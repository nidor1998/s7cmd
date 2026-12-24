// Vendored from s3util-rs@1.1.0
//   src/bin/s3util/cli/mv.rs
// Adjustments: stripped #[cfg(test)] mod tests; rewrote crate::cli → super
// Includes the self-move guard from s3util-rs 1.8.0 (originally PR#25):
//   check_not_self_move rejects `mv` onto the same S3 object before the copy
//   runs (copy-then-delete would destroy the object on an unversioned bucket).

use anyhow::{Result, anyhow};
use tracing::{error, info};

use aws_sdk_s3::error::SdkError;
use aws_sdk_s3::operation::head_object::{HeadObjectError, HeadObjectOutput};
use url::Url;

use s3util_rs::Config;
use s3util_rs::storage::Storage;
use s3util_rs::types::StoragePath;

use super::{CopyPhase, ExitStatus, extract_keys, run_copy_phase_with};

pub async fn run_mv(config: Config) -> Result<ExitStatus> {
    let verify_distinct_objects = match check_not_self_move(&config)? {
        SelfMoveCheck::Distinct => false,
        SelfMoveCheck::Unproven => true,
    };

    let phase = run_copy_phase_with(config.clone(), verify_distinct_objects).await?;
    apply_mv_decision_tree(config, phase).await
}

/// What [`check_not_self_move`] could establish from the arguments alone.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum SelfMoveCheck {
    /// Source and target cannot be the same object.
    Distinct,
    /// The names differ but may still address one object (two spellings of
    /// one endpoint, or a bucket reached through an access point). The copy
    /// phase must compare the two objects before anything is transferred —
    /// see [`ensure_distinct_objects`].
    Unproven,
}

/// Reject `mv` when source and target resolve to the same S3 object.
///
/// `mv` is copy-then-delete, so a self-move deletes what the copy just wrote.
/// On an unversioned bucket that destroys the object outright and still exits 0;
/// on a versioned bucket it survives only because the delete happens to target
/// the pre-copy version. The target key is resolved the same way the transfer
/// resolves it, so directory-style targets are caught too:
/// `mv s3://b/dir/file s3://b/dir/` resolves to the source key itself.
///
/// Two escapes keep legitimate moves working:
/// - Different source/target endpoints may be different services, where equal
///   bucket and key names still name two distinct objects (e.g. migrating
///   between two MinIO instances that share a bucket name). Credentials and
///   profiles are deliberately NOT compared: two profiles can address the
///   same object, and the guard must still fire then. An endpoint that comes
///   from the profile is compared, though: `profile_settings` passes it on
///   as the endpoint option.
/// - An explicit `--source-version-id` turns the same-key `mv` into "promote
///   that version": the copy publishes it as the newest version and the
///   delete removes only the copied version, so nothing is destroyed. The
///   `null` pseudo-version is excluded — on an unversioned or suspended
///   bucket the copy overwrites the `null` version itself, and the delete
///   would then remove the object the copy just wrote. An empty version ID
///   is excluded as well, as it names no version.
///
/// Names alone cannot always settle the question. Equal keys with either
/// - the same bucket name on endpoints that are not provably the same
///   (`http://127.0.0.1:9000` and `http://localhost:9000` may or may not be
///   one server), or
/// - a bucket name that is an access point ARN or alias (which addresses
///   some other bucket's objects)
///
/// return [`SelfMoveCheck::Unproven`], and the copy phase then compares the
/// two objects themselves before transferring anything.
///
/// Checked before the copy runs, so nothing is transferred or deleted.
fn check_not_self_move(config: &Config) -> Result<SelfMoveCheck> {
    let (
        StoragePath::S3 {
            bucket: source_bucket,
            ..
        },
        StoragePath::S3 {
            bucket: target_bucket,
            ..
        },
    ) = (&config.source, &config.target)
    else {
        return Ok(SelfMoveCheck::Distinct);
    };

    let (source_key, target_key) = extract_keys(config)?;
    if source_key != target_key {
        return Ok(SelfMoveCheck::Distinct);
    }

    if config
        .version_id
        .as_deref()
        .is_some_and(|version_id| !version_id.is_empty() && version_id != "null")
    {
        return Ok(SelfMoveCheck::Distinct);
    }

    if source_bucket != target_bucket {
        // Two ordinary bucket names are two buckets. An access point name
        // stands for a bucket this command cannot see, which may be the one
        // on the other side.
        return Ok(
            if is_access_point_name(source_bucket) || is_access_point_name(target_bucket) {
                SelfMoveCheck::Unproven
            } else {
                SelfMoveCheck::Distinct
            },
        );
    }

    let source_endpoint = config
        .source_client_config
        .as_ref()
        .and_then(|c| c.endpoint_url.as_deref());
    let target_endpoint = config
        .target_client_config
        .as_ref()
        .and_then(|c| c.endpoint_url.as_deref());
    if !is_same_endpoint(source_endpoint, target_endpoint) {
        // Different text is not proof of different services: host aliases,
        // loopback spellings and an explicit default endpoint all reach the
        // same server. Let the copy phase compare the objects.
        return Ok(SelfMoveCheck::Unproven);
    }

    Err(anyhow!(
        "cannot mv an object onto itself: source and target both resolve to \
         s3://{source_bucket}/{source_key}. mv is copy-then-delete, so this \
         would delete the object it just wrote; use cp to rewrite an object \
         in place"
    ))
}

/// True when `bucket` is an access point ARN or alias rather than a bucket
/// name: such a name addresses the objects of some other bucket.
fn is_access_point_name(bucket: &str) -> bool {
    bucket.starts_with("arn:")
        || bucket.ends_with("-s3alias")
        || bucket.ends_with("--op-s3")
        || bucket.ends_with("--xa-s3")
        || bucket.ends_with(".mrap")
}

/// True when the two endpoint settings certainly name the same service:
/// both unset, or URLs equal after normalizing scheme and host case, the
/// scheme's default port, numeric host spellings and a trailing slash.
fn is_same_endpoint(source: Option<&str>, target: Option<&str>) -> bool {
    match (source, target) {
        (None, None) => true,
        (Some(source), Some(target)) => {
            if source == target {
                return true;
            }
            match (Url::parse(source), Url::parse(target)) {
                (Ok(source), Ok(target)) => {
                    source.scheme() == target.scheme()
                        && source.host() == target.host()
                        && source.port_or_known_default() == target.port_or_known_default()
                        && source.path().trim_end_matches('/')
                            == target.path().trim_end_matches('/')
                }
                _ => false,
            }
        }
        _ => false,
    }
}

/// Second stage of the self-move guard, for the cases
/// [`check_not_self_move`] reports as [`SelfMoveCheck::Unproven`]: compare
/// the target object with the source object before anything is transferred.
///
/// - Target absent: the two names cannot address one object. Proceed.
/// - Target present with the same ETag, size, last-modified time and
///   version id as the source: treated as the same object. Refuse.
/// - Target present and different in any of those: distinct. Proceed.
/// - Target or source cannot be inspected: refuse. Deleting the source
///   without knowing it is not the copy just written is the data-loss case
///   this guard exists for. This includes a target whose credentials may
///   write but not read: S3 answers 403, not 404, for a missing key when
///   the caller lacks `s3:ListBucket`, so "forbidden" cannot be read as
///   "absent" — the same answer comes back when the key exists and is the
///   source. The refusal names the permissions needed.
///
/// Two genuinely distinct objects with identical content written within the
/// same second are refused too; that is the safe direction.
pub(super) async fn ensure_distinct_objects(
    config: &Config,
    source: &Storage,
    target: &Storage,
    source_key: &str,
    target_key: &str,
) -> Result<()> {
    let target_head = match target
        .head_object(
            target_key,
            None,
            None,
            None,
            config.target_sse_c.clone(),
            config.target_sse_c_key.clone(),
            config.target_sse_c_key_md5.clone(),
        )
        .await
    {
        Ok(head) => head,
        Err(e) if is_head_object_not_found(&e) => return Ok(()),
        Err(e) => {
            let hint = if is_head_object_forbidden(&e) {
                " The target credentials are not allowed to read the target key: \
                 this check needs s3:GetObject on it, and s3:ListBucket on its \
                 bucket for a missing key to be reported as absent."
            } else {
                ""
            };
            return Err(anyhow!(
                "cannot verify that the mv source and target are different objects \
                 (inspecting the target failed: {e:#}); nothing was copied or deleted.{hint} \
                 Use cp, then rm the source once the copy is confirmed"
            ));
        }
    };

    let source_head = match source
        .head_object(
            source_key,
            config.version_id.clone(),
            None,
            None,
            config.source_sse_c.clone(),
            config.source_sse_c_key.clone(),
            config.source_sse_c_key_md5.clone(),
        )
        .await
    {
        Ok(head) => head,
        // The transfer reports a missing source with its own message.
        Err(e) if is_head_object_not_found(&e) => return Ok(()),
        Err(e) => {
            return Err(anyhow!(
                "cannot verify that the mv source and target are different objects \
                 (inspecting the source failed: {e:#}); nothing was copied or deleted"
            ));
        }
    };

    if is_same_object_identity(&source_head, &target_head) {
        return Err(anyhow!(
            "cannot mv an object onto itself: the source and target names differ, \
             but both lead to an object with the same ETag, size, last-modified \
             time and version id. mv is copy-then-delete, so this would delete \
             the object it just wrote; nothing was copied or deleted. If these \
             really are two separate objects, use cp and then rm the source"
        ));
    }
    Ok(())
}

/// True when two HEAD results describe what must be assumed to be one
/// object: every identifying attribute S3 reports is equal.
fn is_same_object_identity(source: &HeadObjectOutput, target: &HeadObjectOutput) -> bool {
    source.e_tag() == target.e_tag()
        && source.content_length() == target.content_length()
        && source.last_modified() == target.last_modified()
        && source.version_id() == target.version_id()
}

/// True when a `head_object` failure means "no such object" (HTTP 404).
fn is_head_object_not_found(e: &anyhow::Error) -> bool {
    e.downcast_ref::<SdkError<HeadObjectError>>()
        .and_then(|sdk| sdk.as_service_error())
        .is_some_and(|service| service.is_not_found())
}

/// True when a `head_object` failure is an access refusal (HTTP 403).
fn is_head_object_forbidden(e: &anyhow::Error) -> bool {
    e.downcast_ref::<SdkError<HeadObjectError>>()
        .and_then(|sdk| sdk.raw_response())
        .is_some_and(|response| response.status().as_u16() == 403)
}

async fn apply_mv_decision_tree(config: Config, phase: CopyPhase) -> Result<ExitStatus> {
    // Gate 1: cancellation observed during/after transfer
    if phase.cancelled {
        return Ok(ExitStatus::Cancelled);
    }

    // Gate 2: transfer error
    let outcome = match phase.transfer_result {
        Ok(o) => o,
        Err(e) => {
            error!(error = format!("{e:#}"), "copy failed; source not deleted.");
            return Err(e);
        }
    };

    // Gate 3: verification warning
    if phase.has_warning && !config.no_fail_on_verify_error {
        let msg =
            "verification failed; source not deleted (use --no-fail-on-verify-error to override)";
        error!("{msg}");
        return Err(anyhow!(msg));
    }

    // Gate 4: defensive cancellation re-check (token may have flipped between
    // gate 1 and now if a SIGINT arrived while gate 2/3 were evaluating).
    if phase.cancellation_token.is_cancelled() {
        return Ok(ExitStatus::Cancelled);
    }

    // Resolve version-id: explicit user-supplied --source-version-id wins;
    // otherwise fall back to the value captured by the transfer.
    let version_id = config.version_id.clone().or(outcome.source_version_id);

    let version_id_for_log = version_id.clone().unwrap_or_default();

    if config.dry_run {
        info!(
            key = %phase.source_key,
            version_id = %version_id_for_log,
            "[dry-run] would delete source object."
        );
        return Ok(ExitStatus::Success);
    }

    match phase
        .source_storage
        .delete_object(&phase.source_key, version_id)
        .await
    {
        Ok(_) => {
            info!(
                key = %phase.source_key,
                version_id = %version_id_for_log,
                "Source delete completed."
            );
            Ok(ExitStatus::Success)
        }
        Err(e) => {
            error!(error = format!("{e:#}"), "source delete failed.");
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    //! Unit tests for `apply_mv_decision_tree`.
    //!
    //! Mirrors the upstream s3util-rs test pattern: synthesize a `CopyPhase`
    //! directly with a `FakeSourceStorage` so each gate can be exercised
    //! without going through `run_copy_phase` (which would require a real
    //! S3 client and real network I/O).
    //!
    //! The fake `Storage` impl records every `delete_object` call and returns
    //! a configurable result. Only `delete_object` and a handful of trivial
    //! getters are reachable from `apply_mv_decision_tree`; the other
    //! `StorageTrait` methods are `unimplemented!()` and are not invoked here.
    use super::*;
    use anyhow::anyhow;
    use async_channel::Sender;
    use async_trait::async_trait;
    use aws_sdk_s3::Client;
    use aws_sdk_s3::operation::delete_object::DeleteObjectOutput;
    use aws_sdk_s3::operation::get_object::GetObjectOutput;
    use aws_sdk_s3::operation::get_object_tagging::GetObjectTaggingOutput;
    use aws_sdk_s3::operation::head_object::HeadObjectOutput;
    use aws_sdk_s3::operation::put_object::PutObjectOutput;
    use aws_sdk_s3::operation::put_object_tagging::PutObjectTaggingOutput;
    use aws_sdk_s3::types::{ChecksumMode, ObjectPart, Tagging};
    use aws_smithy_types::checksum_config::RequestChecksumCalculation;
    use leaky_bucket::RateLimiter;
    use s3util_rs::config::{CLITimeoutConfig, ClientConfig, RetryConfig, TransferConfig};
    use s3util_rs::storage::{Storage, StorageTrait};
    use s3util_rs::transfer::TransferOutcome;
    use s3util_rs::types::token::{PipelineCancellationToken, create_pipeline_cancellation_token};
    use s3util_rs::types::{
        ClientConfigLocation, ObjectChecksum, S3Credentials, SseCustomerKey, StoragePath,
        SyncStatistics,
    };
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use tokio::sync::Semaphore;

    type DeleteCall = (String, Option<String>);

    #[derive(Clone, Debug)]
    enum DeleteResult {
        Ok,
        Err(String),
    }

    #[derive(Clone, Debug)]
    struct FakeSourceStorage {
        delete_calls: Arc<Mutex<Vec<DeleteCall>>>,
        delete_result: Arc<Mutex<DeleteResult>>,
    }

    impl FakeSourceStorage {
        fn new(delete_result: DeleteResult) -> Self {
            Self {
                delete_calls: Arc::new(Mutex::new(Vec::new())),
                delete_result: Arc::new(Mutex::new(delete_result)),
            }
        }
    }

    #[async_trait]
    impl StorageTrait for FakeSourceStorage {
        fn is_local_storage(&self) -> bool {
            false
        }
        fn is_express_onezone_storage(&self) -> bool {
            false
        }
        async fn get_object(
            &self,
            _key: &str,
            _version_id: Option<String>,
            _checksum_mode: Option<ChecksumMode>,
            _range: Option<String>,
            _sse_c: Option<String>,
            _sse_c_key: SseCustomerKey,
            _sse_c_key_md5: Option<String>,
        ) -> Result<GetObjectOutput> {
            unimplemented!()
        }
        async fn get_object_tagging(
            &self,
            _key: &str,
            _version_id: Option<String>,
        ) -> Result<GetObjectTaggingOutput> {
            unimplemented!()
        }
        async fn head_object(
            &self,
            _key: &str,
            _version_id: Option<String>,
            _checksum_mode: Option<ChecksumMode>,
            _range: Option<String>,
            _sse_c: Option<String>,
            _sse_c_key: SseCustomerKey,
            _sse_c_key_md5: Option<String>,
        ) -> Result<HeadObjectOutput> {
            unimplemented!()
        }
        async fn head_object_first_part(
            &self,
            _key: &str,
            _version_id: Option<String>,
            _checksum_mode: Option<ChecksumMode>,
            _sse_c: Option<String>,
            _sse_c_key: SseCustomerKey,
            _sse_c_key_md5: Option<String>,
        ) -> Result<HeadObjectOutput> {
            unimplemented!()
        }
        async fn get_object_parts(
            &self,
            _key: &str,
            _version_id: Option<String>,
            _sse_c: Option<String>,
            _sse_c_key: SseCustomerKey,
            _sse_c_key_md5: Option<String>,
        ) -> Result<Vec<ObjectPart>> {
            unimplemented!()
        }
        async fn get_object_parts_attributes(
            &self,
            _key: &str,
            _version_id: Option<String>,
            _max_parts: i32,
            _sse_c: Option<String>,
            _sse_c_key: SseCustomerKey,
            _sse_c_key_md5: Option<String>,
        ) -> Result<Vec<ObjectPart>> {
            unimplemented!()
        }
        async fn put_object(
            &self,
            _key: &str,
            _source: Storage,
            _source_key: &str,
            _source_size: u64,
            _source_additional_checksum: Option<String>,
            _get_object_output_first_chunk: GetObjectOutput,
            _tagging: Option<String>,
            _object_checksum: Option<ObjectChecksum>,
            _if_none_match: Option<String>,
        ) -> Result<PutObjectOutput> {
            unimplemented!()
        }
        async fn put_object_tagging(
            &self,
            _key: &str,
            _version_id: Option<String>,
            _tagging: Tagging,
        ) -> Result<PutObjectTaggingOutput> {
            unimplemented!()
        }
        async fn delete_object(
            &self,
            key: &str,
            version_id: Option<String>,
        ) -> Result<DeleteObjectOutput> {
            self.delete_calls
                .lock()
                .unwrap()
                .push((key.to_string(), version_id));
            match &*self.delete_result.lock().unwrap() {
                DeleteResult::Ok => Ok(DeleteObjectOutput::builder().build()),
                DeleteResult::Err(msg) => Err(anyhow!(msg.clone())),
            }
        }
        fn get_client(&self) -> Option<Arc<Client>> {
            None
        }
        fn get_stats_sender(&self) -> Sender<SyncStatistics> {
            async_channel::unbounded().0
        }
        async fn send_stats(&self, _stats: SyncStatistics) {}
        fn get_local_path(&self) -> PathBuf {
            PathBuf::new()
        }
        fn get_rate_limit_bandwidth(&self) -> Option<Arc<RateLimiter>> {
            None
        }
        fn generate_copy_source_key(&self, _key: &str, _version_id: Option<String>) -> String {
            unimplemented!()
        }
        fn set_warning(&self) {}
    }

    /// Build a minimal Config sufficient for `apply_mv_decision_tree`. Only
    /// `no_fail_on_verify_error`, `version_id`, and `dry_run` are read by
    /// the gate logic; every other field stays at a default.
    fn minimal_config() -> Config {
        Config {
            source: StoragePath::S3 {
                bucket: "src".to_string(),
                prefix: "k".to_string(),
            },
            target: StoragePath::S3 {
                bucket: "dst".to_string(),
                prefix: "k".to_string(),
            },
            show_progress: false,
            source_client_config: None,
            target_client_config: None,
            tracing_config: None,
            transfer_config: TransferConfig {
                multipart_threshold: 8 * 1024 * 1024,
                multipart_chunksize: 8 * 1024 * 1024,
                auto_chunksize: false,
            },
            disable_tagging: false,
            server_side_copy: false,
            no_guess_mime_type: false,
            disable_multipart_verify: false,
            disable_etag_verify: false,
            disable_additional_checksum_verify: false,
            storage_class: None,
            sse: None,
            sse_kms_key_id: s3util_rs::types::SseKmsKeyId { id: None },
            source_sse_c: None,
            source_sse_c_key: SseCustomerKey { key: None },
            source_sse_c_key_md5: None,
            target_sse_c: None,
            target_sse_c_key: SseCustomerKey { key: None },
            target_sse_c_key_md5: None,
            canned_acl: None,
            additional_checksum_mode: None,
            additional_checksum_algorithm: None,
            cache_control: None,
            content_disposition: None,
            content_encoding: None,
            content_language: None,
            content_type: None,
            expires: None,
            metadata: None,
            no_sync_system_metadata: false,
            no_sync_user_defined_metadata: false,
            website_redirect: None,
            tagging: None,
            put_last_modified_metadata: false,
            disable_payload_signing: false,
            disable_content_md5_header: false,
            full_object_checksum: false,
            source_accelerate: false,
            target_accelerate: false,
            source_request_payer: false,
            target_request_payer: false,
            if_none_match: false,
            disable_stalled_stream_protection: false,
            disable_express_one_zone_additional_checksum: false,
            max_parallel_uploads: 1,
            rate_limit_bandwidth: None,
            version_id: None,
            is_stdio_source: false,
            is_stdio_target: false,
            no_fail_on_verify_error: false,
            fail_on_unreadable_source_tags: false,
            skip_existing: false,
            dry_run: false,
            // Added in s3util-rs 1.6.0: object-annotation sync toggles for
            // cp/mv. Off by default, matching the upstream test fixture.
            enable_sync_object_annotations: false,
            disable_check_annotation_etag: false,
            // Added in s3util-rs 1.13.0: default CRC64NVME checksum state.
            // Off, matching the upstream test fixture.
            enable_default_checksum: false,
            additional_checksum_mode_by_default: false,
            full_object_checksum_by_default: false,
        }
    }

    fn synth_phase(
        transfer_result: Result<TransferOutcome>,
        has_warning: bool,
        cancelled: bool,
        fake_source: Storage,
        token: PipelineCancellationToken,
    ) -> CopyPhase {
        CopyPhase {
            transfer_result,
            source_storage: fake_source,
            source_key: "key".to_string(),
            cancellation_token: token,
            cancelled,
            has_warning,
        }
    }

    /// `mv s3://b/k s3://b/k` is copy-then-delete onto the same object, which
    /// destroys it on an unversioned bucket. It must be rejected before the
    /// copy runs.
    #[test]
    fn self_move_identical_keys_is_rejected() {
        let mut config = minimal_config();
        config.source = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "dir/file.txt".to_string(),
        };
        config.target = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "dir/file.txt".to_string(),
        };

        let err = check_not_self_move(&config).expect_err("self-move must be rejected");
        assert!(
            err.to_string().contains("onto itself"),
            "error must explain the self-move, got: {err}"
        );
    }

    /// The directory-style form resolves to the source key by appending the
    /// basename, so it is the same data-loss case spelled differently.
    #[test]
    fn self_move_via_directory_style_target_is_rejected() {
        let mut config = minimal_config();
        config.source = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "dir/file.txt".to_string(),
        };
        config.target = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "dir/".to_string(),
        };

        assert!(
            check_not_self_move(&config).is_err(),
            "`mv s3://b/dir/file.txt s3://b/dir/` resolves to the source key and must be rejected"
        );
    }

    /// `mv s3://b/file.txt s3://b` — a bucket-only target resolves by appending
    /// the source basename, which for a root-level source is the source key.
    #[test]
    fn self_move_via_bucket_only_target_is_rejected() {
        let mut config = minimal_config();
        config.source = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "file.txt".to_string(),
        };
        config.target = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: String::new(),
        };

        assert!(
            check_not_self_move(&config).is_err(),
            "`mv s3://b/file.txt s3://b` resolves to the source key and must be rejected"
        );
    }

    /// The same bucket-only target is a legitimate move when the source lives in
    /// a subdirectory — it relocates the object to the bucket root.
    #[test]
    fn bucket_only_target_from_subdirectory_is_allowed() {
        let mut config = minimal_config();
        config.source = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "dir/file.txt".to_string(),
        };
        config.target = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: String::new(),
        };

        assert!(
            check_not_self_move(&config).is_ok(),
            "moving dir/file.txt to the bucket root is a genuine move"
        );
    }

    #[test]
    fn genuine_moves_are_allowed() {
        // Same bucket, different key.
        let mut config = minimal_config();
        config.source = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "a.txt".to_string(),
        };
        config.target = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "b.txt".to_string(),
        };
        assert!(check_not_self_move(&config).is_ok());

        // Same key, different bucket.
        config.target = StoragePath::S3 {
            bucket: "other".to_string(),
            prefix: "a.txt".to_string(),
        };
        assert!(check_not_self_move(&config).is_ok());

        // Directory-style target that resolves to a different key.
        config.target = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "dir/".to_string(),
        };
        assert!(check_not_self_move(&config).is_ok());

        // Non-S3 target is never a self-move.
        config.target = StoragePath::Local(PathBuf::from("/tmp/a.txt"));
        assert!(check_not_self_move(&config).is_ok());

        // Stdio on either side is never a self-move (rejected earlier by clap,
        // but the guard must not misfire or panic on it).
        config.target = StoragePath::Stdio;
        assert!(check_not_self_move(&config).is_ok());
        config.source = StoragePath::Stdio;
        config.target = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "a.txt".to_string(),
        };
        assert!(check_not_self_move(&config).is_ok());

        // Local source to S3 target — different storage kinds, never a self-move.
        config.source = StoragePath::Local(PathBuf::from("/tmp/a.txt"));
        assert!(check_not_self_move(&config).is_ok());
    }

    /// A `ClientConfig` that matters to `check_not_self_move` only through its
    /// `endpoint_url`; every other field is a neutral default.
    fn client_config_with_endpoint(endpoint_url: Option<&str>) -> ClientConfig {
        ClientConfig {
            client_config_location: ClientConfigLocation {
                aws_config_file: None,
                aws_shared_credentials_file: None,
            },
            credential: S3Credentials::FromEnvironment,
            region: None,
            endpoint_url: endpoint_url.map(String::from),
            force_path_style: false,
            accelerate: false,
            request_payer: None,
            retry_config: RetryConfig {
                aws_max_attempts: 1,
                initial_backoff_milliseconds: 0,
            },
            cli_timeout_config: CLITimeoutConfig {
                operation_timeout_milliseconds: None,
                operation_attempt_timeout_milliseconds: None,
                connect_timeout_milliseconds: None,
                read_timeout_milliseconds: None,
            },
            disable_stalled_stream_protection: false,
            request_checksum_calculation: RequestChecksumCalculation::WhenRequired,
            parallel_upload_semaphore: Arc::new(Semaphore::new(1)),
        }
    }

    /// Source and target spelling the same object: `s3://b/dir/file.txt` on
    /// both sides.
    fn self_move_shaped_config() -> Config {
        let mut config = minimal_config();
        config.source = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "dir/file.txt".to_string(),
        };
        config.target = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "dir/file.txt".to_string(),
        };
        config
    }

    /// The same bucket and key on two different endpoints are two distinct
    /// objects — e.g. migrating between two MinIO instances that share a
    /// bucket name — so the guard must not fire across endpoints.
    #[test]
    fn same_names_on_different_endpoints_are_not_a_self_move() {
        let mut config = self_move_shaped_config();
        config.source_client_config =
            Some(client_config_with_endpoint(Some("http://old-storage:9000")));
        config.target_client_config =
            Some(client_config_with_endpoint(Some("http://new-storage:9000")));

        assert!(
            check_not_self_move(&config).is_ok(),
            "equal bucket/key names on two different endpoints are two different objects"
        );
    }

    /// One side on AWS (no endpoint override), the other on a custom endpoint:
    /// different services as well.
    #[test]
    fn same_names_with_one_custom_endpoint_are_not_a_self_move() {
        let mut config = self_move_shaped_config();
        config.source_client_config = Some(client_config_with_endpoint(None));
        config.target_client_config = Some(client_config_with_endpoint(Some("http://minio:9000")));

        assert!(check_not_self_move(&config).is_ok());
    }

    /// Equal explicit endpoints are the same service, so the guard must still
    /// fire — the endpoint escape must not swallow the actual data-loss case.
    /// Credentials are deliberately not consulted: two different profiles can
    /// address the same object.
    #[test]
    fn self_move_on_the_same_explicit_endpoint_is_still_rejected() {
        let mut config = self_move_shaped_config();
        config.source_client_config = Some(client_config_with_endpoint(Some("http://minio:9000")));
        config.target_client_config = Some(client_config_with_endpoint(Some("http://minio:9000")));

        assert!(check_not_self_move(&config).is_err());
    }

    /// An explicit `--source-version-id` makes the same-key mv the "promote a
    /// version" operation: the copy publishes that version as the newest one
    /// and the delete removes only the copied version
    /// (`apply_mv_decision_tree` resolves the delete's version-id from
    /// `config.version_id` first), so nothing is destroyed.
    #[test]
    fn self_move_with_explicit_version_id_is_allowed_as_version_promotion() {
        let mut config = self_move_shaped_config();
        config.version_id = Some("3sL4kqtJlcpXroDTDmJ+rmSpXd3dIbrHY".to_string());

        assert!(check_not_self_move(&config).is_ok());
    }

    /// ...except the `null` pseudo-version: on an unversioned or suspended
    /// bucket the copy overwrites the `null` version itself, so the delete
    /// would remove the object the copy just wrote — the original hazard.
    #[test]
    fn self_move_with_null_pseudo_version_is_still_rejected() {
        let mut config = self_move_shaped_config();
        config.version_id = Some("null".to_string());

        assert!(check_not_self_move(&config).is_err());
    }

    /// An empty version ID names no version, so nothing exempts the move.
    #[test]
    fn self_move_with_empty_version_id_is_still_rejected() {
        let mut config = self_move_shaped_config();
        config.version_id = Some(String::new());

        assert!(check_not_self_move(&config).is_err());
    }

    fn self_move_config_with_endpoints(source: Option<&str>, target: Option<&str>) -> Config {
        let mut config = self_move_shaped_config();
        config.source_client_config = Some(client_config_with_endpoint(source));
        config.target_client_config = Some(client_config_with_endpoint(target));
        config
    }

    /// Spellings that a URL parser proves equal are the same service, so the
    /// guard must fire without any request: scheme/host case, the scheme's
    /// default port, a trailing slash, and numeric host forms.
    #[test]
    fn self_move_on_equivalent_endpoint_spellings_is_rejected() {
        let cases = [
            ("http://minio:9000", "http://minio:9000/"),
            ("http://minio:9000", "HTTP://MINIO:9000"),
            ("http://minio", "http://minio:80"),
            ("https://minio", "https://minio:443/"),
            ("http://127.0.0.1:9000", "http://127.1:9000"),
            ("http://minio:9000/base", "http://minio:9000/base/"),
        ];
        for (source, target) in cases {
            let config = self_move_config_with_endpoints(Some(source), Some(target));
            assert!(
                check_not_self_move(&config).is_err(),
                "{source} and {target} are one endpoint; the guard must fire"
            );
        }
    }

    /// Endpoints that differ after normalization may or may not be one
    /// server (`localhost` vs `127.0.0.1`, DNS aliases, an explicit default
    /// endpoint). The guard must neither reject a possible migration nor
    /// wave the move through: it hands over to the object comparison.
    #[test]
    fn same_names_on_unproven_endpoints_require_object_comparison() {
        let cases = [
            (Some("http://127.0.0.1:9000"), Some("http://localhost:9000")),
            (
                Some("http://old-storage:9000"),
                Some("http://new-storage:9000"),
            ),
            (Some("http://minio:9000"), Some("http://minio:9001")),
            (Some("http://minio:9000"), Some("https://minio:9000")),
            (None, Some("https://s3.us-east-1.amazonaws.com")),
            (Some("not a url"), Some("also not a url")),
        ];
        for (source, target) in cases {
            let config = self_move_config_with_endpoints(source, target);
            assert_eq!(
                check_not_self_move(&config).unwrap(),
                SelfMoveCheck::Unproven,
                "{source:?} vs {target:?}"
            );
        }
    }

    /// Different keys never need the comparison, whatever the endpoints are.
    #[test]
    fn different_keys_on_unproven_endpoints_are_distinct() {
        let mut config = self_move_config_with_endpoints(
            Some("http://127.0.0.1:9000"),
            Some("http://localhost:9000"),
        );
        config.target = StoragePath::S3 {
            bucket: "b".to_string(),
            prefix: "dir/other.txt".to_string(),
        };

        assert_eq!(
            check_not_self_move(&config).unwrap(),
            SelfMoveCheck::Distinct
        );
    }

    /// Two ordinary bucket names with the same key are the everyday
    /// bucket-to-bucket move and must not cost extra requests.
    #[test]
    fn same_key_in_two_ordinary_buckets_is_distinct() {
        let mut config = self_move_shaped_config();
        config.target = StoragePath::S3 {
            bucket: "other-bucket".to_string(),
            prefix: "dir/file.txt".to_string(),
        };

        assert_eq!(
            check_not_self_move(&config).unwrap(),
            SelfMoveCheck::Distinct
        );
    }

    /// An access point ARN or alias addresses another bucket's objects —
    /// possibly the bucket named on the other side — so equal keys need the
    /// object comparison, on either side.
    #[test]
    fn same_key_through_an_access_point_requires_object_comparison() {
        let access_points = [
            "arn:aws:s3:us-east-1:123456789012:accesspoint/my-ap",
            "my-ap-0123456789abcdef0123456789abcdef-s3alias",
            "my-ap-0123456789abcdef--op-s3",
            "my-ap--usw2-az1--xa-s3",
            "mfzwi23gnjvgw.mrap",
        ];
        for access_point in access_points {
            for access_point_is_source in [true, false] {
                let mut config = self_move_shaped_config();
                let side = StoragePath::S3 {
                    bucket: access_point.to_string(),
                    prefix: "dir/file.txt".to_string(),
                };
                if access_point_is_source {
                    config.source = side;
                } else {
                    config.target = side;
                }
                assert_eq!(
                    check_not_self_move(&config).unwrap(),
                    SelfMoveCheck::Unproven,
                    "{access_point} (source={access_point_is_source})"
                );
            }
        }
    }

    fn head(e_tag: &str, size: i64, modified_secs: i64, version: Option<&str>) -> HeadObjectOutput {
        HeadObjectOutput::builder()
            .e_tag(e_tag)
            .content_length(size)
            .last_modified(aws_smithy_types::DateTime::from_secs(modified_secs))
            .set_version_id(version.map(String::from))
            .build()
    }

    #[test]
    fn identical_head_results_are_one_object() {
        assert!(is_same_object_identity(
            &head("\"abc\"", 4, 1_700_000_000, None),
            &head("\"abc\"", 4, 1_700_000_000, None),
        ));
        assert!(is_same_object_identity(
            &head("\"abc\"", 4, 1_700_000_000, Some("v1")),
            &head("\"abc\"", 4, 1_700_000_000, Some("v1")),
        ));
    }

    #[test]
    fn head_results_differing_in_any_attribute_are_two_objects() {
        let source = head("\"abc\"", 4, 1_700_000_000, Some("v1"));
        for target in [
            head("\"abd\"", 4, 1_700_000_000, Some("v1")),
            head("\"abc\"", 5, 1_700_000_000, Some("v1")),
            head("\"abc\"", 4, 1_700_000_001, Some("v1")),
            head("\"abc\"", 4, 1_700_000_000, Some("v2")),
            head("\"abc\"", 4, 1_700_000_000, None),
        ] {
            assert!(!is_same_object_identity(&source, &target), "{target:?}");
        }
    }

    /// Only a HEAD 404 proves the target is absent; any other failure
    /// (access denied, transport) must not be read as "not found".
    #[test]
    fn only_a_head_404_counts_as_not_found() {
        use aws_sdk_s3::types::error::NotFound;
        use aws_smithy_runtime_api::http::{Response, StatusCode};
        use aws_smithy_types::body::SdkBody;

        let response =
            |status: u16| Response::new(StatusCode::try_from(status).unwrap(), SdkBody::empty());

        let not_found: SdkError<HeadObjectError> = SdkError::service_error(
            HeadObjectError::NotFound(NotFound::builder().build()),
            response(404),
        );
        assert!(is_head_object_not_found(&anyhow::Error::from(not_found)));

        let denied: SdkError<HeadObjectError> =
            SdkError::service_error(HeadObjectError::unhandled("AccessDenied"), response(403));
        assert!(!is_head_object_not_found(&anyhow::Error::from(denied)));

        assert!(!is_head_object_not_found(&anyhow!("connection refused")));
    }

    /// The guard must be wired into `run_mv` itself, not merely exist as a
    /// helper: a self-move config errors out of `run_mv` before
    /// `run_copy_phase` builds any client or touches the network. (The tests
    /// above call `check_not_self_move` directly; this one would keep passing
    /// only while `run_mv` still invokes it first.)
    #[tokio::test]
    async fn run_mv_rejects_self_move_before_any_transfer() {
        let config = self_move_shaped_config();

        let err = Box::pin(run_mv(config))
            .await
            .expect_err("run_mv must reject a self-move before transferring");
        assert!(
            err.to_string().contains("onto itself"),
            "error must be the self-move rejection, got: {err}"
        );
    }

    #[tokio::test]
    async fn gate_1_cancelled_returns_cancelled_no_delete() {
        let config = minimal_config();
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let calls = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        let phase = synth_phase(
            Ok(TransferOutcome::default()),
            false,
            true,
            Box::new(fake),
            token,
        );

        let result = apply_mv_decision_tree(config, phase).await.unwrap();
        assert!(matches!(result, ExitStatus::Cancelled));
        assert_eq!(calls.lock().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn gate_2_transfer_err_returns_err_no_delete() {
        let config = minimal_config();
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let calls = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        let phase = synth_phase(
            Err(anyhow!("transfer failed")),
            false,
            false,
            Box::new(fake),
            token,
        );

        let err = apply_mv_decision_tree(config, phase).await.unwrap_err();
        assert!(err.to_string().contains("transfer failed"));
        assert_eq!(calls.lock().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn gate_3_warning_without_flag_returns_err_no_delete() {
        let config = minimal_config();
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let calls = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        let phase = synth_phase(
            Ok(TransferOutcome::default()),
            true,
            false,
            Box::new(fake),
            token,
        );

        let err = apply_mv_decision_tree(config, phase).await.unwrap_err();
        assert!(err.to_string().contains("verification failed"));
        assert_eq!(calls.lock().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn gate_3_warning_with_flag_proceeds_to_delete() {
        let mut config = minimal_config();
        config.no_fail_on_verify_error = true;
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let calls = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        let phase = synth_phase(
            Ok(TransferOutcome::default()),
            true,
            false,
            Box::new(fake),
            token,
        );

        let result = apply_mv_decision_tree(config, phase).await.unwrap();
        assert!(matches!(result, ExitStatus::Success));
        assert_eq!(calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn gate_4_late_cancellation_returns_cancelled_no_delete() {
        let config = minimal_config();
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let calls = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        // Trip the token but leave phase.cancelled = false so only gate 4 catches it.
        token.cancel();
        let phase = synth_phase(
            Ok(TransferOutcome::default()),
            false,
            false,
            Box::new(fake),
            token,
        );

        let result = apply_mv_decision_tree(config, phase).await.unwrap();
        assert!(matches!(result, ExitStatus::Cancelled));
        assert_eq!(calls.lock().unwrap().len(), 0);
    }

    #[tokio::test]
    async fn delete_ok_returns_success() {
        let config = minimal_config();
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let calls = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        let phase = synth_phase(
            Ok(TransferOutcome::default()),
            false,
            false,
            Box::new(fake),
            token,
        );

        let result = apply_mv_decision_tree(config, phase).await.unwrap();
        assert!(matches!(result, ExitStatus::Success));
        let recorded = calls.lock().unwrap().clone();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, "key");
    }

    #[tokio::test]
    async fn delete_err_returns_err() {
        let config = minimal_config();
        let fake = FakeSourceStorage::new(DeleteResult::Err("delete boom".to_string()));
        let calls = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        let phase = synth_phase(
            Ok(TransferOutcome::default()),
            false,
            false,
            Box::new(fake),
            token,
        );

        let err = apply_mv_decision_tree(config, phase).await.unwrap_err();
        assert!(err.to_string().contains("delete boom"));
        assert_eq!(calls.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn version_id_explicit_wins_over_captured() {
        let mut config = minimal_config();
        config.version_id = Some("USER".to_string());
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let recorded = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        let outcome = TransferOutcome {
            source_version_id: Some("CAPTURED".to_string()),
        };
        let phase = synth_phase(Ok(outcome), false, false, Box::new(fake), token);

        let _ = apply_mv_decision_tree(config, phase).await.unwrap();
        let calls = recorded.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, Some("USER".to_string()));
    }

    #[tokio::test]
    async fn version_id_falls_back_to_captured() {
        let config = minimal_config();
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let recorded = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        let outcome = TransferOutcome {
            source_version_id: Some("CAPTURED".to_string()),
        };
        let phase = synth_phase(Ok(outcome), false, false, Box::new(fake), token);

        let _ = apply_mv_decision_tree(config, phase).await.unwrap();
        let calls = recorded.lock().unwrap().clone();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, Some("CAPTURED".to_string()));
    }

    #[tokio::test]
    async fn dry_run_skips_source_delete() {
        let mut config = minimal_config();
        config.dry_run = true;
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let calls = fake.delete_calls.clone();
        let token = create_pipeline_cancellation_token();
        let phase = synth_phase(
            Ok(TransferOutcome::default()),
            false,
            false,
            Box::new(fake),
            token,
        );

        let result = apply_mv_decision_tree(config, phase).await.unwrap();
        assert!(matches!(result, ExitStatus::Success));
        assert_eq!(
            calls.lock().unwrap().len(),
            0,
            "dry-run must NOT call delete_object on source"
        );
    }

    // ── FakeSourceStorage coverage ──────────────────────────────────────
    //
    // These tests exercise the trait-impl bodies directly. The decision-tree
    // tests above only invoke `delete_object`, so without these tests every
    // other method (getters returning defaults, `unimplemented!` panics on the
    // unused methods) shows up as uncovered. Mirrored from the upstream
    // s3util-rs mv.rs test module.

    #[test]
    fn fake_source_storage_storage_type_flags_are_false() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        assert!(!fake.is_local_storage());
        assert!(!fake.is_express_onezone_storage());
    }

    #[test]
    fn fake_source_storage_simple_getters_return_defaults() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        assert!(fake.get_client().is_none());
        assert!(fake.get_rate_limit_bandwidth().is_none());
        assert_eq!(fake.get_local_path(), PathBuf::new());
        // set_warning is a no-op on the fake; just confirm it doesn't panic.
        fake.set_warning();
    }

    #[tokio::test]
    async fn fake_source_storage_send_stats_does_not_panic() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        fake.send_stats(SyncStatistics::SyncBytes(0)).await;
        // get_stats_sender returns a fresh unbounded channel — must not panic.
        let _sender = fake.get_stats_sender();
    }

    #[tokio::test]
    #[should_panic(expected = "not implemented")]
    async fn fake_source_storage_get_object_panics_unimplemented() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let _ = fake
            .get_object(
                "k",
                None,
                None,
                None,
                None,
                SseCustomerKey { key: None },
                None,
            )
            .await;
    }

    #[tokio::test]
    #[should_panic(expected = "not implemented")]
    async fn fake_source_storage_get_object_tagging_panics_unimplemented() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let _ = fake.get_object_tagging("k", None).await;
    }

    #[tokio::test]
    #[should_panic(expected = "not implemented")]
    async fn fake_source_storage_head_object_panics_unimplemented() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let _ = fake
            .head_object(
                "k",
                None,
                None,
                None,
                None,
                SseCustomerKey { key: None },
                None,
            )
            .await;
    }

    #[tokio::test]
    #[should_panic(expected = "not implemented")]
    async fn fake_source_storage_head_object_first_part_panics_unimplemented() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let _ = fake
            .head_object_first_part("k", None, None, None, SseCustomerKey { key: None }, None)
            .await;
    }

    #[tokio::test]
    #[should_panic(expected = "not implemented")]
    async fn fake_source_storage_get_object_parts_panics_unimplemented() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let _ = fake
            .get_object_parts("k", None, None, SseCustomerKey { key: None }, None)
            .await;
    }

    #[tokio::test]
    #[should_panic(expected = "not implemented")]
    async fn fake_source_storage_get_object_parts_attributes_panics_unimplemented() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let _ = fake
            .get_object_parts_attributes("k", None, 0, None, SseCustomerKey { key: None }, None)
            .await;
    }

    #[tokio::test]
    #[should_panic(expected = "not implemented")]
    async fn fake_source_storage_put_object_tagging_panics_unimplemented() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let tagging = Tagging::builder()
            .set_tag_set(Some(vec![]))
            .build()
            .unwrap();
        let _ = fake.put_object_tagging("k", None, tagging).await;
    }

    #[tokio::test]
    #[should_panic(expected = "not implemented")]
    async fn fake_source_storage_put_object_panics_unimplemented() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let inner = FakeSourceStorage::new(DeleteResult::Ok);
        let storage: Storage = Box::new(inner);
        let _ = fake
            .put_object(
                "k",
                storage,
                "src_k",
                0,
                None,
                GetObjectOutput::builder().build(),
                None,
                None,
                None,
            )
            .await;
    }

    #[test]
    #[should_panic(expected = "not implemented")]
    fn fake_source_storage_generate_copy_source_key_panics_unimplemented() {
        let fake = FakeSourceStorage::new(DeleteResult::Ok);
        let _ = fake.generate_copy_source_key("k", None);
    }
}
