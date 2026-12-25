# s7cmd

[![Crates.io](https://img.shields.io/crates/v/s7cmd.svg)](https://crates.io/crates/s7cmd)
[![GitHub](https://img.shields.io/github/downloads/nidor1998/s7cmd/total?label=downloads%20%28GitHub%29)](https://github.com/nidor1998/s7cmd/releases)
[![License](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](https://opensource.org/licenses/Apache-2.0)
![CI](https://github.com/nidor1998/s7cmd/actions/workflows/ci.yml/badge.svg?branch=main)
[![codecov](https://codecov.io/gh/nidor1998/s7cmd/graph/badge.svg?token=XFICDPTMDG)](https://codecov.io/gh/nidor1998/s7cmd)

A reliable, flexible, and fast command-line tool for Amazon S3.

s7cmd covers most of the S3 API from one binary: object operations
(`ls`, `cp`, `mv`, `rename`, `rm`, `sync`, `clean`), bucket
administration (lifecycle, policy, encryption, CORS, public access
block, website, logging, notification, and more), and `batch-run`
for executing many s7cmd commands in a single process. Its emphasis
is on `sync`, `ls`, `clean`, and `batch-run`; see
[Who is this for?](#who-is-this-for).

It is aimed at work where both performance and correctness matter:
data engineering pipelines, ML training data preparation,
multi-account bucket governance, and integrity-critical migrations.

s7cmd is a thin command-line wrapper over four Rust libraries by the
same author, [s3sync](https://github.com/nidor1998/s3sync),
[s3ls-rs](https://github.com/nidor1998/s3ls-rs),
[s3util-rs](https://github.com/nidor1998/s3util-rs), and
[s3rm-rs](https://github.com/nidor1998/s3rm-rs), built on
`aws-sdk-rust` and `tokio`. s3sync and s3rm-rs began as separate
tools; in response to user requests for a unified interface, their
functionality was split into focused libraries and bundled into
s7cmd.

## Who is this for?

s7cmd covers most of the S3 API, but four things set it apart from
other S3 tools: the advanced functionality of the `sync`, `ls`, and
`clean` subcommands, and `batch-run`. **If you do not need those
features, there may be no reason to use s7cmd**: the AWS CLI or
another S3 tool you already use is likely sufficient for plain copies,
listings, and bucket configuration.

`sync`, `ls`, and `clean` are each a tool in its own right, with its
own README. Read them to decide whether s7cmd is worth adopting:

- **`sync`** — [s3sync](https://github.com/nidor1998/s3sync)
  ([README](https://github.com/nidor1998/s3sync/blob/main/README.md),
  [full README](https://github.com/nidor1998/s3sync/blob/main/FULL_README.md)).
  An alternative to `aws s3 sync` for users who need reliable
  synchronization and evidence of data integrity: end-to-end object
  integrity check (ETag and additional checksums:
  SHA256/SHA1/CRC32/CRC32C/CRC64NVME/MD5/SHA512/XXHASH128/XXHASH3/XXHASH64),
  ETag- and checksum-based incremental transfer, flexible filtering (regex,
  size, modified time, user-defined metadata, tagging), versioning and
  point-in-time snapshot, server-side copy, Amazon S3 Express One Zone
  support, sync statistics report, rate limiting, and Lua scripting
  and callbacks.
- **`ls`** — [s3ls-rs](https://github.com/nidor1998/s3ls-rs)
  ([README](https://github.com/nidor1998/s3ls-rs/blob/main/README.md)).
  An alternative to `aws s3 ls` for buckets with hundreds of thousands
  or millions of objects: it discovers prefixes and lists them
  concurrently instead of one page at a time. Against Amazon S3 from
  an EC2 instance, and depending on how the objects are arranged under
  prefixes, it can list over 300,000 objects per second. It supports
  versioning (all versions, including delete markers), and offers
  filtering (regex, size, modified time, storage class), sorting, and
  text, TSV, one-per-line, or JSON output. Each format is designed for
  its reader: aligned text for people, and TSV, one-per-line, or JSON
  for other commands.
- **`clean`** — [s3rm-rs](https://github.com/nidor1998/s3rm-rs)
  ([README](https://github.com/nidor1998/s3rm-rs/blob/main/README.md)).
  An alternative to `aws s3 rm --recursive` for bulk deletion: batch
  deletion with parallel workers and constant memory usage, at
  approximately 2,000 to 3,000 objects per second against a standard
  Amazon S3 bucket. It supports versioning (delete all versions, keep
  only the latest versions, or delete only delete markers) and
  advanced filtering: regex, size, modified time, user-defined
  metadata, and tagging, plus a Lua script that decides, object by
  object, what to delete. Safety features include dry-run,
  confirmation, and a deletion limit.
- **`batch-run`** — s7cmd-only; see [`batch-run`](#batch-run) below.
  It reads s7cmd commands from a file or stdin, one per line, and
  executes them in the same process, optionally in parallel, so that
  thousands of small operations (per-object tagging, mixed
  bucket-configuration edits, and so on) run without spawning a
  process per command. Depending on how you use it, this can be very
  useful, but it is not intended for high-throughput transfer of large
  workloads; use `sync` for that.

  For example, this empties every bucket whose name contains
  `test-data-bucket`, all object versions included, 32 buckets at a
  time (explained under [`batch-run`](#batch-run)):

  ```console
  $ s7cmd ls -1 \
          | rg 'test-data-bucket' \
          | sed 's|^|clean -f --show-no-progress --delete-all-versions s3://|' \
          | s7cmd batch-run - --parallel 32
  [========================================] 148/148 (148 successes, 0 failures, 0 warnings, 0 skipped) 00:00:01
  batch-run: 148 succeeded, 0 failed, 0 warnings, 0 skipped, elapsed 1.8s
  ```

The remaining subcommands (`cp`, `mv`, `rm`, bucket and object
configuration, and so on) come from
[s3util-rs](https://github.com/nidor1998/s3util-rs)
([README](https://github.com/nidor1998/s3util-rs/blob/main/README.md)).
They are included so that one binary covers day-to-day S3 work, and
`cp` and `mv` also verify transfers end to end. That breadth is a
convenience, not what sets s7cmd apart.

## Features highlights

s7cmd is designed to pursue reliability and performance as equal goals,
rather than trading one for the other.

- **Single binary, full coverage.** Object transfer, bulk delete, and
  every common bucket-level configuration in one tool.
- **Strong integrity verification.** `sync`, `cp`, and `mv` verify
  transferred objects end to end, so that what arrives at the target
  is what was read from the source, and a finished `sync` can be
  verified again afterwards. See
  [End-to-end object integrity check](#end-to-end-object-integrity-check).
- **Predictable performance.** Configurable workers, multipart
  thresholds, and chunk sizes; bounded memory footprint suitable for
  small instances and large CI runners alike.
- **Apache-2.0 licensed.** No copyleft concerns for enterprise
  deployment or container distribution.

### End-to-end object integrity check

The most notable feature of s7cmd is the end-to-end object integrity
check implemented by the transfer commands: `sync`, `cp`, and `mv`.

s7cmd was designed for strict requirements, where a transfer must
complete with no single-bit errors or transfer errors. It also
supports post-transfer verification with the
`sync --report-sync-status` option.

- s7cmd calculates the ETag (MD5 or equivalent) for each object and
  compares it with the ETag in the target.
- An object that exists on the local disk is read from the disk and
  compared with the checksum in the source or target.
- In the case of S3 to S3, s7cmd simply compares the ETags calculated
  by S3.
- With Amazon S3, s7cmd also uses an additional checksum (CRC64NVME) by
  default. Another algorithm
  (SHA256/SHA1/CRC32/CRC32C/MD5/SHA512/XXHASH128/XXHASH3/XXHASH64) can
  be selected instead.

For example, a sync with an additional SHA256 checksum reports the
verification result in its summary line:

```bash
$ s7cmd sync --additional-checksum-algorithm SHA256 test_data s3://xxxxx
772.00 KiB | 772.00 KiB/sec,  transferred 100 objects | 100 objects/sec,  etag verified 100 objects,  checksum verified 100 objects ...(omitted)
```

`transferred 100 objects | 100 objects/sec,  etag verified 100 objects,  checksum verified 100 objects`
means that all objects have been transferred and ETag (MD5 or
equivalent) and additional checksum (SHA256 in this case) have been
verified successfully.

When a verification fails, the result depends on what did not match:

- **`sync`:** a CRC64NVME mismatch is an error, and the sync fails with
  exit code `1`. The exception is a local source file that was modified
  during the transfer, which is reported as a warning. Any other mismatch
  is a warning: the transfer continues, a warning message is shown, the
  summary counts the object under `warning`, and the exit code is `3`
  instead of `0`.
- **`cp` and `mv`:** any mismatch in an upload from local or stdin, and
  any full-object checksum mismatch, is an error (exit code `1`). Other
  mismatches are warnings (exit code `3`).

Some mismatches are only warnings because they do not always mean
corruption. The ETag and composite checksums of a multipart object
depend on the chunk size used for the multipart upload, so the values
can differ between source and target even when the data was transferred
accurately. Full-object checksums such as CRC64NVME are the exception:
they do not depend on the chunk size.

Two cases are not fully verified by the ETag alone:

- For objects encrypted with SSE-KMS, SSE-C, or DSSE-KMS, the ETag is
  not an MD5 digest and cannot be verified. Use an additional checksum
  to verify these objects.
- For multipart objects downloaded from S3 or copied from S3 to S3,
  s7cmd verifies as much as possible, because the ETag depends on the
  part sizes used at upload. With `--auto-chunksize`, s7cmd matches
  the source part sizes and always verifies, at the cost of more API
  calls and time.

With Amazon S3, `cp` and `mv` also verify with an additional checksum
(CRC64NVME, full object) by default, without any option. `sync` does the
same.

- **Upload (local or stdin to S3):** the object is uploaded with a
  CRC64NVME checksum, and the value S3 reports is compared with the one
  calculated from the source.
- **S3 to S3:** the target is uploaded with a CRC64NVME checksum and
  compared with the CRC64NVME checksum of the source object.
- **Download (S3 to local or stdout):** the checksum stored on the source
  object is compared with the one calculated from the downloaded data.

For objects that are already in S3, this verification depends on the
checksum they were uploaded with. If the source object has no checksum,
or its checksum is not CRC64NVME, the default CRC64NVME verification is
not performed, and no warning is shown. The exception is a download,
which also verifies a full-object checksum of another algorithm (one
without a `-N` part-count suffix). The ETag is still verified as
described above.

This default is turned off by `--disable-default-checksum`, and is not
used with a custom endpoint, because S3-compatible storage may not
support CRC64NVME. `--additional-checksum-algorithm` replaces it with
another algorithm for uploads and S3-to-S3 copies. Amazon S3 Express One
Zone does not support the ETag as verification and has its own default,
which is also CRC64NVME.

For details, see
[Object integrity check detail](https://github.com/nidor1998/s3sync/blob/main/FULL_README.md#object-integrity-check-detail)
in the s3sync documentation.

The `sync` subcommand has many features, so this README cannot cover
everything here; please refer to the
[s3sync FULL_README](https://github.com/nidor1998/s3sync/blob/main/FULL_README.md).

### About the name

The name follows the `s3cmd` / `s4cmd` / `s5cmd` / `s6cmd` lineage,
but s7cmd is not affiliated with, derived from, or compatible with
any of them. The number 7 was chosen simply because it was the
next available one. There is no deeper meaning.

## Usage

```
Usage: s7cmd [OPTIONS] [COMMAND]

Object Operations:
  ls                                    List S3 objects
  cp                                    Copy objects from/to S3 (or S3 to S3)
  mv                                    Move objects from/to S3 (copy then delete source)
  rename                                Rename an S3 object within an Express One Zone bucket
  rm                                    Delete a single S3 object
  restore                               Restore an archived S3 object (formerly restore-object)
  presign                               Generate a pre-signed URL for an S3 object (GET only)
  sync                                  Synchronize files between local and S3 (or S3 to S3)
  clean                                 Bulk-delete S3 objects

Object Metadata:
  head-object                           Head an S3 object
  get-object-tagging                    Get an S3 object's tagging
  put-object-tagging                    Put tagging on an S3 object
  delete-object-tagging                 Delete tagging from an S3 object

Object Annotation:
  get-object-annotation                 Download a named annotation payload from an S3 object
  put-object-annotation                 Attach a named annotation payload to an S3 object
  delete-object-annotation              Delete a named annotation from an S3 object
  list-object-annotations               List the annotations of an S3 object and print them as JSON

Bucket Operations:
  create-bucket                         Create an S3 bucket
  delete-bucket                         Delete an S3 bucket
  head-bucket                           Head an S3 bucket

Bucket Tagging:
  get-bucket-tagging                    Get a bucket's tagging
  put-bucket-tagging                    Put tagging on a bucket
  delete-bucket-tagging                 Delete tagging from a bucket

Bucket Policy:
  get-bucket-policy                     Get a bucket's policy
  put-bucket-policy                     Put a bucket policy
  delete-bucket-policy                  Delete a bucket's policy

Bucket Versioning:
  get-bucket-versioning                 Get a bucket's versioning configuration
  put-bucket-versioning                 Put a bucket versioning configuration

Bucket Lifecycle:
  get-bucket-lifecycle-configuration    Get a bucket's lifecycle configuration
  put-bucket-lifecycle-configuration    Put a bucket lifecycle configuration
  delete-bucket-lifecycle-configuration Delete a bucket's lifecycle configuration

Bucket Encryption:
  get-bucket-encryption                 Get a bucket's encryption configuration
  put-bucket-encryption                 Put a bucket encryption configuration
  delete-bucket-encryption              Delete a bucket's encryption configuration

Bucket CORS:
  get-bucket-cors                       Get a bucket's CORS configuration
  put-bucket-cors                       Put a bucket CORS configuration
  delete-bucket-cors                    Delete a bucket's CORS configuration

Bucket Public Access Block:
  get-public-access-block               Get a bucket's public access block configuration
  put-public-access-block               Put a bucket public access block configuration
  delete-public-access-block            Delete a bucket's public access block configuration

Bucket Website:
  get-bucket-website                    Get a bucket's website configuration
  put-bucket-website                    Put a bucket website configuration
  delete-bucket-website                 Delete a bucket's website configuration

Bucket Logging:
  get-bucket-logging                    Get a bucket's logging configuration
  put-bucket-logging                    Put a bucket logging configuration

Bucket Notification:
  get-bucket-notification-configuration Get a bucket's notification configuration
  put-bucket-notification-configuration Put a bucket notification configuration

Bucket Replication:
  get-bucket-replication                Get a bucket's replication configuration
  put-bucket-replication                Put a bucket replication configuration
  delete-bucket-replication             Delete a bucket's replication configuration

Bucket Transfer Acceleration:
  get-bucket-accelerate-configuration   Get a bucket's transfer acceleration configuration
  put-bucket-accelerate-configuration   Put a bucket transfer acceleration configuration

Bucket Request Payment:
  get-bucket-request-payment            Get a bucket's request payment configuration
  put-bucket-request-payment            Put a bucket request payment configuration

Bucket Policy Status:
  get-bucket-policy-status              Get a bucket's policy status (whether it is public)

Batch:
  batch-run                             Run s7cmd commands from a file (or - for stdin)

Other:
  help                                  Print this message or the help of the given subcommand(s)

Options:
      --auto-complete-shell <SHELL>  Generate shell completions for s7cmd (all subcommands) and exit [possible values: bash, elvish, fish, powershell, zsh]
  -h, --help                         Print help (see more with '--help')
  -V, --version                      Print version
```

### `batch-run`

Reads s7cmd commands from a file (or stdin via `-`), one per line,
and executes them in the same process — avoiding the per-command
fork/exec, dynamic linker work, and Rust/tokio runtime startup you
would pay if you invoked `s7cmd` once per line from a shell loop.
(AWS SDK clients and TLS connections are still built per dispatched
command, so network-side overhead is not eliminated; the win is
process startup.) It is the recommended way to drive thousands of
small operations (per-object tagging, mixed bucket-config edits,
etc.) without spawning a process per command.

> Note that although batch-run avoids launching a separate process
> for each command, it still initializes a new AWS client per
> command. This incurs per-command overhead such as credential
> resolution, region resolution, and HTTP client setup, so batch-run
> is not intended for high-throughput parallel processing of large
> workloads. 
> In my EC2 environment, even after disabling IMDS, copying small files was limited to about 1,000 copies per second (with --parallel 32).
> Using the `sync` subcommand allows you to copy more than 3,000 files per second under similar conditions (though you'll need to adjust the `--worker-size` parameter), so there is a trade-off between flexibility and speed.

```text
Usage: s7cmd batch-run [OPTIONS] <FILE>
```

`<FILE>` is a path to a script file, or `-` to read from stdin
(mirrors `put-bucket-policy`).

**Input format.** One command per line. Each line is tokenized with
shell-style quoting (POSIX `shlex`), so quoted arguments with
spaces work as expected. On Windows a backslash is always an ordinary
character, so native paths such as `C:\data\report.csv` and
`\\server\share\f` can be written as they are; nothing is special
inside single or double quotes there, so a word that must contain one
kind of quote is written inside the other kind. Windows scripts
written for earlier versions, where a backslash was an escape
character there too, must be updated, because `\\`, `\"` and `\ ` are no
longer escapes. `\\` is kept as two backslashes. A quote or a space
after a backslash keeps its usual role: `a\ b` is two words, `a\` and
`b`, and `"a=\"x\""` is the word `a=\x\`, with no error in either case
(write `'a="x"'` for a value that contains double quotes). A `\"` that
leaves a quote unclosed, as in `cp a\"b`, fails with a quoting error.
On other platforms a
backslash escapes the next character, as in a POSIX shell. Blank lines
are ignored. Lines whose first
non-whitespace character is `#` are treated as comments and skipped.
Each line is parsed as if it were a top-level s7cmd invocation
*without* the leading `s7cmd` — i.e. start with the subcommand name:

```text
# create two buckets, then tag one of them
create-bucket s3://example-bucket-1
create-bucket s3://example-bucket-2
put-bucket-tagging --tagging "team=data&env=prod" s3://example-bucket-1

# upload a file with a key that contains spaces
cp ./report.csv "s3://example-bucket-1/reports/Q1 2026.csv"
```

Pass the script as a file argument, or pipe it in via `-`:

```sh
s7cmd batch-run commands.txt
s7cmd batch-run - < commands.txt
```

**Execution modes.** Two read modes and two parallelism modes,
freely combined:

| Flag | Effect |
|------|--------|
| (default) | Read the whole script first, validate every line, then execute. A line that can't be parsed or validated is not rejected up front: it fails with exit code `2` when execution reaches it, so the lines before it still run (see **Failure handling** below). To catch bad lines before any line runs, use `--check-format` first. Shows a progress bar when stderr is a TTY. |
| `--streaming` | Execute commands as they are read. No progress bar. Use for unbounded or pipelined input where buffering the whole script is undesirable. |
| `--parallel 1` (default) | Sequential execution. Lines run in script order. |
| `--parallel N` | Run up to *N* commands concurrently (max 1024; a larger value is rejected at parse time). Completion order is not guaranteed. |
| `--parallel 0` | Use all logical CPUs. Completion order is not guaranteed. |

Script order is preserved only with `--parallel 1`. With
`--parallel N` (or `--parallel 0`), commands may complete in any
order; do not rely on later lines observing the effects of earlier
ones.

Default mode loads the entire script into memory, so very large
scripts will use proportional memory. Use `--streaming` to execute
lines as they are read.

**Failure handling.** By default, the first failing command stops
sequential execution and prevents new spawns in parallel
mode. Pass `--continue-on-error` to run every line regardless, or
`--max-errors N` (`N` ≥ 1) to keep running up to `N` failures and
then stop gracefully (sequential: stops after the N-th failure;
parallel: stops spawning new commands once N failures have been
recorded — in-flight commands complete). Pass
`--continue-on-warning` to keep running past per-line warnings
(exit codes 3 and 4 — `EXIT_CODE_WARNING` and
`EXIT_CODE_NOT_FOUND`) while still stopping on true failures
according to `--max-errors` (or the default first-failure stop).
`--continue-on-error` is mutually exclusive with both
`--max-errors` and `--continue-on-warning`. The process exit code
is the worst seen across all executed commands, ranked by severity
rather than numeric value: `1` (error) > `2` (invalid args) > `3`
(warning) > `4` (not found) > any other non-zero (e.g. `130`
SIGINT) > `0`. So a run mixing exit `1` and exit `130` exits `1`,
not `130`. A run stopped by Ctrl-C that left at least one line unrun
never exits `0`: it exits `130` unless a line that ran produced a
higher-ranked code, even when the line running at the time has no
Ctrl-C handling of its own and completed normally. A Ctrl-C that
arrives after every line has run does not change the exit code.
With `--streaming`, lines that have not been read yet cannot be
counted, so the rule there is about the input: a Ctrl-C that arrives
after at least one line has been read and before the end of the
input exits at least `130`, even if every line read so far has
already run. A Ctrl-C before anything has been read exits `0`.

Lines that can't be parsed or validated (quoting errors, unknown
subcommands, missing or invalid arguments, empty commands) count as
failures the same way runtime failures do — they synthesize exit
code `2`, log at error level, increment the `failed` bucket, and
count toward `--max-errors` / `--continue-on-error`. So
`--max-errors 5` will let you tolerate up to 5 typo'd lines anywhere
in the script. (True read I/O errors — line over the 16 KiB cap,
non-UTF-8 bytes, file unreadable — still abort the whole run.)

**Format check.** Pass `--check-format` to validate the script
without executing anything. The walk stops at the first
parse or validation problem (or read I/O error), reports
that line as a single error-level log entry — identifying the
script source (file path, or `stdin` for `-`) and the line
number — and exits 1. On a clean pass a `"format OK"` message
is emitted.

**Per-line tracing.** Each dispatched line emits a `start` event
and a matching outcome event (`success`, `warning (exit N)`,
`skipped (exit 130)`, or `failure (exit N)`) prefixed with the
line number and the original input text. `start` and `success`
are info level (silent at the default warn level — pass `-v` to
see them); `warning` and `skipped` are warn level and `failure`
is error level, all three visible without `-v`. If a line carries
an inline credential option (`--*-access-key`,
`--*-secret-access-key`, `--*-session-token`, `--*-sse-c-key`,
`--*-sse-c-key-md5`), its value is masked to `****` in the logged
text.

**Tracing flags belong to `batch-run`, not per-line.** Pass
`--json-tracing`, `--aws-sdk-tracing`, `--span-events-tracing`,
`--disable-color-tracing`, and `-v`/`-q` to `batch-run` itself —
e.g. `s7cmd batch-run --aws-sdk-tracing commands.txt`. Lines that
set `--json-tracing`, `--aws-sdk-tracing`, `--span-events-tracing`,
or `--disable-color-tracing` are rejected at validation time;
per-line `-v`/`-q` is silently ignored (the tracing subscriber is
installed once, at the top of the run).

**Caveats and safety.**

- If you're not concerned with performance, it's best to leave
  `--parallel` at its default setting and run the process in series.
  There are many factors to consider when parallelizing.
- Even when you increase the parallelism level (`--parallel`), the
  various rate limits apply on a per-command basis (they are not
  divided across or aggregated over the workers).
- Increasing `--parallel` may increase the load on the operating
  system. It consumes CPU, memory, file descriptors, and other
  resources — pick a value the host and the target service can
  absorb.
- On EC2 instances using an IAM instance profile, setting
  `--parallel` too high is likely to trigger IMDS-related errors
  (credential resolution hits the instance metadata service per
  command, and IMDS will throttle under heavy concurrent load).
- The failure threshold in parallel mode is "stop spawning new
  commands", not "cancel in-flight commands." When `--parallel N`
  is close to or exceeds the number of script lines, every line may
  already be in flight by the time the threshold trips, so the run
  completes as if no threshold were set. The threshold is most
  effective when the line count is significantly larger than `N`. To
  cancel work that is already in flight, send SIGINT (Ctrl-C); per-
  subcommand cancellation handlers propagate it into in-flight
  transfers.
- `batch-run` is a dangerous command and must be used with caution.
  Whenever possible, perform a dry run by using each subcommand's
  `--dry-run` flag, and pass `-v` to `batch-run` itself to surface
  the per-line info-level logs for preliminary verification.

For example, suppose you want to create two buckets and tag one of
them. First, prepare a dry-run script (`sample_dry_run.txt`) with
each subcommand's `--dry-run` flag baked in:

```text
# sample_dry_run.txt — preview only; nothing is sent to S3 except per-subcommand --dry-run client-side validation.
create-bucket --dry-run s3://example-bucket-1
create-bucket --dry-run s3://example-bucket-2
put-bucket-tagging --dry-run --tagging "team=data&env=prod" s3://example-bucket-1
```

Run it with `-v` on `batch-run` itself so the per-line `start` /
`success` events and the per-subcommand `[dry-run] would …` info
lines are visible. `--no-progress` is added so the live progress
bar (drawn by default on TTY stderr) does not interleave with
the log lines you want to read:

```console
$ s7cmd batch-run -v --no-progress sample_dry_run.txt
2026-04-30T23:34:11.178191Z  INFO line started line=2 event="start" command="create-bucket" raw="create-bucket --dry-run s3://example-bucket-1"
2026-04-30T23:34:11.282653Z  INFO [dry-run] would create bucket. bucket=example-bucket-1
2026-04-30T23:34:11.282756Z  INFO line completed line=2 event="success" exit_code=0 command="create-bucket" raw="create-bucket --dry-run s3://example-bucket-1"
2026-04-30T23:34:11.282762Z  INFO line started line=3 event="start" command="create-bucket" raw="create-bucket --dry-run s3://example-bucket-2"
2026-04-30T23:34:11.283018Z  INFO [dry-run] would create bucket. bucket=example-bucket-2
2026-04-30T23:34:11.283038Z  INFO line completed line=3 event="success" exit_code=0 command="create-bucket" raw="create-bucket --dry-run s3://example-bucket-2"
2026-04-30T23:34:11.283040Z  INFO line started line=4 event="start" command="put-bucket-tagging" raw="put-bucket-tagging --dry-run --tagging \"team=data&env=prod\" s3://example-bucket-1"
2026-04-30T23:34:11.283239Z  INFO [dry-run] would put bucket tagging. bucket=example-bucket-1
2026-04-30T23:34:11.283284Z  INFO line completed line=4 event="success" exit_code=0 command="put-bucket-tagging" raw="put-bucket-tagging --dry-run --tagging \"team=data&env=prod\" s3://example-bucket-1"
batch-run: 3 succeeded, 0 failed, 0 warnings, 0 skipped, elapsed 0.1s
```

Once the dry run looks correct, run the same commands without
`--dry-run` (`sample.txt`):

```text
# sample.txt — the real run; this DOES create buckets and apply tags.
create-bucket s3://example-bucket-1
create-bucket s3://example-bucket-2
put-bucket-tagging --tagging "team=data&env=prod" s3://example-bucket-1
```

```console
$ s7cmd batch-run -v --no-progress sample.txt
2026-04-30T23:35:42.418901Z  INFO line started line=2 event="start" command="create-bucket" raw="create-bucket s3://example-bucket-1"
2026-04-30T23:35:43.512214Z  INFO Bucket created. bucket=example-bucket-1
2026-04-30T23:35:43.512410Z  INFO line completed line=2 event="success" exit_code=0 command="create-bucket" raw="create-bucket s3://example-bucket-1"
2026-04-30T23:35:43.512430Z  INFO line started line=3 event="start" command="create-bucket" raw="create-bucket s3://example-bucket-2"
2026-04-30T23:35:44.601877Z  INFO Bucket created. bucket=example-bucket-2
2026-04-30T23:35:44.602008Z  INFO line completed line=3 event="success" exit_code=0 command="create-bucket" raw="create-bucket s3://example-bucket-2"
2026-04-30T23:35:44.602020Z  INFO line started line=4 event="start" command="put-bucket-tagging" raw="put-bucket-tagging --tagging \"team=data&env=prod\" s3://example-bucket-1"
2026-04-30T23:35:44.881342Z  INFO Bucket tagging set. bucket=example-bucket-1
2026-04-30T23:35:44.881455Z  INFO line completed line=4 event="success" exit_code=0 command="put-bucket-tagging" raw="put-bucket-tagging --tagging \"team=data&env=prod\" s3://example-bucket-1"
batch-run: 3 succeeded, 0 failed, 0 warnings, 0 skipped, elapsed 2.5s
```

The per-subcommand `[dry-run] would …` info lines are replaced by
their concrete counterparts (`Bucket created.`,
`Bucket tagging set.`); everything else — the `start` / `success`
events, the trailing summary — is the same shape.

Without `-v`, both the per-line `start` / `success` events and
the per-subcommand info lines (`[dry-run] would …`,
`Bucket created.`, etc.) are suppressed at the default warn
level — only warnings and errors are logged, plus the trailing
summary line on stderr. That is why the safety guidance pairs
`--dry-run` with `-v`: you need info-level output to see what
*would* happen.

A script can also be generated on the fly and piped in via `-`.
The following empties every bucket whose name contains
`test-data-bucket` — all object versions and delete markers
included — 32 buckets at a time. `ls -1` prints one bucket name
per line, `rg` keeps the matching ones, and `sed` turns each name
into a `clean` line:

```console
$ s7cmd ls -1 \
        | rg 'test-data-bucket' \
        | sed 's|^|clean -f --show-no-progress --delete-all-versions s3://|' \
        | s7cmd batch-run - --parallel 32
[========================================] 148/148 (148 successes, 0 failures, 0 warnings, 0 skipped) 00:00:01
batch-run: 148 succeeded, 0 failed, 0 warnings, 0 skipped, elapsed 1.8s
```

`-f` skips `clean`'s confirmation prompt, so nothing asks before
deleting. Check the generated lines first by running the pipeline
without its last stage, or preview the deletions by adding
`--dry-run` to the `clean` line and `-v` to `batch-run`.

**Restrictions.**

- Nested `batch-run` is rejected.
- `cp`/`mv` lines may not use `-` (stdin/stdout) as source or target.
- Per-line input is capped at 16 KiB.

**Summary.** When the run completes (or aborts), an
`N succeeded, N failed, N warnings, N skipped, elapsed Ts` line is
written to stderr. Per-line outcomes bucket as: exit `0` →
`succeeded`; exit `3` or `4` (`EXIT_CODE_WARNING`,
`EXIT_CODE_NOT_FOUND`) → `warnings`; exit `130` (the conventional
Unix code for SIGINT — returned by per-subcommand cancellation
handlers when the user hits Ctrl-C) → `skipped` (logged at warn
level, not error, and never counted toward `--max-errors`); any
other non-zero exit → `failed`; lines that were never dispatched
(fail-fast or `--max-errors` threshold tripped, or SIGINT) →
`skipped`.
Suppress the line with `--no-summary`. With `--json-tracing` the
same information is emitted as a single-line JSON object instead,
e.g. `{"summary":"batch-run","succeeded":48,"failed":1,"warnings":2,"skipped":1,"elapsed_seconds":3.4}`.

**Progress bar.** In read-all mode, when stderr is a TTY, a live
progress bar is drawn on stderr while the run is in progress.
Suppress it with `--no-progress` — useful when stderr is a TTY
but you want machine-readable log output (terminal multiplexers,
`script(1)`, some CI runners). Streaming mode and non-TTY stderr
already suppress the bar. `--json-tracing` also suppresses it
automatically (the bar would interleave with JSON output).
`--no-progress` and `--no-summary` are independent — each controls
only its own visual element; pass both for fully clean output.

## Environment variables

Only the options in the following sections of `s7cmd <command> --help`
are also read from an environment variable of the same name (for
example `--worker-size` ↔ `WORKER_SIZE`): AWS Configuration, Source
Options, Target Options, Performance, Encryption, Tracing/Logging,
Retry Options, and Timeout Options (except `--sse`,
`clean --batch-size`, `--aws-config-file`, and
`--aws-shared-credentials-file`). An option on the command line takes
precedence. `AWS_CONFIG_FILE` and `AWS_SHARED_CREDENTIALS_FILE` are
read by the AWS SDK. The options of `batch-run` itself are not read
from environment variables.

The other options must be specified on the command line, so that a
variable set for another purpose cannot change what s7cmd does. If a
variable that was supported in v1.12.0 or earlier but no longer is
(e.g. `DELETE`, `MAX_DELETE`, `FILTER_EXCLUDE_REGEX`) is set for an
option of the command, s7cmd exits with an error (exit code `2`), so
that it is not silently ignored. Unset it for s7cmd if another tool
needs it, e.g. `env -u DELETE s7cmd ...`.

## Proxy support

s7cmd respects the standard proxy environment variables
(`HTTP_PROXY`, `HTTPS_PROXY`) automatically.
No flags are required — set the variables in your shell and every
subcommand routes its S3 traffic through the proxy.

Proxy authentication is supported via the URL form
`http(s)://user:password@proxy:port`.

## Documentation

Each subcommand is documented in the README of its underlying
library. For details on flags, semantics, and exit codes, refer to:

| Subcommand                         | Documentation                                          |
| ---------------------------------- | ------------------------------------------------------ |
| `ls`                               | [s3ls-rs](https://github.com/nidor1998/s3ls-rs)        |
| `sync`                             | [s3sync](https://github.com/nidor1998/s3sync)          |
| `clean`                            | [s3rm-rs](https://github.com/nidor1998/s3rm-rs)        |
| `cp`, `mv`, `rename`, `rm`, and all others | [s3util-rs](https://github.com/nidor1998/s3util-rs)    |
| `batch-run`                        | s7cmd-only — see the section above                     |

Each of these projects (except `batch-run`) also ships its own
standalone binary, which can be used independently of s7cmd.

**Access points for directory buckets.** An
[access point for directory buckets](https://docs.aws.amazon.com/AmazonS3/latest/userguide/access-points-directory-buckets.html)
(Amazon S3 Express One Zone) can be given by its name, which ends with
`--xa-s3`, or by its ARN, in every subcommand except `rename` and in
`batch-run` scripts:

```bash
s7cmd ls s3://access-point-name--apne1-az4--xa-s3/prefix/
s7cmd ls s3://arn:aws:s3express:ap-northeast-1:000000000000:accesspoint/access-point-name--apne1-az4--xa-s3/prefix/
```

s7cmd uses only the access point name of the ARN, so specify the region
as usual (e.g. `--target-region`).

`rename` accepts only a directory bucket name (ending with `--x-s3`) and
rejects an access point, whether given by name or by ARN.

**`mv` self-move check.** `mv` copies and then deletes the source, so
it refuses to move an object onto itself. When the arguments alone
cannot show that source and target are different objects — the same
bucket and key on two endpoint settings that are not written the same
way, or the same key with an access point ARN or alias on either side
— `mv` first sends a `HeadObject` request for the target key and for
the source key, and refuses the move if both report the same ETag,
size, last-modified time and version id. In these cases the target
credentials therefore need read access as well as write access:
`s3:GetObject` on the target key, and `s3:ListBucket` on its bucket so
that a missing key is reported as absent (404) and not as forbidden
(403). The target request is sent with the `--target-sse-c` settings
of the command, so it also fails when an object already at the target
key cannot be read with them: it is not SSE-C encrypted with the given
key, or it is SSE-C encrypted and no target key was given. If the
target cannot be inspected for any of these reasons, `mv` exits `1`
without copying or deleting anything; use `cp`, then `rm` the source
once the copy is confirmed. Other moves send no extra request.

**Exit code on interruption (v1.8.0+).** Every subcommand that catches
Ctrl-C (SIGINT) for graceful shutdown — `sync`, `ls`, `clean`, `cp`,
and `mv` — exits with code `130` (128 + SIGINT, the conventional shell
encoding for termination by signal) when interrupted, and the
interruption takes precedence over any errors or warnings the aborted
run had recorded. The pinned library releases ship the same behavior
in their standalone binaries (s3sync 1.62.0, s3util-rs 1.10.0,
s3rm-rs 1.6.0, s3ls-rs 1.3.0), so s7cmd and the upstream tools now
agree on interruption exit codes; the vendored frontends differ only
in returning the code instead of calling `process::exit`, so
`batch-run` survives an interrupted line. Subcommands that finish in a
single API call
install no handler, so Ctrl-C terminates them through the default
signal disposition — which shells also report as `130`. At `clean`'s
confirmation prompt, Ctrl-C likewise terminates immediately via the
default handler. Inside `batch-run`, an interrupted line is bucketed
`skipped (exit 130)` and the batch exit code follows the severity
ranking described in the `batch-run` section above. A batch that
Ctrl-C stopped before all of its lines had run exits at least `130`,
whichever kind of line was running. The one exception is a
`--streaming` run that Ctrl-C stopped before it had read any line: it
exits `0`.

## Security assumptions

s7cmd is built on a fundamental security assumption: **both the object storage system and the specific bucket you
operate on must be trusted.**

Within this trust model, s7cmd implements the security measures you would reasonably expect of an S3 command-line
tool: encrypted transport (TLS/HTTPS) for data in transit, end-to-end integrity verification for transfers (ETag,
MD5, SHA256, and CRC checksums), support for server-side encryption, secure handling of credentials through the
standard AWS credential providers (with credential environment-variable values hidden from `--help` output), and —
for `ls` — control-character escaping of the object keys, prefixes, and owner names returned by S3.
These measures protect the confidentiality and integrity of your data against transport-level and accidental
threats.

However, s7cmd assumes that the storage endpoint is honest and non-adversarial — that it correctly implements the
S3 API and returns the data, listings, metadata, and checksum values it actually stores, without tampering. Because
subcommands decide what to transfer, list, or delete from the listings and metadata the endpoint reports, the
integrity-verification and filtering features are **not** a defense against a malicious or compromised storage
backend that deliberately returns falsified data, fabricated listings, or forged checksums. Against such an
adversarial endpoint, these guarantees do not hold.

Crucially, trust must extend to the **bucket**, not just the storage provider. Even when the object storage system
itself is fully trustworthy, a bucket can still be adversarial — for example, a bucket you do not control, a shared
bucket writable by others, or one whose objects, metadata, or checksums were crafted by an attacker. If you
synchronize from, copy from, list, or delete from such a bucket, the data and metadata it serves are already
untrusted at the source, and s7cmd's guarantees no longer apply. A trusted storage provider hosting an untrusted
bucket is, for the purposes of this security model, an untrusted source.

Operating on an untrusted, compromised, or non-conformant endpoint or bucket is outside s7cmd's security model.
Selecting a trustworthy storage provider, and ensuring that every bucket you operate on is one you control or
trust — including its credentials, encryption, and access policies — remains your responsibility.

This mirrors the "Security assumptions" sections of the underlying
[s3sync](https://github.com/nidor1998/s3sync) / [s3util-rs](https://github.com/nidor1998/s3util-rs) /
[s3rm-rs](https://github.com/nidor1998/s3rm-rs) / [s3ls-rs](https://github.com/nidor1998/s3ls-rs) projects.

## Requirements

- x86_64 Linux (kernel 3.2 or later)
- ARM64 Linux (kernel 4.1 or later)
- Windows 11 (x86_64, aarch64)
- macOS 11.0 or later (aarch64)

All features are tested on the above platforms.

## Installation

Download the latest binary from [GitHub Releases](https://github.com/nidor1998/s7cmd/releases)

## Fully AI-generated, always human-verified

Every line of s7cmd's own source code (including the vendored adaptations from upstream), every test, all documentation, CI/CD configuration, and this README were generated by AI using [Claude Code](https://docs.anthropic.com/en/docs/claude-code/overview) (Anthropic). The same applies to three of the four underlying libraries: [s3util-rs](https://github.com/nidor1998/s3util-rs), [s3ls-rs](https://github.com/nidor1998/s3ls-rs), and [s3rm-rs](https://github.com/nidor1998/s3rm-rs). The fourth, [s3sync](https://github.com/nidor1998/s3sync), is human-written and serves as the reference architecture from which the AI-generated siblings were derived.

Human verification is a permanent policy, not a one-time event applied only to the initial build. Human engineers authored the requirements, design specifications, and s3sync reference architecture, and continue to review and verify every change to the design, source code, and tests. Every release is manually tested by humans before it ships, and all E2E test scenarios are verified against live AWS S3. No AI-generated change is released without human review and testing — this applies equally to the initial build and to all future updates, including dependency bumps, bug fixes, and new features. The development follows a spec-driven process: requirements and design documents are written first, and the AI generates code to match those specifications under continuous human oversight.

Every underlying library maintains 96%+ automated test coverage. This serves a dual purpose: it verifies that AI-generated code meets its specifications, and it ensures the project remains maintainable by hand — whether because AI tooling becomes unavailable, or because a future maintainer prefers to work without AI assistance. Combined with the modular library design and Apache-2.0 licensing, this means s7cmd can be safely forked and maintained without AI assistance if the need arises.

### Quality verification (by AI self-assessment)

Measurements below are taken at commit `167e6fa` on `main` (version 1.13.0, tag `v1.13.0`; measured 2026-12-25). The coverage figures are computed from `lcov.info` (the LCOV artifact of `cargo llvm-cov`, dated 2026-12-25), which the maintainer supplied as the result of a combined run on the maintainer's machine with `RUSTFLAGS="--cfg e2e_test"` — so the unit tests, the process-level CLI and batch-run tests, and the live-AWS e2e suite are all included in it. This `lcov.info` carries line and function records only; it has no region or branch data.

| Metric                         | Value                                                         |
|--------------------------------|---------------------------------------------------------------|
| Production code                | ~22,900 lines of Rust across 86 source files in `src/` (including the in-file unit-test modules) |
| Unit tests (in `src/`)         | 639 `#[test]` / `#[tokio::test]` annotations                  |
| CLI integration tests          | 821 annotations across 70 files (69 `tests/cli_*.rs` files plus `tests/batch_run.rs`); they spawn the real binary and need no AWS account — S3 interactions, where exercised, hit a loopback mock server with fake credentials, except seven tests that run a command with no endpoint or credentials given (finding 2 of the assessment below); run in CI |
| E2E integration tests          | 264 annotations across 29 `tests/e2e_*.rs` files (gated behind `--cfg e2e_test`; run only by the maintainer against live AWS) |
| Code coverage (llvm-cov, combined unit + CLI + e2e run) | 98.24% lines (242 / 13,757 missed), 97.86% functions (33 / 1,540 missed); region coverage is not recorded in this `lcov.info` |
| Static analysis (clippy)       | 0 warnings (`cargo clippy --all-features -- -D warnings`)     |
| Formatting                     | 0 diffs (`cargo fmt --all --check`)                           |
| Supply chain (cargo-deny)      | Clean (`cargo deny -L error check`); runs on every push and PR in `ci.yml` and daily at 01:34 UTC in `cargo-deny.yml`; `advisories.ignore = []` |
| Code adapted from the underlying projects | CLI frontends vendored from the upstream binaries — `src/sync_bin/` ([s3sync](https://github.com/nidor1998/s3sync)), `src/util_bin/` ([s3util-rs](https://github.com/nidor1998/s3util-rs)), `src/clean_bin/` ([s3rm-rs](https://github.com/nidor1998/s3rm-rs)), `src/ls_bin/` ([s3ls-rs](https://github.com/nidor1998/s3ls-rs)) — plus adapted dispatch arms in `src/dispatch.rs`; the engines themselves are consumed as exact-pinned library dependencies (s3sync 1.67.0, s3util-rs 1.14.0, s3rm-rs 1.10.0, s3ls-rs 1.6.0). `src/batch_run/` and `src/profile_settings.rs` are s7cmd-original |

What these numbers do and do not show:
- They show what the combined test run exercises — including the live-AWS e2e suite — not how the binary behaves under production load over time. CI asserts only the non-e2e build (unit, CLI, and batch-run tests) on every push and PR, across seven build targets; it neither runs the e2e suite nor produces or gates on coverage.
- Coverage measures s7cmd's own `src/` — the wrapper layer: the clap argument surfaces, subcommand dispatch, the AWS profile settings, the vendored CLI frontends, and batch-run. The transfer, listing, and bulk-delete engines are separate crates measured in their own repositories (each underlying library maintains 96%+ coverage, as noted above); their figures are not part of the numbers in this table.
- Coverage is a structural metric. A covered line can still be incorrect; an uncovered line can still be correct. Use it to size the test surface, not to certify behaviour.
- The e2e suite covers live-AWS paths (object, bucket-configuration, and stdio round-trips, object annotations, batch-run, dry-run, ctrl-c cancellation, exit codes) but runs only on the maintainer's machine, and reproducing the coverage figures above requires AWS credentials.

The codebase is built through spec-driven development with human review at every step. Test counts and coverage will change as dependencies are updated and refinements land.

### AI assessment of safety and correctness (by Claude, Anthropic)

<details>
<summary>Click to expand the full assessment</summary>

> Assessment date: 2026-12-25.
>
> Assessed revision: commit `da7fc6e`, Cargo version 1.13.0. Compared with the version-bump commit `ac83275`, only `README.md` differs.
>
> Assessor: Claude Opus 5.6 (model ID `claude-opus-5-6`), an AI model made by Anthropic, working as a coding agent with a local shell. s7cmd's code was generated with Claude Code, a product of the same company, so the assessor is not an unrelated party.
>
> This section was written from scratch for this revision. It states what was read, what was run and what was observed. It is not a certification.

#### What was examined

- **Source code.** All 86 Rust files under `src/` (22,868 lines, including unit tests) were read in full.
- **Test code.** All 101 files under `tests/` (29,736 lines) were read in full by sub-agents working for the assessor. Statements below about what the tests cover rest on their reports. Finding 2 was also confirmed by running the tests concerned.
- **Build and release files.** `Cargo.toml`, `build.rs`, `deny.toml`, `.cargo/config.toml`, `Dockerfile` and the GitHub Actions workflows.
- **Coverage.** The supplied `lcov.info` (unit, offline and live-AWS tests combined) was analyzed. It was not regenerated.
- **Experiments.** s7cmd was run on macOS (arm64) against a small S3-like server written for this assessment, on the local machine only, with made-up credentials. The server could return damaged data, refuse requests or stop answering. The transfer, deletion, logging and `batch-run` experiments were run with both the debug and the release build. The experiments on hanging, unverifiable objects and time limits used the debug build only.
- **Not examined.** The live-AWS tests were not run, and nothing was sent to AWS. The four libraries that do most of the work (`s3sync`, `s3util-rs`, `s3rm-rs`, `s3ls-rs`; about 196,000 lines under `src/`, including their tests) were read only in part, mainly download verification, delete confirmation and the hiding of secrets. The other 388 packages in `Cargo.lock` were not read. Nothing was run on Linux or Windows.

#### Checks run

| Check | Result |
|---|---|
| `cargo fmt --all --check` | No differences |
| `cargo clippy --all-features --all-targets -- -D warnings` | No warnings |
| The same with `--cfg e2e_test` (compiles the live-AWS tests without running them) | No warnings |
| `cargo deny check` | advisories, bans, licenses and sources ok |
| `cargo build --release --locked` | Succeeded |
| Offline test suite, AWS credentials hidden, `RUST_MIN_STACK=16777216` (the value used on GitHub) | 1,486 passed, 0 failed, 0 ignored |
| The same without `RUST_MIN_STACK` | The unit-test program crashed (finding 6); the other test programs passed |

The 1,486 results are 638 unit tests, 821 offline tests that start or check the program from outside, and 27 unit tests of `src/cli.rs` that run a second time as part of `tests/cli_routing.rs`. One further unit test exists only on Linux.

#### Tests and coverage

| Measure (from `lcov.info`) | Covered | Total | Rate |
|---|---|---|---|
| Lines | 13,515 | 13,757 | 98.24% |
| Functions | 1,507 | 1,540 | 97.86% |
| Lines of program code only, test code excluded (calculated from the per-line records) | 4,949 | 5,075 | 97.52% |

- The 126 program lines that no test executed are mostly error handling. They include declining the `clean` confirmation, several `clean` failure paths, the recording of a crashed `batch-run` task, the warning exit of `cp`, and the refusal of `mv` when the source cannot be inspected.
- Coverage shows that a line was executed, not that its result was checked. It covers s7cmd's own code, not the four libraries.

What the tests in this repository leave open:

- No live-AWS test uses `sync --delete`, `clean --delete-all-versions`, `--max-delete`, encryption of objects with KMS or customer keys, or the additional-checksum options. None checks that the default CRC64NVME verification took place.
- No live-AWS test covers a successful `restore` or `put-bucket-replication`, or `mv` between a local file and S3. The largest object compared byte for byte after a transfer is 16 MiB.
- No offline test runs `cp`, `mv` or `sync` with damaged data. This was done by experiment (next subsection).
- Many tests of bucket-configuration commands check only the exit code.
- Two live-AWS tests are skipped, and still count as passed, when their environment variable is not set.

#### Behavior observed in experiments

| Situation | Observed result |
|---|---|
| `cp` upload, download and S3-to-S3 copy of six sizes from 0 bytes to 30 MiB; 20 MiB through stdin and stdout; `sync` of 31 files in both directions | Data identical, exit 0 |
| `--dry-run` on all 34 commands that have it | Exit 0; no write or delete request was sent |
| `clean` without `--force` and without a terminal | Refused, exit 2, nothing deleted |
| `clean` confirmation prompt | `yes` deleted; `no`, `y` and an empty answer did not |
| `clean --max-delete 2` and `sync --delete --max-delete 2` | Two objects deleted, exit 3 |
| `sync --delete` when the source listing is refused or fails, or a local source folder is missing or partly unreadable | Exit 1 or 2, nothing deleted |
| `sync --delete` from an empty local folder | All objects under the target prefix deleted, none outside it, exit 0 |
| Damaged download of an object with a CRC32 checksum | `cp`, `mv` and `sync`: exit 1, the old local file is kept |
| Damaged download, only the ETag can be checked | `cp` and `sync`: exit 3 with a warning; `mv`: exit 1, source kept. In all three the damaged file replaces the local file (finding 3) |
| Damaged data, nothing can be checked | `mv`: exit 0 and the source is deleted (finding 4) |
| Upload refused, or stored wrongly, by the server | `cp` and `mv`: exit 1; `mv` keeps the source |
| Connection cut during a download | Exit 1, the old local file is kept |
| `mv` of an object onto itself, also through two spellings of the server address | Refused, exit 1, object kept |
| `sync` download of object names containing `../` that point outside the target folder | Refused, exit 3, nothing written outside the folder |
| Unknown field in a `put-bucket-cors` JSON file | Exit 1, nothing sent |
| Environment variables such as `DELETE`, `FORCE`, `DRY_RUN` or `FILTER_EXCLUDE_REGEX` set for a command that has the matching option | Refused, exit 2, with a message naming the variable |
| Most detailed logs (`-vvv`) of `cp`, `mv`, `sync`, `ls`, `clean` and `head-bucket` | The secret key did not appear. In `cp` and `sync`, a session token and a customer encryption key did not appear either |
| `batch-run` with a failing line | Stops at the first failure by default. Lines before an invalid line are still run, as documented |

The server used here counts as a custom endpoint, and s7cmd turns its default CRC64NVME check off for those. That check, which is on by default with Amazon S3, was therefore read in the code but not observed.

#### Findings

The numbers are labels, not a ranking.

1. **`cp` and `mv` can wait forever, and Ctrl-C does not stop them while the server is silent.** There is no default time limit for an operation. Against a server that accepted the connection and never answered, `cp` and `mv` were still running after 75 seconds, 72 seconds after a Ctrl-C. A second Ctrl-C did not help either; they had to be ended by another signal. `sync`, `ls`, `clean`, `rm` and `head-object` ended at the first Ctrl-C. With `--operation-timeout-milliseconds 2000`, `cp`, `mv` and `sync` ended after about 2 seconds. That option does not limit a download that stops halfway: there, `cp` and `mv` ended by themselves with an error after about 22 seconds, and Ctrl-C did not end `cp`, `mv` or `sync` sooner.
2. **Seven offline tests can send real change requests to AWS.** They are in `tests/cli_put_bucket_versioning.rs`, `tests/cli_put_bucket_accelerate_configuration.rs`, `tests/cli_put_bucket_request_payment.rs` (two each) and `tests/cli_restore_object.rs` (one). They use a bucket named `example` and whatever credentials the machine has. Redirecting the default address to a local server caught exactly seven signed requests. This contradicts `tests/README.md`, which says that the offline tests talk only to a local server. It concerns people who run the tests, not users of s7cmd.
3. **A download that fails only the ETag check still replaces the existing local file.** `cp` and `sync` report it with exit code 3 (warning), so a script that treats only exit code 1 as failure would go on with the damaged file. The README documents the warning, but not that the old file is gone. An ETag difference does not always mean damage: an intact 20 MiB file that had been stored in one piece also gave this warning, and `--auto-chunksize` avoided it. When a full-object checksum such as CRC64NVME is available and checked, a mismatch is an error in `cp` and `mv`, and the old file is kept.
4. **`mv` can delete a source that was not verified, or that changed after it was copied.**
   - If the object has neither a usable ETag (for example with SSE-KMS) nor a stored checksum, there is nothing to compare. In the experiment the data was damaged on the way, and `mv` deleted the source and exited 0 without a warning. The README says that such objects cannot be verified by ETag.
   - In a bucket without versioning, if someone else overwrites the source after `mv` has read it, `mv` deletes the newer data and exits 0. In a versioned bucket the code deletes only the version that was copied.
5. **At the `clean` confirmation inside `batch-run`, the first Ctrl-C has no effect.** The prompt keeps waiting, and typing `yes` afterwards still deletes the objects. A second Ctrl-C ends the program. Outside `batch-run`, the first Ctrl-C ends it. In both cases a declined confirmation gives exit code 0, so a script cannot tell it from a completed deletion by the exit code.
6. **A plain `cargo test` crashed on the assessor's machine.** The unit-test program ran out of stack memory (a fixed-size work area) in a test of an invalid `cp` command, every time it was run with the default of 2 MiB. With 2.5 MiB or more, all 638 tests passed. GitHub's checks set 16 MiB, so they do not show this. The program itself was measured separately with 12 different commands in a parallel `batch-run`: the debug build needed between 0.75 and 1 MiB per worker thread, and the release build worked with 0.25 MiB. The default is 2 MiB. In these runs the program did not crash with default settings.
7. **`batch-run` prints a secret if its option name is misspelled.** Correctly written credential options are masked in the log. The secret was printed for `--target-secret-acces-key`, `--target-secret-key`, the option in capital letters, and a space after `=`.
8. **`clean` works on prefixes, not folders.** `clean s3://bucket/logs` also deletes `logs-old/c` and `logs2`. A trailing slash (`logs/`) limits it to that "folder".
9. **The final exit code of `batch-run` can hide a crash or an interruption.** In the code, 101 (crash) and 130 (interrupted) rank below 3 (warning) and 4 (not found) when the results of several lines are combined.
10. **Smaller points.** `rm s3://bucket/key bash` is accepted and deletes the object, because the last word is read as a hidden shell-completion option. `STORAGE_CLASS` is still read from the environment: with `STORAGE_CLASS=GLACIER` set, `cp` uploaded into that storage class. `cp`, `rm` and `put-bucket-tagging` write color codes into redirected log output, also with `NO_COLOR=1`.
11. **Automated checks on GitHub are narrower than the local ones.** They build and test on Linux, Windows and macOS, but do not run the live-AWS tests, do not lint the test code, and do not use `--locked` for tests. Release builds do use `--locked` and publish SHA-256 checksums and a build-provenance attestation. The `Dockerfile` does not use `--locked` and does not pin its base images.

#### Conclusion: can s7cmd be relied on?

**In plain words.** For everyday copying, synchronizing, listing and deleting, this assessment found no reason to regard s7cmd as unreliable. In the experiments it copied data correctly, previews changed nothing, bulk deletion with `clean` asked first or refused, and `mv` kept the original whenever it noticed a problem. Most problems were reported by a message and a non-zero exit code, the number a program returns to say whether it succeeded.

It is not free of weaknesses. They appear mainly when something else goes wrong at the same time: a server that stops answering, data damaged on the way, two people changing the same file, or an interruption at the wrong moment. In a few of these cases data can be lost or a problem can be missed (findings 1, 3, 4 and 5).

That the code was written by AI does not by itself show that it is good or bad. What can be checked is what the code says and what the program does, and that is what this assessment is based on.

**What this conclusion does not cover.** The assessor did not observe s7cmd working with the real Amazon S3, did not read all of the four libraries that move and delete the data, and used only macOS. No assessment can prove that software has no defects.

**What a user can do about the known weaknesses:**

- Run destructive commands with `--dry-run` first, and end a "folder" name with `/`.
- Turn on versioning for buckets that hold important data, and keep a separate backup.
- For data that must not be lost, use `cp`, check the result, and then delete the original, instead of `mv`.
- In scripts, treat every exit code other than 0 as a problem, including 3, and set `--operation-timeout-milliseconds` to a value longer than any single request to the server needs.
- Try the exact commands on unimportant data first.

**Final summary**

| Question | Answer from this assessment |
|---|---|
| Does it copy data correctly? | Yes, in every undisturbed transfer that was run. One intact file was reported with a false warning (finding 3) |
| Do previews and confirmations protect data? | Yes. One exception: Ctrl-C at the prompt inside `batch-run` (finding 5) |
| Does it notice damaged data? | Yes, when a checksum or usable ETag exists. With only an ETag, a damaged download is kept and reported as a warning |
| Does it stop when told to? | Not always: `cp` and `mv` can hang on a silent server (finding 1) |
| Does it keep secrets out of its logs? | Yes in the commands tried, except for misspelled options in `batch-run` (finding 7) |
| How well is it tested? | All 1,486 offline test results were passes with GitHub's stack setting; without it the unit tests crashed here (finding 6). 97.52% of the program lines were executed according to the supplied report. Several options have no live-AWS test |
| What remains unknown? | Behavior on real AWS as seen by the assessor, most of the library code, Linux and Windows |

**Rating: 8 out of 10.** This is the assessor's judgment, not a measurement. It applies to s7cmd's own code and its observed behavior. Points were deducted for findings 1, 3, 4 and 5, and for the gaps in the live-AWS tests. No defect was found that loses data in normal, undisturbed use.

</details>

### AI assessment of safety and correctness (by Codex)

<details>
<summary>Click to expand the full assessment</summary>

#### Scope and test results

I reviewed s7cmd 1.13.0 at commit `310df829` on 2026-12-25. The review covered all [56 commands](src/cli.rs), all 187 tracked Rust files (`build.rs`, 86 under `src/` and 100 under `tests/`), the build configuration and the CI and release workflows. I checked how s7cmd calls its dependencies. The review did not extend to their internal implementations or to the storage services.

On Apple silicon running macOS, `cargo test --all-features --locked --offline --quiet --no-fail-fast` reported **1,486 passed, 0 failed and 0 ignored** outside the sandbox. An initial sandboxed run had 217 failures, including blocked local servers and certificate access errors. I supplied dummy AWS credentials and loopback endpoints for the rerun. Of the 1,486 executions, 638 came from the binary's unit tests and 848 from integration targets. The latter include 27 tests from `src/cli.rs` that ran again through [the routing tests](tests/cli_routing.rs).

Clippy passed for all targets and features with `--cfg e2e_test` and warnings treated as errors. That check included the [live AWS suite](tests/README.md), which defines 264 tests in 29 files. I did not run them against AWS.

**Seven tests in the ordinary suite can inherit the machine's AWS settings.** They invoke [versioning](tests/cli_put_bucket_versioning.rs), [acceleration](tests/cli_put_bucket_accelerate_configuration.rs), [request payment](tests/cli_put_bucket_request_payment.rs) or [restore](tests/cli_restore_object.rs) commands without setting their own mock endpoint or requesting a dry run. They check only that the exit code differs from 2, so a passing result does not establish whether S3 accepted a change.

#### Combined unit and end-to-end coverage

| Measure from `lcov.info` | Executed / recorded | Coverage |
| --- | ---: | ---: |
| Lines, summed file totals (`LH/LF`) | 13,515 / 13,757 | 98.24% |
| Functions, summed file totals (`FNH/FNF`) | 1,507 / 1,540 | 97.86% |
| Individual line records (`DA`) | 12,838 / 12,996 | 98.78% |
| Individual line records outside `#[cfg(test)]` modules | 4,949 / 5,075 | 97.52% |

The supplied report lists 84 files under `src/`. The other two only declare modules. The file totals differ from the individual line counts, so the table reports both. Excluding test code leaves 126 lines without a recorded hit, including error handling for a failed source inspection during a move, a panic in the batch reader and a failure to set file permissions.

The report does not separate unit and end-to-end results or identify the source revision. It contains no branch measurements or test pass counts. Coverage measures which code ran. It cannot establish how often real transfers succeed.

#### What the code and local tests showed

An exit code of 0 means the command reported success. The following cases show why it also matters to check the files and warnings.

- **Listing and destination selection.** [A mock server](tests/cli_sigint_exit_code.rs) served all three pages of a listing and `ls` returned 0. For S3 Express directory buckets, [the parser](src/cli.rs) converts an access point ARN to its name and drops the account and region from that identifier. [A mock test](tests/cli_sync_fake_s3.rs) confirmed that `ls` and `sync` sent the name and preserved the prefix `dir/data#old/`. Check the configured region before making changes.
- **Copies and moves.** In [mock server tests](tests/cli_sigint_exit_code.rs), files downloaded by `cp` and `mv` matched the original. A completed move requested deletion of the source. Interrupting a stalled move returned 130 and sent no delete request. A [move onto the same object through two server names](tests/cli_mv_self_move.rs) stopped after two metadata requests. [The move command](src/util_bin/cli/mv.rs) blocks deletion after a verification warning unless `--no-fail-on-verify-error` is set. If deletion fails, the command does not undo the copy.
- **Synchronization and deletion.** In [local tests](tests/cli_sync_local.rs), `sync --delete` left all three destination files in place when it could not read a source directory. When a destination directory was unreadable, it deleted a stale file elsewhere and returned warning code 3. In a [mock test](tests/cli_clean.rs), `clean --force --max-delete 1` sent a deletion request before returning 3. A warning can mean data has already changed.
- **Download integrity.** When a mock server failed the second part of a [multipart download](tests/cli_sync_fake_s3.rs), `sync` returned 1 and left no output file. For [object annotations](src/util_bin/cli/get_object_annotation.rs), a checksum mismatch preserved the previous file. With no usable checksum or ETag, [a test](tests/cli_get_object_annotation.rs) showed that the command saved the data, warned that it could not verify the contents and returned 0.

#### Four limits reproduced with local inputs

1. **A batch line can delete files even with shell completion selected.** With `--auto-complete-shell bash` before `sync --allow-both-local-storage` and `--delete` enabled, [standalone s7cmd](src/main.rs) printed shell completions and left the destination unchanged. [Batch execution](src/batch_run/mod.rs) copied the source file and deleted a file present only at the destination. Both ordinary and streaming batches returned 0.
2. **The format check misses some required options.** `batch-run --check-format` accepted a local sync followed by `put-bucket-versioning s3://example --dry-run`. During execution, [the second command](src/dispatch.rs) required `--enabled` or `--suspended` and returned 2. The first command's copy remained.
3. **A preview can accept unusable input.** [`cp --dry-run`](src/util_bin/cli/mod.rs) returned 0 for a missing local source file. [`put-bucket-policy --dry-run`](src/util_bin/cli/put_bucket_policy.rs) returned 0 for a file containing invalid JSON. Neither result established that the operation would succeed.
4. **A malformed batch line can expose a secret in the error log.** When the first word was `--target-secret-access-key=DUMMY_VALUE` with no command name, [the batch logger](src/batch_run/executor.rs) masked the value in the `raw` field but printed it in the `command` field. This occurred in both plain text and JSON. Keep credentials out of batch files.

#### Conclusion: can s7cmd be relied on?

**Yes, for routine listing and copying when you can check the result.** I would not trust an unattended move, deletion or batch job with the only copy of a file. Keep a separate recoverable copy. After a warning or failure, check both locations before retrying.

**Reliability rating — 7/10.** The file comparisons and the safeguards observed during failed and interrupted transfers support routine use. I deducted one point each for unexpected batch execution, incomplete checks before changes and the risk of exposing a credential in an error log. This score is a judgment. It does not predict the chance of a transfer succeeding.

</details>

### AI assessment of safety and correctness (by Gemini)

<details>
<summary>Click to expand the full assessment</summary>

> Assessment date: 2026-12-25.
>
> Assessed revision: s7cmd 1.13.0, commit `1e2e39b` on branch `main`. All Rust source files (`src/` and `build.rs`), test files (`tests/`), build/CI files, `Cargo.toml`, and `Cargo.lock` are identical to tag `v1.13.0` (`167e6fa`) and `ac83275`; commits after `v1.13.0` modify only `README.md`.
>
> Assessor: Gemini (Google), an AI coding agent with read access to the repository and local shell execution on macOS (arm64) with `rustc 1.101.0`, `cargo 1.101.0`, and `cargo-deny 0.20.2`.
>
> This assessment was conducted and written from scratch for version 1.13.0. It states only facts verified by reading the entire source and test codebase, inspecting build and CI configurations, analyzing the supplied `lcov.info`, and running local checks and loopback experiments against both debug and release builds. It is not a certification or warranty.

#### Scope and Method

- **Complete source audit (`src/` and `build.rs`):** All 86 Rust files under `src/` (22,868 physical lines: 11,005 production lines and 11,863 lines inside 41 embedded `#[cfg(test)]` blocks across 40 files) and `build.rs` (4 lines) were read in full:
  - Top-level entry point, CLI definition, dispatch table, pipe helpers, and AWS profile settings (`src/main.rs`, `src/cli.rs`, `src/dispatch.rs`, `src/pipe_safe.rs`, `src/profile_settings.rs` — 5 files, 4,653 lines).
  - Original `batch-run` engine (`src/batch_run/` — 8 files, 6,290 lines).
  - Vendored CLI frontends (`src/util_bin/` 59 files / 8,572 lines, `src/sync_bin/` 6 files / 1,446 lines, `src/clean_bin/` 5 files / 1,265 lines, `src/ls_bin/` 3 files / 642 lines).
- **Complete test corpus audit (`tests/`):** All 100 Rust files under `tests/` (29,674 physical lines) and `tests/README.md` were read in full (via two read-only subagents covering all 70 offline test files, all 29 live-AWS E2E test files, and `tests/common/mod.rs`, with key findings and line references verified directly against the files).
- **Build, supply chain, and CI/CD review:** `Cargo.toml`, `Cargo.lock` (393 locked packages), `deny.toml`, `.cargo/config.toml`, `.cargo/min-publish-age.toml`, `Dockerfile`, and all 5 `.github/workflows/` files (`ci.yml`, `cd.yml`, `cargo-deny.yml`, `rust-clippy.yml`, `stale.yml`) were read in full.
- **Local checks and loopback experiments:** Formatting, clippy, rustdoc, `cargo-deny`, release build, and offline tests were run locally with AWS environment variables cleared and AWS config/credentials pointed to `/dev/null`. Behavioral experiments were executed against a local `127.0.0.1` mock HTTP server and a stalling TCP server using fake credentials on **both** `./target/debug/s7cmd` and `./target/release/s7cmd`; both builds produced identical results across all experiments.
- **What was not done:** No request was sent to Amazon S3, and `tests/e2e_*.rs` were statically checked with clippy and audited in source rather than executed live. The four exact-pinned engine crates (`s3sync = "=1.67.0"`, `s3util-rs = "=1.14.0"`, `s3rm-rs = "=1.10.0"`, `s3ls-rs = "=1.6.0"`), the AWS SDK for Rust, and the remaining 388 dependency packages in `Cargo.lock` were not audited. Linux and Windows binaries were not executed locally.

#### Local Verification Checks

| Check | Result |
|---|---|
| `cargo fmt --all --check` | Passed (0 diffs) |
| `cargo clippy --all-features -- -D warnings` | Passed (0 warnings) |
| `cargo clippy --all-features --all-targets -- -D warnings` | Passed (0 warnings) |
| `RUSTFLAGS="--cfg e2e_test" cargo clippy --all-features --all-targets -- -D warnings` | Passed (0 warnings) |
| `cargo doc --no-deps` | Exited 0 with 1 warning (unresolved intra-doc link to `0` at `src/batch_run/parser.rs:13`) |
| `cargo deny -L error check` (`advisories.ignore = []`) | `advisories ok, bans ok, licenses ok, sources ok` |
| `cargo build --release --locked --offline` | Succeeded |
| `cargo test --all-features --locked --offline` (AWS env/config isolated, `RUST_MIN_STACK=16777216`) | 1,486 passed, 0 failed, 0 ignored (638 unit + 848 integration) |
| `cargo test --all-features --locked --offline --bin s7cmd dispatch::tests::dispatch_create_bucket_dry_run_succeeds` (without `RUST_MIN_STACK`) | Aborted with SIGABRT (signal 6, exit 101): thread stack overflow in debug build |

#### Architecture and Verified Safeguards

- **Subcommand structure:** `src/cli.rs` defines 56 subcommands: 21 read-only subcommands, 34 mutating subcommands, and `batch-run`. Fifty-five subcommands delegate storage and transfer work to the four exact-pinned upstream crates; `src/batch_run/` and `src/profile_settings.rs` are original to `s7cmd`.
- **Memory safety, panics, and process exits in `src/`:**
  - Production code in `src/` contains **0** `unsafe` blocks (all **12** `unsafe` blocks in `src/` are `std::env::set_var` / `remove_var` calls inside `#[cfg(test)]` modules of the four `tracing*.rs` files).
  - Production code contains **0** `panic!` calls, **13** `.unwrap()` calls, **8** `.expect()` calls, and **2** `unreachable!` calls. Each relies on a hardcoded progress-bar template, an invariant checked immediately above, a mutex lock, an unclosed Tokio semaphore, or prior clap validation.
  - `[profile.release]` and `[profile.release-min-size]` use `panic = "unwind"` (`Cargo.toml:105-116`), enabling `batch-run` to isolate panics per line with `AssertUnwindSafe(dispatch(*cmd)).catch_unwind().await` (`src/batch_run/executor.rs:130`) and record synthetic exit code `101`.
  - Production code spawns no external shell processes. Direct process exits occur at three sites: two clap exits on startup parse errors (`src/main.rs:84,104`) and `batch-run`'s second-Ctrl-C force-exit (`std::process::exit(130)` at `src/batch_run/mod.rs:385`). Large async futures (`sync`, `cp`, `mv`, and all four object-annotation runners) are heap-pinned with `Box::pin` in `src/dispatch.rs`.
- **Pipe and output handling:** Report and shell-completion stdout writes go through `src/pipe_safe.rs`, converting `BrokenPipe` to exit `0` while propagating other I/O errors. Binary annotation output to stdout (`src/util_bin/cli/get_object_annotation.rs:534-540`) flushes stdout and propagates `BrokenPipe` as exit `1`. On Ctrl-C during `cp`, `main()` calls `runtime.shutdown_background()` (`src/main.rs:69-71`) so an uninterruptible blocking stdin read does not prevent exit.
- **Safeguards verified in source and loopback experiments (both debug and release builds):**
  - **Undisturbed transfers:** `cp` upload and download of 0 B, 1 KiB, and 10 MiB (multipart) payloads and S3-to-S3 copy of 1 KiB all exited `0` with byte-for-byte identical outputs. On the custom loopback endpoint, `config.disable_default_checksum_if_custom_endpoint().await` (`src/util_bin/cli/mod.rs:236`) prevented `x-amz-checksum-*` headers from being sent.
  - **Removed environment-variable rejection and empty version IDs (new in v1.13.0):** `REMOVED_ENV_VARS`, `clear_removed_env`, and `check_removed_env_vars` (`src/cli.rs:703-953`) actively reject 120 removed environment variables with exit `2` without printing their values (verified: `DELETE=true` on `sync` exited `2`; `STORAGE_CLASS=GLACIER` exited `2` on `ls`, while `cp` still read `STORAGE_CLASS` as a Target Options setting and sent `x-amz-storage-class: GLACIER`). `reject_empty_version_ids` (`src/cli.rs:970-977`) enforces `NonEmptyStringValueParser` on `--source-version-id` and `--target-version-id` (verified: `rm --dry-run --source-version-id "" s3://bk/k` exited `2`).
  - **Dry-run paths:** All 34 mutating subcommands implement `--dry-run` and short-circuit before S3 mutation APIs; `init_tracing_for` (`src/main.rs:176-259`) floors verbosity at `Info` under `--dry-run`. Verified on loopback mock: `rm`, `cp`, `mv`, `create-bucket --tagging`, `delete-bucket`, and `put-bucket-policy` with `--dry-run` exited `0` with 0 HTTP requests; `clean --dry-run` sent 1 listing `GET` and 0 write/delete requests; `put-bucket-cors --dry-run` rejected invalid JSON with exit `1` and 0 requests.
  - **`clean` confirmation and limits:** `src/clean_bin/mod.rs` calls `DeletionPipeline::check_prerequisites()`. Verified on loopback mock: `clean` without `--force` on non-TTY stdin exited `2` with 0 requests; `clean --dry-run --force` exited `2` with 0 requests; `clean --force --max-delete 2` on 5 objects deleted 2, left 3, and exited `3`.
  - **`mv` self-move guard and 4-gate copy-before-delete:** `src/util_bin/cli/mv.rs:78-288` rejects self-moves on identical or URL-normalized endpoints (verified: `http://127.0.0.1:<port>` vs trailing `/` exited `1` with 0 requests) and, for unproven cases (`127.0.0.1` vs `localhost` or access point ARNs/aliases), runs `ensure_distinct_objects` via two `HEAD` requests before copying, refusing when ETag, size, last-modified time, and version ID match or when inspection fails (verified: 2 `HEAD` requests, exit `1`, 0 `PUT`/`DELETE`). `apply_mv_decision_tree` (`mv.rs:290-352`) enforces 4 gates before deleting the source: cancellation, transfer error, verification warning (unless `--no-fail-on-verify-error`), and a final cancellation re-check.
  - **Local source validation and path-traversal protection:** `check_local_source_is_regular_file` (`src/util_bin/cli/mod.rs:764-820`) rejects directories, FIFOs, sockets, devices, and zero-size-metadata pseudo-files that yield bytes when read. Against a mock `ListObjectsV2` returning key `../../escape_test.txt`, `sync` exited `3` and wrote nothing outside the destination directory.
  - **Object annotation integrity and atomic replace:** `put-object-annotation` caps reads at 1 MiB + 1 byte, sends Content-MD5 and CRC64NVME, and verifies returned CRC64NVME (`src/util_bin/cli/put_object_annotation.rs`). `get-object-annotation` enforces the 1 MiB cap while streaming, checks content length, AES256 ETag, and any returned additional checksum (CRC64NVME/CRC32/CRC32C/SHA1/SHA256/SHA512/MD5/XXHASH64/3/128), writes to a `NamedTempFile` in the destination directory, and re-reads and re-verifies the temp file on disk before atomically renaming it onto `<OUTFILE>` (`src/util_bin/cli/get_object_annotation.rs`).
  - **`batch-run` controls and SDK trace redaction:** Lines are capped incrementally at 16 KiB (`MAX_LINE_LEN`, `src/batch_run/parser.rs:10`), tokenized without a shell (POSIX `shlex` off Windows; literal-backslash tokenizer on Windows), and validated against nested `batch-run`, conflicting stdin `-` inputs, removed env vars, and per-line tracing flags (`src/batch_run/validate.rs`, `src/batch_run/mod.rs:39-57`). `--parallel` is capped at `0..=1024` (`src/cli.rs:156-170`). `hide_credential_env_values` (`src/cli.rs:996-1010`) hides env-backed `*access_key*`, `*session_token*`, and `*sse_c_key*` values from `--help`. Under `cp -vvv --aws-sdk-tracing`, verified empirically that the secret access key, session token, SSE-C key, and SSE-C key MD5 did not appear in stderr.

#### Test Corpus and Coverage Analysis

- **Test annotation counts:** The repository contains **1,724** distinct `#[test]` / `#[tokio::test]` annotations (**0** `#[ignore]`):
  - `src/`: **639** annotations across 40 files (638 executed on macOS; 1 Linux-only test at `src/util_bin/cli/mod.rs:1164`).
  - `tests/` offline: **821** `#[test]` annotations across 70 files (69 `cli_*.rs` files + `batch_run.rs`; plus `tests/common/mod.rs` with 0). Because `tests/cli_routing.rs:10` includes `#[path = "../src/cli.rs"]`, all **27** unit tests in `src/cli.rs` also compile and run inside the `cli_routing` integration target, producing **848** integration test executions (`638 + 848 = 1,486` passed locally).
  - `tests/e2e_*.rs`: **264** `#[tokio::test]` annotations across 29 files (28 gated with `#![cfg(e2e_test)]`; `tests/e2e_ctrl_c.rs` gated with `#![cfg(all(e2e_test, unix))]`). Two tests silently return and pass when their env var is unset: `S7CMD_E2E_ACCOUNT_ID` (`tests/e2e_bucket_ops.rs:87-93`) and `S7CMD_E2E_REPLICATION_ROLE_ARN` (`tests/e2e_dry_run.rs:1454-1460`).
- **Supplied coverage data (`lcov.info`):** Only `lcov.info` (592,235 bytes, dated 2026-12-25) is present in the repository; `lcov.report` is not present, so LLVM region coverage is unavailable. The assessor did not regenerate `lcov.info` and cannot independently verify which test runs produced it or separate its unit, CLI, and E2E contributions; all recorded line numbers fall within current `src/` file lengths (0 out-of-bounds records). It covers 84 of 86 `src/` files (`src/sync_bin/mod.rs` and `src/util_bin/mod.rs` contain only `pub mod` declarations) and excludes `build.rs` and all external crates.

| Coverage Measure (`lcov.info`, 84 files under `src/`) | Executed | Total | Missed | Rate |
|---|---:|---:|---:|---:|
| LCOV summary lines (`LH` / `LF`) | 13,515 | 13,757 | 242 | 98.24% |
| LCOV summary functions (`FNH` / `FNF`) | 1,507 | 1,540 | 33 | 97.86% |
| LCOV branches (`BRH` / `BRF`) / LLVM regions | Not recorded | Not recorded | Unknown | Unknown |
| Per-line `DA:` records — all `src/` | 12,838 | 12,996 | 158 | 98.78% |
| Per-line `DA:` records — production code (outside `#[cfg(test)]`) | 4,949 | 5,075 | 126 | 97.52% |
| Per-line `DA:` records — embedded `#[cfg(test)]` modules | 7,889 | 7,921 | 32 | 99.60% |

- **Coverage composition and unexecuted production lines:** **60.95%** of all `DA:` records (7,921 / 12,996) belong to embedded `#[cfg(test)]` code rather than production code. The file-summary `LF` total (13,757) exceeds the per-line `DA:` count (12,996) by 761 across 75 files; both figures are reported as found. The **126** unexecuted production `DA:` lines span 43 files:
  - `src/batch_run/mod.rs` (20 lines): `FromArgMatches` error with removed env var (`:52`), duplicate-SIGINT window return (`:379`), SIGINT listener error (`:405-406`), `ThreadReader` `EINTR`/error/early-stop paths (`:453-454,459,482`), script-open thread failure (`:520-521`), streaming reader errors past `--max-errors` / reader panic / post-close read errors (`:638,640,642,649-650,769-770,773,802`), and single-core fallback (`:948`).
  - `src/clean_bin/mod.rs` (13 lines): interactive `"Deletion cancelled."` path (`:76-78`), indicator panic (`:100-101`), pipeline panic/abnormal-termination and empty-error-list paths (`:119-128`), and `is_cancelled_error` loop branch (`:136-137`).
  - `src/util_bin/cli/get_object_annotation.rs` (12 lines): `set_permissions` failure fallback keeping mode `0600` (`:270-275`), temp-file metadata failure fallback (`:347-349,351`), and post-clap missing-argument guards (`:421,426`).
  - `src/batch_run/executor.rs` (8 lines): pre-acquire `fail_cancel` breaks (`:461,616`) and `JoinSet` task-panic fallbacks (`:511-513,692-694`).
  - `src/util_bin/cli/mod.rs` (7 lines): Linux zero-size-with-content pseudo-file rejection (`:795,797-801`, macOS coverage run) and `unreachable!` (`:834`).
  - `src/main.rs` (6 lines), `src/util_bin/cli/mv.rs` (6 lines: non-403 `head_object` hint `:223` and source-HEAD failure `:247,249-252`), `src/dispatch.rs` (5 lines), `src/util_bin/cli/cp.rs` (5 lines, including `ExitStatus::Warning` at `:43`), `src/batch_run/validate.rs` (4 lines), `src/cli.rs` (3 lines: `:521,556,922`), and 37 lines across 32 other files (including `src/profile_settings.rs:82`, Windows tokenizer branch `src/batch_run/parser.rs:48`, signal-listener errors, and defensive post-clap closures).
- **Observed limits in the test suite:**
  - In offline tests: 51 of 77 tests in `tests/cli_help.rs` assert only that `--help` exits `0`; **34 of 55** S3-calling subcommands have 0 offline loopback mock-server tests (92 mock tests exist across 21 files; 58 inspect requests); `tests/cli_mv_self_move.rs:123` and `tests/cli_tracing_to_stderr.rs:14` discard the exit code; `Cmd::Rename` is missing from `tests/cli_routing.rs`; and **53 of 70** offline files do not scrub `RUST_LOG` or removed env vars from the test environment.
  - In live-AWS E2E tests: `tests/e2e_ctrl_c.rs:193-239` (`cancel_clean_sigint_does_not_hang`) discards the exit code (`let _code = ...`) with zero assertions; all 7 tests in `tests/e2e_tracing.rs` discard the exit code; **31** mutating tests across 16 files assert only exit `0` with no SDK read-back (including `tests/e2e_batch_run.rs:880-1064`); and all 7 Requester-Pays tests in `tests/e2e_process_level.rs` run against `BucketOwner` buckets rather than a `Requester`-pays bucket.
  - Features with 0 live-AWS E2E tests: SSE-KMS/SSE-C transfers, additional checksum flags and default CRC64NVME verification on `cp`/`mv`/`sync`/`head-object`, `sync --delete`, `sync --dry-run`, `sync --report-sync-status`, `clean --dry-run`, versioned `clean` (`--delete-all-versions`, `--keep-latest-only`), `--max-delete`, `mv` self-move / versioned / local↔S3, `rm --source-version-id`, `profile_settings` (`endpoint_url`, `s3.addressing_style = path`), Express One Zone access point ARNs, removed-env rejection, happy-path Glacier `restore`, successful `put-bucket-replication`, and non-empty `put-bucket-logging` / `put-bucket-notification-configuration`.
  - Largest live-AWS object transferred and byte-compared is 16 MiB (`tests/e2e_stdio.rs:126-199`); largest completed output-verified `ls` listing is 2 objects (`tests/e2e_object_ops.rs:87-113`); largest batch is 100 commands (`tests/e2e_batch_run.rs:654-836`). Live-AWS tests have 0 RAII/`Drop` cleanup guards (171 of 201 bucket-creating tests clean up after assertions, `TestHelper::delete_all_objects` does not paginate past 1,000 keys, and `tests/e2e_dry_run.rs` creates 16 `./playground/tmp_*` directories without deleting them).

#### Confirmed Technical Findings and Operational Limitations

1. **No default read/operation timeout, and `cp`/`mv` ignore Ctrl-C when a server stalls:** Default AWS SDK clients configure no read or operation timeout. Against a loopback server that accepted TCP connections and never replied, `head-bucket --operation-timeout-milliseconds 1000 --aws-max-attempts 1` exited `1` in 1.08–1.09 s. Without timeouts, `cp` and `mv` logged `"ctrl-c received, shutting down."` on the first SIGINT and remained running after a second SIGINT until terminated with SIGTERM (`src/util_bin/cli/ctrl_c_handler.rs` cancels the token once and does not force-exit). Under the same stall, `sync` and `ls` exited `130` on the first SIGINT, `clean` exited `130` after its 3 s stage-abort timeout, `rm` terminated via default SIGINT, and `batch-run` running a stalled `cp` stayed alive on the first SIGINT and force-exited `130` on the second (`src/batch_run/mod.rs:373-387`).
2. **Corrupted downloads, unverifiable `mv` sources, and non-atomic multi-step operations:**
   - On a corrupted download whose mismatch is detected only by ETag (no full-object checksum), `cp` overwrites an existing local file with the corrupted bytes and exits `3` (warning, `src/util_bin/cli/cp.rs:42-44`); `mv` exits `1`, preserves the S3 source, and still overwrites the existing local file with the corrupted bytes (both verified). When a full-object CRC32 checksum is present and mismatches, both `cp` and `mv` exit `1` and leave the existing local file intact (`mv` keeps the source; verified).
   - When an S3 source has neither a verifiable ETag (e.g. SSE-KMS) nor a stored checksum, a corrupted `mv` download wrote the corrupted bytes, **deleted the source object, and exited `0`** (verified).
   - On an upload ETag mismatch, `cp` exits `1` (object stays on server), `mv` exits `1` and keeps the local source even with `--no-fail-on-verify-error` (verified), while `mv --disable-etag-verify` exits `0` and deletes the local source (verified). For download verification warnings (Gate 3, `src/util_bin/cli/mv.rs:306`), `--no-fail-on-verify-error` overrides the guard and deletes the source. On unversioned buckets `mv` deletion is not conditioned on the copied ETag, and `ensure_distinct_objects` runs as a separate preflight `HEAD` (TOCTOU window under concurrent modification).
   - `get-object-annotation` warns when no AES256 ETag or additional checksum applies, writes the file anyway, and exits `0` (`src/util_bin/cli/get_object_annotation.rs:513-520,556-570`). On Unix, atomic replacement strips setuid/setgid/sticky bits and preserves mode/group, but does not copy extended POSIX ACLs or remove inherited directory default ACLs, and calls `flush()` without `sync_all()` or parent-directory `fsync`.
   - `create-bucket --tagging` runs a preflight `HeadBucket` followed by `CreateBucket` and `PutBucketTagging` (`src/util_bin/cli/create_bucket.rs:62-129`); a concurrent creator can race the preflight, and a tagging failure leaves the bucket created untagged with exit `3`.
   - Missing-bucket exit codes differ by subcommand (verified): exit `4` on `head-bucket`, `get-bucket-policy` (and other `head-*`/`get-*`/`restore`/annotation subcommands), vs exit `1` on `rm`, `delete-bucket-policy`, `ls`, `clean` (and `cp`/`sync`/`rename`/`put-bucket-*`).
3. **`batch-run` executes `--auto-complete-shell` lines and suppresses the first Ctrl-C at `clean`'s prompt:**
   - Standalone `s7cmd --auto-complete-shell bash sync --allow-both-local-storage --delete <src> <dst>` prints the completion script and exits `0` without touching `<dst>` (`src/main.rs:113-115`). Inside `batch-run` (`src/batch_run/mod.rs:177-193,918-921`), `cli.auto_complete_shell` is never checked, so the same line executes `sync --delete` (verified: standalone left `<dst>/victim.txt` intact and copied nothing; `batch-run` copied `keep.txt`, deleted `victim.txt`, and exited `0`).
   - Because `batch-run` installs its own SIGINT listener before dispatching (`src/batch_run/mod.rs:321,546`), the first Ctrl-C while `clean` is waiting at its interactive confirmation prompt does not terminate the prompt: verified via PTY that the process remained alive after the first SIGINT, and typing `yes` afterward still deleted the object and exited `0` (a second Ctrl-C force-exits `130`).
4. **`batch-run` secret redaction leaks secrets on malformed flags and via the `command` field:** `src/batch_run/redact.rs` masks exact lowercase flag names containing `"access-key"`, `"session-token"`, or `"sse-c-key"`, while `execute_line` (`src/batch_run/executor.rs:159`) logs `command = command_token(raw)` unredacted. Verified empirically: valid `--target-secret-access-key` was masked, whereas `--target-secret-acces-key` (typo), `--TARGET-SECRET-ACCESS-KEY` (uppercase), `--target-secret-access-key= SECRET`, and a malformed line starting with `--target-secret-access-key=MYSECRET` (no subcommand name, leaked in `command`) all printed the secret unmasked to stderr.
5. **`--dry-run` and `batch-run --check-format` omit some runtime checks, while `sync` checks local paths before execution:**
   - `cp --dry-run` returns `0` on a missing local source file (`src/util_bin/cli/mod.rs:777`, verified).
   - `mv --dry-run` skips `ensure_distinct_objects` (`src/util_bin/cli/mod.rs:272-341`; verified `127.0.0.1` vs `localhost` self-move exited `0` with 0 requests under `--dry-run`, while real `mv` issued 2 `HEAD` requests and exited `1`).
   - `put-bucket-policy --dry-run` (`src/util_bin/cli/put_bucket_policy.rs:32-45`) does not parse JSON locally (verified invalid JSON exited `0`).
   - `batch-run --check-format` (`src/batch_run/validate.rs`) does not run `check_state_flag`, `RenameArgs::validate()`, or bucket URI validation (verified `put-bucket-versioning s3://example --dry-run` and `delete-bucket not-an-s3-url` exited `0` under `--check-format`, then failed at runtime). Conversely, `sync` runs `s3sync::Config::try_from` during Phase 2 validation (`validate.rs:123`), so a `sync` line targeting a local source directory created by an earlier line fails validation before line 1 executes.
6. **Seven offline tests send real signed mutating requests to live AWS:** `tests/cli_put_bucket_accelerate_configuration.rs:79,93`, `tests/cli_put_bucket_request_payment.rs:75,86`, `tests/cli_put_bucket_versioning.rs:74,89`, and `tests/cli_restore_object.rs:88` run mutating commands against `s3://example` or `s3://example/key` without `--dry-run`, a mock endpoint, or credential scrubbing, asserting only `code != Some(2)`. Redirecting `AWS_ENDPOINT_URL` to a local capture server with fake credentials caught all **7/7** signed `PUT`/`POST` requests (`/?versioning`, `/?accelerate`, `/?requestPayment`, `/key?restore`) while the tests passed. This contradicts `tests/README.md:13` and their file headers; it affects running `cargo test`, not end users of the binary.
7. **`clean` operates on key prefixes, not directories:** Verified on loopback mock: `clean --force s3://bk/logs` deleted `logs/a`, `logs-old/b`, and `logs2` (leaving only `other/c`). A trailing slash (`s3://bk/logs/`) is required to restrict deletion to that prefix.
8. **CLI and `batch-run` runtime nuances:**
   - Clearing `.long(None)` on inherited `auto_complete_shell` args (`src/cli.rs:479-483`) turns the flag into a hidden optional positional `[SHELL]`: verified `rm --dry-run s3://bk/k zsh` exited `0` silently, while any non-shell trailing token exited `2` referencing `[SHELL]`.
   - `severity_rank` (`src/batch_run/executor.rs:305-314`) ranks `1 > 2 > 3 > 4 > other non-zero (including 101 panic and 130 SIGINT) > 0`, so a batch combining a panicked (`101`) or interrupted (`130`) line with a warning (`3`/`4`) exits `3` or `4`.
   - Interrupting an idle `--streaming` batch before any line is read (or while waiting on a FIFO open) exits `0` (`src/batch_run/mod.rs:576-578,717-723`, verified).
   - Read-all mode buffers the whole script in memory; `--streaming` uses an unbounded channel (`mpsc::unbounded_channel`, `mod.rs:551`) and calls `profile_settings::try_get_matches` (which runs `futures::executor::block_on(aws_config::profile::load(...))` synchronously on every line). Parallel `batch-run` runs on a single-threaded `LocalSet` (`executor.rs:448,603`). Each `cp`, `mv`, `sync`, `clean`, and object-`ls` line spawns a `ctrl_c_handler` task whose token is never cancelled on normal completion, retaining those tasks until `batch-run` exits. The nine JSON `put-bucket-*` runners read files/stdin with unbounded `read_to_string`.
9. **Silent fallback in `profile_settings` and ANSI escape codes on non-TTY stderr:**
   - In `src/profile_settings.rs:68-70`, if re-parsing fails after injecting profile options (e.g. a malformed `endpoint_url`), `try_get_matches` falls back to the unmodified `matches`, dropping all injected profile options together (the pinned v1.13.0 libraries also read `s3.addressing_style` themselves).
   - `src/util_bin/tracing_init.rs:46` sets `.with_ansi(!config.disable_color_tracing)` without checking `stderr().is_terminal()` (unlike `sync_bin`, `clean_bin`, and `ls_bin`). Verified empirically: `rm --dry-run` wrote `\x1b[` ANSI sequences to piped stderr even with `NO_COLOR=1`; `--disable-color-tracing` suppresses them.
10. **Unit-test stack overflow, CI/packaging gaps, and test-code hygiene:**
    - Running `cargo test` without `RUST_MIN_STACK=16777216` aborts `dispatch::tests::dispatch_create_bucket_dry_run_succeeds` with SIGABRT (stack overflow) in debug builds (verified; CI sets `RUST_MIN_STACK: 16777216`).
    - CI (`ci.yml`) runs `cargo clippy -- -D warnings` without `--all-targets` or `--cfg e2e_test`, runs `cargo build`/`cargo test` without `--locked`, and does not run live E2E tests. `.cargo/min-publish-age.toml` (`global-min-publish-age = "3 days"`) is not included in `.cargo/config.toml` or referenced by workflows. `Dockerfile` builds with `cargo build --release` (without `--locked`) on floating base tags (`rust:1-trixie`, `debian:trixie-slim`) and runs as non-root user `s7cmd`. Release builds in `cd.yml` use `--locked`, SHA-256 checksums, and GitHub build-provenance attestations; most workflow actions pin major version tags rather than commit SHAs.
    - Broken upstream test references remain in `tests/e2e_exit_codes.rs:281-282` (`tests/e2e_integrity_check.rs`, nonexistent) and `tests/e2e_process_level.rs:609-610` (`local_to_s3_disable_payload_signing_multipart`, nonexistent), and stale `main.rs` comments remain in `tests/cli_config_validation_error.rs:5`, `tests/cli_tracing_to_stderr.rs:5,41`, and `tests/e2e_tracing.rs:161-162`.

#### What This Assessment Does Not Establish

- Behavior against live Amazon S3 (multipart transfers, throttling, retries, default CRC64NVME verification against AWS, Express One Zone, live annotations, versioned bulk deletes, or real S3-compatible services).
- Correctness or security of the four pinned engine crates (`s3sync`, `s3util-rs`, `s3rm-rs`, `s3ls-rs`), the AWS SDK for Rust, or the remaining 388 dependency packages in `Cargo.lock`.
- Behavior on Linux or Windows, at large scale (millions of objects or multi-terabyte transfers), or under adversarial storage endpoints.
- That the supplied `lcov.info` was generated from this exact revision or how its unit, CLI, and E2E portions break down.
- The absence of undiscovered defects in the reviewed code.

#### Conclusion: can s7cmd be relied on?

- **Plain-language answer (for non-engineers):** After reading every line of `s7cmd`'s own source code, auditing all 100 test files, running 1,486 automated tests, and testing both debug and release binaries against a local mock server, **`s7cmd` can be relied on for everyday S3 listing, copying, syncing, and bucket administration when paired with standard operational safeguards — but it should not be relied on blindly for unattended, irreversible, or sole-copy operations.** In normal, undisturbed use, no defect was found in `s7cmd`'s own code that silently corrupts or deletes data, and v1.13.0 strengthened argument safety by actively rejecting 120 removed environment variables and empty version IDs. However, `s7cmd` is a thin wrapper over four much larger transfer/listing/deletion libraries that were not audited here (and live Amazon S3 was not tested here), and real failure modes appear when networks stall, data is corrupted in transit, or edge cases occur in `batch-run`.
- **What users and operators need to watch out for:**
  - **Stalled connections can hang without responding to Ctrl-C:** Without an explicit timeout option, commands wait indefinitely, and a stalled `cp` or `mv` ignores both the first and second Ctrl-C until killed externally (Finding 1).
  - **Damaged downloads and `mv` edge cases can overwrite or delete data:** If a downloaded file fails only an ETag check (no full-object checksum), `cp` and `mv` still overwrite the existing local file (`cp` exits `3`); if an S3 object has no verifiable ETag (such as SSE-KMS) and no stored checksum, a corrupted `mv` download exits `0` and deletes the source (Finding 2).
  - **`batch-run` and previews have sharp edges:** A batch line starting with `--auto-complete-shell` executes its subcommand instead of printing completions; the first Ctrl-C at `clean`'s confirmation prompt inside `batch-run` does not abort it (Finding 3); malformed credential flags or a leading `--target-secret-access-key=...` line leak secrets in error logs (Finding 4); and `--dry-run` / `--check-format` miss some runtime failures (Finding 5).
  - **Prefix deletion and test-suite hygiene:** `clean s3://bucket/logs` without a trailing `/` deletes sibling prefixes such as `logs-old/` and `logs2` (Finding 7), and running `cargo test` on a machine with live AWS credentials sends 7 real signed mutating requests to `s3://example` unless AWS credentials are cleared (Finding 6).
- **Practical precautions before relying on `s7cmd` with important data:**
  1. Keep **S3 bucket versioning** and an independent backup enabled for data that cannot be recreated.
  2. For critical data, prefer `cp` followed by verification and explicit `rm` over `mv`, and always include a trailing `/` when targeting a directory prefix in `clean`.
  3. Preview destructive commands with `--dry-run` (and `batch-run --check-format`), keeping in mind that a clean preview does not guarantee runtime success.
  4. Set explicit timeouts (e.g. `--operation-timeout-milliseconds`) in unattended scripts and pipelines, and treat any non-zero exit code — including exit `3` — as requiring inspection.
  5. Keep credentials in AWS profiles or environment variables rather than inline in `batch-run` scripts, check `batch-run`'s summary counts (`succeeded`, `failed`, `warnings`, `skipped`) alongside its exit code, and scrub AWS credentials before running `cargo test`.

#### Final Summary and Rating

| Area | Basis | Observed Result |
|---|---|---|
| Static checks & supply chain | `fmt`, `clippy` (all targets, with/without `e2e_test`), `cargo-deny`, `cargo doc`, release build | `fmt`, `clippy`, `cargo-deny`, and locked release build passed; `cargo doc` exited 0 with 1 link warning |
| Memory safety & panic isolation | Full audit of all 86 files in `src/` | 0 `unsafe` and 0 `panic!` in production code; `batch-run` isolates panics via `catch_unwind` |
| Offline automated tests | Local run on macOS (`RUST_MIN_STACK=16777216`, AWS env isolated) | 1,486 passed, 0 failed, 0 ignored (1 unit test stack-overflows without `RUST_MIN_STACK`) |
| Code coverage (`src/` only) | Supplied `lcov.info` (`lcov.report` absent) | 98.24% `LH/LF` (13,515/13,757); 97.52% production-only `DA:` (4,949/5,075); no branch/region data |
| Data-safety guards | Source audit + debug/release loopback mock experiments | Undisturbed transfers exact; `--dry-run`, `clean` confirmation, `mv` self-move, `sync` `../` guard, removed-env & empty-version-ID rejections verified |
| Reliability under faults | Stalled server, corruption & SIGINT experiments (debug + release) | No default timeout; stalled `cp`/`mv` ignore 2x Ctrl-C; ETag-only corrupt download overwrites local file (`cp` exit 3); unverifiable SSE-KMS `mv` deletes source on corrupt download |
| CLI & `batch-run` consistency | Source audit + debug/release loopback & PTY experiments | `batch-run` executes `--auto-complete-shell` lines & swallows 1st Ctrl-C at `clean` prompt; hidden `[SHELL]` arg; `--check-format`/`--dry-run` blind spots |
| Secrets & test hygiene | Source audit + debug/release loopback experiments | SDK `-vvv` trace redacts secrets/tokens/SSE-C; `batch-run` redaction leaks typos/uppercase/`= `/leading-flag `command` field; 7 offline tests send signed requests to AWS |
| Outside assessed scope | Not audited or executed | 4 core engine crates (`s3sync`, `s3util-rs`, `s3rm-rs`, `s3ls-rs`), AWS SDK, live AWS, Linux/Windows |

**Rating: 7 out of 10.** This rating is a judgment applying strictly to the assessed scope — `s7cmd`'s own wrapper codebase, test suite, and observed local behavior on macOS — and does not rate the unreviewed transfer/listing/deletion engine crates or live-AWS execution. Points were deducted for (1) lack of default timeouts and uninterruptible `cp`/`mv` under a stalled server, (2) data-safety edge cases under fault conditions (ETag-only corrupt downloads overwriting local files with exit `3` on `cp`, unverifiable SSE-KMS `mv` deleting the source on corrupt download, and `batch-run` swallowing the first Ctrl-C at `clean`'s prompt), and (3) `batch-run`/CLI/test defects (`batch-run` executing `--auto-complete-shell` lines, `batch-run` secret leaks on malformed flags and in the `command` field, `--dry-run`/`--check-format` blind spots, and 7 offline tests that can send real signed mutating requests to AWS).

</details>

### Scope

s7cmd is designed to cover **Amazon S3 object operations and bucket
management** — listing (`ls`), single- and bulk-object transfers
(`cp` / `mv` / `rm`), atomic server-side rename (`rename`), recursive
synchronization (`sync`), bulk delete (`clean`), archive restoration
(`restore`), pre-signed URL generation (`presign`), and the
common bucket-level configurations
(tagging, versioning, policy, policy-status, lifecycle, encryption,
CORS, public-access-block, website, logging, notification,
replication, transfer acceleration, request payment). For any S3 use
case outside that scope, use a more comprehensive tool such as the
[AWS CLI](https://aws.amazon.com/cli/) (`aws s3api`).

s7cmd targets **Amazon S3** as its primary platform and is
optimized for Amazon S3 performance.

> Note that "optimized for Amazon S3 performance" includes the
> allowed request rate: Amazon S3 supports at least 3,500
> PUT/COPY/POST/DELETE or 5,500 GET/HEAD requests per second per
> partitioned prefix, and s7cmd's parallel `ls`, `clean`, and
> `sync` engines assume that capacity. The request rate allowed by
> S3-compatible storage may differ significantly, so running `ls`,
> `clean`, or `sync` against S3-compatible storage can exceed the
> service's rate limit. The request rate can be capped with each
> command's rate-limit option (`--rate-limit-api` for `ls`,
> `--rate-limit-objects` for `clean` and `sync`).

S3-compatible storage (MinIO, Cloudflare R2, Backblaze B2, Wasabi,
Ceph RGW, DigitalOcean Spaces, IBM COS, and similar) is supported on
a **best-effort basis**. Such services are generally usable via
`--endpoint-url` (and `--source-force-path-style` /
`--target-force-path-style` when path-style addressing is required;
`endpoint_url` and `s3.addressing_style = path` of the AWS CLI profile
are honored as well), but they are not part of the official test
matrix, so behavior can differ between services and change between
releases.

This is a structural consequence of building on `aws-sdk-rust`, which
is generated from AWS service models and assumes Amazon S3 semantics
(checksum headers, endpoint resolution, signing variants, response
schemas). Features that depend on AWS-specific semantics may be
unavailable or behave differently against non-AWS endpoints — notably
CRC64NVME checksums and newer S3 API additions, `rename`,
`restore`, and the object-annotation subcommands, and parts of
the bucket-configuration family, whose management APIs such services
implement partially or not at all. Core object operations (`ls`,
`cp`, `mv`, `rm`, `sync`, `clean`, `presign`) are the most likely to
work as documented.

Bug reports about S3-compatible storage are welcome and will be looked
at on a best-effort basis, but they are lower priority than Amazon S3
issues, fixes are not guaranteed, and problems that originate in the
storage service itself belong with that service's operator.

s7cmd is **not** intended to be a drop-in replacement for, or
behaviorally compatible with, any other S3 client — including the
AWS CLI (`aws s3`, `aws s3api`) and tools such as `s3cmd`, `s4cmd`,
`s5cmd`, `s6cmd`, and `rclone`. Its command-line flags, transfer semantics,
verification rules, and exit codes are designed around the
underlying libraries' own scope and design principles — not
interoperability with another tool's interface. Output formats and
flag names will not be adjusted to match any external tool, and
scripts written against another S3 client should not be expected to
work with `s7cmd` unmodified. The numeric progression in the name
(`s3cmd` → `s4cmd` → `s5cmd` → `s6cmd` → `s7cmd`) does **not** imply
succession or compatibility.

## Maintenance Model

s7cmd is maintained as a personal project. The project is considered
functionally complete, and development going forward is limited to
maintenance. New features are not actively solicited. If you need
guaranteed enterprise support, this is not the tool for you.

**Dependency update policy**

The AWS SDK for Rust and the other dependencies are updated on a
regular, roughly monthly cadence, and sooner when a security advisory
requires it.

When an update introduces new S3 features, API additions, or client
settings, they are evaluated and adopted as needed — that is, when
they matter for correctness, safety, or the existing feature set. Not
every new SDK capability will be surfaced as a s7cmd option; additions
that fall outside the [Scope](#scope) above are intentionally left out.

Critical bug fixes are applied on a best-effort basis.

## Contributing

- Bug reports are welcome, but responses are not guaranteed.
- Since this project is considered functionally complete, I will not accept any feature requests.
- If you find this project useful, feel free to fork and modify it as you wish.

**Issue and PR lifecycle**

To keep the tracker focused, an issue or PR with no activity for 30 days is labeled `stale` and closed 7 days later unless a new comment (or, for PRs, a new commit) is added. Items labeled `pinned` or `security` are exempt; PRs are also exempt from `pinned`. Closed items can always be reopened.

## License

Apache-2.0
