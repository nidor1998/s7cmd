//! `batch-run` subcommand.

use anyhow::Result;
use clap::FromArgMatches;
use std::io::{BufRead, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub mod args;
pub mod executor;
pub mod parser;
pub mod progress;
/// Mask credential values in a batch-run line before it is echoed into logs.
mod redact;
pub mod summary;
pub mod validate;

use crate::cli::{BatchRunArgs, Cli};
use executor::{DispatchFn, ExecutorOptions, Interrupt, PreparedLine, resolve_workers};

/// Parse one batch-run line's argv into a `Cli`, using the same
/// post-processed `clap::Command` that `main.rs` uses at the top level.
///
/// `cli_command()` clears the long name on every subcommand's
/// `--auto-complete-shell` (the flag is inherited from upstream args
/// structs and is redundant with the top-level form). Going through it
/// here means per-line `cp --auto-complete-shell <SHELL>` etc. is rejected
/// at parse time with a clean "unexpected argument" error — instead of
/// accepting the line and panicking later when `Config::try_from` calls
/// `parse_storage_path("")` on the absent source positional.
///
/// Direct `Cli::try_parse_from` would skip that mutation and reintroduce
/// the panic. All batch-run line parsing should go through this helper.
///
/// The error is the single-line reason to report. As on the command line, a
/// line is also rejected if a removed environment variable of an option of
/// its subcommand is set. If the line is invalid as well, the reason has both.
fn parse_line_argv(argv: &[String]) -> std::result::Result<Cli, String> {
    // Same rewrites as `main.rs`: an access point for directory buckets
    // given as an ARN is passed on as the access point name, and the
    // settings of the AWS profile are passed on as options.
    let summarize = |e: clap::Error| clap_error_summary(&e.to_string()).to_string();
    let with_removed = |removed: std::result::Result<(), String>, e: clap::Error| match removed {
        Ok(()) => summarize(e),
        Err(removed) => format!("{} {}", flatten(&removed), summarize(e)),
    };
    let matches = crate::profile_settings::try_get_matches(argv)
        .map_err(|e| with_removed(crate::cli::check_removed_env_vars_after_error(argv, &e), e))?;
    let removed = crate::cli::check_removed_env_vars(&matches);
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(e) => return Err(with_removed(removed, e)),
    };
    removed.map_err(|e| flatten(&e))?;
    Ok(cli)
}

pub async fn run(args: BatchRunArgs) -> i32 {
    if args.check_format {
        run_check_format(args)
    } else if args.streaming {
        run_streaming(args).await
    } else {
        run_read_all(args).await
    }
}

/// Drain stdin to EOF without parsing it, so an upstream producer
/// (xargs, a shell loop, etc.) can finish its writes cleanly. If
/// `s7cmd` exits while bytes are still in flight on stdin, the
/// kernel breaks the pipe and the producer gets SIGPIPE on its next
/// write — visible to the user as
/// `xargs: terminated with signal 13`. Reading-and-discarding keeps
/// the pipe open until the producer is done; the data is never
/// parsed because by the time we drain we've already decided to exit
/// with an error.
///
/// Skipped when the script source is a file: stdin isn't the producer
/// in that case, and a real `std::io::copy` would block on a stdin
/// that happens to be connected to something (`< /dev/zero`, etc.).
fn drain_stdin_on_error_exit(args: &BatchRunArgs) {
    if args.script != "-" {
        return;
    }
    let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
}

/// `--check-format` mode. Walk the script line by line; the first
/// tokenize / clap-parse / validate failure (or read I/O error) is
/// reported at error level and the process returns 1 immediately —
/// no further lines are inspected and no command is executed. On a
/// clean walk, log a single info-level success message and return 0.
fn run_check_format(args: BatchRunArgs) -> i32 {
    let source = script_source_label(&args.script);
    let has_issue = if args.script == "-" {
        let stdin = std::io::stdin();
        check_format_lines(stdin.lock(), source)
    } else {
        match std::fs::File::open(&args.script) {
            Ok(f) => check_format_lines(std::io::BufReader::new(f), source),
            Err(e) => {
                tracing::error!(
                    source = source,
                    event = "open_error",
                    error = format!("{e}"),
                    "could not open script",
                );
                drain_stdin_on_error_exit(&args);
                return 1;
            }
        }
    };
    if has_issue {
        drain_stdin_on_error_exit(&args);
        1
    } else {
        tracing::info!(source = source, event = "format_ok", "batch-run format OK",);
        0
    }
}

/// Display label for the script source: `"stdin"` for `-`, the file
/// path otherwise. Used as the `source` structured field on check-format
/// log entries so the user can see at a glance which file is being
/// checked — the real-world failure mode is forgetting `-` and
/// accidentally pointing `batch-run` at a non-script file (`/etc/hosts`,
/// etc.).
fn script_source_label(script: &str) -> &str {
    if script == "-" { "stdin" } else { script }
}

/// Walk lines and stop at the first problem. Returns `true` if an issue
/// was reported (via `tracing::error!`), `false` if every line passed.
/// Per-line errors emit structured fields: `source`, `line`, `event`,
/// and (for invalid lines) `invalid_kind`, `reason`, `raw` — matching
/// the executor path's field shape with an added `source` field for
/// which script was checked.
fn check_format_lines<R: BufRead>(mut reader: R, source: &str) -> bool {
    let mut line_no: usize = 0;
    loop {
        line_no += 1;
        let read = if line_no == 1 {
            parser::read_first_line(&mut reader)
        } else {
            parser::read_line_capped(&mut reader)
        };
        let line = match read {
            Ok(Some(s)) => s,
            Ok(None) => return false,
            Err(e) => {
                tracing::error!(
                    source = source,
                    line = line_no,
                    event = "read_error",
                    error = format!("{e}"),
                    "line read error",
                );
                return true;
            }
        };
        let argv = match parser::tokenize_line(&line) {
            Ok(Some(a)) => a,
            Ok(None) => continue, // blank or comment
            Err(e) => {
                tracing::error!(
                    source = source,
                    line = line_no,
                    event = "invalid",
                    invalid_kind = "tokenize",
                    reason = e.to_string(),
                    raw = redact::redact_secrets(line.trim_end()).as_ref(),
                    "line invalid",
                );
                return true;
            }
        };
        let cli = match parse_line_argv(&argv) {
            Ok(c) => c,
            Err(reason) => {
                tracing::error!(
                    source = source,
                    line = line_no,
                    event = "invalid",
                    invalid_kind = "parse",
                    reason = redact::redact_reason(&reason, line.trim_end()).as_ref(),
                    raw = redact::redact_secrets(line.trim_end()).as_ref(),
                    "line invalid",
                );
                return true;
            }
        };
        let cmd = match cli.command {
            Some(c) => c,
            None => {
                tracing::error!(
                    source = source,
                    line = line_no,
                    event = "invalid",
                    invalid_kind = "empty",
                    reason = "empty command",
                    raw = redact::redact_secrets(line.trim_end()).as_ref(),
                    "line invalid",
                );
                return true;
            }
        };
        if let Err(e) = validate::validate(line_no, &line, &cmd) {
            // validate returns only the underlying error text; source, line,
            // and raw are emitted as separate structured fields here.
            tracing::error!(
                source = source,
                line = line_no,
                event = "invalid",
                invalid_kind = "validate",
                reason = redact::redact_reason(&flatten(&e.to_string()), line.trim_end()).as_ref(),
                raw = redact::redact_secrets(line.trim_end()).as_ref(),
                "line invalid",
            );
            return true;
        }
    }
}

/// Collapse a multi-line error message into a single line so each entry
/// in the error log occupies exactly one line. Used for `validate`
/// errors, whose follow-up lines (`  > <raw>`) carry useful context
/// worth keeping. clap errors take a different path — see
/// `clap_error_summary`.
fn flatten(msg: &str) -> String {
    msg.lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Extract the first non-empty line of a clap error and strip its
/// leading `error: ` prefix, returning a short single-line summary.
///
/// clap formats parse errors as a description line followed by blank-
/// separated `Usage: ...` and `For more information, try '--help'.`
/// blocks. Those trailers are noise in a per-line check-format report
/// (the user already saw the help when they invoked the binary), and
/// the leading `error: ` would otherwise appear right after our own
/// `parse error:` prefix.
fn clap_error_summary(msg: &str) -> &str {
    let first = msg
        .lines()
        .map(str::trim)
        .find(|s| !s.is_empty())
        .unwrap_or("parse error");
    first.strip_prefix("error: ").unwrap_or(first)
}

/// Resolve the failure-stop policy from the (mutually exclusive)
/// `--continue-on-error` and `--max-errors` flags:
///   - `--continue-on-error` → `None` (run every line, never stop on
///     failures).
///   - `--max-errors N`     → `Some(N)` (stop after `N` failures).
///   - neither flag         → `Some(1)` (stop on the first failure —
///     the historical default).
///
/// clap rejects the conflicting combination at parse time, so this
/// function never has to break the tie.
fn error_threshold(args: &BatchRunArgs) -> Option<u64> {
    if args.continue_on_error {
        None
    } else {
        Some(args.max_errors.unwrap_or(1))
    }
}

/// Read-all (default) mode. Read the whole script first (file or stdin),
/// parse and validate every line, then install the SIGINT listener and
/// execute. Original behavior preserved when the script is `-`.
async fn run_read_all(args: BatchRunArgs) -> i32 {
    // Phase 1 - read the script. Default SIGINT behavior applies here, so
    // Ctrl-C immediately kills the process (matching user intuition for
    // "I haven't started anything yet").
    let parsed = if args.script == "-" {
        let stdin = std::io::stdin();
        match parser::read_all(stdin.lock()) {
            Ok(p) => p,
            Err(e) => {
                tracing::error!("{e}");
                return 1;
            }
        }
    } else {
        let file = match std::fs::File::open(&args.script) {
            Ok(f) => f,
            Err(e) => {
                tracing::error!("{}: {e}", args.script);
                return 1;
            }
        };
        match parser::read_all(std::io::BufReader::new(file)) {
            Ok(p) => p,
            Err(e) => {
                tracing::error!("{e}");
                return 1;
            }
        }
    };

    // Phase 2 - parse and validate every line. Still under default SIGINT.
    // Per-line failures (tokenize / clap-parse / empty / validate) are
    // turned into `PreparedLineKind::Invalid` entries here and become
    // exit-2 failures inside the executor — they NO LONGER abort the
    // whole run, so `--max-errors` and `--continue-on-error` apply to
    // them like any other failure.
    let prepared = parse_and_validate(parsed);

    // Phase 3 - install the SIGINT listener. From this point on, Ctrl-C
    // sets the shared flag the executors check before each new spawn;
    // in-flight commands cancel via their own per-subcommand cancellation
    // handlers (registered inside each dispatched command).
    let interrupt: Interrupt = Arc::new(AtomicBool::new(false));
    spawn_sigint_listener(Arc::clone(&interrupt), None);

    let workers = resolve_workers(args.parallel);
    let opts = ExecutorOptions {
        workers,
        error_threshold: error_threshold(&args),
        continue_on_warning: args.continue_on_warning,
        streaming: args.streaming,
        // `--json-tracing` implies machine-readable output — the live
        // progress bar would be visual noise interleaved with JSON, so
        // suppress it just like `--no-progress` does.
        no_progress: args.no_progress || args.json_tracing,
        close_on_stop: false,
    };

    let dispatch: DispatchFn =
        Arc::new(|cmd| Box::pin(async move { crate::dispatch::dispatch(cmd).await }));

    let (code, summary) = if workers == 1 {
        executor::run_sequential(prepared, opts, dispatch, interrupt).await
    } else {
        executor::run_parallel(prepared, opts, dispatch, interrupt).await
    };

    if !args.no_summary {
        // eprintln! panics when stderr is a closed pipe (`s7cmd batch-run
        // ... 2>&1 | head`); the summary is best-effort, like the tracing
        // output, which already ignores a closed stderr.
        let _ = writeln!(
            std::io::stderr(),
            "{}",
            format_summary(&summary, args.json_tracing)
        );
    }

    code
}

/// Install the batch-run SIGINT (Ctrl-C) listener: on the signal, set
/// `interrupt` and wake `notify` if given. The OS-level handler is
/// registered here, synchronously, before the caller starts any work —
/// `tokio::signal::ctrl_c()` inside a spawned task would register only
/// when the task is first polled, and a SIGINT landing before that would
/// hit the default disposition and kill the process with no summary.
///
/// The first signal asks for a graceful stop. The handler stays
/// installed for the life of the process, so the default "Ctrl-C kills"
/// behaviour never comes back on its own; a later signal therefore
/// force-quits with 130, for a line stuck in a call that ignores its own
/// cancellation. A signal within `DUPLICATE_WINDOW` of the first is
/// treated as the same Ctrl-C delivered twice (once from the terminal's
/// process group, once from a wrapper that forwards it), which must not
/// cut short the graceful cancel. The window is far shorter than two
/// deliberate key presses, so pressing Ctrl-C again does force-quit.
fn spawn_sigint_listener(interrupt: Interrupt, notify: Option<Arc<tokio::sync::Notify>>) {
    const DUPLICATE_WINDOW: std::time::Duration = std::time::Duration::from_millis(50);
    let mut first_at: Option<std::time::Instant> = None;
    let mut on_signal = move || {
        if let Some(at) = first_at {
            if at.elapsed() < DUPLICATE_WINDOW {
                return;
            }
            let _ = writeln!(
                std::io::stderr(),
                "batch-run: second interrupt, exiting immediately (no summary)"
            );
            std::process::exit(130);
        }
        first_at = Some(std::time::Instant::now());
        interrupt.store(true, Ordering::SeqCst);
        if let Some(notify) = &notify {
            notify.notify_one();
        }
    };

    #[cfg(any(unix, windows))]
    {
        #[cfg(unix)]
        let listener = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::interrupt());
        #[cfg(windows)]
        let listener = tokio::signal::windows::ctrl_c();
        let mut listener = match listener {
            Ok(l) => l,
            Err(e) => {
                // Without a listener Ctrl-C keeps its default effect of
                // ending the process.
                tracing::debug!("could not install the SIGINT listener: {e}");
                return;
            }
        };
        tokio::spawn(async move {
            while listener.recv().await.is_some() {
                on_signal();
            }
        });
    }

    // Other targets: the portable listener, registered on first poll.
    #[cfg(not(any(unix, windows)))]
    tokio::spawn(async move {
        while tokio::signal::ctrl_c().await.is_ok() {
            on_signal();
        }
    });
}

/// `AsyncRead` over a script source read by a dedicated std thread.
///
/// Used for sources that may never end (stdin, a FIFO). A blocking read
/// of one cannot be cancelled; done on tokio's blocking pool (as
/// `tokio::io::stdin()` and `tokio::fs::File` do) it would keep the
/// runtime from shutting down after an early stop until the pipe closed —
/// forever for `tail -f cmds | s7cmd batch-run --streaming -`. A plain
/// thread is not waited for: when `main` returns, the process exits and
/// the thread goes with it, while the runtime still waits, as usual, for
/// any other blocking work in flight.
struct ThreadReader {
    rx: tokio::sync::mpsc::Receiver<std::io::Result<Vec<u8>>>,
    buf: Vec<u8>,
    pos: usize,
}

impl ThreadReader {
    fn spawn<R: std::io::Read + Send + 'static>(mut source: R) -> Self {
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        std::thread::spawn(move || {
            loop {
                let mut chunk = vec![0u8; 8 * 1024];
                let msg = match source.read(&mut chunk) {
                    Ok(0) => break, // EOF: dropping `tx` ends the stream
                    Ok(n) => {
                        chunk.truncate(n);
                        Ok(chunk)
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => Err(e),
                };
                let failed = msg.is_err();
                // A send error means the reader side is gone: stop.
                if tx.blocking_send(msg).is_err() || failed {
                    break;
                }
            }
        });
        ThreadReader {
            rx,
            buf: Vec::new(),
            pos: 0,
        }
    }
}

impl tokio::io::AsyncRead for ThreadReader {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        out: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        use std::task::Poll;
        if self.pos >= self.buf.len() {
            match self.rx.poll_recv(cx) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(None) => return Poll::Ready(Ok(())), // EOF
                Poll::Ready(Some(Err(e))) => return Poll::Ready(Err(e)),
                Poll::Ready(Some(Ok(chunk))) => {
                    self.buf = chunk;
                    self.pos = 0;
                }
            }
        }
        let n = out.remaining().min(self.buf.len() - self.pos);
        let start = self.pos;
        out.put_slice(&self.buf[start..start + n]);
        self.pos += n;
        Poll::Ready(Ok(()))
    }
}

/// Open the script at `path`, giving up if `interrupt` fires first.
/// Returns `None` on interrupt.
///
/// Opening a FIFO blocks until a writer opens the other end, which may
/// never happen. The open runs on its own thread rather than through
/// `tokio::fs` (tokio's blocking pool): the runtime waits for blocking-pool
/// work at shutdown, so an abandoned open would still keep the process
/// alive until a writer showed up. A detached thread does not hold up the
/// process exit (the same reasoning as `ThreadReader`). `notify_one`
/// stores a permit, so a Ctrl-C that landed before this call is seen too.
async fn open_script_interruptible(
    path: &str,
    interrupt: &tokio::sync::Notify,
) -> Option<std::io::Result<std::fs::File>> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let path = path.to_string();
    std::thread::spawn(move || {
        let _ = tx.send(std::fs::File::open(&path));
    });
    tokio::select! {
        biased;
        _ = interrupt.notified() => None,
        opened = rx => Some(opened.unwrap_or_else(|_| {
            Err(std::io::Error::other("script open thread exited without a result"))
        })),
    }
}

/// Streaming mode. Read and execute lines concurrently. The SIGINT
/// listener is installed BEFORE script reading because read and execute
/// are interleaved — Ctrl-C must abort both halves of the pipeline.
async fn run_streaming(args: BatchRunArgs) -> i32 {
    // Install SIGINT listener early — it sets the shared flag the
    // executor checks and wakes the reader.
    let interrupt: Interrupt = Arc::new(AtomicBool::new(false));
    // Wakes the reader when Ctrl-C lands while it is parked on a read, so
    // a stalled input does not keep the run alive. `notify_one` stores a
    // permit, so a signal that arrives between reads is not lost either.
    let interrupt_notify = Arc::new(tokio::sync::Notify::new());
    spawn_sigint_listener(Arc::clone(&interrupt), Some(Arc::clone(&interrupt_notify)));

    let workers = resolve_workers(args.parallel);
    let opts = ExecutorOptions {
        workers,
        error_threshold: error_threshold(&args),
        continue_on_warning: args.continue_on_warning,
        streaming: args.streaming,
        // See `run_read_all` for the `--json-tracing` rationale.
        no_progress: args.no_progress || args.json_tracing,
        close_on_stop: false, // decided below, once the script is open
    };
    let dispatch: DispatchFn =
        Arc::new(|cmd| Box::pin(async move { crate::dispatch::dispatch(cmd).await }));

    let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<PreparedLine>();

    // Spawn reader task. It reads the script line-by-line, tokenizes/
    // parses/validates each, and forwards a `PreparedLine` on the
    // channel — invalid lines included, as `Invalid` entries. On EOF,
    // read I/O error, ctrl-c, or the executor closing the channel after
    // an early stop, the task returns.
    // File-open failure is reported here before any executor work and
    // short-circuits the run.
    let interrupt_for_reader = Arc::clone(&interrupt_notify);
    let source = script_source_label(&args.script).to_string();
    // `close_on_stop` (see `ExecutorOptions`) for any source that may
    // never end: stdin, and any path that is not a regular file — a FIFO,
    // `/dev/stdin`, a process substitution. Those are read on their own
    // thread (`ThreadReader`); a regular file through `tokio::fs`.
    let mut opts = opts;
    let reader_handle: tokio::task::JoinHandle<Result<ReaderEnd>> = if args.script == "-" {
        opts.close_on_stop = true;
        let reader = tokio::io::BufReader::new(ThreadReader::spawn(std::io::stdin()));
        tokio::spawn(
            async move { streaming_reader(reader, tx, interrupt_for_reader, source).await },
        )
    } else {
        // Ctrl-C while the open is pending ends the run like an idle
        // interrupt (exit 0, as for `-` — see below); nothing has run.
        let Some(opened) = open_script_interruptible(&args.script, &interrupt_notify).await else {
            return 0;
        };
        match opened {
            Ok(f) => {
                let is_file = f.metadata().map(|m| m.is_file()).unwrap_or(false);
                if is_file {
                    let reader = tokio::io::BufReader::new(tokio::fs::File::from_std(f));
                    tokio::spawn(async move {
                        streaming_reader(reader, tx, interrupt_for_reader, source).await
                    })
                } else {
                    opts.close_on_stop = true;
                    let reader = tokio::io::BufReader::new(ThreadReader::spawn(f));
                    tokio::spawn(async move {
                        streaming_reader(reader, tx, interrupt_for_reader, source).await
                    })
                }
            }
            Err(e) => {
                tracing::error!("{}: {e}", args.script);
                return 1;
            }
        }
    };

    // Drive the executor concurrently with the reader. The executor
    // pulls from `rx`; when the reader drops `tx` the channel closes,
    // which the executor uses as the "no more lines" signal.
    let interrupt_flag = Arc::clone(&interrupt);
    let (code, summary) = if workers == 1 {
        executor::run_sequential_streaming(rx, opts, dispatch, interrupt).await
    } else {
        executor::run_parallel_streaming(rx, opts, dispatch, interrupt).await
    };

    // Wait for the reader to finish. It has already returned: the
    // executor only returns once the channel is closed and drained. For a
    // file script that means EOF, so every line after an early stop is
    // counted as skipped. For `-` (`close_on_stop`) the executor closes
    // the channel itself after an early stop, which the reader observes
    // even while parked on a pipe that never ends. The blocking read
    // behind it runs on a `ThreadReader` thread, which does not hold up
    // the process exit.
    //
    // The exit code comes from the lines that ran, plus the interrupt:
    // the executor folds in 130 when Ctrl-C left queued lines unrun, and
    // `with_reader_interrupt` does the same when Ctrl-C stopped the reader
    // before the end of the script. Only a Ctrl-C on a run that had read
    // nothing yet leaves the code alone — an idle interrupted run exits
    // 0, as pinned by `tests/cli_sigint.rs`.
    let final_code = match reader_handle.await {
        Ok(Ok(end)) => with_reader_interrupt(code, interrupt_flag.load(Ordering::SeqCst), end),
        // `--max-errors` ended the run. Decided by position, not timing:
        // the reader reads ahead of the executor, so every line that ran —
        // including the ones that reached the threshold — comes before the
        // bad line, and the run stopped before the bad line would have run.
        // The script was not cut short, so the exit code is what the lines
        // that ran produced, for every source and every interleaving. The
        // error is still shown, as a warning, when the reader got that far
        // (a source closed on stop may be closed before it does).
        Ok(Err(e)) if summary.threshold_reached => {
            tracing::warn!(
                "{} (past the --max-errors stop; not counted)",
                flatten(&e.to_string())
            );
            code
        }
        Ok(Err(e)) => {
            tracing::error!("{}", flatten(&e.to_string()));
            with_reader_failure(code)
        }
        Err(e) => {
            tracing::error!("reader task panicked: {e}");
            with_reader_failure(code)
        }
    };

    if !args.no_summary {
        // Best-effort for the same reason as in `run_read_all`.
        let _ = writeln!(
            std::io::stderr(),
            "{}",
            format_summary(&summary, args.json_tracing)
        );
    }

    final_code
}

/// Fold a streaming-reader failure (read I/O error, over-long line,
/// non-UTF-8 input, reader panic) into the executor's exit code. The run
/// was truncated, so it is a failure (1), combined through the executor's
/// `worse_of` so batch-run has a single exit-code ordering. That ordering
/// ranks 1 above every other code, including 130 (interrupted) and 101
/// (a line panicked): a truncated script must never look like anything
/// but a failure. The reader error itself is already logged.
///
/// This holds even when the user also pressed Ctrl-C (executor code 130):
/// Ctrl-C makes the reader return `Ok` without reading further, so an
/// `Err` comes from a line read before the interrupt — a real defect in
/// the script, which exiting 130 would hide. A read error when
/// `--max-errors` ended the run does not come here; see `run_streaming`.
fn with_reader_failure(code: i32) -> i32 {
    executor::worse_of(code, 1)
}

/// Pick the summary representation: human-readable line by default,
/// JSON object when `--json-tracing` is set on `batch-run`.
fn format_summary(summary: &summary::Summary, json_tracing: bool) -> String {
    if json_tracing {
        summary.format_json()
    } else {
        summary.format()
    }
}

/// How [`streaming_reader`] stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ReaderEnd {
    /// The script was read to its end.
    Eof,
    /// Reading stopped before the end of the script (Ctrl-C, or the
    /// executor closed the channel after an early stop). `lines_read`
    /// counts every line read up to then, blank and comment lines too.
    CutShort { lines_read: usize },
}

/// Fold "Ctrl-C stopped the reader before the end of the script" into the
/// exit code.
///
/// The executor's own interrupt handling (`executor::with_interrupt`) only
/// sees lines that reached the channel. Ctrl-C also stops the reader at
/// once, so with a producer slower than execution
/// (`producer | s7cmd batch-run --streaming -`) the queue can be empty at
/// that moment: no line is counted as skipped, and a running line without
/// Ctrl-C handling of its own still completes with 0. The rest of the
/// script was never read, let alone run, so the run must not exit 0.
///
/// The exception is a run that had read nothing at all yet: an idle
/// interrupted run exits 0, as pinned by `tests/cli_sigint.rs`.
fn with_reader_interrupt(code: i32, interrupted: bool, end: ReaderEnd) -> i32 {
    match end {
        ReaderEnd::CutShort { lines_read } if interrupted && lines_read > 0 => {
            executor::worse_of(code, 130)
        }
        _ => code,
    }
}

/// Async reader loop for streaming mode. Reads the script line by line,
/// tokenizes / parses / validates each line, and pushes a `PreparedLine`
/// onto the channel. Per-line tokenize / clap-parse / empty / validate
/// failures are pushed as `PreparedLineKind::Invalid` so the executor
/// can count them toward `--max-errors` like any other failure — they
/// do NOT short-circuit the reader. Returns:
///   - `Ok(ReaderEnd::Eof)` on EOF.
///   - `Ok(ReaderEnd::CutShort { .. })` on Ctrl-C (`interrupt` notified),
///     or when the executor has closed the channel after stopping early
///     (stdin scripts, see `ExecutorOptions::close_on_stop`). Lines past
///     that point are never read, so they are never reported — which is
///     why the caller has to be told the script was not read to its end.
///   - `Err(_)` only on a true read I/O error (file unreadable, line
///     cap exceeded, non-UTF-8) hit before the channel was closed. The
///     caller prints it and bumps the exit code to 1.
async fn streaming_reader<R>(
    mut reader: R,
    tx: tokio::sync::mpsc::UnboundedSender<PreparedLine>,
    interrupt: Arc<tokio::sync::Notify>,
    source: String,
) -> Result<ReaderEnd>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    let mut line_no: usize = 0;

    loop {
        tokio::select! {
            biased;
            _ = interrupt.notified() => return Ok(ReaderEnd::CutShort { lines_read: line_no }),
            // The executor stopped (`--max-errors` or Ctrl-C) and closed
            // the channel: nothing more will run, so stop reading.
            _ = tx.closed() => return Ok(ReaderEnd::CutShort { lines_read: line_no }),
            result = read_script_line_async(&mut reader, line_no + 1) => {
                line_no += 1;
                let text = match result {
                    Ok(Some(t)) => t,
                    Ok(None) => return Ok(ReaderEnd::Eof),
                    // The executor had already stopped and closed the
                    // channel when this read failed: the line was past the
                    // stop point and was never going to run. Show it, but
                    // it does not fail the run.
                    Err(e) if tx.is_closed() => {
                        tracing::warn!(
                            "{source} read error at line {line_no}: {e} \
                             (after the run stopped; not counted)"
                        );
                        return Ok(ReaderEnd::CutShort { lines_read: line_no });
                    }
                    Err(e) => {
                        return Err(anyhow::anyhow!(
                            "{source} read error at line {line_no}: {e}"
                        ));
                    }
                };

                // Tokenize (skips blank/comment). Tokenize errors flow
                // through as a `TokenizeError` ParsedLine kind so they
                // become exit-2 Invalid lines downstream rather than
                // aborting the reader. Reason carries only the underlying
                // error text — line_no and raw are attached at log time
                // as structured fields by the executor.
                let parsed_kind = match parser::tokenize_line(&text) {
                    Ok(None) => continue, // blank / comment
                    Ok(Some(argv)) => parser::ParsedLineKind::Ok(argv),
                    Err(e) => parser::ParsedLineKind::TokenizeError(e.to_string()),
                };

                let prepared = try_prepare(parser::ParsedLine {
                    line_no,
                    raw: text,
                    kind: parsed_kind,
                });

                if tx.send(prepared).is_err() {
                    // Channel closed; executor finished early.
                    return Ok(ReaderEnd::CutShort { lines_read: line_no });
                }
            }
        }
    }
}

/// Async equivalent of `parser::read_line_capped`. Reads one line from
/// `reader`, capped at `parser::MAX_LINE_LEN` bytes (excluding the `\n`).
/// Returns `Ok(None)` only at EOF before any byte was read; otherwise
/// `Ok(Some(line))` (newline stripped) or `Err` on cap-exceeded /
/// non-UTF-8 / I/O error.
async fn read_line_capped_async<R>(reader: &mut R) -> std::io::Result<Option<String>>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    read_line_capped_async_to(reader, parser::MAX_LINE_LEN).await
}

/// Read script line `line_no` (1-based). The first line goes through the
/// same BOM handling as `parser::read_first_line`: the BOM is stripped and
/// does not count toward `MAX_LINE_LEN`.
async fn read_script_line_async<R>(
    reader: &mut R,
    line_no: usize,
) -> std::io::Result<Option<String>>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    if line_no == 1 {
        parser::finish_first_line(
            read_line_capped_async_to(reader, parser::FIRST_LINE_READ_CAP).await?,
        )
    } else {
        read_line_capped_async(reader).await
    }
}

/// [`read_line_capped_async`] with an explicit byte cap.
async fn read_line_capped_async_to<R>(reader: &mut R, cap: usize) -> std::io::Result<Option<String>>
where
    R: tokio::io::AsyncBufRead + Unpin,
{
    use tokio::io::AsyncBufReadExt;

    let mut buf: Vec<u8> = Vec::new();
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            return if buf.is_empty() {
                Ok(None)
            } else {
                String::from_utf8(buf)
                    .map(Some)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
            };
        }
        match available.iter().position(|&b| b == b'\n') {
            Some(idx) => {
                buf.extend_from_slice(&available[..idx]);
                reader.consume(idx + 1);
                if buf.len() > cap {
                    return Err(parser::too_long_err());
                }
                return String::from_utf8(buf)
                    .map(Some)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e));
            }
            None => {
                buf.extend_from_slice(available);
                let n = available.len();
                reader.consume(n);
                if buf.len() > cap {
                    return Err(parser::too_long_err());
                }
            }
        }
    }
}

/// Convert one `ParsedLine` into a `PreparedLine`. Tokenize / clap-parse
/// / empty-command / validate failures all become `PreparedLineKind::Invalid`
/// with `kind` identifying the failure stage and `reason` carrying the
/// underlying error text. Only successful clap parses with a present
/// subcommand and clean validation become `PreparedLineKind::Cmd`.
/// Per-line failures are NEVER fatal here — the executor schedules
/// `Invalid` lines as exit-2 failures so they count toward `--max-errors`
/// like any runtime failure.
fn try_prepare(parsed: parser::ParsedLine) -> PreparedLine {
    let parser::ParsedLine { line_no, raw, kind } = parsed;
    let kind = match build_prepared_kind(line_no, &raw, kind) {
        Ok(k) => k,
        Err((invalid_kind, reason)) => executor::PreparedLineKind::Invalid {
            kind: invalid_kind,
            reason,
        },
    };
    PreparedLine { line_no, raw, kind }
}

/// `Ok(PreparedLineKind::Cmd(_))` on a successfully parsed + validated line;
/// `Err((InvalidKind, reason))` otherwise. The reason carries only the
/// underlying error text — no `"line N:"` prefix and no raw line tail
/// (those are attached at log time as structured fields).
fn build_prepared_kind(
    line_no: usize,
    raw: &str,
    parsed_kind: parser::ParsedLineKind,
) -> std::result::Result<executor::PreparedLineKind, (executor::InvalidKind, String)> {
    let argv = match parsed_kind {
        parser::ParsedLineKind::TokenizeError(msg) => {
            return Err((executor::InvalidKind::Tokenize, msg));
        }
        parser::ParsedLineKind::Ok(argv) => argv,
    };
    // line_no and raw are attached at log time as structured fields.
    let cli = parse_line_argv(&argv).map_err(|reason| (executor::InvalidKind::Parse, reason))?;
    let cmd = cli
        .command
        .ok_or_else(|| (executor::InvalidKind::Empty, "empty command".to_string()))?;
    validate::validate(line_no, raw, &cmd)
        .map_err(|e| (executor::InvalidKind::Validate, flatten(&e.to_string())))?;
    Ok(executor::PreparedLineKind::Cmd(Box::new(cmd)))
}

/// Phase 2 of `run_read_all`. CPU-bound and embarrassingly parallel:
/// every line goes through clap parsing + validation independently, and
/// the executor cannot start AWS work until the whole Vec is prepared,
/// so this stage was the last serial bottleneck before dispatch. Above a
/// threshold we fan out across `available_parallelism` threads via
/// `thread::scope`; below it the spawn overhead would dominate, so stay
/// sequential. Order is preserved (chunks are merged in submission order)
/// — downstream code keys off `line_no`, but `--max-errors` still wants
/// stable iteration so the user-visible failures correspond to the first
/// failing lines in script order.
fn parse_and_validate(parsed: Vec<parser::ParsedLine>) -> Vec<PreparedLine> {
    const PARALLEL_THRESHOLD: usize = 256;
    let total = parsed.len();
    if total < PARALLEL_THRESHOLD {
        return parsed.into_iter().map(try_prepare).collect();
    }
    let workers = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1)
        .min(total);
    if workers <= 1 {
        return parsed.into_iter().map(try_prepare).collect();
    }
    let chunk_size = total.div_ceil(workers);
    let mut iter = parsed.into_iter();
    let chunks: Vec<Vec<parser::ParsedLine>> = (0..workers)
        .map(|_| iter.by_ref().take(chunk_size).collect())
        .filter(|c: &Vec<_>| !c.is_empty())
        .collect();

    std::thread::scope(|s| {
        let handles: Vec<_> = chunks
            .into_iter()
            .map(|chunk| s.spawn(move || chunk.into_iter().map(try_prepare).collect::<Vec<_>>()))
            .collect();
        let mut out = Vec::with_capacity(total);
        for h in handles {
            // `join()` returns the worker's `Result`. A panic inside
            // `try_prepare` would surface here — propagate it so the
            // caller sees the same failure mode the sequential path has.
            out.extend(h.join().expect("parse_and_validate worker panicked"));
        }
        out
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use parser::ParsedLine;

    fn pl(line_no: usize, raw: &str, argv: &[&str]) -> ParsedLine {
        ParsedLine {
            line_no,
            raw: raw.to_string(),
            kind: parser::ParsedLineKind::Ok(argv.iter().map(|s| s.to_string()).collect()),
        }
    }

    fn pl_tokenize_err(line_no: usize, raw: &str, message: &str) -> ParsedLine {
        ParsedLine {
            line_no,
            raw: raw.to_string(),
            kind: parser::ParsedLineKind::TokenizeError(message.to_string()),
        }
    }

    // ---- parse_and_validate ----
    //
    // Per-line failures are now `PreparedLineKind::Invalid` entries
    // rather than an early `Err` return — the function never bails
    // mid-Vec. Helpers that classify the result by variant.

    fn assert_invalid(line: &PreparedLine, must_contain: &[&str]) {
        match &line.kind {
            executor::PreparedLineKind::Invalid { reason, .. } => {
                for needle in must_contain {
                    assert!(reason.contains(needle), "expected {needle:?} in {reason:?}");
                }
            }
            executor::PreparedLineKind::Cmd(_) => {
                panic!("expected Invalid, got Cmd for line {}", line.line_no)
            }
        }
    }

    fn assert_cmd(line: &PreparedLine) {
        assert!(
            matches!(line.kind, executor::PreparedLineKind::Cmd(_)),
            "expected Cmd for line {}",
            line.line_no
        );
    }

    #[test]
    fn parse_and_validate_empty_input_returns_empty() {
        let out = parse_and_validate(Vec::new());
        assert!(out.is_empty());
    }

    #[test]
    fn parse_and_validate_success_for_one_line() {
        let parsed = vec![pl(
            1,
            "head-bucket s3://bucket",
            &["s7cmd", "head-bucket", "s3://bucket"],
        )];
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].line_no, 1);
        assert_eq!(out[0].raw, "head-bucket s3://bucket");
        assert_cmd(&out[0]);
    }

    #[test]
    fn parse_and_validate_success_for_multiple_lines() {
        let parsed = vec![
            pl(
                1,
                "head-bucket s3://b1",
                &["s7cmd", "head-bucket", "s3://b1"],
            ),
            pl(
                3,
                "head-bucket s3://b2",
                &["s7cmd", "head-bucket", "s3://b2"],
            ),
        ];
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), 2);
        assert_cmd(&out[0]);
        assert_cmd(&out[1]);
    }

    #[test]
    fn parse_and_validate_parse_error_becomes_invalid_with_line_number_and_raw() {
        // Unknown subcommand → clap parse error → `Invalid` PreparedLine.
        // The `reason` carries only the clap summary (no "line N:" prefix).
        let parsed = vec![pl(7, "no-such-command", &["s7cmd", "no-such-command"])];
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].line_no, 7);
        assert_invalid(&out[0], &["no-such-command"]);
        // Verify kind is correctly set.
        assert!(matches!(
            &out[0].kind,
            executor::PreparedLineKind::Invalid {
                kind: executor::InvalidKind::Parse,
                ..
            }
        ));
    }

    /// Per-line `cp --auto-complete-shell <SHELL>` previously panicked
    /// inside `s3util_rs::Config::try_from` because clap accepted the
    /// flag (inherited from upstream `CommonTransferArgs`) with `source` /
    /// `target` left as `None`, and downstream `parse_storage_path("")`
    /// did `unwrap()` on an `Err`. Going through `parse_line_argv` (which
    /// uses `cli_command()`) clears the per-subcommand long name so clap
    /// rejects the flag at parse time. Same behavior the top-level binary
    /// already had — batch-run was the inconsistency.
    #[test]
    fn parse_and_validate_rejects_per_line_auto_complete_shell_on_cp() {
        let parsed = vec![pl(
            4,
            "cp --auto-complete-shell fish",
            &["s7cmd", "cp", "--auto-complete-shell", "fish"],
        )];
        let out = parse_and_validate(parsed);
        assert_invalid(&out[0], &["auto-complete-shell"]);
    }

    #[test]
    fn parse_and_validate_empty_command_becomes_invalid() {
        // `--auto-complete-shell` is a top-level flag that doesn't require
        // a subcommand, so clap parses successfully but `cli.command` is
        // `None` — this exercises the `ok_or_else` branch.
        let parsed = vec![pl(
            2,
            "--auto-complete-shell bash",
            &["s7cmd", "--auto-complete-shell", "bash"],
        )];
        let out = parse_and_validate(parsed);
        assert_invalid(&out[0], &["empty command"]);
    }

    #[test]
    fn parse_and_validate_validate_error_becomes_invalid() {
        // Nested batch-run is rejected by validate::validate. The script
        // positional is required at parse time, so include `-` to reach
        // the validate step.
        let parsed = vec![pl(5, "batch-run -", &["s7cmd", "batch-run", "-"])];
        let out = parse_and_validate(parsed);
        assert_invalid(&out[0], &["nested batch-run"]);
    }

    #[test]
    fn parse_and_validate_continues_past_per_line_errors() {
        // Two lines: first valid, second invalid. Both must appear in
        // the output (Cmd then Invalid) — proving the loop no longer
        // bails at the first per-line failure. This is what makes
        // `--max-errors` apply to parse failures.
        let parsed = vec![
            pl(
                1,
                "head-bucket s3://b1",
                &["s7cmd", "head-bucket", "s3://b1"],
            ),
            pl(2, "batch-run -", &["s7cmd", "batch-run", "-"]),
        ];
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), 2);
        assert_cmd(&out[0]);
        assert_invalid(&out[1], &["nested batch-run"]);
    }

    /// `parse_and_validate` switches to a `thread::scope` fan-out above
    /// `PARALLEL_THRESHOLD` (256) lines. This test sizes the input above
    /// that threshold and mixes `Cmd` and `Invalid` outcomes on alternating
    /// lines, so a regression in either chunk ordering or cross-thread
    /// classification surfaces as a wrong-`line_no` or wrong-variant in the
    /// output. Order preservation is the load-bearing invariant — log
    /// messages and `--max-errors` semantics depend on lines surfacing in
    /// script order.
    #[test]
    fn parse_and_validate_parallel_path_preserves_order_and_results() {
        let n = 300; // > PARALLEL_THRESHOLD (256)
        let parsed: Vec<ParsedLine> = (0..n)
            .map(|i: usize| {
                if i.is_multiple_of(3) {
                    pl(i + 1, "no-such-command", &["s7cmd", "no-such-command"])
                } else {
                    pl(
                        i + 1,
                        "head-bucket s3://b",
                        &["s7cmd", "head-bucket", "s3://b"],
                    )
                }
            })
            .collect();
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), n);
        for (i, p) in out.iter().enumerate() {
            assert_eq!(p.line_no, i + 1, "line_no must match input order");
            if i.is_multiple_of(3) {
                assert_invalid(p, &["no-such-command"]);
            } else {
                assert_cmd(p);
            }
        }
    }

    /// All-Cmd input above the parallel threshold. Variant of the mixed
    /// test that excludes `Invalid` lines — guards a regression where a
    /// worker that happens to hit only `Cmd` lines fails (e.g. a chunk
    /// wholly inside the all-Cmd region behaves differently from a chunk
    /// straddling a mix). Asserts every output is `Cmd` and `line_no`
    /// is monotonic.
    #[test]
    fn parse_and_validate_parallel_path_all_cmd() {
        let n = 280; // > PARALLEL_THRESHOLD
        let parsed: Vec<ParsedLine> = (0..n)
            .map(|i: usize| {
                pl(
                    i + 1,
                    "head-bucket s3://b",
                    &["s7cmd", "head-bucket", "s3://b"],
                )
            })
            .collect();
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), n);
        for (i, p) in out.iter().enumerate() {
            assert_eq!(p.line_no, i + 1);
            assert_cmd(p);
        }
    }

    /// All-Invalid input above the parallel threshold. Mirror of the
    /// all-Cmd test for the failure-classification path. A regression
    /// where the worker thread mishandles `parse_line_argv`'s `Err`
    /// branch (e.g. panics on a clap error) would surface here as a
    /// thread join failure rather than the test silently passing.
    #[test]
    fn parse_and_validate_parallel_path_all_invalid() {
        let n = 280;
        let parsed: Vec<ParsedLine> = (0..n)
            .map(|i: usize| pl(i + 1, "no-such-command", &["s7cmd", "no-such-command"]))
            .collect();
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), n);
        for (i, p) in out.iter().enumerate() {
            assert_eq!(p.line_no, i + 1);
            assert_invalid(p, &["no-such-command"]);
        }
    }

    /// `TokenizeError` ParsedLineKind passes straight through to
    /// `Invalid` without going through `parse_line_argv`. This test
    /// makes sure the parallel path preserves that passthrough — a
    /// chunk dominated by tokenize errors should not pull every line
    /// through the clap parser. The exact chunk dispatch is racy but
    /// the per-line outcome is deterministic.
    #[test]
    fn parse_and_validate_parallel_path_with_tokenize_errors() {
        let n = 270;
        let parsed: Vec<ParsedLine> = (0..n)
            .map(|i: usize| {
                if i.is_multiple_of(2) {
                    pl_tokenize_err(
                        i + 1,
                        "cp \"unterminated",
                        &format!(
                            "line {}: parse error: malformed quoting: cp \"unterminated",
                            i + 1
                        ),
                    )
                } else {
                    pl(
                        i + 1,
                        "head-bucket s3://b",
                        &["s7cmd", "head-bucket", "s3://b"],
                    )
                }
            })
            .collect();
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), n);
        for (i, p) in out.iter().enumerate() {
            assert_eq!(p.line_no, i + 1);
            if i.is_multiple_of(2) {
                // Tokenize-error message comes through verbatim from
                // ParsedLineKind::TokenizeError; verify the
                // characteristic "malformed quoting" substring survived
                // the cross-thread move.
                assert_invalid(p, &["malformed quoting"]);
            } else {
                assert_cmd(p);
            }
        }
    }

    /// Boundary-case sentinel: exactly `PARALLEL_THRESHOLD` lines hits
    /// the parallel path (the guard is `total < PARALLEL_THRESHOLD`),
    /// so this is the smallest input that exercises `thread::scope`.
    /// Pinning the count to a literal mirrors the constant — if someone
    /// raises the threshold without updating this test it will stop
    /// covering the parallel boundary, which is exactly when a follow-up
    /// review should look at it.
    #[test]
    fn parse_and_validate_at_parallel_threshold_boundary() {
        let n = 256; // == PARALLEL_THRESHOLD
        let parsed: Vec<ParsedLine> = (0..n)
            .map(|i: usize| {
                pl(
                    i + 1,
                    "head-bucket s3://b",
                    &["s7cmd", "head-bucket", "s3://b"],
                )
            })
            .collect();
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), n);
        for (i, p) in out.iter().enumerate() {
            assert_eq!(p.line_no, i + 1);
            assert_cmd(p);
        }
    }

    /// Below the threshold the function stays sequential — covered by
    /// the smaller-input tests above, but a 255-line case is the direct
    /// neighbor of the boundary test and the one most at risk of an
    /// off-by-one in a future threshold tweak.
    #[test]
    fn parse_and_validate_just_below_parallel_threshold_sequential_path() {
        let n = 255; // < PARALLEL_THRESHOLD
        let parsed: Vec<ParsedLine> = (0..n)
            .map(|i: usize| {
                pl(
                    i + 1,
                    "head-bucket s3://b",
                    &["s7cmd", "head-bucket", "s3://b"],
                )
            })
            .collect();
        let out = parse_and_validate(parsed);
        assert_eq!(out.len(), n);
        for (i, p) in out.iter().enumerate() {
            assert_eq!(p.line_no, i + 1);
            assert_cmd(p);
        }
    }

    /// Empty input takes the sequential-path early-return (`total <
    /// PARALLEL_THRESHOLD`); guard that the parallel path's chunk-split
    /// math wasn't accidentally wired into the empty case (which would
    /// produce zero non-empty chunks and try to spawn zero workers).
    #[test]
    fn parse_and_validate_empty_input_does_not_panic_in_parallel_path() {
        let out = parse_and_validate(Vec::new());
        assert!(out.is_empty());
    }

    #[test]
    fn parse_and_validate_propagates_tokenize_error_kind_as_invalid() {
        // `parser::read_all` now surfaces tokenize failures as
        // `TokenizeError` ParsedLineKind. Verify `parse_and_validate`
        // converts that 1:1 into an `Invalid` PreparedLine carrying
        // the same message — no re-formatting, just a passthrough.
        let parsed = vec![pl_tokenize_err(
            9,
            "cp \"unterminated",
            "line 9: parse error: malformed quoting: cp \"unterminated",
        )];
        let out = parse_and_validate(parsed);
        assert_invalid(&out[0], &["line 9", "parse error", "malformed"]);
    }

    // ---- run / run_read_all / run_streaming with empty stdin ----
    // NOTE: tests that drive `run(...)` or `streaming_reader(...)` directly
    // are intentionally omitted. Both read from `tokio::io::stdin()`, which
    // cannot be redirected from inside the test process — with an interactive
    // terminal (the default for `cargo test`), they hang indefinitely instead
    // of receiving EOF. Coverage of those paths is provided by the
    // process-level integration tests in `tests/batch_run.rs`, which can
    // pipe a closed stdin via `Stdio::piped()`.

    // ---- read_line_capped_async ----
    //
    // Drive the async helper directly with an in-memory `&[u8]` (which
    // implements `tokio::io::AsyncBufRead` via `BufReader`) — this avoids
    // the stdin-hang problem above and exercises the same cap logic that
    // streaming_reader relies on.

    use parser::MAX_LINE_LEN;

    #[tokio::test]
    async fn capped_async_returns_none_at_eof() {
        let buf: &[u8] = b"";
        let mut r = tokio::io::BufReader::new(buf);
        assert!(read_line_capped_async(&mut r).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn capped_async_handles_final_line_without_newline() {
        let buf: &[u8] = b"hello";
        let mut r = tokio::io::BufReader::new(buf);
        assert_eq!(
            read_line_capped_async(&mut r).await.unwrap().unwrap(),
            "hello"
        );
        assert!(read_line_capped_async(&mut r).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn capped_async_accepts_line_at_max_len() {
        let mut s = String::with_capacity(MAX_LINE_LEN + 1);
        s.extend(std::iter::repeat_n('x', MAX_LINE_LEN));
        s.push('\n');
        let bytes = s.as_bytes();
        let mut r = tokio::io::BufReader::new(bytes);
        let line = read_line_capped_async(&mut r).await.unwrap().unwrap();
        assert_eq!(line.len(), MAX_LINE_LEN);
    }

    #[tokio::test]
    async fn capped_async_rejects_line_over_max_len() {
        let mut s = String::with_capacity(MAX_LINE_LEN + 2);
        s.extend(std::iter::repeat_n('x', MAX_LINE_LEN + 1));
        s.push('\n');
        let bytes = s.as_bytes();
        let mut r = tokio::io::BufReader::new(bytes);
        let err = read_line_capped_async(&mut r).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("exceeds"));
    }

    #[tokio::test]
    async fn capped_async_rejects_non_utf8_final_line_without_terminator() {
        let bytes: &[u8] = &[b'l', b's', 0xff, 0xfe];
        let mut r = tokio::io::BufReader::new(bytes);
        let err = read_line_capped_async(&mut r).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn capped_async_rejects_long_line_without_terminator() {
        let s: String = std::iter::repeat_n('x', MAX_LINE_LEN + 1).collect();
        let bytes = s.as_bytes();
        let mut r = tokio::io::BufReader::new(bytes);
        let err = read_line_capped_async(&mut r).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    #[test]
    fn with_reader_failure_promotes_success_and_warnings_to_failure() {
        assert_eq!(with_reader_failure(0), 1);
        assert_eq!(with_reader_failure(3), 1);
        assert_eq!(with_reader_failure(4), 1);
        assert_eq!(with_reader_failure(2), 1);
        assert_eq!(with_reader_failure(1), 1);
    }

    #[test]
    fn with_reader_failure_overrides_interrupt_and_panic_codes() {
        assert_eq!(with_reader_failure(130), 1);
        assert_eq!(with_reader_failure(101), 1);
    }

    /// A UTF-8 BOM on the first script line must be stripped in streaming
    /// mode too, so the line reaches the executor as a real command.
    #[tokio::test]
    async fn streaming_reader_strips_utf8_bom_from_first_line() {
        let input = "\u{FEFF}head-bucket s3://b1\n";
        let reader = tokio::io::BufReader::new(input.as_bytes());
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<PreparedLine>();
        let interrupt = Arc::new(tokio::sync::Notify::new());
        streaming_reader(reader, tx, interrupt, "test".to_string())
            .await
            .unwrap();
        let line = rx.recv().await.expect("one prepared line");
        assert_eq!(line.raw, "head-bucket s3://b1");
        assert!(
            matches!(line.kind, executor::PreparedLineKind::Cmd(_)),
            "BOM-prefixed first line must parse as a command"
        );
        assert!(rx.recv().await.is_none());
    }

    /// After a `--max-errors` stop the executor must not wait for the
    /// script to end: with an input that stalls (`tail -f cmds | ...`),
    /// the run used to hang because the executor drained the channel
    /// until the reader saw EOF. Now the executor closes the channel and
    /// the reader, parked on the stalled read, returns at once.
    async fn stalled_input_stops_after_threshold(workers: usize) {
        use tokio::io::AsyncWriteExt;
        let (mut writer, read_half) = tokio::io::duplex(1024);
        // One failing line, then the input stalls (writer kept open).
        writer.write_all(b"head-bucket s3://b1\n").await.unwrap();
        let reader = tokio::io::BufReader::new(read_half);
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<PreparedLine>();
        let interrupt_notify = Arc::new(tokio::sync::Notify::new());
        let reader_handle = tokio::spawn(streaming_reader(
            reader,
            tx,
            interrupt_notify,
            "stdin".to_string(),
        ));
        let opts = ExecutorOptions {
            workers,
            error_threshold: Some(1),
            continue_on_warning: false,
            streaming: true,
            no_progress: true,
            close_on_stop: true,
        };
        let dispatch: DispatchFn = Arc::new(|_cmd| Box::pin(async { 1 }));
        let interrupt: Interrupt = Arc::new(AtomicBool::new(false));
        let run = async {
            let (code, summary) = if workers == 1 {
                executor::run_sequential_streaming(rx, opts, dispatch, interrupt).await
            } else {
                executor::run_parallel_streaming(rx, opts, dispatch, interrupt).await
            };
            (code, summary, reader_handle.await)
        };
        let (code, summary, reader_result) =
            tokio::time::timeout(std::time::Duration::from_secs(5), run)
                .await
                .expect("batch-run hung on a stalled input after --max-errors stop");
        assert_eq!(code, 1);
        assert_eq!(summary.failed, 1);
        assert!(
            matches!(reader_result, Ok(Ok(ReaderEnd::CutShort { .. }))),
            "{reader_result:?}"
        );
        drop(writer);
    }

    #[tokio::test]
    async fn sequential_streaming_stalled_input_stops_after_threshold() {
        stalled_input_stops_after_threshold(1).await;
    }

    #[tokio::test]
    async fn parallel_streaming_stalled_input_stops_after_threshold() {
        stalled_input_stops_after_threshold(2).await;
    }

    /// Streaming mode applies the same BOM allowance as `read_all`: the
    /// BOM on line 1 does not count toward `MAX_LINE_LEN`.
    #[tokio::test]
    async fn streaming_first_line_bom_does_not_count_toward_cap() {
        let body = "x".repeat(MAX_LINE_LEN);
        let input = format!("\u{FEFF}{body}\n{body}x\n");
        let mut r = tokio::io::BufReader::new(input.as_bytes());
        assert_eq!(
            read_script_line_async(&mut r, 1).await.unwrap(),
            Some(body.clone())
        );
        // Later lines get no allowance.
        assert!(read_script_line_async(&mut r, 2).await.is_err());
    }

    /// A file script is not closed early: after a `--max-errors` stop the
    /// reader still runs to EOF, so every remaining line of this (valid)
    /// script is counted as skipped and the count does not depend on
    /// reader timing.
    #[tokio::test]
    async fn file_script_counts_every_line_after_stop_as_skipped() {
        for workers in [1, 2] {
            let script = "head-bucket s3://b1\n".repeat(50);
            let reader = tokio::io::BufReader::new(std::io::Cursor::new(script.into_bytes()));
            let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<PreparedLine>();
            let reader_handle = tokio::spawn(streaming_reader(
                reader,
                tx,
                Arc::new(tokio::sync::Notify::new()),
                "script.txt".to_string(),
            ));
            let opts = ExecutorOptions {
                workers,
                error_threshold: Some(1),
                continue_on_warning: false,
                streaming: true,
                no_progress: true,
                close_on_stop: false,
            };
            let dispatch: DispatchFn = Arc::new(|_cmd| Box::pin(async { 1 }));
            let interrupt: Interrupt = Arc::new(AtomicBool::new(false));
            let (_, summary) = if workers == 1 {
                executor::run_sequential_streaming(rx, opts, dispatch, interrupt).await
            } else {
                executor::run_parallel_streaming(rx, opts, dispatch, interrupt).await
            };
            assert!(matches!(reader_handle.await, Ok(Ok(ReaderEnd::Eof))));
            assert_eq!(
                summary.failed + summary.skipped,
                50,
                "workers={workers}: {summary:?}"
            );
        }
    }

    /// `ThreadReader` delivers a source's bytes and then EOF.
    #[tokio::test]
    async fn thread_reader_reads_to_eof() {
        let data: Vec<u8> = (0..50_000u32).map(|i| (i % 251) as u8).collect();
        let mut r = ThreadReader::spawn(std::io::Cursor::new(data.clone()));
        let mut got = Vec::new();
        tokio::io::AsyncReadExt::read_to_end(&mut r, &mut got)
            .await
            .unwrap();
        assert_eq!(got, data);
    }

    /// Ctrl-C must wake a reader parked on a stalled input.
    #[tokio::test]
    async fn streaming_reader_returns_on_interrupt_while_parked() {
        let (_writer, read_half) = tokio::io::duplex(64);
        let reader = tokio::io::BufReader::new(read_half);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<PreparedLine>();
        let interrupt_notify = Arc::new(tokio::sync::Notify::new());
        interrupt_notify.notify_one();
        let r = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            streaming_reader(reader, tx, interrupt_notify, "stdin".to_string()),
        )
        .await
        .expect("reader ignored the interrupt");
        assert_eq!(r.unwrap(), ReaderEnd::CutShort { lines_read: 0 });
    }

    /// The reader reports how far it got, so the caller can tell a Ctrl-C
    /// that cut the script short from one on an input that never started.
    #[tokio::test]
    async fn streaming_reader_reports_lines_read_before_interrupt() {
        use tokio::io::AsyncWriteExt;
        let (mut writer, read_half) = tokio::io::duplex(1024);
        writer.write_all(b"head-bucket s3://b1\n").await.unwrap();
        let reader = tokio::io::BufReader::new(read_half);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<PreparedLine>();
        let interrupt_notify = Arc::new(tokio::sync::Notify::new());
        let handle = tokio::spawn(streaming_reader(
            reader,
            tx,
            Arc::clone(&interrupt_notify),
            "stdin".to_string(),
        ));
        // The line has been read once it arrives; the input then stalls
        // (writer kept open) and Ctrl-C wakes the parked reader.
        assert!(rx.recv().await.is_some());
        interrupt_notify.notify_one();
        let end = tokio::time::timeout(std::time::Duration::from_secs(5), handle)
            .await
            .expect("reader ignored the interrupt")
            .unwrap()
            .unwrap();
        assert_eq!(end, ReaderEnd::CutShort { lines_read: 1 });
        drop(writer);
    }

    /// An input that ends is `Eof`, not cut short.
    #[tokio::test]
    async fn streaming_reader_reports_eof() {
        let reader = tokio::io::BufReader::new(&b"head-bucket s3://b1\n"[..]);
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<PreparedLine>();
        let end = streaming_reader(
            reader,
            tx,
            Arc::new(tokio::sync::Notify::new()),
            "test".to_string(),
        )
        .await
        .unwrap();
        assert_eq!(end, ReaderEnd::Eof);
    }

    /// Ctrl-C that stopped the reader before the end of the script must
    /// not leave the exit code at 0, even when no queued line was skipped;
    /// an idle interrupt, a normal EOF and a non-interrupt stop do.
    #[test]
    fn with_reader_interrupt_folds_130_only_for_a_cut_short_script() {
        let cut = ReaderEnd::CutShort { lines_read: 3 };
        let idle = ReaderEnd::CutShort { lines_read: 0 };
        assert_eq!(with_reader_interrupt(0, true, cut), 130);
        // A worse code from a line that ran still wins.
        assert_eq!(with_reader_interrupt(1, true, cut), 1);
        assert_eq!(with_reader_interrupt(0, true, idle), 0);
        assert_eq!(with_reader_interrupt(0, true, ReaderEnd::Eof), 0);
        // Cut short by a `--max-errors` stop, no Ctrl-C.
        assert_eq!(with_reader_interrupt(2, false, cut), 2);
        assert_eq!(with_reader_interrupt(0, false, cut), 0);
    }

    /// `streaming_reader` is generic over `AsyncBufRead`; in production
    /// it's called with both `tokio::io::stdin()` and `tokio::fs::File`.
    /// On a read I/O error it must name the *actual* source (file path or
    /// "stdin"), not a hardcoded label. Drive it with an in-memory reader
    /// big enough to trip the line-length cap and assert the message
    /// carries the supplied source string.
    #[tokio::test]
    async fn streaming_reader_io_error_uses_source_label() {
        // MAX_LINE_LEN + 1 bytes, no newline → cap-exceeded I/O error.
        let s: String = std::iter::repeat_n('x', MAX_LINE_LEN + 1).collect();
        let reader = tokio::io::BufReader::new(s.as_bytes());
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel::<PreparedLine>();
        let interrupt = Arc::new(tokio::sync::Notify::new());
        let err = streaming_reader(reader, tx, interrupt, "/tmp/script.txt".to_string())
            .await
            .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("/tmp/script.txt read error"),
            "expected source-prefixed read-error message; got: {msg}"
        );
        assert!(msg.contains("line 1"), "msg: {msg}");
    }

    #[tokio::test]
    async fn capped_async_rejects_invalid_utf8() {
        let bytes: &[u8] = &[0xff, 0xfe, b'\n'];
        let mut r = tokio::io::BufReader::new(bytes);
        let err = read_line_capped_async(&mut r).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::InvalidData);
    }

    // ---- check_format_lines ----
    //
    // The function emits the first problem via `tracing::error!` and
    // returns a bool. We can verify the bool without a tracing
    // subscriber. Fail-fast behaviour and visible log output are
    // exercised by the process-level integration tests in
    // `tests/batch_run.rs`.

    #[test]
    fn check_format_lines_empty_input_is_clean() {
        let input: &[u8] = b"";
        assert!(!check_format_lines(input, "test"));
    }

    #[test]
    fn check_format_lines_only_blank_and_comment_is_clean() {
        let input: &[u8] = b"\n# comment\n   \n";
        assert!(!check_format_lines(input, "test"));
    }

    #[test]
    fn check_format_lines_bom_prefixed_script_is_clean() {
        let input: &[u8] = "\u{FEFF}# header\nhead-bucket s3://b1\n".as_bytes();
        assert!(!check_format_lines(input, "test"));
        let input: &[u8] = "\u{FEFF}head-bucket s3://b1\n".as_bytes();
        assert!(!check_format_lines(input, "test"));
    }

    #[test]
    fn check_format_lines_valid_commands_is_clean() {
        let input: &[u8] = b"head-bucket s3://b1\ncreate-bucket --dry-run s3://b2\n";
        assert!(!check_format_lines(input, "test"));
    }

    #[test]
    fn check_format_lines_tokenize_error_returns_true() {
        // Unbalanced quote → shlex rejects.
        let input: &[u8] = b"cp \"oops\n";
        assert!(check_format_lines(input, "test"));
    }

    #[test]
    fn check_format_lines_clap_parse_error_returns_true() {
        let input: &[u8] = b"no-such-command\n";
        assert!(check_format_lines(input, "test"));
    }

    #[test]
    fn script_source_label_maps_dash_to_stdin() {
        assert_eq!(script_source_label("-"), "stdin");
    }

    #[test]
    fn script_source_label_passes_through_paths() {
        assert_eq!(script_source_label("/etc/hosts"), "/etc/hosts");
        assert_eq!(script_source_label("./script.txt"), "./script.txt");
    }

    #[test]
    fn clap_error_summary_strips_error_prefix_and_trailers() {
        let msg = "error: unrecognized subcommand '127.0.0.1'\n\
                   \n\
                   Usage: s7cmd [OPTIONS] [COMMAND]\n\
                   \n\
                   For more information, try '--help'.\n";
        assert_eq!(
            clap_error_summary(msg),
            "unrecognized subcommand '127.0.0.1'"
        );
    }

    #[test]
    fn clap_error_summary_handles_message_without_error_prefix() {
        let msg = "missing required argument <FILE>\n";
        assert_eq!(clap_error_summary(msg), "missing required argument <FILE>");
    }

    #[test]
    fn clap_error_summary_handles_empty_input() {
        assert_eq!(clap_error_summary(""), "parse error");
    }

    #[test]
    fn clap_error_summary_skips_leading_blank_lines() {
        let msg = "\n\nerror: bad thing\n\nUsage: ...";
        assert_eq!(clap_error_summary(msg), "bad thing");
    }

    #[test]
    fn check_format_lines_validate_error_returns_true() {
        // Nested batch-run rejected by validate.
        let input: &[u8] = b"batch-run -\n";
        assert!(check_format_lines(input, "test"));
    }

    #[test]
    fn check_format_lines_stops_at_first_error() {
        // First line is bad. The function must return true after that
        // line; later bad lines are not consumed. `Cursor<&[u8]>`
        // implements `BufRead` directly, so its position tracks exactly
        // what `check_format_lines` consumed (no read-ahead from a
        // wrapping `BufReader`).
        use std::io::{Cursor, Read};
        let payload = b"no-such-command\nbatch-run -\ncp s3://b/k -\n";
        let mut cursor = Cursor::new(&payload[..]);
        assert!(
            check_format_lines(&mut cursor, "test"),
            "first bad line must be reported"
        );
        let mut rest = String::new();
        cursor.read_to_string(&mut rest).unwrap();
        assert!(
            rest.contains("batch-run -"),
            "later lines must remain unread; rest={rest:?}"
        );
    }

    #[test]
    fn check_format_lines_read_error_returns_true() {
        // A line over the 16 KiB cap triggers a read I/O error.
        let mut s = String::with_capacity(parser::MAX_LINE_LEN + 3);
        s.push('#');
        s.extend(std::iter::repeat_n('x', parser::MAX_LINE_LEN));
        s.push('\n');
        assert!(check_format_lines(s.as_bytes(), "test"));
    }
}
