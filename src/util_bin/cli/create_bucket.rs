// Vendored from s3util-rs@1.12.2
//   src/bin/s3util/cli/create_bucket.rs
// Adjustments: the run_create_bucket doc comment describes the HeadBucket
//              check as a preflight that cannot close the race with another
//              process creating the bucket (upstream says an existing
//              bucket's tags are never replaced). The code is unchanged; the
//              upstream file already targets `super::ExitStatus`.
//              Per-bucket S3 client (create_client_for_bucket) ported from s3util-rs 1.13.0.

use anyhow::Result;
use tracing::info;

use aws_sdk_s3::types::{BucketNamespace, Tagging};
use s3util_rs::config::ClientConfig;
use s3util_rs::config::args::create_bucket::CreateBucketArgs;
use s3util_rs::storage::s3::api::{self, HeadError};

use super::ExitStatus;
use super::tagging::parse_tagging_to_tags;

/// Runtime entry for `s3util create-bucket s3://<BUCKET>`.
///
/// Issues `CreateBucket` using the region from `--target-region`. With
/// `--tagging`, follows up with `PutBucketTagging`. A preflight `HeadBucket`
/// first refuses a bucket that exists, or whose absence it cannot confirm
/// (exit 1). The preflight cannot stop another process from creating the
/// bucket between the check and `CreateBucket`; in that window the tagging
/// step can still replace that bucket's tags. If the tagging step fails
/// after the bucket has been created, exits with [`ExitStatus::Warning`]
/// (exit code 3) and logs a warning explaining the partial state.
/// No automatic rollback is performed.
pub async fn run_create_bucket(
    args: CreateBucketArgs,
    client_config: ClientConfig,
) -> Result<ExitStatus> {
    let bucket = args
        .bucket_name()
        .map_err(|e| anyhow::anyhow!("{}", e.trim_end()))?;

    // Pre-parse tagging so dry-run validates user input before short-circuit.
    let tagging = if let Some(raw_tagging) = args.tagging.as_deref() {
        let tags = parse_tagging_to_tags(raw_tagging)?;
        Some(Tagging::builder().set_tag_set(Some(tags)).build()?)
    } else {
        None
    };

    // Account-regional bucket options. Both flags are validated by clap's
    // value_parsers and clap enforces that they are supplied together, so the
    // location constraint is present exactly when the namespace is.
    let bucket_namespace = args.bucket_namespace.as_deref().map(BucketNamespace::from);
    let location_constraint = args.create_bucket_configuration.as_deref();

    let client = client_config.create_client_for_bucket(&bucket).await;

    // PutBucketTagging replaces the whole tag set, so it must only follow a
    // create that made a new bucket. In us-east-1, CreateBucket answers 200
    // for a bucket the caller already owns, which would let the tagging step
    // overwrite that bucket's tags. So `--tagging` probes too (a dry run makes
    // no request for it) and refuses a bucket that is already there or that
    // it cannot confirm is missing.
    let probe_for_tagging = tagging.is_some() && !args.dry_run;
    if args.if_not_exists || probe_for_tagging {
        match api::head_bucket(&client, &bucket).await {
            Ok(_) if args.if_not_exists => {
                if args.dry_run {
                    info!(bucket = %bucket, "[dry-run] would skip: bucket exists.");
                } else {
                    info!(bucket = %bucket, "Bucket exists; skipping create.");
                }
                return Ok(ExitStatus::Success);
            }
            Ok(_) => {
                return Err(anyhow::anyhow!(
                    "bucket s3://{bucket} already exists; nothing was created or tagged. \
                     Use put-bucket-tagging to change the tags of an existing bucket."
                ));
            }
            Err(HeadError::BucketNotFound) | Err(HeadError::NotFound) => {
                // bucket doesn't exist — fall through to the normal create flow
            }
            Err(HeadError::Other(e)) if args.if_not_exists => return Err(e),
            Err(HeadError::Other(e)) => {
                // A 403 (no s3:ListBucket), throttling or a network error
                // leaves it unknown whether the bucket exists, and CreateBucket
                // would succeed for one the caller owns. Stop rather than risk
                // replacing its tags. The way out is only safe for a bucket
                // that is known to be new, so the message says so.
                return Err(e.context(format!(
                    "could not confirm that bucket s3://{bucket} does not exist; \
                     nothing was created or tagged (only if you are sure it does \
                     not exist yet, create it without --tagging, then run \
                     put-bucket-tagging; on an existing bucket put-bucket-tagging \
                     replaces the whole tag set)"
                )));
            }
        }
    }

    if args.dry_run {
        info!(bucket = %bucket, "[dry-run] would create bucket.");
        if let Some(bucket_namespace) = args.bucket_namespace.as_deref() {
            info!(
                bucket = %bucket,
                bucket_namespace,
                location_constraint = location_constraint.unwrap_or_default(),
                "[dry-run] would use account-regional bucket namespace."
            );
        }
        if tagging.is_some() {
            info!(bucket = %bucket, "[dry-run] would put bucket tagging.");
        }
        return Ok(ExitStatus::Success);
    }

    api::create_bucket(&client, &bucket, bucket_namespace, location_constraint).await?;
    info!(bucket = %bucket, "Bucket created.");

    if let Some(tagging) = tagging {
        if let Err(e) = api::put_bucket_tagging(&client, &bucket, tagging).await {
            tracing::warn!(
                error = format!("{e:#}"),
                "bucket s3://{bucket} was created but PutBucketTagging failed; \
                 the bucket exists untagged. Retry tagging or delete the bucket manually."
            );
            return Ok(ExitStatus::Warning);
        }
        info!(bucket = %bucket, "Bucket tagging set.");
    }

    Ok(ExitStatus::Success)
}
