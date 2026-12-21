// Vendored from s3util-rs@1.10.7
//   src/bin/s3util/cli/put_bucket_encryption.rs
// Adjustments: no tests stripped; rewrote crate::cli → super
//              Per-bucket S3 client (create_client_for_bucket) ported from s3util-rs 1.13.0.
use anyhow::{Context, Result};
use tracing::info;

use s3util_rs::config::ClientConfig;
use s3util_rs::config::args::put_bucket_encryption::PutBucketEncryptionArgs;
use s3util_rs::input::json::ServerSideEncryptionConfigurationJson;
use s3util_rs::storage::s3::api;

/// Runtime entry for
/// `s3util put-bucket-encryption s3://<BUCKET> <CONFIG_FILE|->`.
///
/// Reads the configuration JSON from a file path or stdin (`-`), parses it
/// into a `ServerSideEncryptionConfigurationJson` mirror struct (AWS-CLI
/// input shape), converts to the SDK type, and issues `PutBucketEncryption`.
/// Exits silently on success.
pub async fn run_put_bucket_encryption(
    args: PutBucketEncryptionArgs,
    client_config: ClientConfig,
) -> Result<()> {
    let bucket = args
        .bucket_name()
        .map_err(|e| anyhow::anyhow!("{}", e.trim_end()))?;

    let config_arg = args
        .server_side_encryption_configuration
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("server-side-encryption-configuration source required"))?;

    let body = if config_arg == "-" {
        let mut buf = String::new();
        std::io::Read::read_to_string(&mut std::io::stdin(), &mut buf)?;
        buf
    } else {
        std::fs::read_to_string(config_arg).with_context(|| {
            format!("reading server-side-encryption configuration from {config_arg}")
        })?
    };

    let parsed: ServerSideEncryptionConfigurationJson =
        s3util_rs::input::json::from_json_str(&body)
            .with_context(|| format!("parsing JSON from {config_arg}"))?;
    let cfg = parsed.into_sdk()?;

    let client = client_config.create_client_for_bucket(&bucket).await;
    if args.dry_run {
        info!(bucket = %bucket, "[dry-run] would put bucket encryption.");
        return Ok(());
    }
    api::put_bucket_encryption(&client, &bucket, cfg).await?;
    info!(bucket = %bucket, "Bucket encryption set.");
    Ok(())
}
