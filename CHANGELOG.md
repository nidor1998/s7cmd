# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [1.13.0] - 2026-12-25

Brings in s3sync 1.67.0, s3util-rs 1.14.0, s3rm-rs 1.10.0 and s3ls-rs 1.6.0. Contains breaking changes: most options are
no longer read from environment variables, and an empty version ID is rejected.

**Upgrade notes:**

- **Breaking:** s7cmd exits with an error if an environment variable that is no longer read is set (see *Changed*).
- If you use `--aws-config-file` / `--aws-shared-credentials-file` without `--source-profile` / `--target-profile`,
  check the profile in `AWS_PROFILE` (otherwise `default`) in those files before updating: it is now used (see *Fixed*).

### Fixed

#### All subcommands

- `--aws-config-file` / `--aws-shared-credentials-file` were ignored without `--source-profile` / `--target-profile` (in
  the subcommands other than `sync`, `clean` and `ls`, only with access keys or `--source-no-sign-request` /
  `--target-no-sign-request`). The endpoint URL, the region and the credentials were silently read from the default
  files (`~/.aws/config`, `~/.aws/credentials`) instead, so s7cmd could transfer or delete objects in a different
  storage than intended. The custom files are now always read, including `s3.addressing_style`.

#### sync

- `--server-side-copy` failed on an archived source object (e.g. in Glacier Flexible Retrieval or Deep Archive, and not
  restored), even with `--ignore-glacier-warnings`. Such an object is now skipped with a warning, or silently with
  `--ignore-glacier-warnings`, as without `--server-side-copy`.

### Changed

- [Breaking change] Only the options in the following sections of `--help` are now read from environment variables:
  AWS Configuration, Source Options, Target Options, Performance, Encryption, Tracing/Logging, Retry Options and
  Timeout Options (except `--sse`, `clean --batch-size`, `--aws-config-file` and `--aws-shared-credentials-file`). A
  variable set for an unrelated purpose could silently change what s7cmd transfers, lists, verifies or deletes, or run a
  Lua script. Set the other options on the command line instead.
    - s7cmd now exits with an error (exit code `2`) if a variable that is no longer read is set, whatever its value is,
      even if the option is also specified on the command line. Ignoring it could make s7cmd transfer or delete more
      objects than before (e.g. without `MAX_DELETE` or `FILTER_EXCLUDE_REGEX`). The error lists the variables to unset
      and the corresponding options.
    - This includes the variables that v1.12.0 already ignored (e.g. `DRY_RUN`, `DELETE`, `FORCE`, `CONTENT_TYPE`,
      `AUTO_COMPLETE_SHELL`). Their names are generic, so unset them for s7cmd (e.g. `env -u DELETE s7cmd ...`) if
      another tool needs them.
    - Each subcommand checks only the variables of its own options: `MAX_DELETE` is rejected by `sync` and `clean`, but
      not by `cp`. `STORAGE_CLASS` is rejected by `ls`, where it is a filter, but still read by `sync`, `cp` and `mv`.
      In a `batch-run` script, a line whose subcommand rejects a variable fails with exit code `2`.
    - `RUST_LOG` and the environment variables of the AWS SDK (e.g. `AWS_PROFILE`) are not affected.
    - `AWS_CONFIG_FILE` / `AWS_SHARED_CREDENTIALS_FILE` are no longer read into `--aws-config-file` /
      `--aws-shared-credentials-file`. The AWS SDK still reads them, as the AWS CLI does: `~` is expanded, and a missing
      file is ignored.
- `--help` now lists `--disable-stalled-stream-protection` under Advanced in every subcommand, and the SSE-C options of
  `head-object` under Encryption, as `sync`, `cp` and `mv` did.
- [Breaking change] An empty `--source-version-id` or `--target-version-id` (e.g. from an unset shell variable) is now
  rejected with exit code `2`. Previously, `rm` could delete the current version instead of the intended one, and `mv`
  of an object onto itself skipped the self-move check and could delete the only copy. Omit the option to use the
  current version.
- s3sync `v1.66.0 -> v1.67.0`
- s3util-rs `v1.13.0 -> v1.14.0`
- s3rm-rs `v1.9.0 -> v1.10.0`
- s3ls-rs `v1.5.0 -> v1.6.0`
- aws-sdk-s3 `v1.166.0` (unchanged)
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.67.0"
s3util-rs = "=1.14.0"
s3rm-rs = "=1.10.0"
s3ls-rs = "=1.6.0"
```

## [1.12.0] - 2026-12-22

Brings in s3sync 1.66.0, s3util-rs 1.13.0, s3rm-rs 1.9.0 and s3ls-rs 1.5.0: `sync`, `cp` and `mv` now use an
additional checksum (CRC64NVME) by default, access points for directory buckets are supported, and the AWS profile
selected by `--source-profile` / `--target-profile` is fully applied. Contains a breaking change: some options are no
longer read from environment variables.

**Upgrade notes:**

- `sync`, `cp` and `mv` now upload to Amazon S3 with a CRC64NVME checksum and verify it, without any option (see
  *Changed*). A full object checksum mismatch now fails `sync` (exit code 1) instead of ending with a warning. Turn
  the default off with `--disable-default-checksum`. It is not used with a custom endpoint (S3-compatible storage).
- **Breaking:** options such as `--dry-run`, `sync --delete`, `clean --force` and the policy file of
  `put-bucket-policy` are no longer read from environment variables (`DRY_RUN`, `DELETE`, `FORCE`, `POLICY`, ...).
  Set them on the command line (see *Changed* for the full list).

### Added

#### All subcommands

- An access point for directory buckets (Amazon S3 Express One Zone) can be specified by its ARN in every subcommand
  except `rename`, and in `batch-run` scripts
  (e.g. `s3://arn:aws:s3express:ap-northeast-1:000000000000:accesspoint/my-access-point--apne1-az4--xa-s3/prefix`).
  Such a path was rejected as invalid (`ls` and `clean` sent a wrong bucket name). Only the access point name of the
  ARN is used; the region is taken from the usual configuration.
- Path-style addressing is now also enabled by `s3.addressing_style = path` in the AWS config file, as the AWS CLI
  does, so `--source-force-path-style` / `--target-force-path-style` is no longer needed with such a profile. The
  setting is read from the profile specified by `--source-profile` / `--target-profile`, otherwise from the profile
  the AWS SDK uses (`AWS_PROFILE` or `default`). It is ignored with `--source-accelerate` / `--target-accelerate`
  and for a bucket given as an ARN, where path-style addressing cannot be used, and also for an access point alias
  in the subcommands other than `sync`, `clean` and `ls`.

#### sync, cp, mv

- `--disable-default-checksum` turns off the default additional checksum (see *Changed*).

#### ls

- Access point ARNs for general purpose buckets, including Multi-Region Access Points, can be listed
  (e.g. `s3://arn:aws:s3:ap-northeast-1:000000000000:accesspoint/my-access-point/prefix`). Previously the access
  point name was taken as part of the prefix and the listing failed. Any other ARN (e.g. `s3://arn:aws:s3:::my-bucket`)
  is now rejected as an invalid target.

### Security

- Updated `ecdsa` to `v0.17.1` to address [RUSTSEC-2026-0675](https://rustsec.org/advisories/RUSTSEC-2026-0675)
  (since withdrawn). The flaw affects only P-521 signing; the AWS SDK uses `ecdsa` with P-256 for SigV4a, so s7cmd
  was not affected.

### Fixed

#### All subcommands

- Fixed `--source-profile` / `--target-profile` being used only for the credentials and the region. `endpoint_url`
  of the profile, also in the `[services ...]` section the profile refers to, was read from the default profile, so a
  profile for an S3-compatible storage did not work without `--source-endpoint-url` / `--target-endpoint-url`. The
  other SDK settings of the profile (e.g. `use_fips_endpoint`, `use_dualstack_endpoint`) now take effect as well.
- An access point for directory buckets (a name ending in `--xa-s3`) is now handled as S3 Express One Zone in `sync`,
  `cp`, `mv`, `clean` and `ls`, like a directory bucket (`--x-s3`). Previously it was handled as a general purpose
  bucket: an upload with `cp` / `mv` failed with "e_tag mismatch", a copy from S3 ended with a warning (exit code 3)
  and `mv` kept the source, `clean` and `ls` listed in parallel, and `clean --delete-all-versions` called
  `GetBucketVersioning`, which directory buckets do not support.

#### sync

- An S3 source object overwritten during a multipart transfer, or a local source file that shrank while its checksum
  was calculated, is now skipped with a warning (an error with `--warn-as-error`) and synced on the next run, instead
  of failing with a false checksum mismatch.

#### cp, mv

- S3-to-S3 with `--auto-chunksize`, `--enable-additional-checksum` and `--additional-checksum-algorithm` no longer
  fails with "multipart upload size mismatch" for a single-part source larger than `--multipart-chunksize`.
- `--server-side-copy` with `--source-request-payer` no longer fails with 403 (Access Denied) when
  `--target-request-payer` is not given.

#### clean, ls

- With `--target-profile` and only one of `--aws-config-file` and `--aws-shared-credentials-file`, the default
  location of the other file is now read as well, as in the other subcommands.

#### ls

- Bucket listing no longer sends `MaxBuckets` to a custom endpoint given by `AWS_ENDPOINT_URL` /
  `AWS_ENDPOINT_URL_S3` or the profile, and now sends it to a custom endpoint served by Amazon S3 (e.g. a VPC
  interface endpoint). Previously the bucket region and ARN were missing with such an endpoint, and the listing
  failed for an account with a general purpose bucket quota above 10,000.

### Changed

- s3sync `v1.65.0 -> v1.66.0`
- s3util-rs `v1.12.2 -> v1.13.0`
- s3rm-rs `v1.8.0 -> v1.9.0`
- s3ls-rs `v1.4.3 -> v1.5.0`
- aws-sdk-s3 `v1.163.0 -> v1.166.0`
- Updated other dependencies

#### All subcommands

- [Breaking change] The following options are no longer read from environment variables, matching the same change in
  s3sync, s3util-rs, s3rm-rs and s3ls-rs. Their variable names are too generic: a shell, a CI system or another tool
  may set them for an unrelated purpose, which could silently change what s7cmd does (e.g. `FORCE=true` skipped the
  `clean` confirmation prompt, `DELETE=true` enabled `sync --delete`, and `POLICY=<file>` supplied the policy document
  of `put-bucket-policy`). Set these options on the command line instead.
    - All subcommands that have it: `--dry-run` (`DRY_RUN`)
    - `sync`, `cp`, `mv`: `--if-none-match` (`IF_NONE_MATCH`), `--content-type` (`CONTENT_TYPE`), `--content-encoding`
      (`CONTENT_ENCODING`), `--content-language` (`CONTENT_LANGUAGE`), `--content-disposition`
      (`CONTENT_DISPOSITION`), `--cache-control` (`CACHE_CONTROL`), `--expires` (`EXPIRES`), `--metadata`
      (`METADATA`), `--tagging` (`TAGGING`), `--acl` (`ACL`), `--sse` (`SSE`)
    - `sync`: `--delete` (`DELETE`), `--if-match` (`IF_MATCH`)
    - `clean`: `--force` (`FORCE`), `--batch-size` (`BATCH_SIZE`), `--if-match` (`IF_MATCH`)
    - `ls`: `--recursive` (`RECURSIVE`), `--max-depth` (`MAX_DEPTH`), `--sort` (`SORT`), `--reverse` (`REVERSE`),
      `--header` (`HEADER`), `--json` (`JSON`), `--tsv` (`TSV`)
    - `put-object-tagging`, `put-bucket-tagging`, `create-bucket`: `--tagging` (`TAGGING`)
    - `presign --expires-in` (`EXPIRES_IN`), `restore --days` (`DAYS`) and `--tier` (`TIER`), and the policy file
      argument of `put-bucket-policy` (`POLICY`)

  All other options are still read from their environment variables.

#### sync, cp, mv

- An additional checksum (CRC64NVME, full object checksum) is now used by default with Amazon S3. An upload gets a
  CRC64NVME checksum and is verified against it; an S3 source object is verified when it has a comparable full object
  checksum, and one without is transferred without additional verification or warning (so no
  `s3:GetObjectAttributes` is needed). Not used with `--disable-default-checksum`, with
  `--additional-checksum-algorithm`, or with a custom endpoint (`--source-endpoint-url` / `--target-endpoint-url`,
  `AWS_ENDPOINT_URL` / `AWS_ENDPOINT_URL_S3`, or `endpoint_url` in the profile). S3 Express One Zone keeps its own
  default.
- `--disable-additional-checksum-verify` no longer requires `--additional-checksum-algorithm`.

#### sync

- A full object checksum (CRC64NVME) mismatch now fails the sync with an error instead of a warning. A local source
  file modified during the transfer is reported with a warning instead (an error with `--warn-as-error`); its uploaded
  object does not match the source and needs a re-sync.
- With `--server-side-copy`, an object below the multipart threshold is now copied with `x-amz-copy-source-if-match`,
  like the parts of a multipart copy, so a source overwritten in between is skipped with a warning and synced on the
  next run. `--disable-multipart-source-if-match` turns this off, and the skip warning now mentions it.

#### cp, mv

- A checksum mismatch of a local source file modified during the upload is now reported as a modification of the
  source instead of a corruption. The command still fails, and `mv` keeps the source.
- S3-to-S3 with `--enable-additional-checksum` and no `--additional-checksum-algorithm` no longer ends with a warning
  (exit code 3) when the source object has no comparable checksum.
- With `--disable-express-one-zone-additional-checksum`, a copy from a directory bucket to a general purpose bucket
  now gets the default CRC64NVME checksum; add `--disable-default-checksum` to upload without one.

### Underlying libraries

```toml
s3sync = "=1.66.0"
s3util-rs = "=1.13.0"
s3rm-rs = "=1.9.0"
s3ls-rs = "=1.5.0"
```

## [1.11.0] - 2026-12-07

Bug-fix release. We've identified bugs using Fable 5.2 and fixed all major ones. Brings in the bug fixes of s3sync
1.65.0, s3util-rs 1.12.2, s3rm-rs 1.8.0 and s3ls-rs 1.4.3, and fixes `mv`, `batch-run` and `get-object-annotation`.
Contains breaking changes for `batch-run` scripts on Windows and for `clean` Lua filters.

**Upgrade notes:**

- `batch-run` on Windows: a backslash in a script line is now an ordinary character, so native paths such as
  `C:\data\report.csv` can be written as they are (see *Fixed*). **Breaking** for Windows scripts that used POSIX
  escapes: `\\`, `\"` and `\ ` are no longer escapes. `\\` is kept as two backslashes. A quote or a space after a
  backslash keeps its usual role, so `a\ b` is now two words (`a\` and `b`) and `--tagging "a=\"x\""` now sets the
  value `a=\x\`, with no error in either case. A `\"` that leaves a quote unclosed, as in `cp a\"b`, fails with a
  quoting error. Write a path with single backslashes, put a word that contains spaces in quotes, and put a word that
  contains one kind of quote inside the other kind (`--tagging 'a="x"'`). Other platforms are unchanged.
- `clean`: a Lua `filter()` must now return a boolean or `nil` (see *Changed*). **Breaking** for scripts that rely on
  Lua truthiness.
- `mv` between two S3 locations with the same key, when the same bucket is given with two endpoint settings that are
  not written the same way or when either side is an access point ARN or alias, now sends a `HeadObject` request for
  the target and the source before copying. The target credentials need `s3:GetObject` on the target key and
  `s3:ListBucket` on its bucket; without them `mv` exits 1 with "cannot verify that the mv source and target are
  different objects" and copies nothing. The same happens when an object already at the target key cannot be read
  with the command's `--target-sse-c` settings (it is not SSE-C encrypted with the given key, or it is SSE-C
  encrypted and no target key was given). Use `cp`, then `rm`.
- `create-bucket --tagging` now sends `HeadBucket` first, which needs `s3:ListBucket`. It exits 1 without creating or
  tagging anything when the bucket already exists or the check fails.
- `batch-run` stopped by Ctrl-C with lines left unrun now exits 130 instead of 0. With `--streaming` this also applies
  when Ctrl-C arrives after at least one line has been read and before the end of the input; a Ctrl-C before
  any line has been read still exits 0.
- Files downloaded by `sync`, `cp` and `mv`, and the `<OUTFILE>` of `get-object-annotation`, are no longer saved with
  owner-only permissions (mode 0600) on Unix (see *Fixed*): a new file gets the mode of any new file in its directory
  (0644 with the common umask 022), and a replaced file keeps its mode. To keep files private, use a restrictive
  umask such as `umask 077`, or create the file with mode 0600 beforehand. A umask does not change the mode of a file
  that is replaced, and it is not applied to a new file in a directory that has a default ACL.
- `--source-profile` / `--target-profile` now take every setting of the named profile, including `endpoint_url`, and
  `--aws-config-file` / `--aws-shared-credentials-file` are honored without a profile, in every subcommand except
  `sync`, `ls` and `clean`. Requests can therefore go to a different endpoint, or be signed with different
  credentials, than before.
- Option combinations that were accepted and then ignored or misbehaved are now argument errors: in `sync`,
  `--point-in-time` with `--sync-latest-tagging` or `--sync-latest-object-annotations`, `--report-sync-status` with
  `--check-size` or `--check-mtime-and-additional-checksum`, and `--metadata` with a local target; in `cp`/`mv`,
  `--if-none-match` or `--metadata` with a local or stdout target.
- `sync` now pins the reads of a multipart S3 source to the ETag of the first chunk with `If-Match`. With S3-compatible
  storage that rejects `If-Match` on ranged requests, every multipart object is skipped; pass
  `--disable-multipart-source-if-match`.

### Added

#### sync

- Added `--disable-multipart-source-if-match`, to turn off the `If-Match` pinning of multipart source reads (see
  *Fixed*).

### Security

- Updated `serde_json` to `v1.0.157` to address [RUSTSEC-2026-0649](https://rustsec.org/advisories/RUSTSEC-2026-0649) and
  [RUSTSEC-2026-0650](https://rustsec.org/advisories/RUSTSEC-2026-0650).

### Fixed

#### All subcommands except sync, ls and clean

- An S3 path whose bucket part contains user info, a port, or a tab or newline is now rejected with an argument error.
  Previously `s3://staging@prod-bucket/key` and `s3://prod-bucket:9000/key` addressed `prod-bucket`.
- `--source-profile` / `--target-profile` now take every setting from the named profile, read from `--aws-config-file`
  when given. Previously only the credentials and the region did, and `endpoint_url`, `use_fips_endpoint`,
  `use_dualstack_endpoint` and similar settings came from the default profile (or `AWS_PROFILE`), so a request signed
  for one profile could be sent to another profile's endpoint. An explicit `--source-endpoint-url` /
  `--target-endpoint-url` still wins.
- `--aws-config-file` and `--aws-shared-credentials-file` are now honored when no profile is given; previously the
  default credential chain read `~/.aws/config` and `~/.aws/credentials`. When the credentials come from the default
  chain, the region is read from the given config file too (not with access keys or `--*-no-sign-request`).
  Environment variables such as `AWS_ACCESS_KEY_ID` and `AWS_REGION` still take precedence.
- Access point ARNs of every AWS partition (`arn:aws-cn:`, `arn:aws-us-gov:`, ...) and of S3 on Outposts are accepted.

#### sync

- `--delete` no longer deletes target objects that still exist in the S3 source after the source listing failed. The
  deletion stage could start before the listing error was recorded; it now never starts after a failed listing.
- `--delete` no longer deletes target objects when a local source file or directory vanished during the listing or a
  symlink's target was not found. The sync now fails and deletes nothing. With `--filter-exclude-regex` (and without
  `--delete-excluded`) it fails only if it would delete an object under such a path. A source path that is itself a
  symlink is always followed, even with `--ignore-symlinks`. Without `--delete` these are still skipped silently.
- A socket, FIFO or device file in the source is now skipped with a warning instead of a debug log, because the object
  at its key is deleted from the target with `--delete`.
- `--delete` no longer removes files just downloaded from S3, to download them again on the next run, when the source
  prefix has no trailing slash or a key contains `//` (or, on Windows, a backslash). Two S3 keys that are stored in the
  same local file are now reported with a warning.
- An object overwritten during a multipart transfer is no longer spliced from the old and the new content. Parts 2..N
  are read with `If-Match` on the first chunk's ETag; a modified object is skipped with a warning and synced on the
  next run. This also applies to multipart downloads to local storage.
- A source object overwritten after it was listed is no longer synced as a success with the wrong content (a larger
  single-part object was truncated). The downloaded size is compared with the listed size; on a difference the object
  is skipped with a warning (an error with `--warn-as-error`). A source that shrank during a ranged transfer is now
  skipped the same way instead of failing the sync.
- `--point-in-time` now applies the filters (size, mtime, regex, Lua and user-defined) to the version at that time,
  not to every listed version, so a filter can no longer restore an older version or a deleted object.
- `--point-in-time` with `--sync-latest-tagging` or `--sync-latest-object-annotations` is now rejected. The latest
  tagging and annotations were copied instead of those at the point in time.
- With `--enable-versioning` or `--point-in-time`, a source version removed after the listing (e.g. by a lifecycle
  rule) is now skipped with a warning instead of failing the sync.
- Objects are no longer copied again on every run with `--check-etag` and `--sync-latest-tagging` or
  `--sync-latest-object-annotations`.
- An object whose additional checksums match but whose sizes differ is now synced with a warning instead of skipped,
  and reported as a checksum mismatch by `--report-sync-status`.
- An object whose ETags match but whose sizes differ no longer causes a panic ("ETags are same but sizes are
  different."); it is synced with a warning and reported as an ETag mismatch by `--report-sync-status`.
- A newer source object is no longer skipped on every run by `--check-mtime-and-additional-checksum` when either side
  has no additional checksum, or by `--check-mtime-and-etag` when the ETags cannot be compared (e.g. SSE-KMS). It is
  synced if it is newer. `--check-additional-checksum` and `--check-etag` still skip such an object with a warning.
- `--report-sync-status` is now rejected with `--check-size`, where it produced an empty report and exit 0 even when
  objects differed, and with `--check-mtime-and-additional-checksum`, where it reported the ETag.
- The final checksum of an S3 source object is now read with the source object's algorithm, not the target's
  `--additional-checksum-algorithm`. A full-object checksum failed with "failed to get object attributes
  information", and a ranged transfer reported a false mismatch. An S3 target with a different algorithm now skips
  the verification with a warning.
- The "additional checksum algorithm is different from the target storage" warning is no longer reported for every
  object with `--enable-additional-checksum` (or an Express One Zone source) when the S3 target has no
  `--additional-checksum-algorithm`.
- Local files are now hashed through a buffer of at most 8MiB. A whole object was read into memory for a full-object
  checksum or a single-part object verified with `--auto-chunksize`, so a large download could exhaust memory.
- An upload that needs more than 10,000 parts now fails before it starts, with the smallest `--multipart-chunksize`
  that fits, instead of failing after 10,000 parts on every retry. `--auto-chunksize` is not affected.
- After a part of a multipart transfer fails, no further part is started. Previously the failure was noticed only
  once every part had been started. This also applies to multipart downloads to local storage.
- Files downloaded to local storage are no longer always saved with mode 0600 (see *Upgrade notes*). An overwritten
  file keeps its group, or else its group bits are restricted to its "other" bits. If the mode cannot be applied
  (e.g. on a mount that rejects `chmod`), the file is kept with mode 0600 and a warning, instead of failing.
- A named pipe (FIFO) in the local source or at a local target path no longer hangs the sync. Special files are
  skipped as non-regular files without being opened.
- A key not ending in `/` whose local target path is a directory now fails with an error instead of a panic or being
  silently left unsynced.
- A local file name that is not valid UTF-8 no longer causes a panic; it is skipped with a warning (an error with
  `--warn-as-error` or with `--delete` in a local source). With `--max-parallel-listings`, a directory with such a
  name is no longer skipped silently with every file under it.
- A local file whose metadata or ETag cannot be read no longer fails the whole listing without a warning. It is
  skipped with a warning, and fails the sync only with `--warn-as-error` or with `--delete` in a local source.
- Fixed a panic in a local target for a key that consists only of slashes (e.g. `/`).
- Fixed a panic when a local file was removed while it was being listed.
- Fixed a panic when an S3-compatible storage omitted `IsTruncated` from a `ListObjectsV2`, `ListObjectVersions` or
  `GetObjectAttributes` response. An empty later page of object parts no longer discards the parts already
  collected, and a list of parts shorter than the object's part count is now an error instead of producing a wrong
  checksum or chunk layout.
- Fixed a panic with `--auto-chunksize` for a single-part object of 5MiB or more with an additional checksum when its
  final checksum was unknown.
- `--max-delete N` now allows N deletions instead of N-1 (`--max-delete 1` deleted nothing).
- `--metadata` with a local target is now rejected with an argument error instead of being silently ignored.
- A Lua event callback that runs out of memory (`--lua-vm-memory-limit`) no longer causes a panic; a warning is logged.
- A Lua preprocess callback that returns a wrongly typed `upload_metadata` field (e.g. `cache_control = true`) now
  fails the upload of the object with a preprocess error instead of silently clearing that field.
- `--lua-callback-timeout-milliseconds` now applies to the top level of a Lua script, so a long or endless loop there
  no longer hangs the startup.
- `--lua-vm-memory-limit` values above 5GiB are now rejected by the argument check instead of failing later.

#### cp, mv

- `--if-none-match` and `--metadata` are rejected with a local or stdout target. They were ignored, so an existing
  local file was overwritten and `mv` then deleted the source.
- Downloaded files are no longer always saved with mode 0600 (see *Upgrade notes*). An overwritten file keeps its
  group, or else its group bits are reduced to its "other" bits. The file stays 0600 while the download is in
  progress. If the final mode cannot be applied, the file is kept as 0600 and a warning is logged.
- An upload that needs more than 10,000 parts is rejected before it starts, with the smallest `--multipart-chunksize`
  that fits. A stdin upload, whose size is not known in advance, stops with an error at part 10,001 instead of
  sending it.
- After a part of a multipart upload (including stdin and `--auto-chunksize` uploads) or download fails, no further
  parts are started, and a stdin upload stops at once even while it is waiting for input.
- A Ctrl-C that arrives while a part is waiting for a free upload slot no longer starts that part.
- Verifying a local file now reads it in 1MiB pieces instead of loading a whole part, or the whole file, into memory.
- Copies from an Express One Zone directory bucket to a general purpose bucket are now verified with a full-object
  `CRC64NVME` checksum instead of ending with a warning. `--additional-checksum-algorithm` still selects another
  algorithm, and `--disable-express-one-zone-additional-checksum` turns this off.
- S3-to-S3 copies between a general purpose bucket and an Express One Zone directory bucket no longer request the
  source's storage class, which the target rejected. The target bucket's default class is used; between buckets of
  the same type the source's class is still kept, and `--storage-class` still takes precedence.
- `--server-side-copy` from an access point given as an ARN now sends the copy source as
  `<access point ARN>/object/<key>`, as S3 requires (through the outpost for S3 on Outposts). S3 rejected the copy.

#### mv

- `mv` no longer copies an object onto itself and then deletes it when source and target name the same object through
  two spellings of one endpoint or through an access point.

#### create-bucket

- `--tagging` now refuses a bucket that already exists. In `us-east-1`, `CreateBucket` succeeds for a bucket the
  caller already owns, and the following `PutBucketTagging` replaced its whole tag set. The check is a `HeadBucket`
  request before `CreateBucket`, so a bucket that another process creates between the two can still have its tags
  replaced. With `--if-not-exists`, an existing bucket is still skipped with exit 0.

#### get-object-annotation

- On Unix, `<OUTFILE>` was always saved with mode 0600, whatever the umask and whatever the mode of the file it
  replaced. A new file now gets the mode of any new file in that directory (0666 restricted by the umask). A replaced
  regular file keeps its permission bits and, when possible, its group; setuid, setgid and sticky bits are dropped.
  The temporary file stays 0600 until the payload is written and verified. If the mode cannot be worked out or
  applied, a warning is logged and the file is saved with mode 0600.
- ACLs are not supported. The ACL of a replaced file is not copied, and its permission bits are applied as they are,
  so where an ACL is involved (on the replaced file, or inherited from a default ACL of the directory) the new file
  can be accessible to users or groups that could not access the old one.

#### clean

- After Ctrl-C, `--max-delete` or a fatal error in another worker, `clean` no longer issues `DeleteObject` fallback
  retries or waits out the retry interval. Objects whose fallback was cancelled are reported as failed. A fallback
  request already in flight is waited for at most 1 second and then abandoned (S3 may still carry it out).
- `clean` now waits until every stage has recorded its result before choosing its exit code. Previously an error from
  a stage that had just failed could be missed, and the `PIPELINE_ERROR` event skipped.
- After a cancellation, a stage that is still running 3 seconds later (a listing request in retry backoff, a stalled
  `DeleteObjects` request, a blocked filter or event callback) is aborted, and the run ends with a warning (an error
  with `--warn-as-error`) because its statistics and events may be incomplete. Ctrl-C still exits 130. Objects of a
  `DeleteObjects` request that had not returned by then can be deleted without being counted.
- A filter or event callback that blocks its thread beyond that cannot be interrupted and runs on until it returns;
  `clean` does not wait for it. While it holds the event callback, the `PIPELINE_ERROR`, `DELETE_CANCEL`,
  `PIPELINE_END` and `STATS_REPORT` events are dropped if they cannot be delivered within a further 3 seconds.
- `--json-tracing` can now be combined with `--dry-run`. It required `--force`, which conflicts with `--dry-run`.

#### ls

- Ctrl-C now interrupts a list request that is already in flight. A stalled connection could not be interrupted, and
  a request in retry backoff delayed shutdown until all attempts had finished.

#### batch-run

- An interrupted run no longer exits 0 when lines were left unrun. The exception is a `--streaming` run interrupted
  before it has read any line, which exits 0.
- [Breaking change] On Windows, native paths in a script no longer lose their backslashes.
- After Ctrl-C, one more line could occasionally start: a line that Ctrl-C had cut short could finish before
  `batch-run` itself had registered the interrupt, and the next line was then run in full. A line that ends with
  exit code 130 now stops the run itself.

### Changed

- [Breaking change] `clean`: a Lua `filter()` (`--filter-callback-lua-script`) must now return a boolean or `nil`.
  Lua treats every value except `nil` and `false` as true, so a script that returned `0` or `"false"` to keep an
  object deleted it. Any other value now stops the run with exit code 1; `nil` still keeps the object. For example,
  `return string.find(obj.key, "%.tmp$")` becomes `return string.find(obj.key, "%.tmp$") ~= nil`. Objects selected
  before the first bad return value may already be deleted, so check an updated script with `--dry-run` first.
- `sync --delete`: a local target directory or file that cannot be read is skipped with a warning again (an error with
  `--warn-as-error`), as before 1.10.0. Only the source listing decides what is deleted.
- s3sync `v1.64.1 -> v1.65.0`
- s3util-rs `v1.12.1 -> v1.12.2`
- s3rm-rs `v1.7.2 -> v1.8.0`
- s3ls-rs `v1.4.2 -> v1.4.3`
- aws-sdk-s3 `v1.161.0 -> v1.163.0`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.65.0"
s3util-rs = "=1.12.2"
s3rm-rs = "=1.8.0"
s3ls-rs = "=1.4.3"
```

## [1.10.0] - 2026-11-28

Adds the `MD5`, `SHA512`, `XXHASH128`, `XXHASH3` and `XXHASH64` additional checksum algorithms and brings in the bug
fixes of the underlying libraries.

**Upgrade notes:**

- `sync`: the prefix of an S3 path is now used exactly as given (see *Fixed*). Scripts that relied on `%20` being
  decoded, on `?`/`#` cutting the prefix short, or on `.`/`..` being collapsed now address a different key.
- `cp`/`mv` between S3 buckets may send one extra `GetObjectTagging` request per untagged object. If the tags cannot
  be read, `cp` exits 3 and `mv` fails before copying; pass `--disable-tagging` or `--tagging` to proceed.
- `cp`/`mv` now fail when the source S3 object is overwritten during the transfer, and reject a local source that is
  not a regular file.
- `clean` against an S3-compatible store that omits `Deleted` entries from `DeleteObjects` responses now reports
  those objects as failed (exit 3).
- Building from source now requires Rust 1.100.0 or later.

### Added

#### sync, cp, mv

- Added `MD5`, `SHA512`, `XXHASH128`, `XXHASH3` and `XXHASH64` to `--additional-checksum-algorithm` (and to `sync`'s
  `--check-additional-checksum` and `--check-mtime-and-additional-checksum`). Like `SHA1`/`SHA256`, a multipart
  upload gets a composite checksum and they cannot be combined with `--full-object-checksum`.
- `cp`/`mv` downloads with `--enable-additional-checksum` now verify these checksums on the source object.
  Previously such a checksum was ignored.

### Security

- Updated `url` to `v2.5.9` to address [RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592).

### Fixed

#### All subcommands

- `?` or `#` directly after the bucket name (e.g. `s3://bucket?x`) is now rejected with an argument error.
  Previously it was dropped, passed to S3 as part of the bucket name, or silently addressed a different key,
  depending on the subcommand.
- Argument errors detected after parsing (for example `s7cmd sync` with no arguments) are now formatted against the
  subcommand: they end with a newline and show its usage line.

#### sync

- The prefix of an S3 path is now used exactly as given, because any UTF-8 string is a valid S3 key: `?` and `#` are
  part of the prefix, percent escapes are not decoded, and `.`/`..` segments are not collapsed. Previously the path
  was parsed as a URL, so a different key could be addressed silently.
- `--delete` no longer deletes target objects that still exist in a local source that could not be read (e.g.
  permission denied). Such a directory or file was skipped with a warning and its objects were treated as removed;
  with `--delete` it is now an error and nothing is deleted.
- `--if-match` is no longer ignored for single-part objects with `--server-side-copy`.
- `--metadata` no longer discards the origin metadata added by `--enable-versioning` and
  `--put-last-modified-metadata`. With `--enable-versioning` this caused the same versions to be synced on every run.
- `--force-retry-count` now applies to timeouts and connection errors in multipart upload requests and `CopyObject`.
- The remaining parts of a multipart upload are now stopped as soon as one part fails.
- Fixed false mismatches with `--check-etag --auto-chunksize` and with `--check-additional-checksum` for objects
  uploaded in a single part whose local file is not smaller than the multipart threshold. Such objects were treated
  as modified.
- Fixed panics with `--enable-versioning` (a sync warning, or a delete marker reaching the Lua filter callback, also
  with `--point-in-time`) and when a ranged `GetObject` for a later part failed during a multipart download.
- Objects synced from S3 to local storage are no longer counted as skipped when a preprocess callback is registered.
- `--max-parallel-listings` now lists local subdirectories concurrently.

#### cp, mv

- S3-to-S3 copies no longer silently drop the source object's tags when the caller cannot read them. When
  `HeadObject` returns no tag count, the tags are read with `GetObjectTagging`; if that fails, `cp` copies without
  tags and exits 3, and `mv` fails before copying anything.
- A transfer now fails when the source S3 object is overwritten while it is being copied, instead of copying a mix
  of the old and new objects. For `mv`, the source is not deleted.
- A local source that is not a regular file (a pipe or FIFO, a socket, a device, or a file that reports 0 bytes but
  returns data, such as a `/proc` file) is now rejected. Previously an empty object was uploaded and `mv` deleted
  the source. Read such input from stdin instead (`... | s7cmd cp - s3://...`).
- `cp - s3://...` no longer uploads a truncated object when interrupted with Ctrl+C, and now stops on Ctrl+C while
  it is waiting for input.
- When one part of a multipart upload fails or the transfer is cancelled, the other part uploads are stopped before
  the upload is aborted, so no part stays stored under the aborted upload ID.
- `--rate-limit-bandwidth` now applies to the whole of a multipart upload, not only the first part.
- An S3-to-S3 copy of a single-part source with an additional checksum that is uploaded as multipart is now a
  chunk-size warning (exit 3) instead of a checksum mismatch error.
- `--metadata` no longer discards the metadata added by `--put-last-modified-metadata`.
- A local path containing `:` (e.g. `report:2024.txt`) is no longer rejected as a URL with an unknown scheme.

#### clean

- A malformed `DeleteObjects` response from an S3-compatible store can no longer cause a retry to delete a key that
  was not selected, and a retry for a versioned object no longer falls back to an unversioned delete.
- An object whose outcome a `DeleteObjects` response does not determine is now recorded as a failure (error code
  `NotReported` or `Ambiguous`, exit 3) instead of being treated as processed.

#### put-bucket-replication, get-bucket-replication

- The `Not` filter and `Destination.EncryptionConfiguration.UseSourceMultiRegionKey` are now accepted and printed.
  Passing the output of `get-bucket-replication` to `put-bucket-replication` silently removed these settings.

#### get-object-annotation

- A `SHA512`, `MD5`, `XXHASH128`, `XXHASH3` or `XXHASH64` checksum returned with the payload is now verified.
  Previously the command exited 1 without writing the payload.

#### put-bucket-versioning, put-bucket-request-payment, put-bucket-accelerate-configuration

- Errors for the state flags now show `Usage: s7cmd <subcommand>` instead of `Usage: s3util-rs ...`.

#### batch-run

- A UTF-8 BOM at the start of the script is now stripped from the first line in read-all, `--streaming` and
  `--check-format` modes.
- With `--streaming`, a script read error (for example invalid UTF-8) now always exits with 1, including when the
  lines run before it exited 0, 3, 4, 130 (interrupted) or 101 (a line panicked). A read error reached after
  `--max-errors` has already ended the run is shown as a warning and does not change the exit code.
- With `--streaming` on an input that never ends (stdin or a FIFO), `--max-errors` and Ctrl-C now stop the run
  promptly instead of waiting forever for the next line. In parallel mode, no new lines are started after the error
  threshold is reached.
- A second Ctrl-C now force-quits with exit code 130.
- A single Ctrl-C now ends a `--streaming` run that is waiting to open a FIFO with no writer (exit code 0, as for any
  idle interrupted run); previously a second press was needed.

### Changed

- Removed the per-subcommand `--version` flag inherited from the underlying libraries (for `sync`, `ls` and `clean` it
  reported the engine crate's version rather than s7cmd's). Use `s7cmd --version`.
- Documented in the help text that size suffixes are case-sensitive: a suffix ending in a lowercase `b` means bits,
  not bytes (e.g. `8mb` is 1MB). The behavior is unchanged.
- Moved the minimum publish age for dependency resolution from `.cargo/min-publish-age.toml` to
  `.cargo/config.toml`.
- s3sync `v1.63.0 -> v1.64.1`
- s3util-rs `v1.11.0 -> v1.12.1`
- s3rm-rs `v1.7.0 -> v1.7.2`
- s3ls-rs `v1.4.0 -> v1.4.2`
- aws-sdk-s3 `v1.161.0` (unchanged)
- MSRV `1.99.0 -> 1.100.0`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.64.1"
s3util-rs = "=1.12.1"
s3rm-rs = "=1.7.2"
s3ls-rs = "=1.4.2"
```

## [1.9.0] - 2026-11-22

Update for the end of life (EOL) of the `chrono` crate and Lua 5.4.

**Upgrade notes:**

- Timestamp options now accept only strict RFC 3339 (see *Changed*). Scripts passing forms such as
  `2023-02-19T12:00:00+0900` or `2023-02-19T12:00:00 UTC` must switch to `2023-02-19T12:00:00+09:00` or
  `2023-02-19T12:00:00Z` respectively.
- `sync` and `clean` Lua callback scripts now run on Lua 5.5 and may need updating.
- Building from source now requires Rust 1.99.0 or later.

### Security

#### All subcommands

- Replaced the unmaintained `chrono` crate with `time`
  ([RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543)), both in the underlying libraries and as a
  direct dependency of s7cmd.
- Updated `libz-sys` to `v1.1.33` to address
  [RUSTSEC-2026-0544](https://rustsec.org/advisories/RUSTSEC-2026-0544).
- Shortened the minimum publish age for dependency resolution (`.cargo/min-publish-age.toml`) from 7 days to 3 days
  so that security fixes in dependencies can be adopted sooner.

### Changed

- Renamed the `restore-object` subcommand to `restore`. `restore-object` is still accepted as an alias for backward
  compatibility.
- s3sync `v1.62.5 -> v1.63.0`
- s3util-rs `v1.10.7 -> v1.11.0`
- s3rm-rs `v1.6.6 -> v1.7.0`
- s3ls-rs `v1.3.6 -> v1.4.0`
- aws-sdk-s3 `v1.157.0 -> v1.161.0`
- MSRV `1.94.1 -> 1.99.0`
- Updated other dependencies

#### sync, clean, ls

- [Breaking change] `--filter-mtime-before` and `--filter-mtime-after` (and, for `sync`, `--point-in-time` and
  `--expires`), together with their environment variables, now accept only strict RFC 3339 timestamps. Inputs that
  were previously accepted, such as an offset without a colon (`2023-02-19T12:00:00+0900`), a ` UTC` suffix
  (`2023-02-19T12:00:00 UTC`) or leading whitespace, are now rejected with an argument error. A leap second (`:60`)
  is accepted only at 23:59 UTC on the last day of a month and is treated as `23:59:59.999999999`; elsewhere it is
  rejected. Standard RFC 3339 timestamps such as `2023-02-19T12:00:00Z` and `2023-02-19T12:00:00+09:00` work as
  before.

#### sync, clean

- [Breaking change] The embedded Lua engine is now Lua 5.5 (previously Lua 5.4, which has reached end of life). Lua
  5.5 is not fully compatible with Lua 5.4 (for example, `for` loop control variables are now read-only, and `global`
  is now a reserved word), so existing `--filter-callback-lua-script` / `--event-callback-lua-script` scripts may need
  to be updated. See [Incompatibilities with the Previous Version](https://www.lua.org/manual/5.5/manual.html#8) in
  the Lua 5.5 manual.

#### cp, mv

- [Breaking change] `--expires` (and `EXPIRES`) now accepts only strict RFC 3339 timestamps; an offset without a colon
  (`2023-02-19T12:00:00+0900`) and a leap second (`23:59:60`) are now rejected with an argument error. A value outside
  `0001-01-01T00:00:00Z`..`9999-12-31T23:59:59Z` (after conversion to UTC) is now rejected at argument parsing instead
  of failing the upload.

#### put-bucket-lifecycle-configuration

- [Breaking change] A lifecycle `Date` written as an RFC 2822 date with a year before 1900
  (`Mon, 01 Jan 1800 00:00:00 GMT`) is now rejected. The ISO 8601 spelling of the same date is still accepted.

#### ls

- Listing output is unchanged, including `--show-local-time`. An object, version or delete marker whose
  `LastModified` falls outside years -9999 to 9999 is now skipped with a warning, and a bucket whose `CreationDate`
  falls outside that range is listed without a creation date.

### Underlying libraries

```toml
s3sync = "=1.63.0"
s3util-rs = "=1.11.0"
s3rm-rs = "=1.7.0"
s3ls-rs = "=1.4.0"
```

## [1.8.7] - 2026-11-15

Security and bug-fix release: dependency advisories remediated, plus JSON input and output fixes from s3util-rs.

### Security

#### All subcommands

- Bump `rustls-webpki` `v0.103.15 -> v0.103.16` for [RUSTSEC-2026-0382](https://rustsec.org/advisories/RUSTSEC-2026-0382)
  (CVE-2026-111943). TLS certificate verification could accept chains through the distrusted emSign intermediates,
  whose private keys are public. The related [RUSTSEC-2026-0381](https://rustsec.org/advisories/RUSTSEC-2026-0381)
  (`webpki-roots` `v1.0.9 -> v1.0.11`) affects only the test suite.
- Bump `crypto-bigint` `v0.5.5 -> v0.7.10` (via `aws-sigv4` `v1.6.0 -> v1.6.4`) and `ctutils` `v0.4.3 -> v0.4.8` for
  [RUSTSEC-2026-0387](https://rustsec.org/advisories/RUSTSEC-2026-0387) and
  [RUSTSEC-2026-0385](https://rustsec.org/advisories/RUSTSEC-2026-0385): constant-time operations used by SigV4a
  signing could branch on secret values (timing side channel). No practical attack is known.
- Bump `tokio` `v1.53.2 -> v1.54.1` for [RUSTSEC-2026-0386](https://rustsec.org/advisories/RUSTSEC-2026-0386), an
  I/O-safety issue in `AsyncFd` constructors. s7cmd does not use `AsyncFd`.
- Bump `libz-sys` `v1.1.29 -> v1.1.32` for [RUSTSEC-2026-0418](https://rustsec.org/advisories/RUSTSEC-2026-0418): its
  build script wrote the full build environment, including any secrets, under `target/`. Affects only building s7cmd
  from source (e.g. `cargo install`); prebuilt binaries are unaffected.
- Remove the unmaintained `pin-utils` crate ([RUSTSEC-2026-0441](https://rustsec.org/advisories/RUSTSEC-2026-0441))
  by updating `aws-smithy-runtime` to `v1.16.2`.

### Fixed

#### s3util-rs

- `head-object` now emits `ObjectLockEventHold`, `ObjectLockEventHoldDurationDays` and
  `ObjectLockEventHoldDurationYears` when S3 returns them; an object under an event hold was previously shown as having
  none.
- `list-object-annotations` now emits each entry's `ReplicationStatus` (`null` when absent).
- `get-bucket-policy --policy-only` now prints the stored policy re-indented but otherwise verbatim. Previously keys
  were sorted, duplicate keys collapsed and numbers re-spelled (`1.50` became `1.5`).
- `put-bucket-replication` and `put-bucket-notification-configuration` now accept members that are optional in the S3
  model (`DeleteMarkerReplication.Status`, `ReplicationTimeValue.Minutes`, `FilterRule.Name`/`Value`), so
  `get-bucket-replication` output can be fed back in.
- `put-bucket-lifecycle-configuration` no longer panics on a leap-second `Date` (it is now an ordinary error), and
  accepts the other `Date` spellings the AWS CLI accepts (ISO 8601 without seconds/minutes, comma decimals, RFC 2822,
  Unix epoch seconds).
- The eight `put-*` commands that read a JSON document now accept a duplicate object key (last occurrence wins), as the
  AWS CLI does, instead of failing with `duplicate field`.

### Changed

- s3sync `v1.62.4 -> v1.62.5`
- s3util-rs `v1.10.6 -> v1.10.7`
- s3rm-rs `v1.6.5 -> v1.6.6`
- s3ls-rs `v1.3.5 -> v1.3.6`
- aws-sdk-s3 `v1.152.0 -> v1.157.0`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.62.5"
s3util-rs = "=1.10.7"
s3rm-rs = "=1.6.6"
s3ls-rs = "=1.3.6"
```

## [1.8.6] - 2026-10-17

Monthly update. This release only updates the underlying libraries and dependencies; there are no functional
changes.

### Security

#### All subcommands

- Bump `rustls` `v0.23.45 -> v0.23.46` to address [RUSTSEC-2026-0349](https://rustsec.org/advisories/RUSTSEC-2026-0349)
  (GHSA-w44r-93j7-qv28). `rustls` recorded the key-exchange group from a server's unauthenticated ServerHello and
  reused it for later connections to the same server name, so a network attacker could silently downgrade s7cmd's
  subsequent TLS connections to S3 and other AWS endpoints from the post-quantum hybrid X25519MLKEM768 exchange to
  classical X25519. The impact is loss of post-quantum confidentiality on those connections; there is no key compromise
  or authentication bypass. Transitive dependency (pulled in via the AWS SDK's HTTPS client); `Cargo.lock`-only, with
  no public API or behavior change. All four underlying libraries carry the same fix.

### Changed

- s3sync `v1.62.3 -> v1.62.4`
- s3util-rs `v1.10.5 -> v1.10.6`
- s3rm-rs `v1.6.4 -> v1.6.5`
- s3ls-rs `v1.3.4 -> v1.3.5`
- aws-sdk-s3 `v1.146.1 -> v1.152.0`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.62.4"
s3util-rs = "=1.10.6"
s3rm-rs = "=1.6.5"
s3ls-rs = "=1.3.5"
```

## [1.8.5] - 2026-09-26

Bug-fix release. Carries one pinned-library bump and no other dependency changes.

### Fixed

#### get-object-annotation

- `get-object-annotation <BUCKET>/<KEY> -` could exit 0 while delivering nothing. stdout is a `LineWriter`, so a
  payload whose tail contains no newline stayed buffered: `write_all` returned `Ok` even when the reader of the pipe
  was already gone, and the error from the exit-time flush was discarded. Only payloads large enough to escape the
  buffer, or ending in a newline, failed loudly. The payload is now flushed explicitly before success is reported, so
  a lost payload exits non-zero with a write error. Unlike report output, a vanished reader is not treated as benign
  here, because it means lost object bytes.
- This did not affect normal use: it required stdout to be failing already — a closed descriptor, or a pipe whose
  reader had exited — together with a payload small enough to fit stdout's 1 KiB line buffer with no newline in it, so
  that no write ever reached the operating system. With a reader still present, or with a file as `<OUTFILE>`, the
  payload was delivered correctly. The fix changes only how the failure is reported, never the success path.

### Changed

- Corrected the README's `batch-run` execution-modes table, which claimed the default mode catches bad lines before
  any line runs. A line that can't be parsed or validated fails with exit 2 when execution reaches it, so the lines
  before it still run; `--check-format` checks a script without running it. No behavior change.
- s3util-rs `v1.10.4 -> v1.10.5`. That release is the same stdout-flush fix, applied to s3util-rs's own
  `get-object-annotation` binary. s7cmd runs its vendored copy of that code rather than the library's binary, so the
  bump changes no s7cmd behavior on its own; it exists so the vendored file stops diverging from upstream, and the
  divergence note has been dropped from its vendor header.
- No other dependencies updated; `aws-sdk-s3` unchanged at `v1.146.1`

### Underlying libraries

```toml
s3sync = "=1.62.3"
s3util-rs = "=1.10.5"
s3rm-rs = "=1.6.4"
s3ls-rs = "=1.3.4"
```

## [1.8.4] - 2026-09-22

Documentation and support policy release. No code changes.

### Changed

- S3-compatible storage (MinIO, Cloudflare R2, Backblaze B2, Wasabi, Ceph RGW, and similar) is now documented as
  supported on a **best-effort basis** rather than strictly as-is with no support, and Amazon S3 as the *primary*
  platform rather than the only supported one. Bug reports about such services are now welcome at lower priority.
  Amazon S3 remains the only platform in the test matrix.
- Questions and usage help now belong in
  [Discussions (Q&A)](https://github.com/nidor1998/s7cmd/discussions/categories/q-a) instead of being closed. The
  bug report template's required prerequisites are cut from eight checkboxes to three.
- Removed the README Non-Goals and "Intended Audience and Issue Tracker Scope" sections. Maintenance Model now
  states the dependency update policy: roughly monthly, sooner when a security advisory requires it.
- s3sync `v1.62.2 -> v1.62.3`
- s3util-rs `v1.10.3 -> v1.10.4`
- s3rm-rs `v1.6.3 -> v1.6.4`
- s3ls-rs `v1.3.3 -> v1.3.4`
- No other dependencies updated; `aws-sdk-s3` unchanged at `v1.146.1`

### Underlying libraries

```toml
s3sync = "=1.62.3"
s3util-rs = "=1.10.4"
s3rm-rs = "=1.6.4"
s3ls-rs = "=1.3.4"
```

## [1.8.3] - 2026-09-19

Monthly update.

Dependency refresh. All four pinned libraries move to their latest patch releases, each of which is itself a
dependency-only update: none of them changes the behavior, options, or output of any s7cmd subcommand, and no
vendored code needed porting. The release carries the remediation of RUSTSEC-2026-0285 in the transitive `rustls`
dependency and moves the AWS SDK to `aws-sdk-s3` v1.146.1.

### Security

- Updated the transitive `rustls` dependency to `v0.23.45`, remediating
  [RUSTSEC-2026-0285](https://rustsec.org/advisories/RUSTSEC-2026-0285) ("TLS 1.3 handshake messages incorrectly
  accepted across encryption level boundaries"). `rustls` is the TLS implementation behind every connection s7cmd
  opens to Amazon S3, through the AWS SDK's HTTP client. Affected versions accepted TLS 1.3 handshake messages sent
  at the wrong encryption level when they followed a key-changing message in the same record — for example a
  plaintext `EncryptedExtensions` packed into the same record as the `ServerHello` — where RFC 8446 requires the
  connection to be terminated with an `unexpected_message` alert. The handshake transcript is still authenticated,
  so an attacker on the network path cannot use this to alter or complete a handshake; the practical effect is that
  a peer could send handshake messages in plaintext that should have been encrypted without rustls rejecting the
  connection. The advisory is rated low severity upstream. Cargo.lock-only, no public API or behavior change.
- Dependency updates are now resolved under a minimum publish age, as a mitigation against Rust supply chain attacks
  that land as a freshly published version of an existing crate — the kind of attack seen against the `arrayref`
  crate. The new `.cargo/min-publish-age.toml` sets `global-min-publish-age = "7 days"`, so a dependency refresh
  skips any crate version published in the last week, giving the ecosystem time to notice and yank a hijacked
  release before it can reach a s7cmd build. The setting is honoured by nightly Cargo and is inert on stable, which
  is why it lives in its own config file rather than `.cargo/config.toml`. The same measure has been adopted across
  s3sync, s3util-rs, s3rm-rs, and s3ls-rs, so the dependency graph each library ships with is resolved under the
  same rule. This affects only how `Cargo.lock` is produced for a release; no s7cmd behavior, option, or output
  changes.

### Changed

- s3sync `v1.62.1 -> v1.62.2`
- s3util-rs `v1.10.2 -> v1.10.3`
- s3rm-rs `v1.6.2 -> v1.6.3`
- s3ls-rs `v1.3.2 -> v1.3.3`
- aws-sdk-s3 `v1.143.0 -> v1.146.1`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.62.2"
s3util-rs = "=1.10.3"
s3rm-rs = "=1.6.3"
s3ls-rs = "=1.3.3"
```

## [1.8.2] - 2026-08-22

Monthly update.

Bug-fix release. All four pinned libraries move to their latest patch releases. The visible changes come from
s3util-rs: the object-annotation subcommands now report every checksum and pagination key S3 returns, and
`put-bucket-lifecycle-configuration` accepts the full ISO 8601 `Date` syntax instead of only its RFC 3339 subset.
The release also carries the remediation of RUSTSEC-2026-0258 in the transitive `h2` dependency.

### Security

- Updated the transitive `h2` dependency to `v0.4.18`, remediating
  [RUSTSEC-2026-0258](https://rustsec.org/advisories/RUSTSEC-2026-0258) ("h2 unbounded empty DATA frames"). `h2`
  reaches s7cmd through `hyper`, which the AWS SDK's HTTP client uses for the HTTP/2 connections it opens to Amazon
  S3. Affected versions of `h2` accepted and queued empty HTTP/2 DATA frames without any limit, so a peer that
  streamed them at a connection whose streams were not being actively drained could drive unbounded memory growth in
  the client, or a panic if the queued length overflowed. Reaching that state requires a hostile or compromised
  endpoint on the other side of the connection, which makes the practical exposure for s7cmd talking to Amazon S3
  low, and the advisory is rated low severity upstream. Cargo.lock-only, no public API or behavior change.

### Fixed

#### put-object-annotation, get-object-annotation

- The JSON report omitted most of the checksums S3 can return. `put-object-annotation` emitted only
  `ChecksumCRC64NVME`, dropping the other nine `x-amz-checksum-*` values, and `get-object-annotation` omitted
  `ChecksumSHA512`, `ChecksumMD5`, `ChecksumXXHASH64`, `ChecksumXXHASH3`, and `ChecksumXXHASH128` — the algorithms
  that cannot be recomputed locally, which s7cmd already detects and reports on elsewhere. An annotation written by
  another client under one of those algorithms therefore showed no checksum in the report. Both commands now emit
  every checksum S3 returns, matching what `head-object` has always done. Only the JSON report changes; the
  integrity verification both commands perform is unaffected.

#### list-object-annotations

- The JSON report omitted `MaxAnnotationResults` and `ContinuationToken`. Both are returned by S3, and without them
  a caller that sees `IsTruncated: true` cannot tell what page size was in effect or which token produced the page
  it is holding. Both keys are now emitted, as explicit `null` when absent — matching how the report already treats
  `AnnotationPrefix`, `ObjectVersionId`, `RequestCharged`, and `NextContinuationToken`.

#### put-bucket-lifecycle-configuration

- `Date` values that are valid ISO 8601 and accepted by `aws s3api` were rejected. S3 documents the Lifecycle
  `Expiration`/`Transition` `Date` as ISO 8601, but only the RFC 3339 subset of it was accepted, so the basic format
  (`20300102T030405Z`, `20300102`), offsets written without a colon (`+0900`) or as hours only (`+09`), and a
  date-time carrying no offset at all (`2030-01-02T03:04:05`, read as UTC) all failed with
  `invalid ISO 8601 timestamp`. All are now accepted and normalised to UTC. Validation is otherwise unchanged:
  malformed values such as `2030-1-2`, and well-shaped but impossible ones such as `20301301` or `20300230T000000Z`,
  are still rejected — and the error message now shows examples of the shapes that are accepted.

### Changed

- s3sync `v1.62.0 -> v1.62.1`
- s3util-rs `v1.10.1 -> v1.10.2`
- s3rm-rs `v1.6.1 -> v1.6.2`
- s3ls-rs `v1.3.1 -> v1.3.2`
- aws-sdk-s3 `v1.140.0 -> v1.143.0`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.62.1"
s3util-rs = "=1.10.2"
s3rm-rs = "=1.6.2"
s3ls-rs = "=1.3.2"
```

## [1.8.1] - 2026-08-08

Bug-fix release. Command-line validation error messages are now always terminated with a newline; previously some
were printed without one, leaving the next shell prompt on the same line as the error text. The three library pins
move to the upstream releases of the same fix.

### Fixed

#### sync, ls, clean, cp, mv, rename

- Config-validation error messages (the exit-2 failures raised after clap parsing succeeds, e.g.
  `error: --recursive is not valid for bucket listing` from `ls -r`, or
  `error: source S3 URL ending in '/' is not supported: ...` from `cp`) now end with exactly one newline.
  These messages are printed through `clap::Error::raw`, which writes the message verbatim without appending a
  newline, so the shell prompt previously landed on the same line as the error. Message texts and exit codes are
  unchanged; messages that already carried a trailing newline are normalized to a single one.

### Changed

- s3util-rs `v1.10.0 -> v1.10.1`
- s3rm-rs `v1.6.0 -> v1.6.1`
- s3ls-rs `v1.3.0 -> v1.3.1`

These are the upstream releases of the same trailing-newline fix for the standalone `s3util`, `s3rm`, and `s3ls`
binaries. The fixes live in the upstream binary frontends, whose error-printing paths s7cmd replaces with its own
dispatch layer (fixed here directly), so the pin bumps change no s7cmd behavior on their own. No other
dependencies were updated.

### Underlying libraries

```toml
s3sync = "=1.62.0"
s3util-rs = "=1.10.1"
s3rm-rs = "=1.6.1"
s3ls-rs = "=1.3.1"
```

## [1.8.0] - 2026-08-08

Bug-fix release, taken as a minor version because the fix changes an observable exit code. All four underlying
libraries shipped the same SIGINT exit-code fix upstream, and their pins move to those releases (see **Changed**);
the fix also lands in s7cmd's vendored command frontends. Pre-built binaries for Windows on ARM return with this
release (see **Added**).

**Upgrade notes:**

- [Breaking change] `sync`, `ls`, and `clean` runs interrupted by Ctrl+C (SIGINT) now exit with code `130`.
  Previously an interrupted `ls` or `clean` exited `0`, and an interrupted `sync` exited `0`, `1`, or `3`
  depending on what the aborted run had recorded. Scripts and automation that test the exit status should treat
  `130` as user interruption rather than success — and, for `sync`, no longer expect an interrupted run to
  surface as `1` or `3`.

### Added

- Pre-built binaries for Windows on ARM (`aarch64-pc-windows-msvc`). The `windows-11-arm` runner is restored to CI
  (build and test) and to the release workflow, which now publishes a `windows-aarch64` artifact alongside the
  existing platforms. The runner had been dropped in 0.1.1 while the `LNK1322` (Cortex-A53 erratum #843419) build
  failure was unresolved; that failure no longer occurs.

### Fixed

#### sync / ls / clean

- [Breaking change] A run interrupted by Ctrl+C (SIGINT) now exits with code 130 (128 + SIGINT, the conventional
  shell encoding for termination by signal). Previously an interrupted `ls` or `clean` exited 0 —
  indistinguishable from a successful run — while an interrupted `sync` exited 0, 1, or 3 depending on what the
  aborted shutdown had recorded, and the interruption exit code was inconsistent across subcommands (`cp` and
  `mv` already exited 130). The Ctrl+C handler records the signal in a process-global flag before cancelling the
  pipeline, and the frontend checks it once the pipeline has stopped — the interruption takes precedence over
  whatever the forced shutdown recorded, so in particular a Ctrl+C'd `clean` that had already collected genuine
  deletion errors no longer exits 0. Uninterrupted runs are unchanged, and so is `clean`'s confirmation prompt,
  where Ctrl+C still terminates the process immediately through the default OS handler. 

#### cp / mv

- A `cp`/`mv` interrupted by Ctrl+C (SIGINT) now always exits with code 130. Most interrupted runs already did,
  but when the forced shutdown itself surfaced a non-cancellation error — for example a body read that failed
  only after the signal arrived — the run was misreported as a transfer failure (`copy failed.`, exit 1). Ctrl+C
  now takes precedence over any error produced by the shutdown it triggered (ported from s3util-rs 1.10.0).
  Uninterrupted runs are unaffected, a worker failure that cancels the pipeline without a SIGINT is still
  reported as a failure (exit 1), and an interrupted `mv` still never deletes the source object.

#### batch-run

- A Ctrl+C'd `sync`, `ls`, or `clean` line inside a batch is now bucketed `skipped (exit 130)` — matching `cp` and
  `mv` — where it was previously bucketed by whatever exit code the interrupted run happened to produce:
  `succeeded` for `ls`, `clean`, and most `sync` lines, but `failures` or `warnings` for a `sync` whose aborted
  shutdown had recorded errors or warnings. The engines return the interruption code instead of exiting the
  process, so batch-run itself keeps running exactly as before; the batch exit code follows the existing severity
  ranking, under which an interrupted batch with no other failures exits 130.

### Changed

- s3sync `v1.61.2 -> v1.62.0`
- s3util-rs `v1.9.2 -> v1.10.0`
- s3rm-rs `v1.5.2 -> v1.6.0`
- s3ls-rs `v1.2.2 -> v1.3.0`

These are the upstream releases of the same SIGINT exit-code fix: s3rm-rs 1.6.0 and s3ls-rs 1.3.0 ship the fix
the vendored frontends port, s3sync 1.62.0 adopts the same fix for its standalone binary (it landed in s7cmd
first), and the s3util-rs 1.10.0 `cp`/`mv` interruption-precedence fix is ported into the vendored frontend
here.

### Underlying libraries

```toml
s3sync = "=1.62.0"
s3util-rs = "=1.10.0"
s3rm-rs = "=1.6.0"
s3ls-rs = "=1.3.0"
```

## [1.7.2] - 2026-08-04

Bug-fix release. Writing to a pipe whose reader has already exited crashed s7cmd on several output paths — piping to
`head 1` (where `head` treats `1` as a file name, fails to open it, and never reads its input), `head -1` when the
output is larger than the pipe buffer, `grep -q`, or a pager closed early. This release makes every such path
pipe-safe, in s7cmd's own code and in the four underlying libraries, which shipped the same fixes and are updated
here. There are no changes to any subcommand's interface or to what is printed when the pipe stays open; upgrading
requires nothing beyond installing the new binary.

### Fixed

#### All subcommands

- Generating a shell completion script into a closed pipe (`s7cmd --auto-complete-shell bash | head 1`) panicked
  inside clap_complete with `failed to write completion file: ... Broken pipe`. The script is now rendered to an
  in-memory buffer and written pipe-safely: a closed pipe is treated as the normal end of a pipeline and the command
  exits 0 — note that under `set -o pipefail` such pipelines now succeed where the panic previously failed them. Any
  other stdout write failure (e.g. disk full on a redirect) now exits 1 with an error message instead of panicking.

#### Util subcommands that print a report

- Piping report output to a consumer that stops reading before the output ends no longer panics with
  `failed printing to stdout: Broken pipe (os error 32)`. Every subcommand that prints a JSON report or a URL to
  stdout was affected: the `get-bucket-*` family, `get-public-access-block`, `head-bucket`, `head-object`,
  `get-object-tagging`, `list-object-annotations`, `get-object-annotation`, `put-object-annotation`, and `presign`.
  A closed pipe is now treated as the normal end of a pipeline: the S3 operation has already completed, so the
  command exits 0; any other stdout write failure exits 1 with an error message. `cp` streaming an object to stdout
  (and `get-object-annotation` writing its payload to `-`) is unchanged: a download truncated by a vanished reader
  is still reported as a failure, because there the bytes are the object itself, not a report about a completed
  operation. `ls` and the tracing output already handled closed pipes and are unchanged.

#### cp / mv

- The transfer result lines printed to stderr on completion (`-> s3://...` and `Transferred: ...`) panicked when
  stderr was a closed pipe (e.g. `2>&1 | head`). They are now written best-effort, matching the tracing output,
  which already ignored a closed stderr.

#### batch-run

- The end-of-run summary (both the human-readable line and the `--json-tracing` JSON object) panicked when stderr
  was a closed pipe, turning an otherwise fully successful run into exit 101 (abnormal termination) after every
  line had already executed. The summary is now written best-effort.

### Changed

- s3sync `v1.61.1 -> v1.61.2`
- s3util-rs `v1.9.1 -> v1.9.2`
- s3rm-rs `v1.5.1 -> v1.5.2`
- s3ls-rs `v1.2.1 -> v1.2.2`

These are the upstream releases of the same broken-pipe fixes; s7cmd vendors its command frontends, so the fixes
are ported into the vendored code as well.

### Underlying libraries

```toml
s3sync = "=1.61.2"
s3util-rs = "=1.9.2"
s3rm-rs = "=1.5.2"
s3ls-rs = "=1.2.2"
```

## [1.7.1] - 2026-07-26

Dependency-refresh release. All four underlying libraries are updated to their 2026-07-26 releases, which are
themselves dependency updates carrying a newer AWS SDK for Rust. There are no behavior changes in s7cmd's own code
and no changes to any subcommand's interface or output; upgrading requires nothing beyond installing the new binary.

### Changed

- s3sync `v1.61.0 -> v1.61.1`
- s3util-rs `v1.9.0 -> v1.9.1`
- s3rm-rs `v1.5.0 -> v1.5.1`
- s3ls-rs `v1.2.0 -> v1.2.1`
- aws-sdk-s3 `v1.138.1 -> v1.140.0`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.61.1"
s3util-rs = "=1.9.1"
s3rm-rs = "=1.5.1"
s3ls-rs = "=1.2.1"
```

## [1.7.0] - 2026-07-25

Bug-fix release. 

### Fixed

#### All subcommands

- [Breaking change] Exported `SOURCE` / `TARGET` environment variables no longer silently supply positional arguments. The underlying
  libraries declared every positional source/target argument with clap's `env` attribute, so an unrelated exported
  variable named after a positional was parsed as if it had been passed on the command line: `TARGET=s3://bucket
  s7cmd clean` proceeded toward a real deletion pipeline against the env-named bucket, `SOURCE`/`TARGET` satisfied
  `sync` and `cp` paths, an exported `TARGET` satisfied every util subcommand's otherwise-required target (e.g.
  `head-bucket`, `get-bucket-versioning`), and `ls` listed the env-named target instead of falling back to
  bucket-listing mode. The updated libraries drop the `env` attribute from every positional argument; positionals now
  come only from the command line. Explicitly passed positionals were never affected (command-line values always took
  precedence).

#### s3util-rs

- `put-bucket-lifecycle-configuration` now accepts lifecycle `Date` values carrying an ISO 8601 numeric UTC offset
  (e.g. `2030-01-02T03:04:05+00:00`) in addition to `Z`; a non-zero offset is converted to UTC.
  `get-bucket-lifecycle-configuration` emits dates with `+00:00`, so feeding its output back into
  `put-bucket-lifecycle-configuration` failed with `invalid ISO 8601 timestamp` for any date-based rule.

### Underlying libraries

```toml
s3sync = "=1.61.0"
s3util-rs = "=1.9.0"
s3rm-rs = "=1.5.0"
s3ls-rs = "=1.2.0"
```

## [1.6.0] - 2026-07-20

Monthly update.

Security and bug-fix release. It rolls up a large batch of security and correctness fixes across s7cmd and its four
underlying libraries: the pinned libraries are updated to their 2026-07-20 releases — s3sync `v1.60.0`, s3util-rs
`v1.8.0`, s3rm-rs `v1.4.0`, s3ls-rs `v1.1.0` — and issues found in s7cmd's own CLI and `batch-run` code by a
security review are fixed as well (see **Security** and **Fixed** below). `put-bucket-lifecycle-configuration`
gains one new option (see **Added**).

**Upgrade notes:**

- **IAM policies may need updating.** `cp`, `mv`, and S3-to-stdout downloads now pin reads to the object version
  observed at the start of the transfer, and S3 authorizes version-pinned reads against `s3:GetObjectVersion`
  instead of `s3:GetObject`. On buckets that have (or ever had) versioning enabled, least-privilege policies that
  grant only the unversioned actions will start failing with `AccessDenied` — see **Changed** below for the full
  list of required actions. Unversioned buckets are unaffected.
- **Building from source** now requires Rust `1.94.1` or later. Pre-built binaries are unaffected.

### Added

#### put-bucket-lifecycle-configuration

- New `--transition-default-minimum-object-size` option (`varies_by_storage_class` or `all_storage_classes_128K`),
  sent to S3 as the request parameter of the same name. S3 accepts the value only as a request parameter — never
  inside the lifecycle configuration document — so this option is the only way to preserve a non-default setting
  across a get-edit-put roundtrip (see **Fixed › put-bucket-lifecycle-configuration** below).

### Security

- Credential-related command line options no longer display their values in `--help` output when set via environment
  variables, on every subcommand: access keys, secret access keys, session tokens (`*_ACCESS_KEY`,
  `*_SECRET_ACCESS_KEY`, `*_SESSION_TOKEN`), and SSE-C key material (`*_SSE_C_KEY`, `*_SSE_C_KEY_MD5`). Previously
  the exported secret itself appeared in the help text — and from there in terminal scrollback or captured CI logs;
  now only the environment-variable name is shown.
- `batch-run` no longer echoes inline credential values from a script line into its logs. A per-line command may
  legally carry a credential on the command line (`--*-access-key`, `--*-secret-access-key`, `--*-session-token`,
  `--*-sse-c-key`, `--*-sse-c-key-md5`), and batch-run logs each line's raw text on its per-line events — the
  `warning` / `failure` / `invalid` / `panicked` events at the default verbosity and, with `--json-tracing`, as
  machine-readable JSON. The value of every such credential option — the same set hidden from `--help` above — is
  now masked to `****` before the line is logged; a line carrying no credential is logged unchanged.

### Fixed

#### All subcommands

- An exported `AUTO_COMPLETE_SHELL` environment variable no longer alters how subcommands parse and run. The
  underlying libraries attach a hidden per-subcommand `--auto-complete-shell` option that also reads this
  environment variable, so exporting it (for example, for one of the standalone upstream tools) armed the hidden
  option on every s7cmd subcommand. That silently rewrote argument handling — `sync` / `clean` source and target
  paths defaulted to a placeholder bucket, and otherwise-required arguments on other subcommands stopped being
  required — and the command then went on to execute instead of printing shell completions the way the standalone
  tools do; destructive subcommands such as `rm` and `clean` could run where a completion listing was expected.
  Subcommands now ignore the variable entirely; shell completions are generated by s7cmd's own top-level
  `--auto-complete-shell` option, which is unchanged.

#### cp / mv

- A transfer-worker failure that cancels the internal pipeline (e.g. a failed chunk download or a stdout write error
  during parallel S3-to-stdout downloads) is now reported as a failure (exit code 1) with its error logged, instead of
  being misreported as a user cancellation (exit code 130) with the error message suppressed. A genuine SIGINT still
  exits 130.
- A local target directory spelled with a trailing forward slash (e.g. `out/`) now resolves to `out/<basename>` on
  Windows as well. Previously the `/` form was only recognized on Unix, so on Windows the literal path `out/` was
  treated as a directory and nothing was written (and `mv` would then delete the source).
- `mv` now rejects moving an S3 object onto itself (`mv s3://b/k s3://b/k`, including directory-style and bucket-only
  spellings that resolve to the source key). `mv` is copy-then-delete, so a self-move deleted the object it had just
  written on an unversioned bucket — and still exited 0. Moves between different endpoints with equal bucket/key names
  are still allowed, and an explicit `--source-version-id` (other than `null`) is still accepted as a
  version-promotion operation.

#### put-bucket-lifecycle-configuration

- A top-level `TransitionDefaultMinimumObjectSize` key in the input JSON — as produced by
  `get-bucket-lifecycle-configuration` — is now rejected with guidance instead of being silently dropped. S3 accepts
  the value only as a request parameter, never inside the configuration document, so silently dropping it reset a
  bucket configured with `varies_by_storage_class` back to S3's default of `all_storage_classes_128K` on a
  get-edit-put roundtrip. The error points to the new `--transition-default-minimum-object-size` option (see
  **Added**), which sends the value the way S3 accepts it. More generally, every `put-*` JSON input now rejects
  unknown fields (see **Changed**).

#### batch-run

- `--parallel` now rejects a value greater than 1024 at parse time (a clean exit 2) instead of accepting an
  arbitrarily large worker count, and the `--help` text documents the limit. An extremely large value previously
  panicked and aborted the whole run with exit 101 before any line executed; the bound also stops an
  oversized-but-valid value from spawning a runaway number of concurrent commands (file-descriptor / connection
  exhaustion). `--parallel 0` (use all logical CPUs) is still accepted.
- `put-bucket-versioning`, `put-bucket-accelerate-configuration`, and `put-bucket-request-payment` lines missing
  their required state flag (`--enabled` / `--suspended`, `--requester` / `--bucket-owner`) no longer terminate the
  whole batch. The validation error previously exited the batch-run process itself mid-run — bypassing
  `--continue-on-error` and `--max-errors`, skipping every later line, and suppressing the summary. It is now an
  ordinary per-line failure (same message, same exit code 2) governed by the failure-policy flags like any other
  invalid line. Standalone invocations of the three subcommands are unchanged.

#### clean

- `clean` no longer panics with exit code 101 when stderr is closed early by a downstream pipe (e.g.
  `s7cmd clean ... 2>&1 | head`). Writing the final summary or the `Deletion cancelled.` message to the closed pipe
  aborted the process even though the deletion itself had already succeeded; these writes now tolerate a closed
  stderr, matching `sync`.

### Documentation

- Added a "Security assumptions" section to the README describing the trust model s7cmd is built on, mirroring the
  equivalent sections in the s3sync / s3util-rs / s3rm-rs / s3ls-rs READMEs.

### Changed

- s3sync `v1.59.0 -> v1.60.0`, s3util-rs `v1.7.1 -> v1.8.0`, s3rm-rs `v1.3.8 -> v1.4.0`, s3ls-rs
  `v1.0.3 -> v1.1.0` (all released 2026-07-20). The user-visible changes these updates bring, beyond the sections
  above:
  - **cp/mv/s3-to-stdout reads are version-pinned (s3util-rs).** Reads of a source object are pinned to the version
    observed by the initial `HeadObject`, so an overwrite landing mid-download can no longer produce a silently
    truncated copy or interleaved stdout bytes. **IAM impact:** the pinned reads carry a `versionId`, which S3
    authorizes against `s3:GetObjectVersion` instead of `s3:GetObject`. Reading from a bucket that has (or ever had)
    versioning enabled now requires `s3:GetObjectVersion` (plus `s3:GetObjectVersionTagging` where tags are read, and
    `s3:DeleteObjectVersion` for `mv`); least-privilege policies granting only the unversioned actions will start
    failing with `AccessDenied`. Unversioned buckets are unaffected; `--source-version-id` still takes precedence.
  - **`--target-request-payer` is now actually sent** by `rm`, `head-object`, `get-object-tagging`,
    `put-object-tagging`, `restore-object`, `presign`, and the target-exists probe of `cp --skip-existing` (the flag
    was previously parsed and discarded, yielding `403` on Requester Pays buckets). The vendored runners wire the
    parameter through the updated s3util-rs API signatures. For `presign`, `x-amz-request-payer` becomes part of the
    URL's signature, so whoever fetches the URL must send `x-amz-request-payer: requester` as well.
  - **`put-*` JSON inputs reject unknown fields (s3util-rs `deny_unknown_fields`),** matching the AWS CLI's "Unknown
    parameter" behavior. A misspelled or wrongly nested key previously vanished silently and the truncated remainder
    replaced the whole bucket configuration — most severely, piping `get-public-access-block` output (wrapped in a
    `PublicAccessBlockConfiguration` key) straight back into `put-public-access-block` parsed as "all four flags
    absent" and disabled every public-access protection on the bucket.
  - **`clean` versioning semantics (s3rm-rs).** Versioning-*suspended* buckets are treated as versioned, so
    `--delete-all-versions` permanently removes historical versions and delete markers instead of degrading to
    versionless deletes; `--keep-latest-only` and `--filter-delete-marker-only` no longer reject suspended buckets.
    Delete markers are excluded from the size/content-type/metadata/tag filters (a marker has none of those
    attributes, and deleting a latest marker resurrects the object it hides); `--filter-delete-marker-only` now
    conflicts with those filters, and markers no longer abort filtered `--delete-all-versions` runs (the
    `HeadObject`/`GetObjectTagging` HTTP 405 on a marker version is skipped rather than cancelling the pipeline).
  - **`ls` listing fidelity (s3ls-rs).** `--max-parallel-listings` is enforced for deep-prefix (leaf) listings —
    previously the permit was released before each leaf scan, allowing unbounded concurrent `ListObjectsV2` calls —
    and `--rate-limit-api` enforces the exact requested rate instead of rounding down to a multiple of 10.
  - **`sync` hardening (s3sync).** `ONEZONE_IA` naming in `--storage-class`/`--annotation-storage-class`; stable
    object-version ordering when versions share a last-modified second; `--check-etag` with SSE-C uses the *source*
    SSE-C parameters for the source ETag; `--force-retry-count` applies to `HeadObject` and the object-annotation
    APIs; a `DeleteMarker` reports size 0 / no ETag instead of panicking; invalid `Expiration`/`Expires` values warn
    instead of panicking; stricter S3-path-prefix and `--metadata` validation; downloads verify on the temporary file
    before it is persisted (an object failing verification never becomes visible at the destination).
  - **`cp`/`mv` transfer verification hardening (s3util-rs).** Buffer sizes derived from server-reported part sizes
    are validated (a hostile or non-compliant endpoint can no longer force an allocation abort); two reachable panics
    in the transfer paths now return errors; single-part server-side copies no longer double-count progress bytes;
    S3-to-stdout ETag/checksum verification computes correct digests incrementally (no spurious exit-3 mismatches, no
    whole-object buffering); ETag-shape mismatches are explained (`--auto-chunksize` hint) instead of being reported
    as corruption; `--disable-additional-checksum-verify` is honoured on downloads; `--if-none-match` and the
    metadata/content-header flags now apply to stdin uploads on both the buffered and multipart paths; downloads
    verify on the temporary file before persisting, as in `sync`.
- aws-sdk-s3 `v1.137.0 -> v1.138.1`; the re-exported AWS SDK minors are synced to match the new library releases
  (aws-config `1.9`, aws-smithy-runtime-api `1.13`, aws-smithy-types `1.6`), keeping the dependency tree unified.
- MSRV `1.91.1 -> 1.94.1` (required by the updated libraries).

### Underlying libraries

```toml
s3sync = "=1.60.0"
s3util-rs = "=1.8.0"
s3rm-rs = "=1.4.0"
s3ls-rs = "=1.1.0"
```

## [1.5.0] - 2026-07-11

### Added

#### s3util-rs

- `create-bucket` gains account-level regional bucket support: pass `--bucket-namespace account-regional` together with
  `--create-bucket-configuration LocationConstraint=<region>` to create a bucket in your account's regional namespace
  (name shape `<prefix>-<accountid>-<region>-an`). The two options are required together — `account-regional` is the
  only accepted `--bucket-namespace` value and `LocationConstraint=<region>` the only accepted
  `--create-bucket-configuration` value — and when both are supplied they are sent to `CreateBucket` verbatim, bypassing
  the region/name-derived configuration.

### Fixed

#### s3util-rs

- `get-object-annotation`: an object whose additional checksum uses an algorithm s3util cannot recompute (e.g. `SHA512`,
  `MD5`, `XXHASH*`) now fails with a clear integrity error instead of panicking. The unsupported algorithm is detected
  up front and rejected rather than reaching the checksum constructor.

### Security

- Bump `crossbeam-epoch` `v0.9.18 -> v0.9.20` to address [RUSTSEC-2026-0204](https://rustsec.org/advisories/RUSTSEC-2026-0204).
  Transitive dependency (pulled in via `s3ls-rs` → `rayon`); `Cargo.lock`-only, with no public API or behavior change.

### Changed

- s3util-rs `v1.6.0 -> v1.7.1`

### Underlying libraries

```toml
s3sync = "=1.59.0"
s3util-rs = "=1.7.1"
s3rm-rs = "=1.3.8"
s3ls-rs = "=1.0.3"
```

## [1.4.0] - 2026-07-05

Adds S3 object-annotation support.

### Added

#### s3util-rs

- `get-object-annotation`, `put-object-annotation`, `delete-object-annotation`, and `list-object-annotations`
  subcommands: download, attach, delete, and list named annotation payloads on an S3 object.
  `put-object-annotation` sends a Content-MD5 and an explicit CRC64NVME and verifies the value S3 returns;
  `get-object-annotation` verifies content length, the AES256 ETag/MD5, and any additional checksum, then writes the
  payload to a file (atomic rename, re-verified on disk) or to stdout. All four surface a missing bucket, object,
  version, or annotation as exit code 4.
- `cp`/`mv` gain object-annotation sync options (`--enable-sync-object-annotations`, `--disable-check-annotation-etag`).

#### s3sync

- `sync` gains object-annotation options `--enable-sync-object-annotations`, `--disable-check-annotation-etag`,
  `--sync-latest-object-annotations`, and `--report-annotations-sync-status`. These flow through automatically from the
  updated s3sync dependency; the `--report-sync-status` summary now also reports annotation match/mismatch counts.

### Changed

- s3sync `v1.58.9 -> v1.59.0`
- s3util-rs `v1.5.3 -> v1.6.0`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.59.0"
s3util-rs = "=1.6.0"
s3rm-rs = "=1.3.8"
s3ls-rs = "=1.0.3"
```

## [1.3.1] - 2026-06-27

Monthly update.

### Security

#### s3sync

- Harden directory traversal check used when saving S3 objects to local files: reject `.` and `..` path segments (
  previously only `../` and`..\` were caught), and detect separators on both `/` and `\`. Does not affect S3 access
  itself.

### Fixed

#### s3util-rs

- S3 keys are now taken verbatim from `s3://` paths. Previously `.` and `..` segments were resolved away as if the key
  were a filesystem path (e.g. `cp /etc/hosts s3://bucket/..` uploaded to key `hosts`), and `%XX` sequences were
  percent-decoded. Keys are now stored exactly as written, matching the AWS CLI.
- Downloading to a bare filename in the current directory (e.g. `cp s3://bucket/key xyz`) no longer fails with
  `parent directory does not exist: ''`. Previously this required an explicit `./xyz`; the current directory is now used
  correctly when the target has no directory component.

### Changed

- aws-sdk-s3 `v1.133.0 -> v1.137.0`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.58.9"
s3util-rs = "=1.5.3"
s3rm-rs = "=1.3.8"
s3ls-rs = "=1.0.3"
```

## [1.3.0] - 2026-05-24

Monthly update.

### Added

#### s3util-rs

- `rename` subcommand: atomically rename an object within the same S3 Express One Zone directory bucket using the
  RenameObject API.
  Both source and target must be in the same bucket (name must end with --x-s3). Supports optional conditional checks.

### Changed

- aws-sdk-s3 `v1.131.0 -> v1.133.0`
- Updated other dependencies

### Underlying libraries

```toml
s3sync = "=1.58.8"
s3util-rs = "=1.5.2"
s3rm-rs = "=1.3.7"
s3ls-rs = "=1.0.2"
```

## [1.2.4] - 2026-05-17

### Changed

#### s3sync

- AWS SDK for Rust does not support the new checksums XXHash64/3/128, MD5, and SHA-512, so an error check has been added
  to prevent these from being specified as additional checksums. We plan to remove this restriction when AWS SDK for
  Rust supports these new checksums.

### Underlying libraries

```toml
s3sync = "=1.58.7"
s3util-rs = "=1.4.0"
s3rm-rs = "=1.3.6"
s3ls-rs = "=1.0.1"
```

## [1.2.3] - 2026-05-09

### Fixed

- `batch-run` now catches panics in dispatched subcommands. A
  panicked subcommand surfaces as exit code `101` with a structured
  `event = "panicked"` log entry carrying `line`, `raw`, `command`,
  and `panic` fields, is recorded as a failure in the summary, and
  counts toward `--max-errors` (so `--continue-on-error` and the
  failure-threshold flags apply to panics like any other failure).
  Previously, in the default sequential mode (`--parallel 1`), a
  panic in any subcommand crashed the entire `batch-run` process
  with no summary line, no structured log entry, and no chance to
  apply the failure-policy flags; in parallel mode the panic was
  caught but the recovery log did not identify which line panicked.

### Changed

- All build profiles now use `panic = "unwind"`. The
  `release-min-size` profile previously set `panic = "abort"`, which
  would have suppressed the new `batch-run` panic recovery for
  binaries built under that profile.

### Underlying libraries

Pinned versions are unchanged from 1.2.2:

```toml
s3sync = "=1.58.6"
s3util-rs = "=1.4.0"
s3rm-rs = "=1.3.6"
s3ls-rs = "=1.0.1"
```

## [1.2.2] - 2026-05-09

### Changed

- `batch-run` per-line and `--check-format` logs now emit their
  details as structured `tracing` fields rather than packing
  everything into the message string.

### Underlying libraries

Pinned versions are unchanged from 1.2.1:

```toml
s3sync = "=1.58.6"
s3util-rs = "=1.4.0"
s3rm-rs = "=1.3.6"
s3ls-rs = "=1.0.1"
```

## [1.2.1] - 2026-05-09

### Changed

- Documentation: clarified that **Amazon S3 is the only supported
  platform**. S3-compatible storage (MinIO, Cloudflare R2,
  Backblaze B2, Wasabi, Ceph RGW, DigitalOcean Spaces, IBM COS,
  and similar) is provided strictly **as-is**, with **absolutely
  no support or assistance**. Bug reports, questions, and
  assistance requests regarding S3-compatible storage will not be
  addressed.
- Bug report template (`.github/ISSUE_TEMPLATE/bug_report.md`):
  tightened the Storage line to state that issues regarding
  S3-compatible services will be closed automatically,
  unconditionally, and without exception; added a Region field;
  added a notice that only clear, reproducible bugs in s7cmd
  itself are accepted (no support, questions, feature requests,
  or usage help).

### Underlying libraries

Pinned versions are unchanged from 1.2.0:

```toml
s3sync = "=1.58.6"
s3util-rs = "=1.4.0"
s3rm-rs = "=1.3.6"
s3ls-rs = "=1.0.1"
```

## [1.2.0] - 2026-05-07

### Added

One new subcommand sourced from `s3util-rs` 1.4.0:

- **Pre-signed URLs** — `presign s3://<BUCKET>/<KEY> [--expires-in N]`
  generates a SigV4-signed `GetObject` URL locally and prints it to
  stdout. Default `--expires-in` is 3600 seconds; maximum is 604800
  seconds (one week). Zero, negative, non-numeric, and over-max
  values are rejected at parse time. Bucket-only paths
  (`s3://<BUCKET>` or `s3://<BUCKET>/`) and local-path targets are
  rejected post-parse and exit 1; unsupported URL schemes (e.g.
  `http://...`) are rejected by clap's value-parser and exit 2.
  presign is GET-only (no `--source-version-id`) and has no
  `--dry-run` (signing is local — no S3 API call is made), matching
  `aws s3 presign`.

### Changed

- Bumped `s3util-rs` from 1.3 to 1.4 (vendored CLI sources synced
  to match) — this is what brings `presign`.
- Top-level `--help` reorganization: `restore-object` and `presign`
  now appear inside the "Object Operations" group (right after
  `rm`); the standalone "Object Restore" / "Object Presign"
  sections were removed. Per-subcommand `--help` is unchanged.

### Underlying libraries

This release pins the following exact versions of the underlying
libraries:

```toml
s3sync = "=1.58.6"
s3util-rs = "=1.4.0"
s3rm-rs = "=1.3.6"
s3ls-rs = "=1.0.1"
```

## [1.1.0] - 2026-05-06

### Added

Nine new subcommands sourced from `s3util-rs` 1.3.0. Each one
mirrors the upstream behavior (argument names, log messages,
exit codes, output JSON shape) and respects s7cmd's
`--dry-run`, `--target-profile`, `batch-run`, and exit-code
conventions.

- **Bucket Replication** — `get-bucket-replication`,
  `put-bucket-replication`, `delete-bucket-replication` for
  managing cross-region and same-region replication rules.
  `put-bucket-replication` accepts the AWS-CLI shape
  (top-level `Role` + `Rules`) from a file path or `-` for
  stdin (file path only inside `batch-run`, matching the
  other `put-*` family).
- **Transfer Acceleration** — `get-bucket-accelerate-configuration`,
  `put-bucket-accelerate-configuration` to read and toggle S3
  Transfer Acceleration. `put-` takes mutually-exclusive
  `--enabled` / `--suspended` flags.
- **Requester Pays** — `get-bucket-request-payment`,
  `put-bucket-request-payment` for switching between owner-pays
  and requester-pays billing. `put-` takes mutually-exclusive
  `--requester` / `--bucket-owner` flags.
- **Policy Status** — `get-bucket-policy-status` to report whether
  a bucket policy makes the bucket public
  (`{"PolicyStatus": {"IsPublic": …}}`).
- **Object Restore** — `restore-object` to initiate restoration
  of S3 Glacier-class archived objects with `--days N` and
  `--tier {Standard,Bulk,Expedited}`. Supports
  `--source-version-id` for version-targeted restores.

### Changed

- Bumped `s3util-rs` from 1.2 to 1.3 (vendored CLI sources
  synced to match). This release also picks up the upstream
  bug fixes for output formatting (object-size filters and
  version-related fields in lifecycle output, encryption
  blocking rules, target grants in logging, `ChecksumSHA512` /
  `ChecksumMD5` in object metadata, replication metrics and
  RTC time containers) and accepts ISO 8601 (`YYYY-MM-DD`)
  dates in lifecycle rules.

### Underlying libraries

This release pins the following exact versions of the underlying
libraries:

```toml
s3sync = "=1.58.6"
s3util-rs = "=1.3.0"
s3rm-rs = "=1.3.6"
s3ls-rs = "=1.0.1"
```

## [1.0.0] - 2026-05-04

Initial release.

## [0.3.0] - 2026-05-03

### Added

- **`cp --skip-existing`**: when the target object or file already
  exists, skip the copy instead of overwriting. Lets you resume
  partial bulk transfers (uploads, downloads, S3-to-S3) without
  re-sending objects that already landed at the destination.
  Combine with `--dry-run` to preview which objects would be
  skipped before running for real.
- **`create-bucket --if-not-exists`**: if the bucket already exists
  (and you own it), exit 0 without re-creating. Makes provisioning
  scripts idempotent — re-running the same
  `create-bucket --if-not-exists s3://my-bucket` is safe whether
  or not the bucket is already there. When combined with
  `--tagging`, the tagging step is also skipped on the
  existing-bucket path.

### Changed

- Bumped `s3util-rs` from 1.1 to 1.2 (vendored CLI sources synced
  to match) — this is what brings the two new flags above.
- Expanded the README's *Intended Audience and Issue Tracker Scope*
  section: questions about concurrency-induced performance or
  resource exhaustion, and questions that belong with AWS, with
  the operator of an S3-compatible storage service, or with the
  operating system vendor, are now explicitly out of scope for
  the issue tracker.
- Added a note in the `batch-run` section of the README clarifying
  that while batch-run avoids per-command process startup, it
  still constructs a fresh AWS client (credential, region, HTTP
  client setup) per command — so it is not intended for
  high-throughput parallel processing of large workloads.

### Underlying libraries

This release pins the following exact versions of the underlying
libraries:

```toml
s3sync = "=1.58.6"
s3util-rs = "=1.2.0"
s3rm-rs = "=1.3.6"
s3ls-rs = "=1.0.0"
```

## [0.2.0] - 2026-05-02

### Added

- **`batch-run` subcommand** for running many s7cmd commands from a
  script file (or `-` for stdin). Choose sequential or parallel
  execution (`--parallel N`, `0` picks the CPU count) and pick how
  failures are handled:
    - default: stop on the first non-zero exit (sequential) or stop
      spawning new commands (parallel; in-flight lines finish);
    - `--continue-on-error`: run every line regardless of outcome;
    - `--continue-on-warning`: keep running past warnings (exit codes
      `3` and `4`) but still stop on true failures;
    - `--max-errors N`: stop once `N` failures have been recorded.
      Parse/validation errors (typos, unknown subcommands, bad
      arguments) count the same as runtime failures, so
      `--max-errors 5` tolerates up to 5 broken lines anywhere.

  The final exit code is the worst seen across the whole batch,
  ranked by severity (`1` > `2` > `3` > `4` > any other non-zero >
  `0`) rather than by numeric value, so an actionable error always
  wins over a SIGINT skip or a "not found". A trailing summary
  `N succeeded, N failed, N warnings, N skipped, elapsed Ts` is
  written to stderr; suppress with `--no-summary`, or pass
  `--json-tracing` to emit it as a single-line JSON object instead.
- **Live progress bar in `batch-run`** drawn on TTY stderr in
  read-all mode while the run is in progress. Suppress with
  `--no-progress` (useful inside terminal multiplexers, `script(1)`,
  or CI runners). Streaming mode, non-TTY stderr, and
  `--json-tracing` already suppress the bar.
- **`--check-format`** validates a `batch-run` script without
  executing anything. It stops at the first problematic line —
  prefixed with the script source (file path, or `stdin` for `-`)
  and the line number — and exits 1; a clean script logs `format OK`.
- **Per-line tracing in `batch-run`**: each line logs a `start` event
  and a matching outcome — `success`, `warning (exit N)`,
  `skipped (exit 130)` (Ctrl-C / SIGINT), or `failure (exit N)` —
  prefixed with the line number and the original command. `start`
  and `success` are info level (silent at the default warn level —
  pass `-v`); `warning`, `skipped`, and `failure` are visible
  without `-v`. Per-line outcome buckets: `0` → succeeded;
  `3` / `4` → warnings; `130` → skipped (never counts toward
  `--max-errors`); other non-zero → failed.
- **`--dry-run` on every state-mutating subcommand** (`cp`, `mv`,
  `rm`, `create-bucket`, `delete-bucket`, all `put-*` and
  `delete-*`). Arguments and inputs are still validated, an
  `[dry-run]` log line describes what would have happened, and the
  command exits 0 without touching AWS. Read-only commands (`get-*`,
  `head-*`, `ls`) intentionally do not accept this flag.

### Changed

- `sync`, `clean`, and `ls` no longer terminate the process on their
  own — required so a single failing line inside `batch-run` does not
  kill the rest of the batch. Behavior of standalone invocations is
  unchanged.
- Bumped `s3util-rs` from 1.0 to 1.1 (vendored CLI sources synced to
  match).

### Fixed

- Dispatching `cp` / `mv` could overflow the thread stack on
  platforms with small default stacks; the inner futures are now
  boxed so dispatch is safe regardless of stack size.

## [0.1.3] - 2026-04-29

### Changed

- Documentation updates.

## [0.1.2] - 2026-04-29

### Added

- `CHANGELOG.md` documenting changes per Keep a Changelog format.

### Changed

- Bumped `s3util-rs` to `1.0.0` and synced vendored CLI sources to upstream `4edffac`. Under `--show-progress`, the
  destination line (`-> <path>`) is now printed unconditionally on success.
- Expanded README: scope, non-goals, requirements, installation, and AI-development disclosure.

### Removed

- Dropped Windows UAC manifest infrastructure (`s7cmd.manifest`, `s7cmd.rc`, `embed-resource` build dependency).

## [0.1.1] - 2026-04-29

### Changed

- Bumped `nix` from `0.30.1` to `0.31.2`.
- Dropped `windows-11-arm` runner from CI/CD; pre-built `aarch64-pc-windows-msvc` binaries are not available while the
  `LNK1322` (Cortex-A53 erratum #843419) build failure is unresolved.

## [0.1.0] - 2026-04-29

Initial preview release.

### Added

- Object operations: `ls`, `cp`, `mv`, `rm`, `sync`, `clean`.
- Object metadata: `head-object`, `get-object-tagging`, `put-object-tagging`, `delete-object-tagging`.
- Bucket operations: `create-bucket`, `delete-bucket`, `head-bucket`.
- Bucket-level configuration subcommands: tagging, policy, versioning, lifecycle, encryption, CORS, public-access-block,
  website, logging, notification.
- Shell completion generation (`--auto-complete-shell`) for bash, elvish, fish, powershell, and zsh.
- E2E test suite covering object/bucket operations against live AWS S3.
- Pre-built binaries for Linux (x86_64, aarch64), macOS (aarch64), and Windows (x86_64).
