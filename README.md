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
- Optionally, s7cmd can also calculate and compare additional checksums
  (SHA256/SHA1/CRC32/CRC32C/CRC64NVME/MD5/SHA512/XXHASH128/XXHASH3/XXHASH64)
  for each object.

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

Note that when a verification fails in `sync`, it is treated as a
warning rather than an error: the transfer continues, a warning message
is shown, and the summary counts the object under `warning`. You can
detect this from the process exit code, which is `3` (exit with
warning) instead of `0`. `cp` and `mv` report a mismatch as a warning
(exit code `3`) or as an error (exit code `1`), depending on the
transfer direction.

The reason is that a mismatch does not always mean corruption. The
ETag and composite checksums of a multipart object depend on the
chunk size used for the multipart upload, so the values can differ
between source and target even when the data was transferred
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

At this time, CRC64NVME is not enabled by default, given the current
status of additional checksum support in S3-compatible storage. The
exception is Amazon S3 Express One Zone, which does not support the
ETag as verification: there, s7cmd verifies with an additional
checksum (CRC64NVME) by default.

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

Measurements below are taken at commit `f307431` on `main` (version 1.11.0 — tag `v1.11.0` plus four commits that change no file under `src/` or `tests/`; measured 2026-12-13). The coverage figures are computed from `lcov.info` (the LCOV artifact of `cargo llvm-cov`, dated 2026-12-13), which the maintainer supplied as the result of a combined run on the maintainer's machine with `RUSTFLAGS="--cfg e2e_test"` — so the unit tests, the process-level CLI and batch-run tests, and the live-AWS e2e suite are all included in it. This `lcov.info` carries line and function records only; it has no region or branch data.

| Metric                         | Value                                                         |
|--------------------------------|---------------------------------------------------------------|
| Production code                | ~20,800 lines of Rust across 85 source files in `src/` (including the in-file unit-test modules) |
| Unit tests (in `src/`)         | 595 `#[test]` / `#[tokio::test]` annotations                  |
| CLI integration tests          | 793 annotations across 68 files (67 `tests/cli_*.rs` files plus `tests/batch_run.rs`); they spawn the real binary and need no AWS account — S3 interactions, where exercised, hit a loopback mock server with fake credentials, except seven tests that run a command with no endpoint or credentials given (finding 2 of the assessment below); run in CI |
| E2E integration tests          | 264 annotations across 29 `tests/e2e_*.rs` files (gated behind `--cfg e2e_test`; run only by the maintainer against live AWS) |
| Code coverage (llvm-cov, combined unit + CLI + e2e run) | 98.12% lines (236 / 12,583 missed), 97.72% functions (32 / 1,402 missed); region coverage is not recorded in this `lcov.info` |
| Static analysis (clippy)       | 0 warnings (`cargo clippy --all-features -- -D warnings`)     |
| Formatting                     | 0 diffs (`cargo fmt --all --check`)                           |
| Supply chain (cargo-deny)      | Clean (`cargo deny -L error check`); runs on every push and PR in `ci.yml` and daily at 01:34 UTC in `cargo-deny.yml`; `advisories.ignore = []` |
| Code adapted from the underlying projects | CLI frontends vendored from the upstream binaries — `src/sync_bin/` ([s3sync](https://github.com/nidor1998/s3sync)), `src/util_bin/` ([s3util-rs](https://github.com/nidor1998/s3util-rs)), `src/clean_bin/` ([s3rm-rs](https://github.com/nidor1998/s3rm-rs)), `src/ls_bin/` ([s3ls-rs](https://github.com/nidor1998/s3ls-rs)) — plus adapted dispatch arms in `src/dispatch.rs`; the engines themselves are consumed as exact-pinned library dependencies (s3sync 1.65.0, s3util-rs 1.12.2, s3rm-rs 1.8.0, s3ls-rs 1.4.3). `src/batch_run/` is s7cmd-original |

What these numbers do and do not show:
- They show what the combined test run exercises — including the live-AWS e2e suite — not how the binary behaves under production load over time. CI asserts only the non-e2e build (unit, CLI, and batch-run tests) on every push and PR, across seven build targets; it neither runs the e2e suite nor produces or gates on coverage.
- Coverage measures s7cmd's own `src/` — the wrapper layer: the clap argument surfaces, subcommand dispatch, the vendored CLI frontends, and batch-run. The transfer, listing, and bulk-delete engines are separate crates measured in their own repositories (each underlying library maintains 96%+ coverage, as noted above); their figures are not part of the numbers in this table.
- Coverage is a structural metric. A covered line can still be incorrect; an uncovered line can still be correct. Use it to size the test surface, not to certify behaviour.
- The e2e suite covers live-AWS paths (object, bucket-configuration, and stdio round-trips, object annotations, batch-run, dry-run, ctrl-c cancellation, exit codes) but runs only on the maintainer's machine, and reproducing the coverage figures above requires AWS credentials.

The codebase is built through spec-driven development with human review at every step. Test counts and coverage will change as dependencies are updated and refinements land.

### AI assessment of safety and correctness (by Claude, Anthropic)

<details>
<summary>Click to expand the full assessment</summary>

> Assessment date: 2026-12-13.
>
> Assessed revision: commit `f307431` on `main`, Cargo version 1.11.0. This is tag `v1.11.0` plus four commits that change only `.cargo/config.toml`, `.cargo/min-publish-age.toml`, `.github/dependabot.yml` and `Cargo.lock`.
>
> Assessor: Claude Fable 5.2 (model ID `claude-fable-5-2`), an AI model made by Anthropic, working as a coding agent with read access to the repository and a local shell.
>
> This section was written from scratch for this revision. It states what was read, what was run, and what was observed. It is not a certification, and it does not replace your own testing against your own data.

#### Scope and method

- **Source code read.** All 85 Rust files under `src/` (20,770 lines) were read in full by the assessor.
- **Test code read.** All 98 Rust files under `tests/` (28,823 lines) were read in full by two reader sub-agents of the same model, which reported findings with file and line references. The assessor then checked a sample of those references against the files; the claims in finding 2 were additionally reproduced by experiment.
- **Upstream comparison.** s7cmd is a command-line front end for four libraries by the same author, pinned to exact versions in `Cargo.toml`: s3sync `=1.65.0` (`sync`), s3util-rs `=1.12.2` (52 subcommands), s3rm-rs `=1.8.0` (`clean`) and s3ls-rs `=1.4.3` (`ls`). 71 of the 85 source files are adapted copies of those libraries' own command-line code. Each was compared, token by token and ignoring comments and test modules, with the published source of the pinned version.
- **Experiments.** A debug build of this revision was run against a mock S3 server written for this assessment, listening on the loopback interface only, with made-up credentials and with the AWS configuration files pointed at paths that do not exist. The mock recorded every request it received.
- **Not done.** No command was run against Amazon S3. The live-AWS test suite (`tests/e2e_*.rs`) was read but not run. The internals of the four libraries and of the AWS SDK were not reviewed, except where a specific behavior of s7cmd had to be traced into them. Windows and Linux builds were not run; everything was executed on macOS (arm64) with rustc 1.100.1.

#### Checks re-run for this assessment

| Check | Result |
|---|---|
| `cargo fmt --all --check` | No differences |
| `cargo clippy --all-features -- -D warnings` | No warnings |
| `cargo clippy --all-features --all-targets -- -D warnings` | No warnings |
| The same clippy command with `RUSTFLAGS="--cfg e2e_test"` (compiles and lints the live-AWS tests without running them) | No warnings |
| `cargo test --all-features --locked`, with AWS credentials hidden from the process | 1,398 passed, 0 failed, 0 ignored |
| `cargo deny check` (cargo-deny 0.20.2: advisories, bans, licenses, sources) | `advisories ok, bans ok, licenses ok, sources ok`; `deny.toml` ignores no advisory |

#### Tests and coverage

- **Tests that ran.** 594 unit tests inside `src/` and 804 process-level tests in 68 files (`tests/cli_*.rs`, `tests/batch_run.rs`) that start the real binary. All 1,398 passed.
- **Tests that did not run.** The 29 `tests/e2e_*.rs` files contain 264 tests that create and delete real S3 buckets. Every one of these files is compiled only when the `e2e_test` flag is set, and no workflow under `.github/workflows/` sets it, so these tests are run by the maintainer by hand and not by CI. CI (`ci.yml`) runs `cargo build` and `cargo test` on seven targets (Linux glibc and musl on x86_64 and aarch64, Windows on x86_64 and aarch64, macOS on aarch64), plus rustfmt, clippy and cargo-deny.
- **Coverage figures.** They come from the `lcov.info` file supplied with this revision, which the maintainer states combines unit and live-AWS test runs. The assessor did not regenerate it and cannot confirm which runs produced it; every line number in it lies inside the current source files.

  | Measure (from `lcov.info`, 83 files under `src/`) | Covered | Total | Rate |
  |---|---|---|---|
  | Lines | 12,347 | 12,583 | 98.12% |
  | Functions | 1,370 | 1,402 | 97.72% |
  | Lines outside `#[cfg(test)]` modules (program code) | 4,638 | 4,760 | 97.44% |

  The file contains no branch or region data, so branch coverage is unknown. It measures only s7cmd's own source; the four libraries and the AWS SDK, which do the transfers, listings and deletions, are not in it.
- **What the uncovered program lines are.** 122 program lines were never executed in the measured runs. They include the part of `clean` that converts errors recorded during deletion into an exit code (`src/clean_bin/mod.rs:119-137`), the cancellation branch at the `clean` confirmation prompt (`src/clean_bin/mod.rs:76-78`), several error branches of `batch-run` input handling in `src/batch_run/mod.rs`, and some error branches of `get-object-annotation` and `mv`.
- **Limits of the tests found by reading them.**
  - Most offline `--dry-run` tests (`tests/cli_dry_run.rs`) check only the exit status and the `[dry-run]` log line. They use no mock server, so they do not themselves show that no request was sent. Three tests in `tests/cli_sigint_exit_code.rs` do count requests, for `clean`, `sync` and `cp`.
  - In the live-AWS suite, one test has no assertion (`cancel_clean_sigint_does_not_hang`, `tests/e2e_ctrl_c.rs:235`), all seven tests in `tests/e2e_tracing.rs` discard the exit status, and many bucket-configuration tests check only the exit status of the `put-*` command, or read the result back through s7cmd itself.
  - The live-AWS suite has no test for SSE-KMS, SSE-C, additional-checksum options, `sync --delete`, `sync --dry-run`, `clean --dry-run`, deletion of object versions by `clean`, `mv` of a versioned object, the `mv` self-move refusal, or a successful `put-bucket-replication`. Some of these, such as the `mv` self-move refusal, have offline tests against a mock instead.
  - A failed live-AWS test leaves its buckets behind; there is no automatic clean-up. Bucket names are random (`s7cmd-e2e-<uuid>`), and no test deletes a bucket that it did not create.

#### Architecture

- **One process, no shell.** `src/main.rs` parses the arguments with clap, builds one Tokio runtime, and calls `dispatch::run`, which returns an exit code as a number. s7cmd starts no other program.
- **Exit codes.** 0 success, 1 error, 2 invalid arguments or configuration, 3 warning, 4 not found, 101 internal panic, 130 interrupted by Ctrl-C.
- **Difference from the libraries' own tools.** The upstream command-line tools end the process directly on errors. The copies in s7cmd return an exit code instead, so that one failing line of a `batch-run` script cannot end the whole run. Apart from clap's handling of top-level argument errors, the only call that ends the process directly is the second-Ctrl-C handler of `batch-run` (`src/batch_run/mod.rs:368`).
- **Vendored code.** Of the 71 copied files, 39 are identical to the pinned upstream source after ignoring comments, test modules and the crate name. The differences in the other 32 fall into these groups: returning exit codes instead of ending the process; logging "not found" at warning level instead of error level; logging setup that tolerates being called once per `batch-run` line; a second self-move check and a restructured `--dry-run` path for `cp`/`mv`; argument checks for three `put-bucket-*` commands that report an error instead of ending the process; file handling in `get-object-annotation`; and the removal of test-only callback hooks. No difference was found in which the s7cmd copy omits a check that the pinned upstream performs. The header comments of the copied files name the older versions from which each file was first taken, and two comments in `src/cli.rs` (lines 527-528 and 665-666) name library versions that are no longer the pinned ones; the code itself matches the pinned versions as described.
- **Memory safety.** Program code contains no `unsafe` block (the 12 occurrences in `src/` are in test modules). It contains 13 `.unwrap()`, 8 `.expect()` and 2 `unreachable!` calls outside tests; each was read, and each depends on a fixed string, on a value checked immediately before, on a semaphore that the code never closes, or on a condition established by earlier validation. A panic inside one `batch-run` line is caught and reported as exit code 101 for that line (`src/batch_run/executor.rs:130`).
- **Dependencies.** `Cargo.lock` lists 393 packages. TLS uses rustls; `deny.toml` bans `openssl-sys` and allows only crates.io as a source. A cargo setting (`.cargo/min-publish-age.toml`) refuses dependency versions published less than three days ago. Release binaries are built by `cd.yml` with `--locked`, with a SHA-256 file and a GitHub build-provenance attestation for each archive.

#### Behavior observed in experiments

All rows were observed against the loopback mock server with a debug build.

| Scenario | Observed |
|---|---|
| Upload, then download of the same object | Exit 0 both ways; downloaded file identical; new local file created with mode `rw-r--r--` under the default umask. |
| `--dry-run` for `cp`, `mv`, `rm`, `sync --delete`, `clean`, `delete-bucket`, `delete-bucket-policy`, `put-bucket-versioning`, `put-object-tagging`, `restore`, `delete-object-annotation`, `create-bucket` (plain and with `--tagging`) | No request that changes anything. `cp`, `mv`, `rm` and the bucket and object commands sent no request at all; `sync` and `clean` sent only the listing request. `create-bucket --dry-run --if-not-exists` sent one read-only HeadBucket. |
| Upload where the server returns a wrong ETag | `cp` exited 1 with "e_tag mismatch. file in the target storage may be corrupted." With `--disable-etag-verify` it exited 0. |
| Download where the data does not match the ETag | `cp` exited 3, logged "e_tag mismatch. file in the local storage may be corrupted." and kept the downloaded file. |
| `mv` local to S3, and S3 to S3 | The source was deleted only after the copy succeeded. Request order for S3 to S3: HEAD, GET, PUT, then DELETE of the source. |
| `mv` from a versioned source | The DELETE carried the version ID of the version that had been copied. |
| `mv` when the upload fails verification, or the download does not match its ETag | Exit 1, "source not deleted", and no DELETE was sent. With `--no-fail-on-verify-error`, the mismatching download was followed by a DELETE of the source and exit 0. |
| `mv` when deleting the source is refused (HTTP 403) | Exit 1 with "source delete failed."; the copy remained. |
| `mv` of an object onto itself, same endpoint text on both sides | Refused before any request, exit 1. |
| `mv` of an object onto itself, written as `localhost` on one side and `127.0.0.1` on the other | Refused after two HEAD requests showed the same ETag, size, time and version; exit 1; no PUT and no DELETE. |
| `clean` without `--force`, input not a terminal (including `yes` piped in) | Refused with exit 2; no request sent. |
| `clean --force` | One listing request and one batch-delete request; exit 0. |
| Bucket that does not exist | Exit 4 from `head-bucket`, `head-object`, `get-bucket-policy`, `get-object-tagging`, `restore`, `delete-object-annotation`; exit 1 from `rm`, `delete-bucket`, `ls`, `clean`, `cp`, `sync`, `put-bucket-tagging`. |
| Help text with secrets present in environment variables | The values of the access key, secret key, session token and SSE-C key variables appeared in none of the eight help screens checked. |
| `batch-run --parallel 4`, first line fails, 40 slow lines follow (5 runs) | Each run started exactly 4 lines, reported 37 skipped, and exited 1. |
| `batch-run --parallel 2 --max-errors 2`, every line fails (3 runs) | Each run started exactly 2 lines, reported 28 skipped, and exited 1. |
| `batch-run`, sequential, second of three lines fails | The third line was not run; exit 1. With `--continue-on-error` all three ran; exit 1. |
| `batch-run` failure log for a line containing credentials | The values after `--target-access-key`, `--target-secret-access-key`, `--target-session-token`, `--source-sse-c-key` and `--source-sse-c-key-md5` were replaced by `****`, also in `=value` form, with quoted option names, with `-v`, and with `--json-tracing`. Exceptions: finding 3. |
| `batch-run --streaming` from a pipe whose writer stays open | A failing line ended the run at once with exit 2. After a successful line the run waited for the writer to close, as streaming requires. |
| Server that accepts a request and never answers | See finding 1. |
| Ctrl-C during a `batch-run` on that server | The first Ctrl-C did not end the line in progress; the second ended the process with exit 130 and the message "second interrupt, exiting immediately (no summary)". Lines not yet started were not run. |
| Ctrl-C during `ls`, `clean`, `sync` on that server | Exit 130 within about 3 seconds. |
| `--operation-timeout-milliseconds 1500` on that server | The command ended with an error after about 1.5 seconds. |

#### Findings, ordered by impact

1. **No timeout by default, and `cp`/`mv` did not stop on Ctrl-C when the server stopped answering.** Against a server that accepted the request and never replied, `head-bucket` was still waiting after 20 seconds, when the experiment was ended. The help text says so: "Operation timeout (milliseconds). The default has no timeout." In the same situation `cp` and `mv` logged "ctrl-c received, shutting down." but were still running 13 seconds later, after a second Ctrl-C, and had to be killed. The local source file of the `mv` was not deleted. Commands without their own Ctrl-C handling, such as `head-bucket` and `rm`, ended immediately. Workaround: set `--operation-timeout-milliseconds` (or another timeout option) for unattended runs, and stop a stalled `cp` or `mv` with SIGTERM (`kill <pid>`).

2. **Seven offline tests send a signed, state-changing request to real AWS when the machine has usable AWS credentials.** `tests/README.md` describes the `cli_*.rs` tests as talking "only to a loopback mock endpoint with fake credentials". Seven of them run a real command with no endpoint, no credentials and no clean-up of the environment, and assert only that the exit code is not 2: two each in `tests/cli_put_bucket_versioning.rs` (lines 74 and 89), `tests/cli_put_bucket_accelerate_configuration.rs` (79 and 93) and `tests/cli_put_bucket_request_payment.rs` (75 and 86), and one in `tests/cli_restore_object.rs` (88). They target a bucket named `example`. Reproduced with made-up credentials in environment variables and `AWS_ENDPOINT_URL` set to the mock: `put-bucket-versioning s3://example --enabled` sent a signed `PUT /example/?versioning`, and the `restore-object` command sent `POST /example/key?restore`. How AWS answers such a request was not tested. This affects people who run `cargo test` on a machine with AWS credentials, including CI if credentials were present; it does not affect users of the released binary. For this assessment the test suite was run with credentials hidden.

3. **`batch-run` logs a secret in plain text when the option name in front of it is misspelled.** The masking of failure log lines recognizes option names that contain `access-key`, `session-token` or `sse-c-key` (`src/batch_run/redact.rs`). In the experiment the values after `--target-secret-acces-key` (misspelled), `--target-secret-key` (not an s7cmd option) and `--TARGET-SECRET-ACCESS-KEY` (upper case) were printed unmasked in the "line invalid" log entry, as was a value separated from `--target-secret-access-key=` by a space. Each of these lines is rejected and not executed, but the log entry that reports the rejection shows the value. Workaround: keep credentials in AWS profiles or environment variables and not in batch scripts.

4. **An SSE-C key is written to the log when `--aws-sdk-tracing` is combined with `-vvv`.** With `head-object -vvv --aws-sdk-tracing` and SSE-C options, the key given on the command line appeared in one log line produced by the AWS SDK's request-signing code; the access key ID appeared in four lines. The secret access key did not appear. Without `--aws-sdk-tracing`, neither the SSE-C key nor either credential value appeared at `-vv` or `-vvv`. Workaround: do not combine SSE-C with SDK trace logging, or treat such logs as secret.

5. **A stray extra argument is silently accepted if it is the name of a shell.** Subcommands inherit a hidden positional argument from the libraries' shell-completion option (`src/cli.rs:478-482`). `rm --dry-run s3://bk/k bash` and `cp --dry-run a.txt s3://bk/k zsh` ran normally with exit 0, and so did `ls` and `head-bucket` with a trailing `fish` or `bash`; the extra word was ignored. Any other extra word was rejected with exit 2 and a message that names `[SHELL]`, which does not appear in the help text.

6. **A verification warning does not always stop a command, and exit 0 does not always mean the data was verified.** A download whose data did not match its ETag ended `cp` with exit 3 (warning), not 1, and the mismatching file was kept. `mv --no-fail-on-verify-error` deleted the source after such a mismatch and exited 0. `--disable-etag-verify` turns the check off. `get-object-annotation` writes the payload and exits 0 with a warning when the response carries no checksum that it can verify (`src/util_bin/cli/get_object_annotation.rs`). `create-bucket --tagging` exits 3 when the bucket was created but tagging failed, and the bucket is left in place (`src/util_bin/cli/create_bucket.rs:118-126`). Scripts should treat exit 3 as "check the result".

7. **`--dry-run` does not perform every check of the real run.** `mv --dry-run` of an object onto itself, written with two different endpoint spellings, printed "would copy" and "would delete source object" and exited 0, while the real command refused it; the second self-move check needs requests that a dry run does not send. A dry run also does not contact the service for most commands, so it cannot report missing buckets or missing permissions.

8. **Exit codes for a missing bucket differ between commands.** See the table above: the read-style commands return 4 (not found), while `rm`, `delete-bucket`, `ls`, `clean`, `cp`, `sync` and `put-bucket-tagging` return 1. `rename` reports a missing bucket or object as exit 1 by design (`src/util_bin/cli/rename.rs:52-57`). A script that tests for 4 will not see every "not found".

9. **In `batch-run`, a `sync` line with a local source is checked against the file system when the script is read, not when the line runs.** The line was rejected with `invalid_kind="validate"` and "source file/directory not found", exit 2. In the default mode the whole script is validated before the first line runs (`src/batch_run/mod.rs`), so a script cannot create a directory in one line and `sync` from it in a later line. A line that fails validation is counted as a failed line; the valid line before it in the experiment had been executed.

10. **Color codes are written to log output that is not a terminal.** Log lines of `cp` and `rm` contained ANSI escape sequences when standard error was redirected to a file. The logging setup shared by the 52 s3util-derived subcommands does not test for a terminal (`src/util_bin/tracing_init.rs:46`); the pinned upstream code is the same. `sync`, `clean`, `ls` and the `batch-run` log did not emit them. `--disable-color-tracing` removed them.

11. **`batch-run` memory use grows with the number of lines.** Peak memory of the debug build was 44 MB for 200 `rm --dry-run` lines and 97 MB for 4,000 (about 14 KB per line), and 33 MB for 200 `cp --dry-run` lines and 85 MB for 2,000 (about 29 KB per line). The cause was not isolated. No failure was observed at these sizes; scripts with millions of lines were not tried.

12. **Informational: gaps in automated checking.** The live-AWS tests are not part of CI (see above). The clippy job in `ci.yml` runs without `--all-targets` and without the `e2e_test` flag, so it does not lint the test code; both were linted cleanly for this assessment. Most GitHub Actions used by the workflows are referenced by version tag, not by commit hash. The `Dockerfile` builds from `rust:1-trixie` and `debian:trixie-slim` without pinned digests and runs the program as a non-root user.

#### What this assessment does not establish

- **Behavior against Amazon S3 itself.** Everything observed here was observed against a mock that imitates a small part of S3. Multipart transfers, checksums other than the ETag, SSE-KMS, SSE-C transfers, versioned deletes by `clean`, Express One Zone, object annotations on a real bucket, throttling and retries were not exercised by the assessor. The supplied coverage file indicates that the maintainer's live tests executed the corresponding s7cmd code, but the assessor did not see those runs.
- **Correctness of the libraries and the AWS SDK.** The code that moves, verifies and deletes data is in s3sync, s3util-rs, s3rm-rs, s3ls-rs and the AWS SDK for Rust. They were not reviewed here, and the coverage figures do not include them.
- **Completeness.** Reading code and running experiments finds some defects and misses others. The absence of a finding in an area is not evidence that the area has no defect.
- **Other platforms and scale.** Nothing was run on Windows or Linux, with large objects, with large numbers of objects, or under network faults other than a server that stops answering.
- **Security against a hostile party.** No attempt was made to attack the program with crafted server responses, crafted file names or a compromised dependency, beyond the checks listed.
- **The development process.** This assessment looked at the code and its behavior. It did not verify statements made elsewhere in this README about how the code was produced or reviewed.

#### Conclusion: can s7cmd be relied on?

**For people who are not software engineers:** in everything that was read and tried here, s7cmd did what it was asked, did not delete or overwrite anything that it had not been asked to, and reported failure when something went wrong. No defect was found that silently loses or damages data. This is evidence, not a guarantee: the program was not run against the real Amazon S3 service in this assessment, and the libraries that perform the actual transfers were not reviewed.

- **What held.**
  - Preview mode (`--dry-run`) is offered by 34 of the 56 commands. In the code of all 34, the preview returns before the request that changes anything; for the 13 command forms tried, the mock server confirmed that no such request arrived.
  - `mv` deleted the original only after the copy had succeeded and been verified, deleted exactly the version it had copied, and refused to move an object onto itself, including when the two sides were written differently.
  - `clean` refused to bulk-delete without `--force` when no person could confirm.
  - A corrupted upload was reported as an error; a corrupted download was reported as a warning (see finding 6).
  - Every command that failed in the experiments ended with a non-zero exit status, and an interrupted `batch-run` ended with 130.
  - The secret access key did not appear in help text or in any log examined, except as described in finding 3.
  - The automated checks (formatting, lint, 1,398 tests, dependency audit) all passed, and the program code contains no `unsafe` block.

- **What to know before relying on it.**
  - A command can wait forever on a server that stops answering unless a timeout option is given, and a stalled `cp` or `mv` may need `kill` to stop (finding 1).
  - Exit code 3 means "finished with a warning", and one such warning is a downloaded file that failed verification (finding 6).
  - A preview does not catch every mistake (finding 7).
  - Secrets typed into a batch script can end up in the log if the option name is misspelled (finding 3), and an SSE-C key ends up in the log at the most detailed SDK logging level (finding 4).
  - If you build and test s7cmd yourself on a machine with AWS credentials, seven tests contact AWS (finding 2).

- **Practical advice.** As with any tool that deletes or overwrites data: preview destructive work with `--dry-run`, set a timeout for unattended runs, check the exit status (treating 3 as "look at the result"), keep credentials in AWS profiles and not in scripts, and keep a backup or bucket versioning for data that cannot be recreated.

This assessment judged the program by its code and by its observed behavior, neither of which depends on who or what wrote the code.

</details>

### AI assessment of safety and correctness (by Codex)

<details>
<summary>Click to expand the full assessment</summary>

#### Scope and evidence

Assessed on **2026-09-26**, for **s7cmd 1.8.5**, at source commit `37b6c7598f6109f8c2233188242c8bee454c60a2`.
The application-source review covered **all 85 Rust files under `src/` (17,903 physical lines, including embedded tests)** and `build.rs`: command parsing and dispatch, every batch module, every object and bucket command, all four command frontends, cancellation, tracing, output, and progress reporting. Build and dependency configuration, the Dockerfile, CI/release workflows, test infrastructure, and relevant process-level tests were also examined. Findings below come from this source review, the supplied coverage artifacts, and fresh local checks.

The reviewed repository delegates storage operations, transfer algorithms, retries, configuration conversion, and substantial validation to dependencies. `Cargo.toml` and `Cargo.lock` specify `s3sync 1.62.3`, `s3util-rs 1.10.5`, `s3rm-rs 1.6.4`, and `s3ls-rs 1.3.4`. Reviewing every application source file does **not** constitute a complete audit of those libraries, the AWS SDK, their transitive dependencies, or AWS itself. No claim of defect-free operation follows from this review.

#### Latest coverage and fresh verification

The supplied [`lcov.info`](lcov.info) and `lcov_report.txt`, identified for this assessment as the latest combined E2E/unit coverage results, agree on file, line, and function totals. Summing the per-file report rows also reproduces its region totals:

| Metric | Executed | Total | Unexecuted | Coverage |
|---|---:|---:|---:|---:|
| Lines | 10,713 | 10,876 | 163 | 98.50% |
| Functions | 1,166 | 1,201 | 35 | 97.09% |
| Regions | 14,886 | 15,262 | 376 | 97.54% |
| Branches | No measurements | No measurements | Not established | Not established |

There are **83 source-file records**. The two `src/` files without records, `sync_bin/mod.rs` and `util_bin/mod.rs`, contain only module declarations. `build.rs` and dependency implementations are outside these reported totals. The totals **include embedded unit-test functions and test helpers**, including fake-storage methods; they are not production-code-only percentages. In particular, 100% line coverage for `mv.rs` does not establish that every move scenario is safe.

These artifacts record execution, not whether every assertion passed or whether the assertions were sufficient. They provide no separate E2E-only and unit-only percentages, no measured branch coverage, and no embedded source revision or run configuration establishing exact provenance. A line executed once can still behave incorrectly for another input, scheduling order, or service response.

Fresh checks on macOS with Rust/Cargo 1.98.1 produced these results:

- `cargo fmt --all --check`: passed.
- `cargo clippy --all-features --all-targets --locked --offline -- -D warnings`: passed.
- `cargo test --all-features --locked --offline`: **1,249 passed, 0 failed, 0 ignored**: 506 binary unit tests and 743 integration tests. The initial sandboxed attempt failed while loading native TLS root certificates; the same command passed outside the sandbox.

The fresh test run did **not** enable `cfg(e2e_test)`, so live-AWS E2E tests were not rerun. The supplied coverage remains separate evidence from that fresh run. Some E2E tests return early when optional account/role configuration is absent; these artifacts alone cannot establish that those scenarios ran. Local reproductions below used synthetic secrets, invalid commands, or dry-runs and did not mutate live S3 data.

#### Safeguards present in the code

- **Moves check the copy outcome before deletion.** [`mv.rs`](src/util_bin/cli/mv.rs) retains the source after a reported copy failure, cancellation, or verification warning unless the warning override is enabled. It checks cancellation again before deletion and uses an explicit source version, or the version returned by the transfer, when available. It also rejects matching source/destination bucket, resolved key, and endpoint strings, subject to its explicit-version exception. The endpoint limitation is described below.
- **Mutating commands have dry-run paths.** The object and bucket runners return before their mutating API calls; the move dry-run omits source deletion. Sync status reporting forces dry-run. Dry-run is not necessarily network-free: existence checks and annotation inspection can still read remote state. It does not establish that a later write will be authorized or succeed.
- **Annotation downloads protect an existing output file during verification.** [`get_object_annotation.rs`](src/util_bin/cli/get_object_annotation.rs) limits payload size, checks reported length and applicable integrity metadata, writes to a neighboring temporary file, rereads it, and persists it only after those checks. Verification errors leave the existing destination untouched. This path uses `flush`, not a file-and-directory durability protocol, so it does not establish survival of a power failure.
- **Batch lines are parsed as arguments, not executed by a shell.** The parser limits each input line to 16 KiB. Validation rejects nested batches and specified stdin-consuming operations. Explicit parallelism is limited to 1,024. Dispatch returns command statuses, and batch execution catches unwinding panics from command futures. These mechanisms do not undo completed writes or make a batch transactional.
- **Output errors have explicit handling.** Report printing and listing treat a closed output pipe as normal pipeline termination. Annotation payload output propagates write/flush errors. Credential environment values are hidden in CLI help, and batch logging masks ordinary spellings of known credential flags. That masking has confirmed gaps below.

#### Confirmed findings and their consequences

**1. The move self-target check compares endpoint strings, not storage identity.** In [`check_not_self_move`](src/util_bin/cli/mv.rs), unequal endpoint strings bypass the same-bucket/key rejection. A local `mv --dry-run s3://b/k s3://b/k` with source endpoint `https://s3.ap-northeast-1.amazonaws.com` and target endpoint `https://s3.ap-northeast-1.amazonaws.com/` exited 0 and reported both a copy and source deletion. This confirms the guard bypass, not an observed live deletion. If two endpoint spellings reach the same unversioned object and the copy succeeds, the subsequent source deletion targets that same object. The existing guard therefore does not cover every self-move.

**2. Batch secret redaction is incomplete.** [`redact.rs`](src/batch_run/redact.rs) scans the raw line for literal flag substrings before tokenizing it. The spelling `--target-secret-access-\key` is accepted by shell-style tokenization as `--target-secret-access-key`, but misses that raw substring check. A format-check invocation with this spelling and an invalid argument printed the synthetic secret in its error log. A quoted credential flag followed by malformed quoting also exposed the synthetic value through the whitespace fallback. Thus batch diagnostics cannot be treated as reliably free of inline credentials.

**3. Parallel fail-fast can dispatch another line after the failure threshold is reached.** Both parallel executors in [`executor.rs`](src/batch_run/executor.rs) check the failure flag before waiting for a worker permit, but do not recheck that flag after the wait. Already-running tasks are intentionally allowed to finish; additionally, the waiting producer can start another task after a failure releases a permit. With eight invalid lines and the default first-error threshold, a local run recorded one failure and seven skips sequentially, but three failures and five skips with `--parallel 2`. A failure threshold is therefore not a strict boundary on subsequent command starts or side effects.

**4. SIGINT does not always produce a non-success batch exit.** Batch exit status is derived from command results; the interrupt flag itself does not force exit 130. A local streaming batch waiting for its first command received SIGINT, then had stdin closed, and exited **0** with no commands recorded. This matters to automation that interprets exit 0 as uninterrupted completion. Transfer frontends have their own cancellation handling, so this finding is not a claim that every interrupted transfer returns success.

**5. Streaming does not bound total queued work or guarantee immediate fail-fast exit.** [`batch_run/mod.rs`](src/batch_run/mod.rs) sends prepared lines through an unbounded channel. The streaming executors drain remaining input after reaching their error threshold, so an input producer that keeps the stream open can delay termination. Read-all mode retains the script in memory; parallel executors also retain completed task results until their spawning loop finishes. The line-length and worker-count limits do not impose a total memory limit.

#### Other limits relevant to reliability

`--check-format` checks parsing and selected batch restrictions, not all execution-time validation. Local checks accepted `put-bucket-versioning s3://b` without a state flag and `delete-bucket not-an-s3-url`, returning “format OK”; execution rejects those inputs later. A successful format check is not authorization to assume a script will execute successfully. Likewise, `put-bucket-policy --dry-run` reads its input but does not parse the policy JSON in the runner.

Several successful or partially successful outcomes require interpretation:

- `cp --skip-existing` returns success when the target exists without comparing its contents. Its existence check and later transfer are separate operations, not an atomic reservation.
- `get-object-annotation` logs a warning but returns success when no applicable integrity check can verify the payload. For `mv`, `--no-fail-on-verify-error` permits deletion despite the warning flag and returns success if deletion succeeds.
- A move's copy and deletion are separate operations. Deletion failure can leave both copies; there is no rollback. Without a specific source version, the runner does not condition deletion on the copied object's identity, so concurrent source changes require consideration.
- Bucket creation followed by tagging is also separate: tagging failure leaves the bucket created and returns warning status 3. Batch continuation options do not reverse earlier operations. Parallel commands have no dependency ordering or per-destination coordination, and their stdout results have no batch-level record framing.

The repository's CI configuration includes formatting, tests, linting, and dependency-policy checks; release builds use `--locked` and produce checksum/provenance artifacts. Those workflow definitions do not prove that a particular release passed those checks. This assessment did not perform a fresh vulnerability-database audit, verify distributed binaries, or establish behavior on every supported platform, S3-compatible service, or configuration.

#### Conclusion: is the software reliable?

**The evidence supports reliability in the scenarios actually tested, but s7cmd is not established as a fail-safe tool for unattended destructive work.** The passing tests and implemented safeguards provide concrete evidence of working behavior. The reproduced redaction, stopping, interruption-status, and self-move-guard problems prevent an unconditional statement that the software is reliable or safe in all supported uses.

For a non-engineer: the program has extensive automated checks, but it can still expose a secret in a log, do more batch work after an error than expected, report success after an interruption, or fail to recognize a move onto the same stored object. It also cannot undo a completed deletion. **The current evidence does not justify relying on it as the sole protection for irreplaceable data.** Recoverable copies, permissions that limit destructive actions, and checking the resulting data remain necessary where a mistake would be costly. Neither the AI origin of the code nor a 98.50% coverage figure supplies a guarantee; no real-world failure rate has been established here.

</details>

### AI assessment of safety and correctness (by Gemini)

<details>
<summary>Click to expand the full assessment</summary>

> Assessment date: 2026-09-26.
>
> Assessed version: s7cmd 1.8.5, source code at commit `443ea60` (branch `fix/annotation-stdout-flush`). Its Rust source code is identical to commits `37d493d`, `8e91eeb`, and `37b6c75`.
>
> Evaluator metadata: LLM Name: Gemini | Model: Gemini 3.8 Flash | Effort: High.
>
> Scope and method of evidence: This evaluation was conducted entirely from scratch for version 1.8.5. All 85 Rust source files under `src/` (17,903 physical lines) were audited in their entirety: the top-level entry point and dispatch (`src/main.rs`, `src/cli.rs`, `src/dispatch.rs`, `src/pipe_safe.rs`), the core `batch-run` execution engine (`src/batch_run/`, 8 files, 4,746 lines), and the four vendored CLI frontends (`src/util_bin/` 59 files, `src/sync_bin/` 6 files, `src/ls_bin/` 3 files, `src/clean_bin/` 5 files). The complete test corpus of 1,496 test annotations was analyzed across 94 test files under `tests/` (25,465 lines; 732 offline tests in 65 files, 258 live-AWS e2e tests in 28 files, and 1 shared test helper) and 506 unit tests in `src/`. Pinned engine dependencies (`s3sync = "=1.62.3"`, `s3util-rs = "=1.10.5"`, `s3rm-rs = "=1.6.4"`, `s3ls-rs = "=1.3.4"`), build configuration (`Cargo.toml`, `Cargo.lock` with 402 locked packages, `build.rs`), supply-chain configuration (`deny.toml`), container definitions (`Dockerfile`), and GitHub Actions workflows (`ci.yml`, `cd.yml`, `cargo-deny.yml`) were thoroughly examined. Verification checks were executed locally: `cargo fmt --all --check` produced 0 diffs; `cargo clippy --all-features --all-targets --locked -- -D warnings` and `RUSTFLAGS="--cfg e2e_test" cargo clippy --all-features --all-targets --locked -- -D warnings` produced 0 warnings; `cargo deny -L error check` confirmed all advisories, bans, licenses, and sources clean; and `RUST_MIN_STACK=16777216 cargo test --all-features --locked` passed all 1,249 offline tests cleanly (506 unit tests and 743 integration tests across 94 test binaries). Latest code coverage artifacts `lcov_report.txt` and `lcov.info` were analyzed record by record.
>
> Limits of evidence: Static source audit and deterministic local test execution. Live-AWS E2E tests (`cfg(e2e_test)`) were examined and statically checked, but live runs require maintainer AWS credentials and were not re-executed against active AWS infrastructure. Coverage measurements indicate code path execution during automated runs, not formal mathematical proof of correctness across all possible network timings, distributed S3 states, or untyped third-party S3 implementations.

#### Scope and Core Architectural Guarantees

s7cmd provides 56 subcommands: 21 read-only subcommands, 34 mutating subcommands, and one batch execution engine (`batch-run`). For 55 subcommands, s7cmd translates command-line arguments and configuration structures to delegate execution to four exact-pinned upstream engine crates. The 56th subcommand, `batch-run`, is s7cmd's own batch execution engine.

A review of the complete production source code in `src/` establishes the following architectural guarantees:

- **Complete Non-Exiting Dispatch Contract**: Production code in `src/` contains zero calls to `std::process::exit`. In the vendored frontends (`src/util_bin/`, `src/sync_bin/`, `src/clean_bin/`, `src/ls_bin/`), upstream process-terminating calls (`load_config_exit_if_err`, state validation exits) were refactored into structured returns of numeric exit statuses (`i32` or `ExitStatus`). In `main()`, `dispatch::dispatch` returns a numeric exit code, which is converted to `std::process::ExitCode` (`src/main.rs:80`). This ensures that an invalid command or runtime error inside one subcommand cannot abruptly terminate the host process, allowing `batch-run` to maintain loop control and execute subsequent commands.
- **Subcommand Future Pinning**: In `src/dispatch.rs:23,41`, large future types generated by underlying engines (`cp`, `mv`, `sync`, `clean`) are heap-allocated via `Box::pin`. This keeps dispatch stack frames bounded and prevents stack overflow during deep async execution on worker threads.
- **Pipe Safety and Output Resilience**: Report generation, object listing, and shell completion scripts route stdout and stderr writes through `pipe_safe` wrappers (`src/pipe_safe.rs`, `src/main.rs:91-103`). When downstream consumers close the pipe early (e.g. `head -n 1`), `ErrorKind::BrokenPipe` is caught and treated as a normal exit 0 rather than a fatal panic. Conversely, on data delivery paths such as downloading annotation payloads to stdout (`src/util_bin/cli/get_object_annotation.rs:362-378`), broken pipes are explicitly propagated as errors (exit 1) and stdout is flushed prior to reporting status, preventing silent truncation of binary data.

#### `batch-run` Engine Architecture and Fault Isolation

The `batch-run` module (`src/batch_run/`) provides original execution logic for serial and parallel script execution with several defensive barriers:

- **Bounded Incremental Line Buffering**: Script lines are read via `read_line_capped` (`src/batch_run/parser.rs:101-135`), which enforces a strict 16 KiB limit (`MAX_LINE_LEN`) incrementally using `BufRead::fill_buf`. Malformed or hostile single-line inputs exceeding 16 KiB abort the line reader without allocating gigabytes of memory.
- **Pre-Execution Argument Validation**: In `src/batch_run/validate.rs`, parsed line structures are validated prior to execution. Validation disallows recursive `batch-run` invocations, stdio dash operands (`-`) on subcommands that require an interactive pipe, and per-line logging/tracing flags (`-v`, `--tracing-log-format`). Validation failures synthesize exit 2 and count toward failure limits without crashing the batch.
- **Panic Boundary Containment**: Command futures in `batch-run` are isolated using `futures::FutureExt::catch_unwind` (`src/batch_run/executor.rs:130`). Any unexpected panic within an individual subcommand is caught, logged with line numbers and redacted command text, assigned synthetic exit code 101, and counted toward error limits. This containment is guaranteed by `panic = "unwind"` across all profiles in `Cargo.toml`.
- **Parallel Concurrency Bounds**: The `--parallel` option is constrained to `0..=1024` by a custom clap parser (`src/cli.rs:162-170`), preventing process-aborting panics in Tokio's semaphore allocation. A Tokio `LocalSet` drives execution on the current thread, accommodating non-`Send` futures across await boundaries.
- **Phased Signal Handling**: `batch-run` installs its process-wide SIGINT handler only after script parsing and validation are complete (`src/batch_run/mod.rs`), preventing signal handlers from interfering with terminal interrupts during initial configuration.

#### Operator Controls, Data Transfer Integrity & Mutation Safeguards

- **Dry-Run Enforcement**: All 34 mutating subcommands implement `--dry-run`; all 21 read-only subcommands reject `--dry-run` (`tests/cli_dry_run.rs`). Mutating wrappers abort execution before invoking S3 mutation APIs, while automatically escalating minimum logging verbosity to `info` level (`src/main.rs:136-200`) so `[dry-run]` preview notices are emitted to the operator.
- **Bulk Deletion Safeguards**: The `clean` subcommand (`src/clean_bin/mod.rs`) mandates either the `--force` flag or interactive confirmation via standard input. In non-interactive environments (no TTY), running without `--force` is rejected immediately with exit 2. In interactive terminals, any response other than `"yes"` aborts deletion cleanly.
- **Four-Gate Transfer-and-Delete Verification in `mv`**: The `mv` command implements a copy-then-delete workflow guarded by a 4-gate verification tree (`src/util_bin/cli/mv.rs:100-162`):
  1. Transfer cancellation status check: aborts if cancellation occurred during copy.
  2. Copy outcome validation: aborts if the copy operation returned an error.
  3. Integrity check: aborts if checksum/ETag verification reported a warning, unless explicitly overridden by `--no-fail-on-verify-error`.
  4. Final cancellation token re-check: aborts if SIGINT was signaled between transfer completion and deletion.
  When all four gates pass, `mv` deletes the exact version ID read or created during the copy step, preventing race conditions against newly written versions.
- **Object Annotation Atomic Verification**:
  - `put-object-annotation` (`src/util_bin/cli/put_object_annotation.rs`) validates the 1-byte..=1-MiB payload limit, computes Content-MD5 and CRC64NVME locally, and verifies the returned CRC64NVME from S3 before reporting success.
  - `get-object-annotation` (`src/util_bin/cli/get_object_annotation.rs`) enforces the 1 MiB limit, streams payload bytes into a neighboring temporary file (`NamedTempFile`), computes on-disk checksums/ETags against the local file, and executes an atomic rename (`tmp.persist`) only after disk verification succeeds. If verification fails, the temporary file is deleted and any existing destination file remains intact.
- **Credential Sanitization**: The CLI parser strips environment variable secrets from `--help` listings across all subcommands (`src/cli.rs:hide_credential_env_values`). In `batch-run`, `redact_secrets` (`src/batch_run/redact.rs`) masks access keys, secret keys, session tokens, and SSE-C encryption keys in logged command lines. Pinned engine crates derive `Zeroize`/`ZeroizeOnDrop` for credential structures and return masked strings in `Debug` implementations.

#### Test Corpus & Coverage Analysis

The test corpus comprises 1,496 test annotations across three categories:
1. **Embedded Unit Tests**: 506 test annotations in `src/` modules (testing argument parsing, dispatch mappings, batch execution, secret redaction, and annotation validation).
2. **Offline CLI & Batch Integration Tests**: 732 test annotations across 65 files under `tests/` (64 `tests/cli_*.rs` files and `tests/batch_run.rs`). These tests execute the compiled `s7cmd` binary against local loopback mock HTTP servers without AWS credentials or network access.
3. **Live-AWS E2E Tests**: 258 test annotations across 28 files (`tests/e2e_*.rs`), gated behind `--cfg e2e_test`, verifying live S3 round-trips against AWS infrastructure using isolated per-test UUID bucket names.

The latest combined coverage artifacts (`lcov_report.txt` and `lcov.info`) record:
- **Executable Lines**: 98.50% (10,713 executed / 10,876 total; 163 missed)
- **Functions**: 97.09% (1,166 executed / 1,201 total; 35 missed)
- **Regions**: 97.54% (14,886 executed / 15,262 total; 376 missed)
- **Branch Coverage**: Not recorded (Rust's LLVM source-based code coverage instrumentation does not measure condition/decision branch coverage)

Analysis of the machine-readable `lcov.info` artifact reveals the distribution of the test suite:
- `lcov.info` contains 10,192 physical line records across 83 source files (the 2 files without records, `sync_bin/mod.rs` and `util_bin/mod.rs`, contain only module declarations).
- Of the 10,192 physical line records, 10,113 were executed (99.22%) and 79 were never executed (0.78%).
- **Separation of Production Code and Test Modules**: 59% of all line records in `lcov.info` (6,026 records) belong to embedded `#[cfg(test)]` modules inside `src/` (with 18 unexecuted records, 99.70% executed). Production code accounts for 4,166 records (with 61 unexecuted records, 98.54% executed). The headline 98.50% figure reflects the combined execution of production logic and internal unit-test assertions.
- **Breakdown of 61 Unexecuted Production Line Records**: Auditing the unexecuted lines across the 21 affected files shows they fall into distinct edge-case categories:
  - OS signal registration failure handlers (10 lines across `ctrl_c_handler.rs` modules).
  - Broken pipe and stream flush error paths (8 lines across `main.rs`, `pipe_safe.rs`, `clean_bin/tracing_init.rs`, `ls_bin/tracing_init.rs`, `util_bin/tracing_init.rs`).
  - Worker panic handling inside Tokio `JoinSet` tasks (8 lines in `src/batch_run/executor.rs:449-452, 613-616`).
  - Single-core CPU detection branch during parallel batch validation (1 line in `src/batch_run/mod.rs:631`).
  - Unreachable validation safeguards, such as checking `mv` for stdio which s3util-rs already rejects at parse time (3 lines in `src/batch_run/validate.rs:29-31`).
  - Interactive clean prompt rejection where user types a response other than "yes" (3 lines in `src/clean_bin/mod.rs:76-78`).
  - Copy exit 3 upon integrity verification warning (1 line in `src/util_bin/cli/cp.rs:42`).
  - Remaining lines correspond to unreachable enum arms, defensive error propagation, and downstream engine error conversions.

#### Confirmed Technical Findings & Operational Limitations

1. **Parallel Executor Spawns Additional Line After Error Limit Reached**: In `run_parallel` and `run_parallel_streaming` (`src/batch_run/executor.rs:406-418`, `551-577`), the execution loop checks `fail_cancel` before calling `sem.clone().acquire_owned().await`, but does not re-check `fail_cancel` after acquiring the permit. If all worker permits are occupied and a failing command releases its permit, the loop acquires that permit, checks only the `interrupt` flag, and dispatches the next queued command. Under parallel execution, `--max-errors N` does not strictly prevent command spawns beyond the Nth error.
2. **Interrupted Batch Run Exits With Status 0**: In `src/batch_run/executor.rs:294-314`, batch exit status is calculated from executed lines using `worse_of`. Commands skipped due to SIGINT are counted as skipped and do not alter the exit code. If SIGINT arrives between commands or during a command that does not install a SIGINT handler and succeeds (such as `head-bucket` or `put-bucket-tagging`), the batch exits 0 despite unfinished commands. Callers checking only `$?` or exit codes in CI pipelines will observe success.
3. **Credential Flag Exposure on Misspelled Options in `batch-run`**: `redact_secrets` (`src/batch_run/redact.rs:29-71`) searches for exact substrings `"access-key"`, `"session-token"`, and `"sse-c-key"`. Misspelled flag names (e.g. `--target-secret-acces-key`, `--target-secret-key`) or bash-escaped syntax (`--target-secret-access-\key`) do not match these substrings and bypass masking. When clap subsequently rejects the invalid argument, `batch-run` logs the entire raw line at error level, exposing the credential value in plain text.
4. **SSE-C Encryption Key Exposure Under Trace-Level SDK Logging**: Combining `--aws-sdk-tracing` and `-vvv` (or setting `RUST_LOG=trace`) configures the AWS SDK's `aws_sigv4` module at trace level (`src/util_bin/tracing_init.rs:55-58`). The SDK's canonical request logging outputs all signed HTTP headers, printing `x-amz-server-side-encryption-customer-key` and its MD5 digest in plain text in terminal output and trace logs.
5. **Indefinite Blocking on Stalled Connections Without Explicit Timeouts**: The underlying AWS SDK client builder configures only a default connect timeout (~3.1 s), without default read or total operation timeouts. If an established TCP connection to an S3 endpoint stops transmitting data, `head-bucket`, `cp`, `ls`, and batch commands wait indefinitely. Furthermore, the SIGINT handler in `cp` and `ls` only acts once; a socket blocked in a synchronous read may fail to terminate on SIGINT, requiring SIGTERM.
6. **Bypass of `mv` Self-Move Protection via Non-Canonical Endpoint Strings**: In `src/util_bin/cli/mv.rs:65-77`, `check_not_self_move` checks endpoint identity via raw string equality (`source_endpoint != target_endpoint`). Syntactically different strings referencing the same endpoint (such as `https://s3.amazonaws.com` versus `https://s3.amazonaws.com/`, or an IP address versus a hostname) bypass the self-move check. On an unversioned bucket, `mv` will copy the object onto itself and then delete the source key, destroying the object.
7. **Hidden Positional Argument `[SHELL]` Accepted by Subcommands**: In `src/cli.rs:471-477`, removing the long name and environment variable for `--auto-complete-shell` on subcommands causes clap to interpret the field as an optional positional argument `[SHELL]`. A trailing shell name (e.g. `rm s3://b/k zsh`) is silently accepted and ignored; any other trailing string causes clap to reject the command with a misleading error referring to `[SHELL]`.
8. **Unbounded Memory in Large Batch Runs**: While individual lines are capped at 16 KiB, sequential `batch-run` buffers all parsed lines in memory, and `--streaming` queues parsed lines into an unbounded channel (`src/batch_run/mod.rs`). Additionally, background Ctrl-C tasks spawned by `cp`, `mv`, `sync`, `clean`, and `ls` lines persist until process termination (~0.9 KiB per line).
9. **Uncapped JSON File Reads in Nine Bucket Configuration Commands**: Nine bucket configuration commands (`put-bucket-policy`, CORS, lifecycle, encryption, website, logging, notification, replication, public-access-block) read input files using unbounded `read_to_string`, unlike annotation payloads which enforce a 1 MiB cap.
10. **`put-bucket-policy --dry-run` Does Not Validate JSON**: `put-bucket-policy` sends policy files verbatim to S3 without local JSON validation (`src/util_bin/cli/put_bucket_policy.rs`), allowing invalid JSON to pass `--dry-run` with exit 0. Other bucket configuration commands parse JSON locally before checking `--dry-run`.
11. **Mode 0600 on Saved Object Annotations**: `get-object-annotation` uses `NamedTempFile`, which creates files with mode 0600 (owner read/write only). Existing destination files replaced by annotations lose their original file permissions.
12. **Permanent Source Version Deletion in `mv`**: On versioned buckets, `mv` deletes the exact source version ID captured during copy (`src/util_bin/cli/mv.rs:129-146`), permanently purging that specific version rather than creating a soft delete marker.

#### Conclusion: Is the Software Reliable?

**Technical Conclusion**: s7cmd is **conditionally reliable** for its documented command-line and batch operations when operated within defined boundaries. The codebase demonstrates disciplined defensive engineering: exhaustive subcommand dispatch, non-exiting batch execution, panic containment via unwind boundaries, four-gate copy-before-delete verification, and dry-run previews across all mutating commands. However, it is **not fail-safe** for unattended, unmonitored destructive operations on irreplaceable data without operational safeguards. The presence of confirmed edge cases—specifically parallel error-limit overrun, exit 0 reporting on interrupted batches, self-move guard bypass via non-canonical endpoints, and indefinite network waits without explicit timeouts—precludes an unqualified certification of reliability.

**Plain-Language Explanation for Non-Engineers**:

To determine whether software is "reliable", we ask three fundamental questions:
1. *Does it do what you told it to do?*
2. *Does it protect your data from accidental loss or corruption?*
3. *Does it tell the truth when something goes wrong?*

Here is how s7cmd answers those questions:

- **What works reliably**:
  - For normal day-to-day operations (uploading, downloading, synchronizing, listing, and moving files), s7cmd performs consistently.
  - Before making changes, all 34 file-modifying commands allow you to run a preview (`--dry-run`) to see what would happen without touching your data.
  - When moving files (`mv`), it copies the file first and confirms the copy succeeded before deleting the original. If the copy fails or the data looks corrupted, it keeps your original file safe.
  - When deleting large numbers of files (`clean`), it refuses to run unless you type `"yes"` or provide an explicit `--force` flag.
  - The software has been tested with nearly 1,500 automated tests covering over 98% of its code.
- **Where it can fail or mislead you**:
  - **Interrupted Batches Can Report Success**: If you stop a batch of commands halfway through by pressing `Ctrl-C`, the program can report exit code `0` (which normally means "everything succeeded"), even though some commands were skipped. If an automated script relies solely on this exit code, it may assume all work was finished when it was not.
  - **Parallel Stopping Delay**: If you run commands in parallel and tell it to stop after an error, it may still start one additional command after reaching the error limit.
  - **Accidental Self-Deletion on Moves**: If you ask it to move a file to the exact same file, it tries to stop you. However, if you type the server address slightly differently for the source and destination (for example, adding a `/` at the end), it fails to recognize that they are the same file, overwrites the file, and then deletes it. On a storage bucket without versioning, the file is permanently lost.
  - **Frozen Network Connections**: If your network stops responding after a connection is opened, the tool will wait indefinitely unless you explicitly specify a timeout.
  - **Leaked Secrets in Error Logs**: If you misspell a password or secret key flag in a batch file, that secret can be printed in error logs.

**Operational Safeguards for Users**:
1. **Enable S3 Bucket Versioning**: Always enable versioning on buckets containing critical or irreplaceable data. This ensures that even an accidental deletion can be undone.
2. **Always Preview Destructive Commands**: Run with `--dry-run` (and `batch-run --check-format` for batch scripts) before running real deletions or bulk moves.
3. **Use Canonical Endpoints**: When using `mv`, ensure source and destination endpoint URLs are spelled identically.
4. **Set Explicit Timeouts**: In automated scripts or CI/CD pipelines, always pass `--operation-timeout-milliseconds` to prevent indefinite hangs.
5. **Inspect Batch Summary Lines**: For automated batch scripts, parse the summary text line (`succeeded`, `failed`, `skipped`) on stderr rather than relying solely on the process exit code.
6. **Pass Credentials via Environment or Profiles**: Configure credentials using AWS configuration profiles or environment variables, never inline in script lines.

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
`--target-force-path-style` when path-style addressing is required),
but they are not part of the official test matrix, so behavior can
differ between services and change between releases.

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
