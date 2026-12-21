// Vendored from s3util-rs@1.1.0
//   src/bin/s3util/cli/delete_object_tagging.rs
// Adjustments: no tests stripped; rewrote crate::cli → super
//              Per-bucket S3 client (create_client_for_bucket) ported from s3util-rs 1.13.0.

use anyhow::Result;
use tracing::info;

use s3util_rs::config::ClientConfig;
use s3util_rs::config::args::delete_object_tagging::DeleteObjectTaggingArgs;
use s3util_rs::storage::s3::api;

/// Runtime entry for `s3util delete-object-tagging s3://<BUCKET>/<KEY>`.
///
/// Builds the SDK client from `client_config`, issues `DeleteObjectTagging`,
/// removing all tags from the object. Silent on success.
pub async fn run_delete_object_tagging(
    args: DeleteObjectTaggingArgs,
    client_config: ClientConfig,
) -> Result<()> {
    let (bucket, key) = args
        .bucket_key()
        .map_err(|e| anyhow::anyhow!("{}", e.trim_end()))?;

    let client = client_config.create_client_for_bucket(&bucket).await;

    if args.dry_run {
        info!(
            bucket = %bucket,
            key = %key,
            version_id = %args.source_version_id.as_deref().unwrap_or_default(),
            "[dry-run] would delete object tagging."
        );
        return Ok(());
    }

    api::delete_object_tagging(&client, &bucket, &key, args.source_version_id.as_deref()).await?;
    info!(
        bucket = %bucket,
        key = %key,
        version_id = %args.source_version_id.as_deref().unwrap_or_default(),
        "Object tagging deleted."
    );
    Ok(())
}
