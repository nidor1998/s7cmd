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

Measurements below are taken at commit `57a2fe8` on `main` (version 1.12.0 — tag `v1.12.0` plus one commit that changes only `README.md`; measured 2026-12-22). The coverage figures are computed from `lcov.info` (the LCOV artifact of `cargo llvm-cov`, dated 2026-12-22), which the maintainer supplied as the result of a combined run on the maintainer's machine with `RUSTFLAGS="--cfg e2e_test"` — so the unit tests, the process-level CLI and batch-run tests, and the live-AWS e2e suite are all included in it. This `lcov.info` carries line and function records only; it has no region or branch data.

| Metric                         | Value                                                         |
|--------------------------------|---------------------------------------------------------------|
| Production code                | ~22,500 lines of Rust across 86 source files in `src/` (including the in-file unit-test modules) |
| Unit tests (in `src/`)         | 634 `#[test]` / `#[tokio::test]` annotations                  |
| CLI integration tests          | 806 annotations across 69 files (68 `tests/cli_*.rs` files plus `tests/batch_run.rs`); they spawn the real binary and need no AWS account — S3 interactions, where exercised, hit a loopback mock server with fake credentials, except seven tests that run a command with no endpoint or credentials given (finding 2 of the assessment below); run in CI |
| E2E integration tests          | 264 annotations across 29 `tests/e2e_*.rs` files (gated behind `--cfg e2e_test`; run only by the maintainer against live AWS) |
| Code coverage (llvm-cov, combined unit + CLI + e2e run) | 98.24% lines (240 / 13,629 missed), 97.83% functions (33 / 1,520 missed); region coverage is not recorded in this `lcov.info` |
| Static analysis (clippy)       | 0 warnings (`cargo clippy --all-features -- -D warnings`)     |
| Formatting                     | 0 diffs (`cargo fmt --all --check`)                           |
| Supply chain (cargo-deny)      | Clean (`cargo deny -L error check`); runs on every push and PR in `ci.yml` and daily at 01:34 UTC in `cargo-deny.yml`; `advisories.ignore = []` |
| Code adapted from the underlying projects | CLI frontends vendored from the upstream binaries — `src/sync_bin/` ([s3sync](https://github.com/nidor1998/s3sync)), `src/util_bin/` ([s3util-rs](https://github.com/nidor1998/s3util-rs)), `src/clean_bin/` ([s3rm-rs](https://github.com/nidor1998/s3rm-rs)), `src/ls_bin/` ([s3ls-rs](https://github.com/nidor1998/s3ls-rs)) — plus adapted dispatch arms in `src/dispatch.rs`; the engines themselves are consumed as exact-pinned library dependencies (s3sync 1.66.0, s3util-rs 1.13.0, s3rm-rs 1.9.0, s3ls-rs 1.5.0). `src/batch_run/` and `src/profile_settings.rs` are s7cmd-original |

What these numbers do and do not show:
- They show what the combined test run exercises — including the live-AWS e2e suite — not how the binary behaves under production load over time. CI asserts only the non-e2e build (unit, CLI, and batch-run tests) on every push and PR, across seven build targets; it neither runs the e2e suite nor produces or gates on coverage.
- Coverage measures s7cmd's own `src/` — the wrapper layer: the clap argument surfaces, subcommand dispatch, the AWS profile settings, the vendored CLI frontends, and batch-run. The transfer, listing, and bulk-delete engines are separate crates measured in their own repositories (each underlying library maintains 96%+ coverage, as noted above); their figures are not part of the numbers in this table.
- Coverage is a structural metric. A covered line can still be incorrect; an uncovered line can still be correct. Use it to size the test surface, not to certify behaviour.
- The e2e suite covers live-AWS paths (object, bucket-configuration, and stdio round-trips, object annotations, batch-run, dry-run, ctrl-c cancellation, exit codes) but runs only on the maintainer's machine, and reproducing the coverage figures above requires AWS credentials.

The codebase is built through spec-driven development with human review at every step. Test counts and coverage will change as dependencies are updated and refinements land.

### AI assessment of safety and correctness (by Claude, Anthropic)

<details>
<summary>Click to expand the full assessment</summary>

> Assessment date: 2026-12-22.
>
> Assessed revision: commit `9b47985` on branch `docs/quality-verification-v1.12.0`, Cargo version 1.12.0. This is tag `v1.12.0` plus two commits that change only `README.md`.
>
> Assessor: Claude Fable 5.2 (model ID `claude-fable-5-2`), an AI model made by Anthropic, working as a coding agent with read access to the repository and a local shell.
>
> This section was written from scratch for this revision. It states what was read, what was run, and what was observed. It is not a certification, and it does not replace your own testing against your own data.

#### Scope and method

- **Source code.** All 86 Rust files under `src/` (22,502 lines) were read in full by the assessor, including the test modules inside them.
- **Test code.** All 98 test files under `tests/`, `tests/common/mod.rs` and `tests/README.md` (29,291 lines of Rust) were read in full by three sub-agents of the same model, which reported with file and line references. The assessor spot-checked those references against the files. Statements below about test files rest on those reports.
- **Build and release files.** `Cargo.toml`, `build.rs`, `deny.toml`, `.cargo/` settings, the five GitHub Actions workflows, `Dockerfile` and `SECURITY.md` were read.
- **Checks.** The static checks and the offline test suite were re-run locally (macOS, arm64). Results are in the next subsection.
- **Coverage.** The supplied `lcov.info` was analyzed with a script written for this assessment. The file was not regenerated.
- **Experiments.** The debug binary built from this revision was run against a mock S3 server written for this assessment, listening only on `127.0.0.1`, with made-up credentials and with the AWS configuration files pointed at paths that do not exist. The mock recorded every request it received.
- **Not done.** The live-AWS end-to-end suite was not run, and no request was sent to AWS. The four libraries that perform the actual transfers, listings and deletions (`s3sync`, `s3util-rs`, `s3rm-rs`, `s3ls-rs`) and the other 388 packages in `Cargo.lock` were not reviewed. Only macOS was used; Linux and Windows behavior was not observed.

#### Checks re-run

Tool versions: rustc 1.100.1, cargo-deny 0.20.2.

| Check | Result |
|---|---|
| `cargo fmt --all -- --check` | Exit 0, no differences |
| `cargo clippy --all-features --all-targets -- -D warnings` | Exit 0, no warnings |
| The same clippy command with `--cfg e2e_test` (compiles and lints the e2e tests without running them) | Exit 0, no warnings |
| `cargo deny check` | `advisories ok, bans ok, licenses ok, sources ok` |
| `cargo doc --no-deps` | Exit 0 |
| `cargo test --all-features --locked`, AWS credentials hidden, `RUST_MIN_STACK=16777216` as in CI | 1,462 passed, 0 failed, 0 ignored |
| The same test command without `RUST_MIN_STACK` | Aborted: one unit test overflowed its stack (finding 9) |

The 1,462 tests are 633 unit tests and 829 tests in 69 offline integration-test files. The other 29 test files are the live-AWS suite and compile to nothing without `--cfg e2e_test`.

#### Tests and coverage

Test functions counted in the source:

| Kind | Files | Test functions |
|---|---|---|
| Unit tests in `src/` | 41 test modules | 634 (one is Linux-only) |
| Offline process-level tests (`tests/cli_*.rs`, `tests/batch_run.rs`) | 69 | 806 |
| Live-AWS tests (`tests/e2e_*.rs`) | 29 | 264 |

Figures from the supplied `lcov.info`, which covers the 84 files under `src/` that contain executable code:

| Measure | Total | Not executed | Covered |
|---|---|---|---|
| Lines, from the file's summary records (`LF`/`LH`) | 13,629 | 240 | 98.24% |
| Lines, from the file's per-line records (`DA`) | 12,872 | 157 | 98.78% |
| Functions (`FNF`/`FNH`) | 1,520 | 33 | 97.83% |
| Lines outside test modules, from the per-line records | 4,997 | 125 | 97.50% |

- The two line totals come from the same file and differ; both are shown as found. The file has no branch or region records.
- 61% of the measured lines are test code inside `src/`. The last row excludes it.
- The 125 unexecuted program lines are mostly error branches. Examples: the "Deletion cancelled." answer to the `clean` confirmation prompt (`src/clean_bin/mod.rs:76-78`), the `clean` failure and abnormal-termination returns (`:100-137`), the `cp` return for exit code 3 (`src/util_bin/cli/cp.rs:43`), the `mv` refusal when the source cannot be inspected (`src/util_bin/cli/mv.rs:246-251`), and the fallback when a file mode cannot be set (`src/util_bin/cli/get_object_annotation.rs:270-275`).
- Coverage measures only s7cmd's own `src/`. It says nothing about the four libraries.

What the tests do and do not check, from the reading of the test files:

- 51 of the 77 tests in `tests/cli_help.rs` assert only that `--help` exits 0.
- No offline `--dry-run` test counts requests. The 45 dry-run tests in `tests/cli_dry_run.rs` run without any server and assert the exit code and log text. The live-AWS dry-run tests (34) check that AWS state is unchanged afterwards.
- Offline tests that do inspect requests exist for `sync` (20 tests against a recording server), for the `mv` self-move guard, for profile settings and for Ctrl-C handling.
- In the live-AWS suite, 30 tests check a state-changing command by exit code only, with no read-back. No live test covers `sync --delete`, `clean --dry-run`, object encryption options (SSE-KMS, SSE-C), additional-checksum options, a completed multipart S3-to-S3 copy, or the default CRC64NVME verification added in 1.12.0. The largest object transferred and compared byte for byte is 16 MiB; the largest listing is 300 objects.
- Live-AWS tests clean up with explicit calls at the end of each test. A test that fails before that point leaves its bucket behind. All bucket names are generated per test, and no test deletes a resource it did not create.

#### Architecture

- s7cmd is one binary with 56 subcommands. `sync` is provided by `s3sync` 1.66.0, `clean` by `s3rm-rs` 1.9.0, `ls` by `s3ls-rs` 1.5.0 and 52 subcommands by `s3util-rs` 1.13.0. All four are pinned to exact versions. `batch-run` is s7cmd's own.
- s7cmd's own code is the command-line definition (`src/cli.rs`), dispatch and exit codes (`src/dispatch.rs`), AWS profile settings (`src/profile_settings.rs`), `batch-run` (`src/batch_run/`) and copies of the four libraries' command-line front ends (`src/*_bin/`).
- The copied front ends were compared with the pinned libraries' own front-end sources, ignoring comments, blank lines and test modules: 37 of 71 files have identical program text and 34 differ. The differences were read on the s7cmd side but were not traced line by line against upstream.
- `unsafe` appears 12 times in `src/`, all in test modules, all to set or remove an environment variable.
- Outside test modules, the process is ended directly in two places: clap's exit on a command-line error in `src/main.rs`, and exit code 130 on a second Ctrl-C in `batch-run` (`src/batch_run/mod.rs:371`).
- Each `batch-run` line runs under `catch_unwind`; a panic in one line is reported as exit code 101 for that line.
- Exit codes: 0 success, 1 error, 2 invalid arguments or configuration, 3 warning, 4 not found, 101 panic, 130 interrupted.
- Release workflow: builds use `--locked`, publish a SHA-256 file and a build-provenance attestation per archive. `deny.toml` allows only crates.io as a source, bans `openssl-sys` and has an empty advisory ignore list. New dependency versions must be at least 3 days old.

#### Behavior observed in experiments

All rows were observed on the mock server, which recorded the requests.

| Scenario | Observed |
|---|---|
| `--dry-run` on `rm`, `cp` (upload and download), `mv`, `create-bucket` (with and without `--tagging`), `delete-bucket`, `put-bucket-versioning`, `put-bucket-policy`, `delete-bucket-policy`, `put-object-tagging`, `restore` | Exit 0, 0 requests |
| `clean --dry-run`, `sync --dry-run`, `sync --dry-run --delete` | Exit 0, 1 listing request, no write or delete request |
| `clean` without `--force`, no terminal | Exit 2, 0 requests |
| `clean --dry-run --force` | Rejected, exit 2 |
| `mv` S3 to S3 | Requests in order: HEAD, GET tagging, GET, PUT, then DELETE of the source |
| `mv` of an object onto itself | Exit 1, 0 requests |
| The same with the two sides spelled `127.0.0.1` and `localhost` | Exit 1 after 2 HEAD requests, nothing copied or deleted |
| Upload where the server returns a wrong ETag: `cp` | Exit 1. The object stays in the bucket |
| The same with `mv` | Exit 1, local source kept, also with `--no-fail-on-verify-error` |
| The same with `mv --disable-etag-verify` | Exit 0, local source deleted |
| The same with `sync` | Exit 3 |
| Download where the server returns altered bytes: `cp` | Exit 3 with a warning. The altered file stays at the target path (finding 4) |
| The same with `mv` | Exit 1, source object not deleted, altered file stays |
| The same with `sync` | Exit 3, altered files stay |
| Missing bucket | Exit 4 for `head-bucket`, `get-bucket-policy`; exit 1 for `rm`, `cp`, `ls`, `clean`, `delete-bucket-policy` |
| Upload to the mock (a custom endpoint) | No `x-amz-checksum-*` header was sent, consistent with the documented rule that a custom endpoint turns the default CRC64NVME checksum off. The default-on behavior against AWS was not observed |
| `-vvv`, with and without `--aws-sdk-tracing`, on `ls`, `sync`, `clean`, `cp` with an SSE-C key | The secret access key and the SSE-C key did not appear in the output |
| `batch-run`, one line exits 4 | Batch stops, exit 4; with `--continue-on-warning` the next line runs |
| `batch-run --continue-on-error`, lines exiting 1, 4, 2, 0 | All lines run, exit 1 |
| `batch-run`, invalid third line | Without `--streaming` the invalid line is found when the script is read, yet line 1 still ran first (1 request); exit 1 |
| `batch-run --check-format` | Exit 1 on the invalid script, 0 requests |
| `batch-run` with 2,000 and 20,000 dry-run lines (release build of the same source) | Peak memory 76 MB and 130 MB; 30 MB with `--streaming` |

#### Findings, ordered by impact

1. **No default timeout, and `cp`/`mv` do not stop on Ctrl-C when the server stops answering.** Against a server that accepts a request and never replies, `head-object` was still waiting after 90 seconds. With `--operation-timeout-milliseconds 3000` it exited 1 after 3.1 seconds. In the same situation `cp` (upload and download) and `mv` were still running 25 seconds after Ctrl-C, also after a second Ctrl-C. `ls`, `sync` and `clean` exited 130 within about 3 seconds. `rm` and `head-object` were ended by the signal itself. A `batch-run` whose current line was stalled kept running after the first Ctrl-C and exited 130 after the second.
2. **Seven offline tests can send signed, state-changing requests to AWS.** `tests/cli_put_bucket_versioning.rs:74` and `:89`, `tests/cli_put_bucket_accelerate_configuration.rs:79` and `:93`, `tests/cli_put_bucket_request_payment.rs:75` and `:86`, and `tests/cli_restore_object.rs:88` run a real command against a bucket named `example` with no endpoint override, no `--dry-run` and the inherited environment. They assert only that the exit code is not 2. On a machine with AWS credentials a plain `cargo test` sends these requests. `tests/README.md:13` states that the offline tests talk only to a loopback mock.
3. **Secret redaction in `batch-run` logs depends on the option being spelled correctly.** Values after `--target-secret-access-key` (space and `=` forms), `--target-session-token`, `--source-sse-c-key` and `--target-access-key` were masked. A value was printed in the log when the option was misspelled (`--target-secret-acces-key`), did not exist (`--target-secret-key`), was upper-case, or was written as `--target-secret-access-key= VALUE`.
4. **A download that fails verification is kept, and `cp` reports it with exit code 3.** See the table. A script that treats only exit code 1 as failure will use the altered file.
5. **Many options are also read from environment variables with unprefixed names.** With `STORAGE_CLASS=GLACIER` in the environment, `cp` sent `x-amz-storage-class: GLACIER`. With `FILTER_EXCLUDE_REGEX='.*'`, `sync` uploaded nothing and exited 0. 27 generic names such as `DRY_RUN`, `FORCE` and `DELETE` are excluded from this (`src/cli.rs`), and `DRY_RUN=true` was confirmed to be ignored.
6. **A stray extra argument is accepted.** `rm s3://bk/new bash` deleted the object and exited 0. The per-subcommand shell-completion option is kept as a hidden positional argument (`src/cli.rs`).
7. **The exit code for a missing bucket differs by subcommand** (4 or 1; see the table).
8. **Log lines of the `s3util-rs`-derived subcommands contain ANSI color codes when stderr is a file.** Observed for `rm`, `cp`, `head-bucket`; `NO_COLOR=1` did not change it; `--disable-color-tracing` removes them. `ls`, `clean` and `sync` did not emit them.
9. **One unit test overflows the default test-thread stack.** With the AWS config file missing, `dispatch::tests::dispatch_create_bucket_dry_run_succeeds` aborted the debug test binary in 3 of 3 runs. It passes with `RUST_MIN_STACK=16777216`, which CI sets. The same command ran without error in the debug and release binaries.
10. **`batch-run` checks a local `sync` source when the script is read.** A `sync` line whose source directory does not exist yet is rejected with exit 2 before any line runs, so a script cannot create that directory in an earlier line.
11. **CI gaps.** The CI clippy job runs without `--all-targets` and without the e2e configuration, so test code is not linted there. The live-AWS suite does not run in CI. CI test jobs do not use `--locked`. Workflow actions are referenced by tag except one. The `Dockerfile` uses unpinned base-image tags and builds without `--locked`.
12. **Stale comments.** Comments in `src/cli.rs` describe behavior as "unreleased after" library versions older than the pinned ones. `tests/e2e_exit_codes.rs:282` refers to a test file that does not exist.

No case was found in the source reading or the experiments where a command deleted or overwrote data it was not asked to, where `--dry-run` sent a write or delete request, or where `mv` deleted its source after a failed or unverified copy (other than with verification switched off by the user).

#### What this assessment does not establish

- That the four libraries are correct. They do the transfers, checksums, listings and deletions, and they were not reviewed.
- That the live-AWS tests pass at this revision. They were not run for this assessment.
- Behavior against AWS itself, against other S3-compatible services, on Linux or Windows, with large objects, with large listings, or under network faults other than the ones in the table.
- That `lcov.info` corresponds to this revision. It was taken as supplied.
- The absence of defects. Reading and testing can show defects; they cannot show there are none.

#### Conclusion: can s7cmd be relied on?

- **For non-engineers.** In everything that was read and run here, s7cmd did what its commands say, refused the dangerous cases it claims to refuse, and reported failures with a non-zero exit code. Its previews (`--dry-run`) changed nothing. No behavior was found that destroys data by itself. The assessment covered s7cmd's own code completely, but not the four libraries underneath it that move and delete the data, and not real AWS.
- **What "reliable" depends on.** The observed weaknesses concern how the tool behaves when something else goes wrong or when it is used in scripts:
  - A stalled server can make a command wait indefinitely, and `cp`/`mv` may then need to be killed (finding 1).
  - Exit code 3 means "finished with a warning", and one such warning is a downloaded file that failed verification (finding 4).
  - Environment variables with common names can change what a command does (finding 5).
  - A secret typed into a batch script with a misspelled option name is written to the log (finding 3).
  - Running the test suite on a machine with AWS credentials contacts AWS (finding 2).
- **Practical use.** Preview destructive work with `--dry-run`, set a timeout for unattended runs, treat every non-zero exit code including 3 as needing attention, run scripts with a clean environment, and try the tool on non-critical data first.

#### Final summary and rating

| Area | Basis | Result |
|---|---|---|
| Static checks | fmt, clippy (all targets, with and without e2e cfg), cargo-deny, doc | All pass |
| Offline tests | 1,462 run locally with credentials hidden | All pass |
| Coverage of s7cmd's own program lines | `lcov.info` | 97.50% (125 of 4,997 not executed) |
| Data-safety guards | The scenarios in the table above, on a mock server | Behaved as documented; no unrequested write or delete |
| Robustness | Stalled server, Ctrl-C | No default timeout; `cp`/`mv` not interruptible when stalled |
| Test-suite hygiene | Reading of all test files | 7 tests can reach AWS; many tests assert exit code only |
| Secrets | `-vvv` output, `batch-run` logs | Not printed in normal use; printed for misspelled options |
| Not assessed | Four libraries, live AWS, Linux, Windows | No statement |

**Rating: 8 out of 10.** The rating is the assessor's judgment of the assessed scope only: s7cmd's own code, tests and observed behavior. Points were deducted for findings 1 to 5. Nothing found justified a lower score, and the unreviewed libraries and the unrun live-AWS suite are the reason the score says nothing about the complete system.

This assessment judged the program by its code and by its observed behavior, neither of which depends on who or what wrote the code.

</details>

### AI assessment of safety and correctness (by Codex)

<details>
<summary>Click to expand the full assessment</summary>

#### What was reviewed

I reviewed s7cmd 1.12.0 at commit `746f7b9b` on 2026-12-22. The review included all 56 commands, the build configuration, the CI workflows and all 186 tracked Rust files (`build.rs`, 86 under `src/` and 99 under `tests/`). It included how s7cmd calls the transfer, listing and deletion libraries and the AWS SDK. Those external codebases and the storage services themselves were outside the review.

#### What the tests establish

On Apple silicon running macOS, the completed run of `cargo test --all-features --locked --offline --quiet` reported **1,462 passed, 0 failed and 0 ignored**. That includes 633 executions in the binary's unit-test suite and 829 in integration-test targets. Some tests run twice because [the routing tests](tests/cli_routing.rs) also compile `src/cli.rs`. An initial sandboxed run stopped with 54 certificate-store failures and one file-permission assertion failure. The full run passed outside that sandbox.

The 29 end-to-end (E2E) test files contain 264 test cases behind `cfg(e2e_test)`. They include checks of downloaded bytes, the source and destination after moves, and stored data after dry runs. This review compiled and checked those tests with Clippy but did not run the live AWS suite.

**The default tests can use the machine's AWS settings.** Seven tests in the [versioning](tests/cli_put_bucket_versioning.rs), [acceleration](tests/cli_put_bucket_accelerate_configuration.rs), [request payment](tests/cli_put_bucket_request_payment.rs) and [restore](tests/cli_restore_object.rs) suites invoke commands against `s3://example` or `s3://example/key` without forcing a mock endpoint or a dry run. They only check that the exit code differs from 2. Their passing results do not establish whether a request reached S3 or changed anything.

#### Combined unit and E2E coverage from `lcov.info`

| Measure | Executed / recorded | Coverage |
| --- | ---: | ---: |
| Lines, summed file summaries (`LH/LF`) | 13,389 / 13,629 | 98.24% |
| Functions, summed file summaries (`FNH/FNF`) | 1,487 / 1,520 | 97.83% |
| Individual line entries (`DA`) | 12,715 / 12,872 | 98.78% |
| Individual line entries outside test-only modules | 4,872 / 4,997 | 97.50% |

The report covers 84 files under `src/`. The two remaining files only declare modules. The file summaries and individual line entries give different totals, so the table shows both counts separately. The last row excludes inline test modules and the test-only signal helper in `main.rs`. Among the 125 remaining lines with no recorded hit are error paths for inspecting a move's source, handling a failed batch reader and setting annotation file permissions.

The supplied report does not identify the source commit or separate the unit and E2E runs. It contains no branch measurements or test pass counts. Coverage shows which code ran. It cannot tell how often a real transfer will succeed or whether every result was checked.

#### What happens when something goes wrong

- **Choosing a destination.** An explicit endpoint takes precedence over [profile settings](src/profile_settings.rs). If adding profile options causes a parsing error, s7cmd falls back to the original arguments. When using a custom storage service, confirm the endpoint before making changes.
- **Copies and moves.** [`cp --skip-existing`](src/util_bin/cli/cp.rs) stops if S3 denies the destination check. [`mv`](src/util_bin/cli/mv.rs) copies first, then deletes the source. It rejects a move to the same bucket and key on the same endpoint unless a specific non-`null` source version is selected. A failed copy, cancellation detected before deletion or a verification warning stops the delete. `--no-fail-on-verify-error` overrides the warning safeguard. If deletion fails, s7cmd does not undo the copy.
- **Bulk deletion.** In a [local sync test](tests/cli_sync_local.rs), `sync --delete` encountered an unreadable source directory, returned 1 and left every destination file in place. In a [mock S3 test](tests/cli_clean.rs) with two listed objects, `clean --max-delete 1` sent a deletion request and returned warning code 3. A warning can follow an actual change.
- **Bucket settings.** [`create-bucket --tagging`](src/util_bin/cli/create_bucket.rs) creates the bucket and applies tags in separate requests. If tagging fails after creation, the command returns 3 and leaves the bucket in place. [`put-bucket-policy --dry-run`](src/util_bin/cli/put_bucket_policy.rs) reads the policy text without parsing its JSON or submitting it to S3. A successful preview leaves the policy's validity and effect on access untested.
- **Downloaded annotations.** [`get-object-annotation`](src/util_bin/cli/get_object_annotation.rs) writes to a temporary file and checks it before replacing the destination. A checksum mismatch stops replacement. If no usable checksum or ETag is available, the command can save the file, log a warning and return 0. A successful exit alone cannot establish that the contents were verified.

#### Two batch behaviors reproduced with local files

1. [`batch-run --check-format`](src/batch_run/mod.rs) accepted a two-line script containing a local `sync` followed by `put-bucket-versioning s3://example --dry-run`. Execution copied the file, then returned 2 because the second line lacked `--enabled` or `--suspended`. The copy remained. Some checks happen only when a command runs, and a later failure does not undo earlier work.
2. With `--auto-complete-shell bash` before a local `sync` command, [standalone s7cmd](src/main.rs) printed a completion script and copied nothing. The same arguments on a batch line **ran the sync and copied the file**. Both ordinary and streaming batches showed this behavior.

#### Conclusion: can s7cmd be relied on?

**Yes for routine listing and copying when you can check the result. For work that could erase the only copy of a file, I would not rely on s7cmd alone.** Keep a recoverable copy, preview changes where supported and check what actually changed before retrying a failed operation.

**Reliability rating — 7/10.** This is a judgment about unattended use. The tests demonstrate safeguards against unintended deletion and compare copied files with their originals. I deducted one point each for differences between batch and standalone execution, changes that can remain after a failure, and annotation downloads that can report success without verifying the contents. The score does not predict the chance of a transfer succeeding.

</details>

### AI assessment of safety and correctness (by Gemini)

<details>
<summary>Click to expand the full assessment</summary>

> Assessment date: 2026-12-22.
>
> Assessed revision: s7cmd 1.12.0, commit `d1b8aa0` (branch `docs/quality-verification-v1.12.0`). All Rust source files (`src/` and `build.rs`), test files (`tests/`), build/CI files, `Cargo.toml`, and `Cargo.lock` are identical to tag `v1.12.0` (`a140867`) and `main` (`57a2fe8`); commits after `v1.12.0` modify only `README.md`.
>
> Assessor: Gemini (Google), an AI coding agent with read access to the repository and local shell execution on macOS (arm64) with `rustc 1.100.1`, `cargo 1.100.1`, and `cargo-deny 0.20.2`.
>
> This assessment was written from scratch for version 1.12.0. It states only facts verified by reading the source and test code, inspecting build and CI configurations, analyzing the supplied `lcov.info`, and running local checks and loopback experiments. It is not a certification or warranty.

#### Scope and Method

- **Complete source audit (`src/` and `build.rs`):** All 86 Rust files under `src/` (22,502 physical lines: 10,795 production lines and 11,707 lines inside 41 embedded `#[cfg(test)]` modules across 40 files) and `build.rs` (4 lines) were read in full:
  - Top-level entry point, CLI definition, dispatch table, pipe helpers, and AWS profile settings (`src/main.rs`, `src/cli.rs`, `src/dispatch.rs`, `src/pipe_safe.rs`, `src/profile_settings.rs` — 5 files, 4,304 lines).
  - Original `batch-run` engine (`src/batch_run/` — 8 files, 6,283 lines).
  - Vendored CLI frontends (`src/util_bin/` 59 files / 8,562 lines, `src/sync_bin/` 6 files / 1,446 lines, `src/clean_bin/` 5 files / 1,265 lines, `src/ls_bin/` 3 files / 642 lines).
- **Complete test corpus audit (`tests/`):** All 99 Rust files under `tests/` (29,291 physical lines) and `tests/README.md` were audited in full (via two read-only subagents covering the 69 offline files and 29 live-AWS E2E files plus `tests/common/mod.rs`, with key findings and line references verified directly against the files).
- **Build, supply chain, and CI/CD review:** `Cargo.toml`, `Cargo.lock` (393 locked packages), `deny.toml`, `.cargo/config.toml`, `.cargo/min-publish-age.toml`, `Dockerfile`, and `.github/workflows/` (`ci.yml`, `cd.yml`, `cargo-deny.yml`, `rust-clippy.yml`) were read in full.
- **Local checks and loopback experiments:** Formatting, clippy, rustdoc, `cargo-deny`, and offline tests were run locally with AWS environment variables cleared and AWS config/credentials pointed to `/dev/null`. Behavioral experiments were executed using `./target/debug/s7cmd` against a local `127.0.0.1` mock HTTP server with fake credentials.
- **What was not done:** No request was sent to Amazon S3, and `tests/e2e_*.rs` were statically checked with clippy and audited in source rather than executed live. The four exact-pinned engine crates (`s3sync = "=1.66.0"`, `s3util-rs = "=1.13.0"`, `s3rm-rs = "=1.9.0"`, `s3ls-rs = "=1.5.0"`), the AWS SDK for Rust, and the remaining 388 dependency packages in `Cargo.lock` were not audited. Linux and Windows binaries were not executed locally.

#### Local Verification Checks

| Check | Result |
|---|---|
| `cargo fmt --all --check` | Passed (0 diffs) |
| `cargo clippy --all-features -- -D warnings` | Passed (0 warnings) |
| `cargo clippy --all-features --all-targets -- -D warnings` | Passed (0 warnings) |
| `RUSTFLAGS="--cfg e2e_test" cargo clippy --all-features --all-targets -- -D warnings` | Passed (0 warnings) |
| `cargo doc --no-deps` | Exited 0 with 2 warnings (unresolved intra-doc links in `src/batch_run/parser.rs:13` and `src/batch_run/redact.rs`) |
| `cargo deny -L error check` (`advisories.ignore = []`) | `advisories ok, bans ok, licenses ok, sources ok` |
| `cargo test --all-features --locked` (AWS env/config isolated, `RUST_MIN_STACK=16777216`) | 1,462 passed, 0 failed, 0 ignored (633 unit + 829 integration) |
| `cargo test --all-features --locked --bin s7cmd dispatch::tests::dispatch_create_bucket_dry_run_succeeds` (without `RUST_MIN_STACK`) | Aborted with SIGABRT (exit 101): thread stack overflow in debug build |

#### Architecture and Verified Safeguards

- **Subcommand structure:** `src/cli.rs` defines 56 subcommands: 21 read-only subcommands, 34 mutating subcommands, and `batch-run`. Fifty-five subcommands delegate storage and transfer operations to the four exact-pinned upstream crates; `src/batch_run/` and `src/profile_settings.rs` are original to `s7cmd`.
- **Memory safety, panics, and process exits in `src/`:**
  - Production code in `src/` contains **0** `unsafe` blocks (all **12** `unsafe` blocks in `src/` are `std::env::set_var` / `remove_var` calls inside `#[cfg(test)]` modules of the four `tracing*.rs` files).
  - Production code contains **0** `panic!` calls, **13** `.unwrap()` calls, **8** `.expect()` calls, and **2** `unreachable!` calls. Each relies on a hardcoded progress-bar template, an invariant checked immediately above, a mutex lock, an unclosed Tokio semaphore, or prior clap validation.
  - `[profile.release]` and `[profile.release-min-size]` use `panic = "unwind"` (`Cargo.toml:105-116`), enabling `batch-run` to catch panics per line with `AssertUnwindSafe(dispatch(*cmd)).catch_unwind().await` (`src/batch_run/executor.rs:130`) and record synthetic exit code `101`.
  - Production code does not spawn external shell processes. Direct process exits occur at three sites: two clap exits on startup parse errors (`src/main.rs:82,96`) and `batch-run`'s second-Ctrl-C force-exit (`std::process::exit(130)` at `src/batch_run/mod.rs:371`). Large async futures (`sync`, `cp`, `mv`, and all four object-annotation runners) are heap-pinned with `Box::pin` in `src/dispatch.rs`.
- **Pipe and output handling:** Report and shell-completion stdout writes go through `src/pipe_safe.rs`, converting `BrokenPipe` to exit `0` while propagating other I/O errors. Binary annotation output to stdout (`src/util_bin/cli/get_object_annotation.rs:534-539`) flushes stdout and propagates `BrokenPipe` as exit `1`. On Ctrl-C during `cp`, `main()` calls `runtime.shutdown_background()` (`src/main.rs:69-71`) so an uninterruptible blocking stdin read does not prevent exit.
- **Mutation and transfer safeguards verified in source and loopback experiments:**
  - **Dry-run paths:** All 34 mutating subcommands implement `--dry-run` and short-circuit before S3 mutation APIs; `init_tracing_for` (`src/main.rs:166-243`) floors verbosity at `Info` under `--dry-run`. Verified on loopback mock: `rm`, `cp` (upload/download), `mv`, `create-bucket --tagging`, `delete-bucket`, and `put-bucket-policy` with `--dry-run` exited `0` with 0 requests; `clean --dry-run` and `sync --dry-run --delete` exited `0` with 1 listing `GET` and 0 write/delete requests.
  - **`clean` confirmation:** `src/clean_bin/mod.rs` calls `DeletionPipeline::check_prerequisites()`. Verified on loopback mock: `clean` without `--force` on non-TTY stdin exited `2` with 0 requests, and `clean --dry-run --force` exited `2` with 0 requests.
  - **`mv` self-move guard and 4-gate copy-before-delete:** `src/util_bin/cli/mv.rs:78-288` rejects self-moves on identical or URL-normalized endpoints (0 requests, exit `1` confirmed) and, for unproven cases (such as `127.0.0.1` vs `localhost` or access point ARNs/aliases), runs `ensure_distinct_objects` via two `HEAD` requests before copying, refusing when ETag, size, last-modified time, and version ID match or when inspection fails (confirmed: 2 `HEAD` requests, exit `1`, 0 `PUT`/`DELETE`). `apply_mv_decision_tree` (`mv.rs:290-352`) enforces 4 gates before source deletion: cancellation, transfer error, verification warning (unless `--no-fail-on-verify-error`), and a final cancellation re-check.
  - **Local source validation in `cp`/`mv`:** `check_local_source_is_regular_file` (`src/util_bin/cli/mod.rs:764-820`) rejects directories, FIFOs, sockets, devices, and zero-size-metadata pseudo-files that yield bytes when read.
  - **Object annotation integrity and atomic replace:** `put-object-annotation` caps reads at 1 MiB + 1 byte, sends Content-MD5 and CRC64NVME, and verifies returned CRC64NVME (`src/util_bin/cli/put_object_annotation.rs`). `get-object-annotation` enforces the 1 MiB cap while streaming, checks content length, AES256 ETag, and any returned additional checksum (CRC64NVME/CRC32/CRC32C/SHA1/SHA256/SHA512/MD5/XXHASH64/3/128), writes to a `NamedTempFile` in the destination directory, re-reads and re-verifies the temp file on disk before atomically renaming it onto `<OUTFILE>` (`src/util_bin/cli/get_object_annotation.rs`).
  - **Custom-endpoint default checksum disabling:** `run_copy_phase_with` calls `config.disable_default_checksum_if_custom_endpoint().await` (`src/util_bin/cli/mod.rs:236`). Confirmed on loopback mock: `cp` upload to a custom endpoint sent no `x-amz-checksum-*` header.
  - **`batch-run` controls:** Lines are capped incrementally at 16 KiB (`MAX_LINE_LEN`, `src/batch_run/parser.rs:10`), tokenized without a shell (POSIX `shlex` off Windows; literal-backslash tokenizer on Windows), and validated against nested `batch-run`, conflicting stdin `-` inputs, and per-line tracing flags (`src/batch_run/validate.rs`). `--parallel` is bounded to `0..=1024` (`src/cli.rs:156-170`). Both parallel executors re-check `interrupt` and `fail_cancel` after acquiring each semaphore permit (`src/batch_run/executor.rs:470-477,640-650`).
  - **Credential hiding in `--help` and AWS SDK trace redaction:** `hide_credential_env_values` (`src/cli.rs:766-780`) marks env-backed `*access_key*`, `*session_token*`, and `*sse_c_key*` args `hide_env_values(true)`. Under `-vvv --aws-sdk-tracing`, verified empirically against the loopback mock that `aws-sigv4` 1.7.1 now prints `** redacted (length=...) **` for `x-amz-server-side-encryption-customer-key` and `x-amz-server-side-encryption-customer-key-md5`; neither the secret access key nor the SSE-C key appeared in stderr (only the non-secret access key ID appeared).

#### Test Corpus and Coverage Analysis

- **Test annotation counts:** The repository contains **1,704** distinct `#[test]` / `#[tokio::test]` annotations (**0** `#[ignore]`):
  - `src/`: **634** annotations across 40 files (633 executed on macOS; 1 Linux-only test at `src/util_bin/cli/mod.rs:1164`).
  - `tests/` offline: **806** `#[test]` annotations across 69 files (68 `cli_*.rs` files + `batch_run.rs`; plus `tests/common/mod.rs` with 0). Because `tests/cli_routing.rs:10` includes `#[path = "../src/cli.rs"]`, the **23** unit tests in `src/cli.rs` also compile and run inside the `cli_routing` integration binary, yielding **829** integration test executions (`633 + 829 = 1,462` passed locally).
  - `tests/e2e_*.rs`: **264** `#[tokio::test]` annotations across 29 files (28 gated with `#![cfg(e2e_test)]`; `tests/e2e_ctrl_c.rs` gated with `#![cfg(all(e2e_test, unix))]`). Two tests skip at runtime if `S7CMD_E2E_ACCOUNT_ID` (`e2e_bucket_ops.rs:87-93`) or `S7CMD_E2E_REPLICATION_ROLE_ARN` (`e2e_dry_run.rs:1454-1460`) is unset.
- **Supplied coverage data (`lcov.info`):** Only `lcov.info` (581,540 bytes, dated 2026-12-22) is present in the repository; `lcov.report` is not present, so LLVM region coverage is unavailable. The assessor did not regenerate `lcov.info` and cannot independently verify which test runs produced it; all recorded line numbers fall within current `src/` file lengths (0 out-of-bounds records). It covers 84 of 86 `src/` files (`src/sync_bin/mod.rs` and `src/util_bin/mod.rs` contain only `pub mod` declarations) and excludes `build.rs` and all external crates.

| Coverage Measure (`lcov.info`, 84 files under `src/`) | Executed | Total | Missed | Rate |
|---|---:|---:|---:|---:|
| LCOV summary lines (`LH` / `LF`) | 13,389 | 13,629 | 240 | 98.24% |
| LCOV summary functions (`FNH` / `FNF`) | 1,487 | 1,520 | 33 | 97.83% |
| LCOV branches (`BRH` / `BRF`) / LLVM regions | Not recorded | Not recorded | Unknown | Unknown |
| Per-line `DA:` records — all `src/` | 12,715 | 12,872 | 157 | 98.78% |
| Per-line `DA:` records — production code (outside `#[cfg(test)]`) | 4,872 | 4,997 | 125 | 97.50% |
| Per-line `DA:` records — embedded `#[cfg(test)]` modules | 7,843 | 7,875 | 32 | 99.59% |

- **Coverage composition and unexecuted production lines:** **61.18%** of all `DA:` records (7,875 / 12,872) belong to embedded `#[cfg(test)]` code rather than production code. The file-summary `LF` total (13,629) exceeds the per-line `DA:` count (12,872) by 757 across 75 files; both figures are reported as found. The **125** unexecuted production `DA:` lines span 43 files:
  - `src/batch_run/mod.rs` (19 lines): duplicate-SIGINT window return (`:365`), SIGINT listener error (`:391-392`), `ThreadReader` `EINTR`/error/early-stop paths (`:439-440,445,468`), open-thread failure (`:506-507`), streaming reader errors past `--max-errors` / reader panic / post-close read errors (`:624,626,628,635-636,755-756,759,788`), and single-core fallback (`:941`).
  - `src/clean_bin/mod.rs` (13 lines): interactive `"Deletion cancelled."` path (`:76-78`), indicator panic (`:100-101`), pipeline panic/abnormal-termination and empty-error-list paths (`:119-128`), and `is_cancelled_error` loop branch (`:136-137`).
  - `src/util_bin/cli/get_object_annotation.rs` (12 lines): `set_permissions` failure fallback keeping mode `0600` (`:270-275`), temp-file metadata failure fallback (`:347-349,351`), and post-clap missing-argument guards (`:421,426`).
  - `src/batch_run/executor.rs` (8 lines): pre-acquire `fail_cancel` breaks (`:461,616`) and `JoinSet` task-panic fallbacks (`:511-513,692-694`).
  - `src/util_bin/cli/mod.rs` (7 lines): Linux zero-size-with-content pseudo-file rejection (`:795,797-801`, macOS coverage run) and `unreachable!` (`:834`).
  - `src/main.rs` (6 lines), `src/util_bin/cli/mv.rs` (6 lines: non-403 `head_object` hint `:222` and source-HEAD failure `:246,248-251`), `src/dispatch.rs` (5 lines), `src/util_bin/cli/cp.rs` (5 lines, including `ExitStatus::Warning` at `:43`), `src/batch_run/validate.rs` (4 lines), and 40 lines across 33 other files (including `src/profile_settings.rs:80`, Windows tokenizer branch `src/batch_run/parser.rs:48`, signal-listener errors, and defensive post-clap error closures).
- **Observed limits in the test suite:**
  - In offline tests: 51 of 77 tests in `tests/cli_help.rs` assert only that `--help` exits `0`. Only 9 of 69 files (57 tests) inspect HTTP requests against a loopback mock; `tests/cli_dry_run.rs` (53 tests) runs without any mock server. `tests/cli_mv_self_move.rs:123` discards the exit code of `mv_proceeds_to_the_transfer_when_the_objects_differ`.
  - In live-AWS E2E tests: `tests/e2e_ctrl_c.rs:196-238` (`cancel_clean_sigint_does_not_hang`) discards the exit code (`let _code = ...`) with zero assertions; all 7 tests in `tests/e2e_tracing.rs` discard the process exit code; ~31 state-changing tests across `e2e_bucket_*.rs`, `e2e_object_metadata.rs`, `e2e_stdio.rs`, `e2e_exit_codes.rs`, and `e2e_batch_run.rs:879-1064` assert only exit `0` with no SDK read-back.
  - Features with 0 live-AWS E2E tests: SSE-KMS/SSE-C object transfers, additional checksum flags and v1.12.0 default CRC64NVME verification on `cp`/`mv`/`sync`/`head-object`, `sync --delete`, `sync --dry-run`, `sync --report-sync-status`, `clean --dry-run`, versioned `clean`, `mv` self-move / versioned / local↔S3, `rm --source-version-id`, completed multipart S3-to-S3 copy/move, `profile_settings` (`endpoint_url`, `s3.addressing_style = path`), Express One Zone access point ARNs, real Glacier restores, successful `put-bucket-replication`, and non-empty `put-bucket-logging` / `put-bucket-notification-configuration`.
  - Largest live-AWS object transferred to completion and byte-compared is 16 MiB (`tests/e2e_stdio.rs:145`); largest completed output-verified `ls` listing is 2 objects (`tests/e2e_object_ops.rs:87-113`), and largest batch/listing in E2E is 300 objects (`e2e_ctrl_c.rs:394`, interrupted). Live-AWS tests have no RAII/`Drop` cleanup (failed tests can leave buckets behind, and `tests/e2e_dry_run.rs` creates 16 `./playground/tmp_*` directories without removing them).

#### Confirmed Technical Findings and Operational Limitations

1. **No default read/operation timeout, and `cp`/`mv` ignore Ctrl-C when a server stalls:** Default AWS SDK clients set no read or operation timeout. Against a loopback mock that accepted TCP connections and never replied, `head-bucket` with `--operation-timeout-milliseconds 1000 --aws-max-attempts 1` exited `1` in 1.09 s; without timeouts, `cp` logged `"ctrl-c received, shutting down."` on the first SIGINT and remained running after a second SIGINT until terminated with SIGTERM (`src/util_bin/cli/ctrl_c_handler.rs` cancels the token once and does not force-exit). Under the same stall, `batch-run` stayed running after the first SIGINT and force-exited `130` after the second (`src/batch_run/mod.rs:360-372`).
2. **Seven offline tests can send real signed mutating requests to live AWS:** `tests/cli_put_bucket_accelerate_configuration.rs:78,92`, `tests/cli_put_bucket_request_payment.rs:74,85`, `tests/cli_put_bucket_versioning.rs:73,88`, and `tests/cli_restore_object.rs:87` invoke mutating commands against `s3://example` or `s3://example/key` without `--dry-run`, `--target-endpoint-url`, or AWS environment scrubbing, asserting only `code != Some(2)`. On a machine with ambient AWS credentials, a plain `cargo test` sends signed requests for these 7 tests — contradicting `tests/README.md:13` and the tests' own file headers. This affects running `cargo test`, not end users of the binary.
3. **`batch-run` ignores top-level `--auto-complete-shell` and executes the following subcommand:** Standalone `s7cmd --auto-complete-shell bash sync ...` prints the completion script and exits `0` without running `sync` (`src/main.rs:105-107`). In `batch-run` (`src/batch_run/mod.rs:178-192,912-917`), `cli.auto_complete_shell` is never checked, so the same line inside a batch script executes `sync`. Verified empirically: standalone copied nothing (`rc=0`); `batch-run` ran `sync`, copied the file, and exited `0`.
4. **`batch-run` secret redaction misses misspelled, uppercase, and `= `-separated flags:** `src/batch_run/redact.rs` masks exact lowercase flag names containing `"access-key"`, `"session-token"`, or `"sse-c-key"`. Verified empirically: valid `--target-secret-access-key` was masked, whereas `--target-secret-acces-key` (typo), `--TARGET-SECRET-ACCESS-KEY` (uppercase), and `--target-secret-access-key= SECRET` all printed the secret unmasked in the `line invalid` error log.
5. **Non-fatal verification warnings, unremoved corrupt downloads, and non-atomic multi-step operations:**
   - On a corrupted download (altered bytes vs ETag), `cp` leaves the corrupted file on disk and returns `ExitStatus::Warning` (exit `3`, `src/util_bin/cli/cp.rs:42-44`; verified empirically). `mv` returns exit `1`, preserves the source object, and also leaves the corrupted file on disk (verified).
   - On an upload ETag mismatch, `cp` exits `1` (uploaded object stays on server), `mv` exits `1` and keeps the local source even with `--no-fail-on-verify-error` (verified), while `mv --disable-etag-verify` exits `0` and deletes the local source (verified). For verification warnings (Gate 3, `src/util_bin/cli/mv.rs:306`), `--no-fail-on-verify-error` overrides the block and deletes the source. On versioned buckets `mv` permanently deletes the specific copied version ID (not a delete marker); on unversioned buckets deletion is not conditioned on the copied ETag, and `ensure_distinct_objects` runs as a separate preflight request (TOCTOU window under concurrent modification).
   - `get-object-annotation` warns when no AES256 ETag or additional checksum applies, writes the file anyway, and exits `0` (`src/util_bin/cli/get_object_annotation.rs:513-520,556-570`). On Unix, replacement strips setuid/setgid/sticky bits and preserves mode/group, but does not copy extended POSIX ACLs or remove inherited directory default ACLs, and uses `flush()` without `sync_all()` or parent-directory `fsync`.
   - `create-bucket --tagging` performs a preflight `HeadBucket` followed by `CreateBucket` and `PutBucketTagging` (`src/util_bin/cli/create_bucket.rs:62-129`); a concurrent creator can race the preflight, and a tagging failure leaves the bucket created untagged with exit `3`.
   - Missing-bucket exit codes differ by subcommand (verified empirically): exit `4` on `head-bucket`, `get-bucket-policy` (and other `head-*`/`get-*`/`restore`/annotation subcommands), vs exit `1` on `rm`, `delete-bucket-policy`, `ls`, `clean` (and `cp`/`sync`/`rename`/`put-bucket-*`).
6. **Many options still read unprefixed environment variables, and a hidden `[SHELL]` positional is accepted:** `src/cli.rs:697-725` strips 27 generic env var names (verified `DRY_RUN=true` was ignored), but remaining upstream options still read unprefixed env vars (verified `STORAGE_CLASS=GLACIER` caused `cp` to send `x-amz-storage-class: GLACIER`). Separately, clearing `.long(None)` on inherited `auto_complete_shell` args (`src/cli.rs:478-482`) turns it into a hidden optional positional `[SHELL]`: verified `s7cmd rm --dry-run s3://bk/k zsh` exited `0` silently, while any non-shell trailing token exited `2` referencing `[SHELL]`.
7. **`--dry-run` and `batch-run --check-format` omit some runtime checks, while `sync` checks local paths before execution:**
   - `mv --dry-run` skips `ensure_distinct_objects` (`src/util_bin/cli/mod.rs:272-341`; verified `127.0.0.1` vs `localhost` self-move exited `0` with 0 requests under `--dry-run`, while real `mv` issued 2 `HEAD` requests and refused with exit `1`).
   - `put-bucket-policy --dry-run` (`src/util_bin/cli/put_bucket_policy.rs:32-45`) does not parse JSON locally (verified invalid JSON exited `0`).
   - `batch-run --check-format` (`src/batch_run/validate.rs`) does not run `check_state_flag`, `RenameArgs::validate()`, or bucket URI validation (verified `put-bucket-versioning s3://example --dry-run` and `delete-bucket not-an-s3-url` passed `--check-format` with exit `0`, then `put-bucket-versioning` failed exit `2` at runtime). Conversely, `sync` runs `s3sync::Config::try_from` during Phase 2 validation (`validate.rs:123`), so a `sync` line targeting a local source directory that does not yet exist is marked `Invalid` (exit `2`) before line 1 runs, preventing an earlier line in the batch from creating that directory (verified).
8. **`batch-run` runtime nuances (idle interrupt exit `0`, exit-code ranking, memory/task retention, and synchronous profile loading):**
   - Interrupting an idle `--streaming` batch before any line is read (or while waiting on a FIFO open) exits `0` (`src/batch_run/mod.rs:562-564,703-709`; verified empirically).
   - `severity_rank` (`src/batch_run/executor.rs:305-314`) ranks `1 > 2 > 3 > 4 > other non-zero (including 101 panic and 130 SIGINT) > 0`, so a batch with both a panicked line (`101`) and a warning/not-found line (`3`/`4`) exits `3` or `4`, not `101`.
   - Read-all mode buffers the entire script in memory; `--streaming` uses an unbounded channel (`mpsc::unbounded_channel`, `mod.rs:537`) and calls `profile_settings::try_get_matches` (which runs `futures::executor::block_on(aws_config::profile::load(...))` synchronously on every line inside the async reader). Parallel `batch-run` runs on a single-threaded `LocalSet` (`executor.rs:448,603`). Each `cp`, `mv`, `sync`, `clean`, and object-`ls` line spawns a `ctrl_c_handler` task whose `cancellation_token` is never cancelled on normal completion, retaining those tasks until `batch-run` exits. The nine JSON `put-bucket-*` runners read files/stdin with unbounded `read_to_string`.
9. **Silent fallback in `profile_settings` and ANSI escape codes on non-TTY stderr:**
   - In `src/profile_settings.rs:68-70`, if re-parsing fails after injecting profile options (e.g. an invalid `endpoint_url`), `try_get_matches` falls back to the unmodified `matches`, dropping all injected profile options together (the pinned v1.12.0 libraries also read `s3.addressing_style` directly).
   - `src/util_bin/tracing_init.rs:46` sets `.with_ansi(!config.disable_color_tracing)` without checking `stderr().is_terminal()` (unlike `sync_bin`, `clean_bin`, and `ls_bin`). Verified empirically: `rm --dry-run` emitted `\x1b[` ANSI sequences to piped stderr even with `NO_COLOR=1`; `--disable-color-tracing` suppresses them.
10. **Unit-test stack overflow, CI/packaging gaps, and minor hygiene items:**
    - Running `cargo test` without `RUST_MIN_STACK=16777216` aborts `dispatch::tests::dispatch_create_bucket_dry_run_succeeds` with SIGABRT (stack overflow) in debug builds (verified; CI sets `RUST_MIN_STACK: 16777216`).
    - CI (`ci.yml`) runs `cargo clippy -- -D warnings` without `--all-targets` or `--cfg e2e_test`, runs `cargo build`/`cargo test` without `--locked`, and does not run live E2E tests. `.cargo/min-publish-age.toml` (`global-min-publish-age = "3 days"`) is not included in `.cargo/config.toml` or referenced by workflows. `Dockerfile` builds with `cargo build --release` (without `--locked`) on floating base tags (`rust:1-trixie`, `debian:trixie-slim`) and runs as non-root user `s7cmd`. Release builds in `cd.yml` use `--locked`, SHA-256 files, and GitHub build-provenance attestations; most workflow actions pin major version tags rather than commit SHAs.
    - Stale comments remain in `src/cli.rs:587,681` (referencing older library versions), and broken test-file references remain in `tests/e2e_exit_codes.rs:282` (`tests/e2e_integrity_check.rs`, which does not exist) and `tests/e2e_process_level.rs:609`.

#### What This Assessment Does Not Establish

- Behavior against live Amazon S3 (multipart transfers, throttling, retries, default CRC64NVME verification against AWS, Express One Zone, live annotations, versioned bulk deletes, or real S3-compatible services).
- Correctness or security of the four pinned engine crates (`s3sync`, `s3util-rs`, `s3rm-rs`, `s3ls-rs`), the AWS SDK for Rust, or the remaining 388 dependency packages in `Cargo.lock`.
- Behavior on Linux or Windows, at large scale (millions of objects or multi-terabyte transfers), or under adversarial storage endpoints.
- That the supplied `lcov.info` was generated from this exact revision or how its unit, CLI, and E2E portions break down.
- The absence of undiscovered defects in the reviewed code.

#### Conclusion: can s7cmd be relied on?

- **Plain-language answer (for non-engineers):** After reading every line of `s7cmd`'s own source code and running 1,462 automated tests plus local mock-server experiments, **`s7cmd` can be relied on for everyday S3 listing, copying, syncing, and bucket administration when you use normal operational safeguards — but it should not be trusted blindly for unattended or irreversible work.** No bug was found in `s7cmd`'s own code that silently deletes or overwrites data during normal use, and its core safety checks (`--dry-run`, `clean`'s confirmation prompt, and `mv`'s self-move and copy-before-delete guards) behaved as documented. However, because `s7cmd` is a thin wrapper around four separate transfer/listing/deletion libraries that were not audited here (and live Amazon S3 was not tested here), and because several edge cases appear when networks stall or scripts fail, you should never make `s7cmd` your sole safeguard against data loss.
- **What users and operators need to watch out for:**
  - **Stalled connections can hang indefinitely:** Without an explicit timeout option, commands wait without a default limit, and a stalled `cp` or `mv` does not exit on Ctrl-C (even twice) and must be killed (Finding 1).
  - **Warnings and exit codes require attention:** Exit code `3` can mean a downloaded `cp` file failed integrity verification and was still left on disk, or a `create-bucket --tagging` created the bucket without tags; `get-object-annotation` exits `0` with a warning when no verifiable checksum is present (Finding 5).
  - **Previews and `batch-run` have subtle traps:** `--dry-run` and `batch-run --check-format` miss some runtime errors (Finding 7); a batch line starting with `--auto-complete-shell` executes its subcommand instead of printing completions (Finding 3); and earlier changes in a multi-step `mv` or `batch-run` are not rolled back if a later step fails.
  - **Environment and logging edge cases:** Unprefixed environment variables (such as `STORAGE_CLASS`) can alter command behavior (Finding 6), and misspelled or uppercase credential flags in a `batch-run` script are written unmasked to error logs (Finding 4).
  - **Running `cargo test` yourself:** If you have live AWS credentials configured, 7 offline tests will send real signed mutating requests to `s3://example` unless AWS credentials are cleared (Finding 2).
- **Practical precautions before relying on `s7cmd` with important data:**
  1. Keep **S3 bucket versioning** and independent backups enabled for data that cannot be recreated.
  2. Preview destructive commands with `--dry-run` (and `batch-run --check-format`), remembering that a clean preview does not guarantee runtime success.
  3. Set explicit timeouts (e.g. `--operation-timeout-milliseconds`) for unattended scripts and jobs.
  4. Treat any non-zero exit code — including exit `3` — as requiring inspection, and check `batch-run`'s summary counts (`succeeded`, `failed`, `warnings`, `skipped`) rather than exit code `0` alone.
  5. Run automated jobs in a clean environment, keep credentials in AWS profiles/environment variables rather than inline in batch scripts, and scrub AWS credentials before running `cargo test`.

#### Final Summary and Rating

| Area | Basis | Observed Result |
|---|---|---|
| Static checks & supply chain | `fmt`, `clippy` (all targets, with/without `e2e_test`), `cargo-deny`, `cargo doc` | `fmt`, `clippy`, `cargo-deny` clean; `cargo doc` exits 0 with 2 link warnings |
| Memory safety & panic isolation | Full audit of all 86 files in `src/` | 0 `unsafe` and 0 `panic!` in production code; `batch-run` isolates panics via `catch_unwind` |
| Offline automated tests | Local run on macOS (`RUST_MIN_STACK=16777216`, AWS env isolated) | 1,462 passed, 0 failed, 0 ignored (1 unit test stack-overflows without `RUST_MIN_STACK`) |
| Code coverage (`src/` only) | Supplied `lcov.info` (`lcov.report` absent) | 98.24% `LH/LF` (13,389/13,629); 97.50% production-only `DA:` (4,872/4,997); no branch/region data |
| Data-safety guards | Source audit + loopback mock experiments | `--dry-run`, `clean` confirmation, `mv` self-move & copy-before-delete behaved as documented; no silent data destruction observed |
| Reliability under faults | Stalled mock server + SIGINT experiments | No default timeout; stalled `cp`/`mv` ignore Ctrl-C; corrupt `cp` download kept on disk with exit `3` |
| CLI & `batch-run` consistency | Source audit + loopback experiments | `batch-run` executes `--auto-complete-shell` lines; hidden `[SHELL]` arg; unprefixed env vars; `--check-format`/`--dry-run` gaps |
| Secrets & test hygiene | Source audit + loopback experiments | SDK SSE-C trace redacted in v1.12.0; `batch-run` redaction misses typos/uppercase/`= `; 7 offline tests can contact live AWS |
| Outside assessed scope | Not audited or executed | 4 core engine crates (`s3sync`, `s3util-rs`, `s3rm-rs`, `s3ls-rs`), AWS SDK, live AWS, Linux/Windows |

**Rating: 7 out of 10.** This rating applies strictly to the assessed scope — `s7cmd`'s own wrapper codebase, test suite, and observed local behavior — and does not rate the unreviewed transfer/listing/deletion engine crates or live-AWS execution. Points were deducted for (1) lack of default timeouts and uninterruptible `cp`/`mv` under a stalled server, (2) CLI and `batch-run` edge cases (`batch-run` executing `--auto-complete-shell` lines, `--dry-run`/`--check-format` blind spots, unprefixed env vars, and hidden `[SHELL]`), and (3) verification/exit-code sharp edges (corrupt `cp` download left on disk with exit `3`, unverifiable annotations exiting `0`), `batch-run` redaction gaps on malformed flags, and the 7 offline tests that can send real requests to AWS.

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
