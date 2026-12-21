// Vendored from s3util-rs@1.7.1
//   src/bin/s3util/cli/get_object_annotation.rs
// Adjustments: local verify-before-rename output path — write_verified_output
//              writes to a temp file, re-verifies its on-disk bytes, and only
//              then atomically renames onto <OUTFILE> (upstream renames first,
//              then verifies), plus the accompanying write_verified_output_*
//              and verify_saved_file_err_when_file_unreadable unit tests. The
//              detect_checksum / check_integrity tracks upstream 1.12.0:
//              SHA512, MD5 and the XXHASH family are verified, not rejected.
//              Report println made pipe-safe (ported from s3util-rs 1.9.2).
//              File mode of <OUTFILE> (persist_temp_file and its helpers):
//              ported from s3util-rs PR #51, storage/local/fs_util.rs. Replace
//              them with s3util_rs::storage::local::fs_util::persist_temp_file
//              once a release that has it is pinned.
//              Per-bucket S3 client (create_client_for_bucket) ported from s3util-rs 1.13.0.

use std::io::Write as _;
use std::path::Path;

use anyhow::{Context, Result};
use aws_sdk_s3::operation::get_object_annotation::GetObjectAnnotationOutput;
use aws_sdk_s3::types::{ChecksumAlgorithm, ChecksumType, ServerSideEncryption};
use tempfile::NamedTempFile;
#[cfg(unix)]
use tracing::debug;
use tracing::{info, warn};

use s3util_rs::config::ClientConfig;
use s3util_rs::config::args::get_object_annotation::GetObjectAnnotationArgs;
use s3util_rs::output::json::get_object_annotation_to_json;
use s3util_rs::storage::annotation;
use s3util_rs::storage::checksum::AdditionalChecksum;
use s3util_rs::storage::s3::api::{self, GetObjectAnnotationParams, ObjectAnnotationError};

use crate::pipe_safe::println_pipe_safe;

use super::ExitStatus;

/// Pick the single additional checksum S3 returned. The CRC family is checked
/// first (cheapest to recompute), then the SHA family, then SHA512, MD5 and the
/// XXHASH family. Every algorithm S3 can return is surfaced, so the integrity
/// check verifies it instead of silently skipping verification. Returns `None`
/// when no additional checksum is present.
fn detect_checksum(out: &GetObjectAnnotationOutput) -> Option<(ChecksumAlgorithm, String)> {
    if let Some(v) = out.checksum_crc64_nvme() {
        return Some((ChecksumAlgorithm::Crc64Nvme, v.to_string()));
    }
    if let Some(v) = out.checksum_crc32() {
        return Some((ChecksumAlgorithm::Crc32, v.to_string()));
    }
    if let Some(v) = out.checksum_crc32_c() {
        return Some((ChecksumAlgorithm::Crc32C, v.to_string()));
    }
    if let Some(v) = out.checksum_sha1() {
        return Some((ChecksumAlgorithm::Sha1, v.to_string()));
    }
    if let Some(v) = out.checksum_sha256() {
        return Some((ChecksumAlgorithm::Sha256, v.to_string()));
    }
    if let Some(v) = out.checksum_sha512() {
        return Some((ChecksumAlgorithm::Sha512, v.to_string()));
    }
    if let Some(v) = out.checksum_md5() {
        return Some((ChecksumAlgorithm::Md5, v.to_string()));
    }
    if let Some(v) = out.checksum_xxhash64() {
        return Some((ChecksumAlgorithm::Xxhash64, v.to_string()));
    }
    if let Some(v) = out.checksum_xxhash3() {
        return Some((ChecksumAlgorithm::Xxhash3, v.to_string()));
    }
    if let Some(v) = out.checksum_xxhash128() {
        return Some((ChecksumAlgorithm::Xxhash128, v.to_string()));
    }
    None
}

/// Result of running the available integrity checks against a byte buffer.
#[derive(Debug)]
enum IntegrityCheck {
    /// At least one applicable check passed.
    Verified,
    /// No check applied (not AES256, and no additional checksum was present).
    Unverifiable,
}

/// Run every available integrity check against `bytes`: content-length equality,
/// the AES256 ETag/MD5, and the additional checksum (if any). Returns `Verified`
/// when at least one check passed, `Unverifiable` when none applied, or `Err` on
/// any mismatch. Used for both the pre-write (in-transit) and post-write
/// (on-disk) verifications so both run identical logic.
fn check_integrity(
    bytes: &[u8],
    content_length: Option<i64>,
    e_tag: Option<&str>,
    sse: Option<&ServerSideEncryption>,
    checksum: Option<&(ChecksumAlgorithm, String)>,
    bucket: &str,
    key: &str,
) -> Result<IntegrityCheck> {
    // Content-length sanity check (always possible; mismatch is fatal).
    if let Some(len) = content_length
        && len != bytes.len() as i64
    {
        anyhow::bail!(
            "content length mismatch for s3://{bucket}/{key}: response said {len} bytes, received {}",
            bytes.len()
        );
    }

    let mut verified = false;
    match annotation::verify_etag_md5(bytes, e_tag, sse) {
        Some(true) => verified = true,
        Some(false) => anyhow::bail!("ETag (MD5) verification failed for s3://{bucket}/{key}"),
        None => {}
    }
    if let Some((algo, expected)) = checksum {
        // Defensive only: `detect_checksum` reads just the typed SDK accessors,
        // all of which `is_supported` accepts, so this cannot fire today. It
        // guards against `detect_checksum` gaining an algorithm that
        // `AdditionalChecksum::new` cannot build (it would panic there).
        if !AdditionalChecksum::is_supported(algo) {
            anyhow::bail!(
                "s3://{bucket}/{key} carries a {} checksum, which s3util cannot verify",
                algo.as_str()
            );
        }
        if annotation::verify_additional_checksum(bytes, algo.clone(), expected) {
            verified = true;
        } else {
            anyhow::bail!(
                "{} checksum verification failed for s3://{bucket}/{key}",
                algo.as_str()
            );
        }
    }

    Ok(if verified {
        IntegrityCheck::Verified
    } else {
        IntegrityCheck::Unverifiable
    })
}

/// Re-read the just-written temp file from disk and re-run the integrity checks
/// against its on-disk bytes — the recompute-from-disk verification. Runs
/// against the temp file *before* it is renamed into place: `persist` is an
/// atomic same-directory rename that never rewrites data, so a mismatch here can
/// only mean the write corrupted the data. Checking before the rename means a
/// corrupt write is caught while any pre-existing `<OUTFILE>` is still intact,
/// instead of after it has already been clobbered. `Verified`/`Unverifiable` are
/// both success (the pre-write step already warned about un-verifiability).
fn verify_saved_file(
    path: &Path,
    content_length: Option<i64>,
    e_tag: Option<&str>,
    sse: Option<&ServerSideEncryption>,
    checksum: Option<&(ChecksumAlgorithm, String)>,
    bucket: &str,
    key: &str,
) -> Result<()> {
    let on_disk = std::fs::read(path).with_context(|| {
        format!(
            "re-reading the freshly-written temp file {} for verification",
            path.display()
        )
    })?;
    check_integrity(&on_disk, content_length, e_tag, sse, checksum, bucket, key).with_context(
        || {
            format!(
                "post-write verification failed for s3://{bucket}/{key}: the payload was corrupted while writing to disk"
            )
        },
    )?;
    Ok(())
}

/// Write `payload` to a temp file next to `outfile`, verify the temp file's
/// on-disk bytes, and only on success atomically rename it onto `outfile`.
///
/// The verify runs *before* the rename, so a corrupt write (or any integrity
/// mismatch) aborts with `Err` while the temp file is dropped and any
/// pre-existing `outfile` is left untouched — a real run never replaces a good
/// copy with unverified data. The temp file is 0o600 until it is verified; the
/// rename gives it its final mode (see [`persist_temp_file`]). Factored out of [`run_get_object_annotation`] so
/// this write→verify→persist ordering is unit-testable without a live S3 client.
#[allow(clippy::too_many_arguments)]
fn write_verified_output(
    outfile: &str,
    payload: &[u8],
    content_length: Option<i64>,
    e_tag: Option<&str>,
    sse: Option<&ServerSideEncryption>,
    checksum: Option<&(ChecksumAlgorithm, String)>,
    bucket: &str,
    key: &str,
) -> Result<()> {
    let path = Path::new(outfile);
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let mut tmp = NamedTempFile::new_in(parent)
        .with_context(|| format!("creating temp file next to {outfile}"))?;
    tmp.write_all(payload)
        .context("writing annotation payload to temp file")?;
    tmp.flush()
        .context("flushing annotation payload temp file")?;

    // Post-write verification, run *before* the atomic rename: re-read the temp
    // file and recompute the ETag / additional checksum from its on-disk bytes.
    // A mismatch can only mean the write corrupted the data. Verifying here —
    // rather than after persist — means a corrupt write never replaces a
    // pre-existing <OUTFILE>: on failure the temp file is dropped (deleted) and
    // the destination is left untouched. `persist` is an atomic same-directory
    // rename that never rewrites data, so it cannot reintroduce corruption after
    // this check.
    verify_saved_file(
        tmp.path(),
        content_length,
        e_tag,
        sse,
        checksum,
        bucket,
        key,
    )
    .with_context(|| format!("aborted saving to {outfile}; the destination was left untouched"))?;

    persist_temp_file(tmp, path)
        .map_err(|e| anyhow::anyhow!("persisting annotation payload to {outfile}: {e}"))?;
    Ok(())
}

/// Moves the temporary file to `real_path`.
///
/// The temporary file is 0o600 while it is written and verified. On Unix, just
/// before the rename, it gets its final mode:
/// - when an existing regular file is overwritten, its permission bits (except
///   setuid/setgid/sticky), so that overwriting never loosens access that was
///   set on it. The new file is owned by the user running the command, so it is
///   first given the old file's group (which succeeds when that user is a member
///   of it). When it still has another group, its group bits are restricted to
///   the old file's "other" bits, because the members of the new group may only
///   have had "other" access to the old file. ACLs are not supported: the ACL
///   of the old file is not copied, and an ACL that the new file inherits from
///   a default ACL of the directory is not removed. On a file with an extended
///   POSIX ACL the group bits are the ACL mask, so the owning group of the new
///   file may get more access than its ACL entry gave it on the old file, and
///   the old mode becomes the mask of the inherited entries;
/// - otherwise, the mode that any new file created in that directory gets
///   (0o666 restricted by the umask, or by a default ACL).
///
/// The data is already written and verified at this point, so a failure to work
/// out or apply the final mode does not fail the command: a warning is logged
/// and the file is persisted with 0o600. This happens, for example, on
/// filesystems that reject chmod (some FUSE, SMB/CIFS or vfat mounts), when
/// the probe file cannot be created because the disk or quota is full, or when
/// the metadata of `real_path` cannot be read for another reason than the file
/// not existing.
fn persist_temp_file(temp_file: NamedTempFile, real_path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let directory = temp_file.path().parent().unwrap_or(Path::new("."));
        if let Some(mode) = final_mode(temp_file.as_file(), real_path, directory)
            && let Err(e) = temp_file
                .as_file()
                .set_permissions(std::fs::Permissions::from_mode(mode))
        {
            let path = real_path.to_string_lossy();
            warn!(
                path = path.as_ref(),
                mode = format!("{mode:o}"),
                error = e.to_string(),
                "failed to set the file mode. the file is kept with mode 600."
            );
        }
    }

    temp_file.persist(real_path).map_err(|e| e.error)?;
    Ok(())
}

/// Returns the final mode for `temp_file`, which is persisted to `real_path`
/// from `directory`, or `None` (after logging a warning) when it cannot be
/// worked out: the mode of a new file cannot be probed, or it is not known
/// whether `real_path` exists.
///
/// When `real_path` is an existing regular file, `temp_file` may also be given
/// its group.
#[cfg(unix)]
fn final_mode(temp_file: &std::fs::File, real_path: &Path, directory: &Path) -> Option<u32> {
    match std::fs::symlink_metadata(real_path) {
        Ok(metadata) if metadata.is_file() => Some(existing_file_mode(temp_file, &metadata)),
        // The file may exist with a mode that must be kept, so the mode of a
        // new file is not applied.
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            let path = real_path.to_string_lossy();
            warn!(
                path = path.as_ref(),
                error = e.to_string(),
                "failed to read the metadata of the file to replace. the file is kept with mode 600."
            );
            None
        }
        _ => match new_file_mode_in(directory) {
            Ok(mode) => Some(mode),
            Err(e) => {
                let path = real_path.to_string_lossy();
                warn!(
                    path = path.as_ref(),
                    error = format!("{e:#}"),
                    "failed to determine the mode for a new file. the file is kept with mode 600."
                );
                None
            }
        },
    }
}

/// Returns the mode for `temp_file` that replaces the existing file described
/// by `existing`.
///
/// `temp_file` is first given the existing file's group when it has another
/// one. If that fails, the group bits are restricted to the existing file's
/// "other" bits, so that the members of the new group get no access that they
/// did not have to the existing file.
#[cfg(unix)]
fn existing_file_mode(temp_file: &std::fs::File, existing: &std::fs::Metadata) -> u32 {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let mode = existing.permissions().mode() & 0o777;

    let same_group = match temp_file.metadata() {
        Ok(metadata) if metadata.gid() == existing.gid() => true,
        Ok(_) => match std::os::unix::fs::fchown(temp_file, None, Some(existing.gid())) {
            Ok(()) => true,
            Err(e) => {
                debug!(
                    gid = existing.gid(),
                    error = e.to_string(),
                    "failed to give the new file the group of the file it replaces."
                );
                false
            }
        },
        Err(e) => {
            debug!(
                error = e.to_string(),
                "failed to read the group of the new file."
            );
            false
        }
    };

    if same_group {
        mode
    } else {
        restrict_group_bits_to_other_bits(mode)
    }
}

#[cfg(unix)]
fn restrict_group_bits_to_other_bits(mode: u32) -> u32 {
    let other_bits_as_group_bits = (mode & 0o007) << 3;
    (mode & 0o707) | (mode & other_bits_as_group_bits)
}

/// Returns the mode that a new file created with 0o666 in `directory` gets.
///
/// The umask cannot be read without setting it (umask(2)), which is
/// process-wide and would affect files that other threads create meanwhile. So
/// an empty probe file is created instead, and the kernel applies the umask (or
/// the directory's default ACL) to it like to any new file. The probe never
/// holds any data.
#[cfg(unix)]
fn new_file_mode_in(directory: &Path) -> Result<u32> {
    use std::os::unix::fs::PermissionsExt;
    let probe = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o666))
        .tempfile_in(directory)
        .context("tempfile::Builder::tempfile_in failed.")?;
    let mode = probe
        .as_file()
        .metadata()
        .context("std::fs::File::metadata() failed.")?
        .permissions()
        .mode()
        & 0o777;
    Ok(mode)
}

/// Runtime entry for
/// `s3util get-object-annotation s3://<BUCKET>/<KEY> <OUTFILE> --annotation-name N`.
///
/// Fetches the annotation payload (checksum-mode ENABLED), buffers it in memory
/// (≤1 MiB), verifies content length, the ETag/MD5 (only for AES256 objects),
/// and the additional checksum (if any); warns when neither check applies. Then,
/// for file output, writes the payload to a temp file next to `<OUTFILE>`,
/// re-reads that temp file and recomputes the same ETag / additional checksum
/// from disk so a corrupt write is caught, and only then atomically renames it
/// onto `<OUTFILE>` (streaming to stdout instead when `<OUTFILE>` is `-`).
/// Verifying before the rename means a post-write mismatch aborts with `Err` and
/// discards the temp file, leaving any pre-existing `<OUTFILE>` untouched rather
/// than replaced with corrupt data.
/// Finally it prints AWS-CLI-shape JSON metadata (file mode only). Returns
/// `ExitStatus::NotFound` (exit 4) when the bucket, object, or version does not
/// exist, or when the object exists but has no annotation under the requested
/// name (`NoSuchAnnotation`, logged as "annotation … not found"); a
/// verification mismatch returns `Err` (exit 1).
pub async fn run_get_object_annotation(
    args: GetObjectAnnotationArgs,
    client_config: ClientConfig,
) -> Result<ExitStatus> {
    let (bucket, key) = args
        .bucket_key()
        .map_err(|e| anyhow::anyhow!("{}", e.trim_end()))?;

    let annotation_name = args
        .annotation_name
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("--annotation-name is required"))?;
    annotation::validate_annotation_name(annotation_name)?;
    let outfile = args
        .outfile
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("outfile is required"))?;

    let request_payer = client_config.request_payer.clone();
    let client = client_config.create_client_for_bucket(&bucket).await;

    let params = GetObjectAnnotationParams {
        bucket: &bucket,
        key: &key,
        annotation_name,
        version_id: args.target_version_id.as_deref(),
        request_payer,
    };

    let out = match api::get_object_annotation(&client, params).await {
        Ok(out) => out,
        Err(ObjectAnnotationError::BucketNotFound) => {
            tracing::error!("bucket s3://{bucket} not found");
            return Ok(ExitStatus::NotFound);
        }
        Err(ObjectAnnotationError::NotFound) => {
            match args.target_version_id.as_deref() {
                Some(v) => tracing::error!("s3://{bucket}/{key} (versionId={v}) not found"),
                None => tracing::error!("object s3://{bucket}/{key} not found"),
            }
            return Ok(ExitStatus::NotFound);
        }
        Err(ObjectAnnotationError::AnnotationNotFound) => {
            match args.target_version_id.as_deref() {
                Some(v) => tracing::error!(
                    "annotation {annotation_name} not found for s3://{bucket}/{key} (versionId={v})"
                ),
                None => {
                    tracing::error!(
                        "annotation {annotation_name} not found for s3://{bucket}/{key}"
                    )
                }
            }
            return Ok(ExitStatus::NotFound);
        }
        Err(ObjectAnnotationError::Other(e)) => return Err(e),
    };

    // Gather everything we need from `out` before consuming its payload body.
    let json = get_object_annotation_to_json(&out);
    let e_tag = out.e_tag().map(str::to_string);
    let sse = out.server_side_encryption().cloned();
    let content_length = out.content_length();
    let is_composite = matches!(out.checksum_type(), Some(ct) if *ct == ChecksumType::Composite);
    let checksum = if is_composite {
        None
    } else {
        detect_checksum(&out)
    };

    // Consume the payload body with a bounded read (moves the public
    // `annotation_payload` field). Streaming with a hard cap means a buggy or
    // hostile endpoint returning more than the 1 MiB annotation limit can't OOM
    // the process before the content-length check runs.
    let mut body = out.annotation_payload;
    let cap = annotation::MAX_ANNOTATION_PAYLOAD_LEN;
    let mut payload: Vec<u8> = Vec::new();
    while let Some(chunk) = body
        .try_next()
        .await
        .context("reading annotation payload body")?
    {
        payload.extend_from_slice(&chunk);
        if payload.len() > cap {
            anyhow::bail!(
                "annotation payload for s3://{bucket}/{key} exceeds the 1 MiB limit ({cap} bytes)"
            );
        }
    }

    // Integrity verification against the in-transit payload (pre-write). A
    // mismatch is fatal and stops us writing known-bad data; when no check
    // applies we warn but still write.
    let verified = match check_integrity(
        &payload,
        content_length,
        e_tag.as_deref(),
        sse.as_ref(),
        checksum.as_ref(),
        &bucket,
        &key,
    )? {
        IntegrityCheck::Verified => true,
        IntegrityCheck::Unverifiable => {
            warn!(
                bucket = %bucket,
                key = %key,
                "payload integrity could not be verified (no AES256 ETag and no additional checksum)."
            );
            false
        }
    };

    // Output.
    if outfile == "-" {
        // Flush before reporting success: stdout is a `LineWriter`, so a
        // payload tail with no newline in it (annotation payloads are
        // arbitrary binary) stays buffered and `write_all` alone returns
        // `Ok` even when the pipe's reader is already gone. `main` returns
        // an `ExitCode`, so that buffer is flushed by the runtime's exit
        // cleanup, which discards the error after the exit code is fixed —
        // leaving exit 0 with nothing delivered. Unlike the report paths,
        // a vanished reader here means lost object bytes, so BrokenPipe is
        // propagated rather than swallowed (see `crate::pipe_safe`).
        let mut stdout = std::io::stdout().lock();
        stdout
            .write_all(&payload)
            .and_then(|()| stdout.flush())
            .context("writing annotation payload to stdout")?;
        return Ok(ExitStatus::Success);
    }

    // Write to a temp file, verify its on-disk bytes, and only then rename it
    // onto <OUTFILE> (verify-before-rename, so a corrupt write never clobbers a
    // pre-existing file — see write_verified_output).
    write_verified_output(
        outfile,
        &payload,
        content_length,
        e_tag.as_deref(),
        sse.as_ref(),
        checksum.as_ref(),
        &bucket,
        &key,
    )?;

    println_pipe_safe(&serde_json::to_string_pretty(&json)?)?;
    let outcome = if verified {
        "written and verified"
    } else {
        "written, but integrity could NOT be verified"
    };
    info!(
        bucket = %bucket,
        key = %key,
        annotation_name = %annotation_name,
        outfile = %outfile,
        "Annotation payload {}.",
        outcome
    );
    Ok(ExitStatus::Success)
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_sdk_s3::primitives::ByteStream;

    // `detect_checksum` ignores the payload, but `annotation_payload` is a
    // required builder field, so every output carries an empty stream.
    fn empty_payload() -> ByteStream {
        ByteStream::from_static(b"")
    }

    #[test]
    fn detect_checksum_none_when_no_checksum_present() {
        let out = GetObjectAnnotationOutput::builder()
            .annotation_payload(empty_payload())
            .build();
        assert!(detect_checksum(&out).is_none());
    }

    #[test]
    fn detect_checksum_crc64nvme() {
        let out = GetObjectAnnotationOutput::builder()
            .annotation_payload(empty_payload())
            .checksum_crc64_nvme("crc64val")
            .build();
        let (algo, val) = detect_checksum(&out).expect("checksum present");
        assert_eq!(algo, ChecksumAlgorithm::Crc64Nvme);
        assert_eq!(val, "crc64val");
    }

    #[test]
    fn detect_checksum_crc32() {
        let out = GetObjectAnnotationOutput::builder()
            .annotation_payload(empty_payload())
            .checksum_crc32("crc32val")
            .build();
        let (algo, val) = detect_checksum(&out).expect("checksum present");
        assert_eq!(algo, ChecksumAlgorithm::Crc32);
        assert_eq!(val, "crc32val");
    }

    #[test]
    fn detect_checksum_crc32c() {
        let out = GetObjectAnnotationOutput::builder()
            .annotation_payload(empty_payload())
            .checksum_crc32_c("crc32cval")
            .build();
        let (algo, val) = detect_checksum(&out).expect("checksum present");
        assert_eq!(algo, ChecksumAlgorithm::Crc32C);
        assert_eq!(val, "crc32cval");
    }

    #[test]
    fn detect_checksum_sha1() {
        let out = GetObjectAnnotationOutput::builder()
            .annotation_payload(empty_payload())
            .checksum_sha1("sha1val")
            .build();
        let (algo, val) = detect_checksum(&out).expect("checksum present");
        assert_eq!(algo, ChecksumAlgorithm::Sha1);
        assert_eq!(val, "sha1val");
    }

    #[test]
    fn detect_checksum_sha256() {
        let out = GetObjectAnnotationOutput::builder()
            .annotation_payload(empty_payload())
            .checksum_sha256("sha256val")
            .build();
        let (algo, val) = detect_checksum(&out).expect("checksum present");
        assert_eq!(algo, ChecksumAlgorithm::Sha256);
        assert_eq!(val, "sha256val");
    }

    // CRC64NVME outranks every other algorithm when several are present.
    #[test]
    fn detect_checksum_prefers_crc64nvme_over_others() {
        let out = GetObjectAnnotationOutput::builder()
            .annotation_payload(empty_payload())
            .checksum_crc64_nvme("crc64val")
            .checksum_crc32("crc32val")
            .checksum_crc32_c("crc32cval")
            .checksum_sha1("sha1val")
            .checksum_sha256("sha256val")
            .build();
        let (algo, val) = detect_checksum(&out).expect("checksum present");
        assert_eq!(algo, ChecksumAlgorithm::Crc64Nvme);
        assert_eq!(val, "crc64val");
    }

    // Absent CRC64NVME, CRC32 outranks the SHA family.
    #[test]
    fn detect_checksum_prefers_crc32_over_sha() {
        let out = GetObjectAnnotationOutput::builder()
            .annotation_payload(empty_payload())
            .checksum_crc32("crc32val")
            .checksum_sha1("sha1val")
            .checksum_sha256("sha256val")
            .build();
        let (algo, val) = detect_checksum(&out).expect("checksum present");
        assert_eq!(algo, ChecksumAlgorithm::Crc32);
        assert_eq!(val, "crc32val");
    }

    // Every additional checksum S3 can return must be surfaced (not ignored),
    // so the integrity check verifies it instead of silently skipping
    // verification.
    #[test]
    fn detect_checksum_surfaces_every_new_algorithm() {
        let cases = [
            (
                GetObjectAnnotationOutput::builder()
                    .annotation_payload(empty_payload())
                    .checksum_sha512("v")
                    .build(),
                ChecksumAlgorithm::Sha512,
            ),
            (
                GetObjectAnnotationOutput::builder()
                    .annotation_payload(empty_payload())
                    .checksum_md5("v")
                    .build(),
                ChecksumAlgorithm::Md5,
            ),
            (
                GetObjectAnnotationOutput::builder()
                    .annotation_payload(empty_payload())
                    .checksum_xxhash64("v")
                    .build(),
                ChecksumAlgorithm::Xxhash64,
            ),
            (
                GetObjectAnnotationOutput::builder()
                    .annotation_payload(empty_payload())
                    .checksum_xxhash3("v")
                    .build(),
                ChecksumAlgorithm::Xxhash3,
            ),
            (
                GetObjectAnnotationOutput::builder()
                    .annotation_payload(empty_payload())
                    .checksum_xxhash128("v")
                    .build(),
                ChecksumAlgorithm::Xxhash128,
            ),
        ];
        for (out, expected) in cases {
            let (algo, val) = detect_checksum(&out).expect("checksum present");
            assert_eq!(algo, expected, "unexpected algorithm for {expected:?}");
            assert_eq!(val, "v");
        }
    }

    // The SHA family is checked before SHA512 when both are present.
    #[test]
    fn detect_checksum_prefers_sha256_over_sha512() {
        let out = GetObjectAnnotationOutput::builder()
            .annotation_payload(empty_payload())
            .checksum_sha256("sha256val")
            .checksum_sha512("sha512val")
            .build();
        let (algo, _) = detect_checksum(&out).expect("checksum present");
        assert_eq!(algo, ChecksumAlgorithm::Sha256);
    }

    #[test]
    fn check_integrity_verified_on_matching_checksum() {
        let payload = b"hello world";
        let checksum = (
            ChecksumAlgorithm::Crc64Nvme,
            annotation::compute_checksum_base64(payload, ChecksumAlgorithm::Crc64Nvme),
        );
        let res = check_integrity(
            payload,
            Some(payload.len() as i64),
            None,
            None,
            Some(&checksum),
            "b",
            "k",
        )
        .unwrap();
        assert!(matches!(res, IntegrityCheck::Verified));
    }

    #[test]
    fn check_integrity_verified_on_matching_aes256_etag() {
        let payload = b"hello";
        let etag = format!("\"{:x}\"", md5::compute(payload));
        let res = check_integrity(
            payload,
            None,
            Some(&etag),
            Some(&ServerSideEncryption::Aes256),
            None,
            "b",
            "k",
        )
        .unwrap();
        assert!(matches!(res, IntegrityCheck::Verified));
    }

    #[test]
    fn check_integrity_unverifiable_when_nothing_applies() {
        let res = check_integrity(b"hello", Some(5), None, None, None, "b", "k").unwrap();
        assert!(matches!(res, IntegrityCheck::Unverifiable));
    }

    // Every algorithm S3 can return is verified against the payload: a
    // matching checksum passes and a wrong one is an integrity error.
    #[test]
    fn check_integrity_verifies_every_new_algorithm() {
        let payload = b"hello world";
        for algo in [
            ChecksumAlgorithm::Sha512,
            ChecksumAlgorithm::Md5,
            ChecksumAlgorithm::Xxhash64,
            ChecksumAlgorithm::Xxhash3,
            ChecksumAlgorithm::Xxhash128,
        ] {
            let checksum = (
                algo.clone(),
                annotation::compute_checksum_base64(payload, algo.clone()),
            );
            let res = check_integrity(
                payload,
                Some(payload.len() as i64),
                None,
                None,
                Some(&checksum),
                "b",
                "k",
            )
            .unwrap();
            assert!(matches!(res, IntegrityCheck::Verified), "{algo:?}");

            // The same checksum does not match different bytes.
            let err = check_integrity(b"hello WORLD", None, None, None, Some(&checksum), "b", "k")
                .unwrap_err();
            assert!(
                format!("{err:#}").contains("checksum verification failed"),
                "{algo:?}: unexpected error: {err:#}"
            );
        }
    }

    // Known answers computed independently with Python's hashlib, so the
    // verification is not only consistent with itself.
    #[test]
    fn check_integrity_verifies_md5_and_sha512_known_answers() {
        for (algo, expected) in [
            (ChecksumAlgorithm::Md5, "kAFQmDzST7DWlj99KOF/cg=="),
            (
                ChecksumAlgorithm::Sha512,
                "3a81oZNherrMQXNJriBBMRLm+k6JqX6iCp7u5ktV05ohkpkqJ0/BqDa6PCOj/uu9RU1EI2Q86A4qmslPpUyknw==",
            ),
        ] {
            let checksum = (algo.clone(), expected.to_string());
            let res =
                check_integrity(b"abc", Some(3), None, None, Some(&checksum), "b", "k").unwrap();
            assert!(matches!(res, IntegrityCheck::Verified), "{algo:?}");
        }
    }

    #[test]
    fn check_integrity_err_on_unknown_algorithm() {
        // An algorithm s3util cannot recompute must return a clean error
        // rather than panic in `AdditionalChecksum::new`.
        let checksum = (
            ChecksumAlgorithm::from("UNKNOWN"),
            "anybase64value".to_string(),
        );
        let err =
            check_integrity(b"hello", None, None, None, Some(&checksum), "b", "k").unwrap_err();
        assert!(
            format!("{err:#}").contains("s3util cannot verify"),
            "unexpected error: {err:#}"
        );
    }

    #[test]
    fn check_integrity_err_on_content_length_mismatch() {
        let err = check_integrity(b"hello", Some(999), None, None, None, "b", "k").unwrap_err();
        assert!(format!("{err:#}").contains("content length mismatch"));
    }

    #[test]
    fn check_integrity_err_on_etag_mismatch() {
        // AES256 + a plain (non-multipart) ETag that does not match the payload.
        let err = check_integrity(
            b"hello",
            None,
            Some("\"00000000000000000000000000000000\""),
            Some(&ServerSideEncryption::Aes256),
            None,
            "b",
            "k",
        )
        .unwrap_err();
        assert!(format!("{err:#}").contains("ETag (MD5) verification failed"));
    }

    #[test]
    fn check_integrity_err_on_checksum_mismatch() {
        let checksum = (ChecksumAlgorithm::Crc64Nvme, "AAAAAAAAAAA=".to_string());
        let err = check_integrity(b"hello world", None, None, None, Some(&checksum), "b", "k")
            .unwrap_err();
        assert!(format!("{err:#}").contains("checksum verification failed"));
    }

    #[test]
    fn verify_saved_file_ok_when_bytes_match_checksum() {
        let payload = b"hello world";
        let checksum = (
            ChecksumAlgorithm::Crc64Nvme,
            annotation::compute_checksum_base64(payload, ChecksumAlgorithm::Crc64Nvme),
        );
        let tmp = NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), payload).unwrap();
        let res = verify_saved_file(
            tmp.path(),
            Some(payload.len() as i64),
            None,
            None,
            Some(&checksum),
            "b",
            "k",
        );
        assert!(res.is_ok(), "expected ok, got: {res:?}");
    }

    #[test]
    fn verify_saved_file_err_when_bytes_corrupted() {
        let payload = b"hello world";
        // Checksum computed over the *correct* payload; the file on disk holds
        // different bytes, simulating a corrupt write.
        let checksum = (
            ChecksumAlgorithm::Crc64Nvme,
            annotation::compute_checksum_base64(payload, ChecksumAlgorithm::Crc64Nvme),
        );
        let tmp = NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), b"totally different bytes").unwrap();
        let err =
            verify_saved_file(tmp.path(), None, None, None, Some(&checksum), "b", "k").unwrap_err();
        let msg = format!("{err:#}");
        assert!(
            msg.contains("corrupted while writing to disk"),
            "got: {msg}"
        );
    }

    #[test]
    fn verify_saved_file_ok_when_nothing_verifiable() {
        // No AES256 ETag and no additional checksum: nothing to recompute, so a
        // correctly-written file must still pass (Unverifiable is treated as
        // success, matching the pre-write path). Content-length still matches.
        let payload = b"hello world";
        let tmp = NamedTempFile::new().unwrap();
        std::fs::write(tmp.path(), payload).unwrap();
        let res = verify_saved_file(
            tmp.path(),
            Some(payload.len() as i64),
            None,
            None,
            None,
            "b",
            "k",
        );
        assert!(res.is_ok(), "expected ok, got: {res:?}");
    }

    #[test]
    fn verify_saved_file_err_when_file_unreadable() {
        // The temp file vanished (or is unreadable) between write and verify:
        // the re-read itself fails and the error names the file being verified.
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("never-written.bin");
        let err = verify_saved_file(&missing, None, None, None, None, "b", "k").unwrap_err();
        let msg = format!("{err:#}");
        assert!(
            msg.contains("re-reading the freshly-written temp file"),
            "got: {msg}"
        );
    }

    #[test]
    fn write_verified_output_preserves_existing_file_on_verify_failure() {
        // A pre-existing <OUTFILE> holding good data must survive a post-write
        // verification failure: the corrupt temp copy is discarded and the
        // destination is never overwritten. Regression guard for verifying
        // *before* the rename rather than after.
        let dir = tempfile::tempdir().unwrap();
        let outfile = dir.path().join("out.bin");
        std::fs::write(&outfile, b"PRE-EXISTING GOOD DATA").unwrap();

        let payload = b"new payload bytes";
        // Expected checksum deliberately does NOT match `payload`, so the temp
        // file — though written correctly — fails verification, standing in for
        // a corrupt write.
        let wrong_checksum = (ChecksumAlgorithm::Crc64Nvme, "AAAAAAAAAAA=".to_string());

        let err = write_verified_output(
            outfile.to_str().unwrap(),
            payload,
            Some(payload.len() as i64),
            None,
            None,
            Some(&wrong_checksum),
            "b",
            "k",
        )
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("the destination was left untouched"),
            "got: {err:#}"
        );

        // Central guarantee: the pre-existing file is intact, not clobbered...
        assert_eq!(
            std::fs::read(&outfile).unwrap(),
            b"PRE-EXISTING GOOD DATA",
            "pre-existing outfile must be preserved on verify failure"
        );
        // ...and the discarded temp file left nothing behind.
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            1,
            "only the untouched outfile should remain in the directory"
        );
    }

    #[test]
    fn write_verified_output_replaces_file_and_leaves_no_temp_on_success() {
        // On successful verification the payload is atomically renamed onto
        // <OUTFILE> (replacing prior contents) with no temp file left behind.
        let dir = tempfile::tempdir().unwrap();
        let outfile = dir.path().join("out.bin");
        std::fs::write(&outfile, b"OLD CONTENT").unwrap();

        let payload = b"hello world";
        let checksum = (
            ChecksumAlgorithm::Crc64Nvme,
            annotation::compute_checksum_base64(payload, ChecksumAlgorithm::Crc64Nvme),
        );

        write_verified_output(
            outfile.to_str().unwrap(),
            payload,
            Some(payload.len() as i64),
            None,
            None,
            Some(&checksum),
            "b",
            "k",
        )
        .unwrap();

        assert_eq!(std::fs::read(&outfile).unwrap(), payload);
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            1,
            "temp file must be renamed onto the outfile, not left behind"
        );
    }

    #[test]
    fn write_verified_output_err_when_temp_file_cannot_be_created() {
        // The <OUTFILE>'s parent directory does not exist, so the temp file
        // cannot be created next to it. write_verified_output must surface a
        // clean error naming the file rather than write anything — covering the
        // `NamedTempFile::new_in` failure arm.
        let dir = tempfile::tempdir().unwrap();
        let outfile = dir.path().join("no-such-subdir").join("out.bin");
        let payload = b"payload bytes";
        let err = write_verified_output(
            outfile.to_str().unwrap(),
            payload,
            Some(payload.len() as i64),
            None,
            None,
            None,
            "b",
            "k",
        )
        .unwrap_err();
        assert!(
            format!("{err:#}").contains("creating temp file next to"),
            "got: {err:#}"
        );
        assert!(
            !outfile.exists(),
            "no file may be created when the temp write fails"
        );
    }

    /// Saves `payload` to `outfile` with nothing to verify but its length.
    #[cfg(unix)]
    fn save_unverified(outfile: &Path, payload: &[u8]) {
        write_verified_output(
            outfile.to_str().unwrap(),
            payload,
            Some(payload.len() as i64),
            None,
            None,
            None,
            "b",
            "k",
        )
        .unwrap();
    }

    #[cfg(unix)]
    fn mode_of(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o7777
    }

    #[cfg(unix)]
    #[test]
    fn write_verified_output_gives_a_new_file_the_mode_of_an_ordinary_new_file() {
        // A saved annotation is an ordinary file: its mode follows the umask
        // instead of staying at the 0600 of the temp file it was written to.
        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("umask_probe");
        std::fs::File::create(&probe).unwrap();
        let expected = mode_of(&probe);
        let outfile = dir.path().join("out.bin");

        save_unverified(&outfile, b"hello world");

        let mode = mode_of(&outfile);
        assert_eq!(mode, expected, "{mode:o} != {expected:o}");
    }

    #[cfg(unix)]
    #[test]
    fn write_verified_output_keeps_the_mode_of_the_file_it_replaces() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let outfile = dir.path().join("out.bin");
        std::fs::write(&outfile, b"old").unwrap();
        std::fs::set_permissions(&outfile, std::fs::Permissions::from_mode(0o640)).unwrap();

        save_unverified(&outfile, b"new");

        assert_eq!(std::fs::read(&outfile).unwrap(), b"new");
        let mode = mode_of(&outfile);
        assert_eq!(mode, 0o640, "{mode:o}");
    }

    #[cfg(unix)]
    #[test]
    fn write_verified_output_drops_setuid_setgid_and_sticky_of_the_file_it_replaces() {
        use std::os::unix::fs::PermissionsExt;
        // Content from S3 must never become a setuid executable just because
        // the file it replaces was one.
        let dir = tempfile::tempdir().unwrap();
        let outfile = dir.path().join("tool");
        std::fs::write(&outfile, b"old").unwrap();
        std::fs::set_permissions(&outfile, std::fs::Permissions::from_mode(0o4755)).unwrap();
        assert_eq!(mode_of(&outfile), 0o4755);

        save_unverified(&outfile, b"new");

        let mode = mode_of(&outfile);
        assert_eq!(mode, 0o755, "{mode:o}");
    }

    #[cfg(unix)]
    #[test]
    fn write_verified_output_replaces_a_file_that_its_owner_cannot_read() {
        use std::os::unix::fs::PermissionsExt;
        // The payload is verified on the temp file, before it gets the mode of
        // the file it replaces, so a write-only <OUTFILE> can still be saved.
        let dir = tempfile::tempdir().unwrap();
        let outfile = dir.path().join("write-only.bin");
        std::fs::write(&outfile, b"old").unwrap();
        std::fs::set_permissions(&outfile, std::fs::Permissions::from_mode(0o200)).unwrap();

        save_unverified(&outfile, b"new");

        let mode = mode_of(&outfile);
        assert_eq!(mode, 0o200, "{mode:o}");
    }

    #[cfg(unix)]
    #[test]
    fn final_mode_is_none_when_the_probe_fails() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let missing_directory = dir.path().join("missing");
        let temp_file = NamedTempFile::new_in(dir.path()).unwrap();

        // A new file whose mode cannot be probed is left as it is instead of failing.
        assert_eq!(
            final_mode(
                temp_file.as_file(),
                &dir.path().join("new.bin"),
                &missing_directory
            ),
            None
        );

        // An existing file does not need the probe.
        let existing = dir.path().join("existing.bin");
        std::fs::write(&existing, b"old").unwrap();
        std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert_eq!(
            final_mode(temp_file.as_file(), &existing, &missing_directory),
            Some(0o640)
        );
    }

    #[cfg(unix)]
    #[test]
    fn restrict_group_bits_to_other_bits_test() {
        assert_eq!(restrict_group_bits_to_other_bits(0o660), 0o600);
        assert_eq!(restrict_group_bits_to_other_bits(0o664), 0o644);
        assert_eq!(restrict_group_bits_to_other_bits(0o646), 0o646);
        assert_eq!(restrict_group_bits_to_other_bits(0o674), 0o644);
        assert_eq!(restrict_group_bits_to_other_bits(0o777), 0o777);
        assert_eq!(restrict_group_bits_to_other_bits(0o000), 0o000);
    }

    #[cfg(unix)]
    #[test]
    fn write_verified_output_keeps_the_group_of_the_file_it_replaces() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let dir = tempfile::tempdir().unwrap();
        let outfile = dir.path().join("out.bin");
        std::fs::write(&outfile, b"old").unwrap();
        let directory_gid = std::fs::metadata(&outfile).unwrap().gid();

        // Another group that this user is a member of, so that the existing file can be given it.
        let Ok(output) = std::process::Command::new("id").arg("-G").output() else {
            return;
        };
        let Some(other_gid) = String::from_utf8_lossy(&output.stdout)
            .split_whitespace()
            .filter_map(|gid| gid.parse::<u32>().ok())
            .find(|gid| *gid != directory_gid)
        else {
            return;
        };
        std::os::unix::fs::chown(&outfile, None, Some(other_gid)).unwrap();
        std::fs::set_permissions(&outfile, std::fs::Permissions::from_mode(0o660)).unwrap();

        save_unverified(&outfile, b"new");

        let metadata = std::fs::metadata(&outfile).unwrap();
        assert_eq!(metadata.gid(), other_gid);
        assert_eq!(metadata.permissions().mode() & 0o777, 0o660);
    }

    #[cfg(unix)]
    #[test]
    fn final_mode_is_none_when_the_destination_metadata_cannot_be_read() {
        // <OUTFILE> may exist with a mode that must be kept, but its metadata
        // cannot be read (here: a path component is a regular file, which is
        // not a "not found" error). The umask mode of a new file must not be
        // applied then; the file keeps the 0600 of the temp file.
        let dir = tempfile::tempdir().unwrap();
        let not_a_directory = dir.path().join("plain-file");
        std::fs::write(&not_a_directory, b"x").unwrap();
        let unreadable = not_a_directory.join("out.bin");
        let error = std::fs::symlink_metadata(&unreadable).unwrap_err();
        assert_ne!(error.kind(), std::io::ErrorKind::NotFound);
        let temp_file = NamedTempFile::new_in(dir.path()).unwrap();

        assert_eq!(
            final_mode(temp_file.as_file(), &unreadable, dir.path()),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_verified_output_err_when_the_outfile_is_a_directory() {
        // The payload is written and verified, but a file cannot be renamed
        // onto a directory: the error names the outfile, the directory is left
        // as it is and the temp file is removed.
        let dir = tempfile::tempdir().unwrap();
        let outfile = dir.path().join("a-directory");
        std::fs::create_dir(&outfile).unwrap();
        let payload = b"payload bytes";

        let err = write_verified_output(
            outfile.to_str().unwrap(),
            payload,
            Some(payload.len() as i64),
            None,
            None,
            None,
            "b",
            "k",
        )
        .unwrap_err();

        assert!(
            format!("{err:#}").contains("persisting annotation payload to"),
            "got: {err:#}"
        );
        assert!(outfile.is_dir());
        assert_eq!(
            std::fs::read_dir(dir.path()).unwrap().count(),
            1,
            "the temp file must not be left behind"
        );
    }

    #[cfg(unix)]
    #[test]
    fn existing_file_mode_restricts_the_group_bits_when_the_group_cannot_be_kept() {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        // The new file cannot be given a group that this user is not a member
        // of, so the members of its own group get at most the "other" bits of
        // the file it replaces. Such a file cannot be created without
        // privileges; a system file stands in for it (only its metadata is
        // read). Skipped when run as root or when no such file is found.
        let ids = |flag: &str| -> Option<Vec<u32>> {
            let output = std::process::Command::new("id").arg(flag).output().ok()?;
            Some(
                String::from_utf8_lossy(&output.stdout)
                    .split_whitespace()
                    .filter_map(|id| id.parse().ok())
                    .collect(),
            )
        };
        let (Some(uid), Some(gids)) = (ids("-u"), ids("-G")) else {
            return;
        };
        if uid.first().is_none_or(|uid| *uid == 0) || gids.is_empty() {
            return;
        }
        let candidates = [
            "/etc/passwd",
            "/etc/group",
            "/etc/hosts",
            "/etc",
            "/usr",
            "/",
        ];
        let Some(existing) = candidates
            .iter()
            .filter_map(|path| std::fs::metadata(path).ok())
            .find(|metadata| !gids.contains(&metadata.gid()))
        else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let temp_file = NamedTempFile::new_in(dir.path()).unwrap();
        let gid_before = temp_file.as_file().metadata().unwrap().gid();

        // A debug-level subscriber, so that the fields of the log line that
        // reports the failed group change are evaluated too.
        let subscriber = tracing_subscriber::fmt()
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(std::io::sink)
            .finish();
        let mode = tracing::subscriber::with_default(subscriber, || {
            existing_file_mode(temp_file.as_file(), &existing)
        });

        let existing_mode = existing.permissions().mode() & 0o777;
        assert_eq!(
            mode,
            restrict_group_bits_to_other_bits(existing_mode),
            "{mode:o} from {existing_mode:o}"
        );
        assert_eq!(temp_file.as_file().metadata().unwrap().gid(), gid_before);
    }
}
