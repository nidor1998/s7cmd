use clap::{CommandFactory, Parser, Subcommand};
use clap_complete::shells::Shell;
use clap_verbosity_flag::{Verbosity, WarnLevel};
use std::sync::LazyLock;

#[cfg(feature = "version")]
use shadow_rs::shadow;

#[cfg(feature = "version")]
shadow!(build);

#[derive(Parser, Clone, Debug)]
#[cfg_attr(
    feature = "version",
    command(version = format!(
        "{} ({} {}), {}",
        build::PKG_VERSION,
        build::SHORT_COMMIT,
        build::BUILD_TARGET,
        build::RUST_VERSION
    ))
)]
#[cfg_attr(not(feature = "version"), command(version))]
#[command(
    name = "s7cmd",
    about = "Reliable, flexible, and fast command-line tool for Amazon S3",
    arg_required_else_help = true,
    // clap 4.6 has no per-subcommand help_heading in derive, so the grouped
    // listing below is static. The order/names must match the `Cmd` enum
    // variants — `tests/cli_help.rs::top_level_help_*` exercise the basics,
    // but adding/renaming a subcommand requires a manual edit here.
    help_template = "\
{about-with-newline}
{usage-heading} {usage}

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
{options}{after-help}",
)]
pub struct Cli {
    /// Generate shell completions for s7cmd (all subcommands) and exit.
    ///
    /// Equivalent to `<subcommand> --auto-complete-shell <SHELL>`,
    /// but does not require picking a subcommand.
    #[arg(long, value_enum, value_name = "SHELL", global = false)]
    pub auto_complete_shell: Option<Shell>,

    #[command(subcommand)]
    pub command: Option<Cmd>,
}

/// Upper bound on `batch-run --parallel`. An unbounded worker count has two
/// failure modes: `tokio::sync::Semaphore::new` panics — aborting the whole
/// process with exit 101 — once the value exceeds `usize::MAX >> 3`, and even
/// a large-but-valid value would spawn that many concurrent dispatch tasks,
/// exhausting file descriptors / connections. 1024 concurrent whole-subcommand
/// executions is already far beyond any practical batch workload (each line
/// may itself be a multi-worker transfer), so the cap stays generous while
/// keeping the knob safe. `0` (use all logical CPUs) is always accepted.
pub(crate) const MAX_PARALLEL: usize = 1024;

/// Value parser for `--parallel`. Accepts `0..=MAX_PARALLEL`, rejecting an
/// oversized or non-numeric value at clap parse time (clean exit 2) rather
/// than letting it reach `Semaphore::new` and panic (exit 101). Mirrors the
/// custom-parser style used for `presign --expires-in` upstream.
fn parse_parallel(s: &str) -> Result<usize, String> {
    let n: usize = s
        .parse()
        .map_err(|_| format!("invalid value '{s}': expected an integer in 0..={MAX_PARALLEL}"))?;
    if n > MAX_PARALLEL {
        return Err(format!("--parallel must be no more than {MAX_PARALLEL}"));
    }
    Ok(n)
}

#[derive(clap::Args, Clone, Debug)]
pub struct BatchRunArgs {
    /// Path to a script file with s7cmd commands, or `-` to read from stdin.
    #[arg(value_name = "FILE")]
    pub script: String,

    /// Number of commands to run concurrently. 1 = sequential (default).
    /// 0 = use all logical CPUs. Must be no more than 1024;
    /// an oversized value is rejected at parse time rather than panicking the
    /// tokio semaphore.
    #[arg(long, default_value_t = 1, value_name = "N", value_parser = parse_parallel)]
    pub parallel: usize,

    /// Execute commands as they are read from stdin (no progress bar).
    /// By default, all commands are read first, then executed.
    #[arg(long)]
    pub streaming: bool,

    /// Continue executing remaining commands after any non-zero exit
    /// (failure or warning). By default, the first non-zero exit stops
    /// execution (sequential) or prevents new commands from starting
    /// (parallel). Mutually exclusive with `--max-errors` and
    /// `--continue-on-warning`.
    #[arg(long, conflicts_with_all = ["max_errors", "continue_on_warning"])]
    pub continue_on_error: bool,

    /// Continue executing remaining commands after a per-line warning
    /// (exit codes 3 and 4 — `EXIT_CODE_WARNING` and `EXIT_CODE_NOT_FOUND`).
    /// True failures (any other non-zero exit) still stop the run
    /// according to `--max-errors` (or the default first-failure stop).
    /// Mutually exclusive with `--continue-on-error`.
    #[arg(long, conflicts_with = "continue_on_error")]
    pub continue_on_warning: bool,

    /// Stop spawning new commands once `N` failures have been recorded
    /// (graceful: in-flight commands complete). Must be >= 1. When
    /// omitted, the run stops on the first failure — the same behavior
    /// as no flag at all. Mutually exclusive with `--continue-on-error`.
    /// When combined with `--continue-on-warning`, only true failures
    /// (non-warning non-zero exits) count toward `N`.
    ///
    /// In parallel mode this only stops NEW spawns; in-flight commands
    /// run to completion. When `--parallel` is close to or exceeds the
    /// total line count, every line may already be in flight by the
    /// time the threshold trips, so the threshold has no visible effect.
    /// Send SIGINT to cancel in-flight work.
    #[arg(
        long,
        value_name = "N",
        value_parser = clap::value_parser!(u64).range(1..),
    )]
    pub max_errors: Option<u64>,

    /// Suppress the end-of-run summary line on stderr.
    #[arg(long)]
    pub no_summary: bool,

    /// Suppress the live progress bar on stderr (the end-of-run summary
    /// is still printed unless `--no-summary` is also set). Useful when
    /// stderr is a TTY but you want machine-readable log output —
    /// terminal multiplexers, `script(1)`, some CI runners. Has no
    /// effect with `--streaming` or non-TTY stderr, which already
    /// suppress the bar.
    #[arg(long)]
    pub no_progress: bool,

    /// Only validate the script's format. Stops at the first
    /// problematic line, reports it at error level, and exits 1 — no
    /// command is executed. On success an info-level message is logged.
    /// Verbosity is forced to at least info while this flag is set so
    /// the success message is visible at the default warn level.
    #[arg(long)]
    pub check_format: bool,

    // Tracing flags — same names as every other subcommand's tracing
    // block. AWS auth/endpoint flags are intentionally NOT included
    // (each per-line subcommand brings its own).
    /// Show trace as json format.
    #[arg(long, default_value_t = false, help_heading = "Tracing/Logging")]
    pub json_tracing: bool,

    /// Enable aws sdk tracing.
    #[arg(long, default_value_t = false, help_heading = "Tracing/Logging")]
    pub aws_sdk_tracing: bool,

    /// Show span event tracing.
    #[arg(long, default_value_t = false, help_heading = "Tracing/Logging")]
    pub span_events_tracing: bool,

    /// Disable ANSI terminal colors.
    #[arg(long, default_value_t = false, help_heading = "Tracing/Logging")]
    pub disable_color_tracing: bool,

    #[command(flatten)]
    pub verbosity: Verbosity<WarnLevel>,
}

#[derive(Subcommand, Clone, Debug)]
pub enum Cmd {
    // Object Operations
    /// List S3 objects
    Ls(Box<s3ls_rs::CLIArgs>),
    /// Copy objects from/to S3 (or S3 to S3)
    Cp(s3util_rs::config::args::CpArgs),
    /// Move objects from/to S3 (copy then delete source)
    Mv(s3util_rs::config::args::MvArgs),
    /// Rename an S3 object within an Express One Zone bucket (atomic server-side rename)
    Rename(s3util_rs::config::args::RenameArgs),
    /// Delete a single S3 object
    Rm(s3util_rs::config::args::RmArgs),
    // Renamed from `restore-object`; the old name is kept as a hidden
    // alias for backward compatibility.
    /// Restore an archived S3 object
    ///
    /// This subcommand was formerly named `restore-object`. The old name is
    /// still accepted for backward compatibility.
    #[command(name = "restore", alias = "restore-object")]
    RestoreObject(s3util_rs::config::args::RestoreObjectArgs),
    /// Generate a pre-signed URL for an S3 object (GET only)
    Presign(s3util_rs::config::args::PresignArgs),
    /// Synchronize files between local and S3 (or S3 to S3)
    Sync(Box<s3sync::CLIArgs>),
    /// Bulk-delete S3 objects
    Clean(Box<s3rm_rs::CLIArgs>),

    // Object Metadata
    /// Head an S3 object
    HeadObject(s3util_rs::config::args::HeadObjectArgs),
    /// Get an S3 object's tagging
    GetObjectTagging(s3util_rs::config::args::GetObjectTaggingArgs),
    /// Put tagging on an S3 object
    PutObjectTagging(s3util_rs::config::args::PutObjectTaggingArgs),
    /// Delete tagging from an S3 object
    DeleteObjectTagging(s3util_rs::config::args::DeleteObjectTaggingArgs),

    // Object Annotation
    /// Download a named annotation payload from an S3 object
    GetObjectAnnotation(s3util_rs::config::args::GetObjectAnnotationArgs),
    /// Attach a named annotation payload to an S3 object
    PutObjectAnnotation(s3util_rs::config::args::PutObjectAnnotationArgs),
    /// Delete a named annotation from an S3 object
    DeleteObjectAnnotation(s3util_rs::config::args::DeleteObjectAnnotationArgs),
    /// List the annotations of an S3 object and print them as JSON
    ListObjectAnnotations(s3util_rs::config::args::ListObjectAnnotationsArgs),

    // Bucket Operations
    /// Create an S3 bucket
    CreateBucket(s3util_rs::config::args::CreateBucketArgs),
    /// Delete an S3 bucket
    DeleteBucket(s3util_rs::config::args::DeleteBucketArgs),
    /// Head an S3 bucket
    HeadBucket(s3util_rs::config::args::HeadBucketArgs),

    // Bucket Tagging
    /// Get a bucket's tagging
    GetBucketTagging(s3util_rs::config::args::GetBucketTaggingArgs),
    /// Put tagging on a bucket
    PutBucketTagging(s3util_rs::config::args::PutBucketTaggingArgs),
    /// Delete tagging from a bucket
    DeleteBucketTagging(s3util_rs::config::args::DeleteBucketTaggingArgs),

    // Bucket Policy
    /// Get a bucket's policy
    GetBucketPolicy(s3util_rs::config::args::GetBucketPolicyArgs),
    /// Put a bucket policy
    PutBucketPolicy(s3util_rs::config::args::PutBucketPolicyArgs),
    /// Delete a bucket's policy
    DeleteBucketPolicy(s3util_rs::config::args::DeleteBucketPolicyArgs),

    // Bucket Versioning
    /// Get a bucket's versioning configuration
    GetBucketVersioning(s3util_rs::config::args::GetBucketVersioningArgs),
    /// Put a bucket versioning configuration
    PutBucketVersioning(s3util_rs::config::args::PutBucketVersioningArgs),

    // Bucket Lifecycle
    /// Get a bucket's lifecycle configuration
    GetBucketLifecycleConfiguration(s3util_rs::config::args::GetBucketLifecycleConfigurationArgs),
    /// Put a bucket lifecycle configuration
    PutBucketLifecycleConfiguration(s3util_rs::config::args::PutBucketLifecycleConfigurationArgs),
    /// Delete a bucket's lifecycle configuration
    DeleteBucketLifecycleConfiguration(
        s3util_rs::config::args::DeleteBucketLifecycleConfigurationArgs,
    ),

    // Bucket Encryption
    /// Get a bucket's encryption configuration
    GetBucketEncryption(s3util_rs::config::args::GetBucketEncryptionArgs),
    /// Put a bucket encryption configuration
    PutBucketEncryption(s3util_rs::config::args::PutBucketEncryptionArgs),
    /// Delete a bucket's encryption configuration
    DeleteBucketEncryption(s3util_rs::config::args::DeleteBucketEncryptionArgs),

    // Bucket CORS
    /// Get a bucket's CORS configuration
    GetBucketCors(s3util_rs::config::args::GetBucketCorsArgs),
    /// Put a bucket CORS configuration
    PutBucketCors(s3util_rs::config::args::PutBucketCorsArgs),
    /// Delete a bucket's CORS configuration
    DeleteBucketCors(s3util_rs::config::args::DeleteBucketCorsArgs),

    // Bucket Public Access Block
    /// Get a bucket's public access block configuration
    GetPublicAccessBlock(s3util_rs::config::args::GetPublicAccessBlockArgs),
    /// Put a bucket public access block configuration
    PutPublicAccessBlock(s3util_rs::config::args::PutPublicAccessBlockArgs),
    /// Delete a bucket's public access block configuration
    DeletePublicAccessBlock(s3util_rs::config::args::DeletePublicAccessBlockArgs),

    // Bucket Website
    /// Get a bucket's website configuration
    GetBucketWebsite(s3util_rs::config::args::GetBucketWebsiteArgs),
    /// Put a bucket website configuration
    PutBucketWebsite(s3util_rs::config::args::PutBucketWebsiteArgs),
    /// Delete a bucket's website configuration
    DeleteBucketWebsite(s3util_rs::config::args::DeleteBucketWebsiteArgs),

    // Bucket Logging
    /// Get a bucket's logging configuration
    GetBucketLogging(s3util_rs::config::args::GetBucketLoggingArgs),
    /// Put a bucket logging configuration
    PutBucketLogging(s3util_rs::config::args::PutBucketLoggingArgs),

    // Bucket Notification
    /// Get a bucket's notification configuration
    GetBucketNotificationConfiguration(
        s3util_rs::config::args::GetBucketNotificationConfigurationArgs,
    ),
    /// Put a bucket notification configuration
    PutBucketNotificationConfiguration(
        s3util_rs::config::args::PutBucketNotificationConfigurationArgs,
    ),

    // Bucket Replication
    /// Get a bucket's replication configuration
    GetBucketReplication(s3util_rs::config::args::GetBucketReplicationArgs),
    /// Put a bucket replication configuration
    PutBucketReplication(s3util_rs::config::args::PutBucketReplicationArgs),
    /// Delete a bucket's replication configuration
    DeleteBucketReplication(s3util_rs::config::args::DeleteBucketReplicationArgs),

    // Bucket Transfer Acceleration
    /// Get a bucket's transfer acceleration configuration
    GetBucketAccelerateConfiguration(s3util_rs::config::args::GetBucketAccelerateConfigurationArgs),
    /// Put a bucket transfer acceleration configuration
    PutBucketAccelerateConfiguration(s3util_rs::config::args::PutBucketAccelerateConfigurationArgs),

    // Bucket Request Payment
    /// Get a bucket's request payment configuration
    GetBucketRequestPayment(s3util_rs::config::args::GetBucketRequestPaymentArgs),
    /// Put a bucket request payment configuration
    PutBucketRequestPayment(s3util_rs::config::args::PutBucketRequestPaymentArgs),

    // Bucket Policy Status
    /// Get a bucket's policy status (whether the policy makes the bucket public)
    GetBucketPolicyStatus(s3util_rs::config::args::GetBucketPolicyStatusArgs),

    // Batch
    /// Run s7cmd commands from a file (or - for stdin)
    BatchRun(BatchRunArgs),
}

/// Build the s7cmd `Command` with `--auto-complete-shell` hidden on every
/// subcommand. The flag is inherited from each upstream args struct (we
/// cannot remove it), but it's redundant with the top-level
/// `--auto-complete-shell` — both produce the same full-tree completion.
///
/// `hide(true)` alone only suppresses the flag from `--help`. clap_complete
/// does not honor `hide(true)` for args, so we additionally clear the long
/// name to keep it out of generated completion scripts, and clear the env
/// source: upstream declares the arg with `env`, so an exported
/// `AUTO_COMPLETE_SHELL` would otherwise still populate it and fire its
/// clap side effects (`default_value_if` defaulting sync source/target to
/// `s3://ignored`, `required_unless_present` lifting required util targets)
/// even though dispatch ignores the parsed value. With both cleared, the
/// arg id stays and `FromArgMatches` derives `auto_complete_shell: None`;
/// users who want completions use the top-level `--auto-complete-shell`.
#[allow(dead_code)] // used from main.rs; cli_routing integration test includes this file directly
pub fn cli_command() -> clap::Command {
    // The clap `Command` tree is large (~40 subcommands embedding sizable
    // upstream arg structs from s3sync, s3util_rs, etc.) and rebuilding
    // it on every call dominates `batch-run` startup at scale: phase 2 of
    // `run_read_all` calls this once per script line on a single thread,
    // serially, before any AWS work begins. Cache and clone instead — the
    // mutations below are idempotent and don't depend on inputs, so the
    // cached tree is reusable across all callers.
    CLI_COMMAND.clone()
}

static CLI_COMMAND: LazyLock<clap::Command> = LazyLock::new(build_cli_command);

fn build_cli_command() -> clap::Command {
    // Cap help-text wrap width so long flag descriptions stay readable on
    // wide terminals (otherwise clap wraps at the detected terminal width
    // and produces 200+ char lines). Requires the clap `wrap_help`
    // feature for terminal-size detection. Propagates to subcommands.
    let mut cmd = Cli::command().max_term_width(100);
    let names: Vec<String> = cmd
        .get_subcommands()
        .map(|s| s.get_name().to_string())
        .collect();
    for name in names {
        cmd = cmd.mut_subcommand(name, |sub| {
            let has_flag = sub
                .get_arguments()
                .any(|a| a.get_id().as_str() == "auto_complete_shell");
            let sub = if has_flag {
                sub.mut_arg("auto_complete_shell", |a| {
                    a.hide(true)
                        .long(None::<&'static str>)
                        .env(None::<&'static str>)
                })
            } else {
                sub
            };
            // Upstream parsers (s3sync, s3ls-rs, s3rm-rs) declare their own
            // `version`, so `s7cmd sync --version` would report the engine
            // crate's version under a `s7cmd-sync` name. s7cmd's version is
            // the top-level `s7cmd --version`; drop the per-subcommand flag
            // so every subcommand behaves like `cp` (no `--version`).
            let sub = sub.version(None::<&'static str>).disable_version_flag(true);
            let sub = correct_help_headings(sub);
            let sub = clear_removed_env(sub);
            let sub = reject_empty_version_ids(sub);
            hide_credential_env_values(sub)
        });
    }
    cmd
}

/// Return the s7cmd subcommand `name` (as seen in `s7cmd <name>`), ready
/// to format a `clap::Error` against, so the error's `Usage:` line reads
/// `s7cmd <name> ...` rather than the upstream crate's binary name
/// (`s3util-rs`, `s3sync`, ...) or the bare top-level `s7cmd [COMMAND]`.
/// Falls back to the top-level command for an unknown name.
#[allow(dead_code)] // used from main.rs / util_bin; cli_routing test includes this file directly
pub fn subcommand_for_error(name: &str) -> clap::Command {
    // `check_state_flag` failures call this once per bad line in
    // batch-run, so cache the *built* tree rather than cloning and
    // building all ~40 subcommands each time; only the one subcommand
    // that is found gets cloned.
    static BUILT: LazyLock<clap::Command> = LazyLock::new(|| {
        let mut top = cli_command();
        // Build once so clap fills in usage/bin-name metadata for subcommands.
        top.build();
        top
    });
    match BUILT.find_subcommand(name) {
        Some(sub) => sub.clone().bin_name(format!("s7cmd {name}")),
        None => BUILT.clone(),
    }
}

/// Name suffix of an access point for directory buckets (S3 Express One
/// Zone).
const EXPRESS_ONEZONE_ACCESS_POINT_SUFFIX: &str = "--xa-s3";

/// Ids of the positionals that take an `s3://` path in the upstream args
/// structs (`sync`, `cp`, `mv`, `rename`: both; every other subcommand:
/// `target`).
const PATH_POSITIONAL_IDS: [&str; 2] = ["source", "target"];

/// Rewrite the ARN of an access point for directory buckets, e.g.
/// `s3://arn:aws:s3express:us-east-1:111111111111:accesspoint/name--use1-az4--xa-s3/prefix`,
/// to the path of the access point name: `s3://name--use1-az4--xa-s3/prefix`.
/// `None` for anything else.
///
/// The AWS SDK rejects this ARN as a bucket name ("S3Express bucket name is
/// not a valid virtual hostable name") but accepts the access point name, so
/// the name is what every subcommand must hand to the SDK. The region and
/// account ID of the ARN are not used: the region comes from the usual
/// configuration.
///
/// Accepts exactly what s3sync accepts
/// (`^s3://arn:aws[a-z-]*:s3express:[^:/]+:[^:/]+:accesspoint/([^/]+--xa-s3)(/(?s:.*))?$`),
/// so `s7cmd sync` and the other subcommands agree. Everything after the
/// name is kept byte for byte: any UTF-8 string is a valid S3 key.
fn express_onezone_access_point_path(path: &str) -> Option<String> {
    let rest = path.strip_prefix("s3://arn:aws")?;
    let (partition_suffix, rest) = rest.split_once(':')?;
    if !partition_suffix
        .chars()
        .all(|c| c.is_ascii_lowercase() || c == '-')
    {
        return None;
    }
    let rest = rest.strip_prefix("s3express:")?;
    let (region, rest) = rest.split_once(':')?;
    let (account_id, rest) = rest.split_once(':')?;
    if region.is_empty()
        || region.contains('/')
        || account_id.is_empty()
        || account_id.contains('/')
    {
        return None;
    }
    let rest = rest.strip_prefix("accesspoint/")?;
    let (name, prefix) = match rest.split_once('/') {
        Some((name, prefix)) => (name, Some(prefix)),
        None => (rest, None),
    };
    if name.len() <= EXPRESS_ONEZONE_ACCESS_POINT_SUFFIX.len()
        || !name.ends_with(EXPRESS_ONEZONE_ACCESS_POINT_SUFFIX)
    {
        return None;
    }
    Some(match prefix {
        Some(prefix) => format!("s3://{name}/{prefix}"),
        None => format!("s3://{name}"),
    })
}

/// Return `argv` with every source/target path that is the ARN of an access
/// point for directory buckets rewritten to the access point name (see
/// [`express_onezone_access_point_path`]), or `None` when there is nothing
/// to rewrite. Both `main` and `batch-run` pass their argv through this
/// before the real parse.
///
/// s3sync accepts this ARN itself after 1.65.0 (unreleased); s3util-rs,
/// s3rm-rs and s3ls-rs do not, and their path parsers cannot be wrapped
/// (clap's `ValueParser` cannot be called from outside clap, and the
/// libraries do not all export their check functions). So the rewrite
/// happens on argv, and clap decides which tokens are paths: a first parse
/// whose path positionals accept any string finds the source/target values,
/// and only tokens equal to one of them are rewritten. An ARN-shaped value
/// of another option (`--metadata`, a filter regex, ...) is left alone.
///
/// The first parse ignores usage errors (`ignore_errors`), so a mistake
/// elsewhere on the command line (a missing required option, an unknown
/// flag) is reported by the real parse as what it is, not as an invalid
/// path. With `--help` there is nothing to rewrite.
#[allow(dead_code)] // used from main.rs / batch_run; cli_routing test includes this file directly
pub fn rewrite_express_onezone_access_point_arns<T>(argv: &[T]) -> Option<Vec<std::ffi::OsString>>
where
    T: AsRef<std::ffi::OsStr>,
{
    // Fast path: batch-run calls this once per script line.
    if !argv.iter().any(|token| {
        token
            .as_ref()
            .to_str()
            .is_some_and(|token| express_onezone_access_point_path(token).is_some())
    }) {
        return None;
    }

    // The same tree as the real parse, except that the path positionals
    // accept any string.
    static LENIENT: LazyLock<clap::Command> = LazyLock::new(|| {
        let mut cmd = cli_command().ignore_errors(true);
        let names: Vec<String> = cmd
            .get_subcommands()
            .map(|s| s.get_name().to_string())
            .collect();
        for name in names {
            cmd = cmd.mut_subcommand(name, |sub| {
                sub.mut_args(|a| {
                    if a.is_positional() && PATH_POSITIONAL_IDS.contains(&a.get_id().as_str()) {
                        a.value_parser(clap::builder::ValueParser::string())
                    } else {
                        a
                    }
                })
            });
        }
        cmd
    });

    let matches = LENIENT
        .clone()
        .try_get_matches_from(argv.iter().map(AsRef::as_ref))
        .ok()?;
    let (_, sub_matches) = matches.subcommand()?;
    let paths: Vec<&std::ffi::OsStr> = PATH_POSITIONAL_IDS
        .iter()
        .filter_map(|id| sub_matches.try_get_raw(id).ok().flatten())
        .flatten()
        .collect();

    let mut rewritten_any = false;
    let rewritten = argv
        .iter()
        .enumerate()
        .map(|(i, token)| {
            let token = token.as_ref();
            // argv[0] is the binary name, never a path.
            if i > 0
                && paths.contains(&token)
                && let Some(path) = token.to_str().and_then(express_onezone_access_point_path)
            {
                rewritten_any = true;
                return path.into();
            }
            token.to_os_string()
        })
        .collect();
    rewritten_any.then_some(rewritten)
}

/// Environment variables that were read into the options (or the positional
/// argument) of the same name in v1.12.0 or earlier. They are not read, and
/// it is an error if one is set (see [`check_removed_env_vars`]).
///
/// Only the options in the AWS Configuration, Source Options, Target Options,
/// Performance, Encryption, Tracing/Logging, Retry Options and Timeout
/// Options sections of `--help` are read from the environment. The others
/// decide what is transferred, verified, listed or deleted, so a variable
/// set for an unrelated purpose must not change them. Ignoring the variables
/// silently would be as bad: without `MAX_DELETE` or `FILTER_EXCLUDE_REGEX`,
/// `sync` and `clean` may delete more objects than before.
///
/// The list is the union of the ones in s3sync, s3util-rs, s3rm-rs and
/// s3ls-rs (unreleased after 1.66.0, 1.13.0, 1.9.0 and 1.5.0). s7cmd and the
/// standalone tools agree, except that `DISABLE_STALLED_STREAM_PROTECTION` is
/// also rejected by `clean` and `ls`, while s3rm and s3ls still read it:
/// s7cmd treats the option the same in every subcommand. The pinned releases
/// still declare most of the variables with clap's `env` attribute, which
/// [`clear_removed_env`] clears.
///
/// `STORAGE_CLASS` applies only to `ls` (see [`is_removed_env_var`]).
/// `AWS_CONFIG_FILE` and `AWS_SHARED_CREDENTIALS_FILE` are not included,
/// because the AWS SDK still reads them.
const REMOVED_ENV_VARS: &[&str] = &[
    // Not read since v1.12.0 or earlier.
    "ACL",
    "AUTO_COMPLETE_SHELL",
    "BATCH_SIZE",
    "CACHE_CONTROL",
    "CONTENT_DISPOSITION",
    "CONTENT_ENCODING",
    "CONTENT_LANGUAGE",
    "CONTENT_TYPE",
    "DAYS",
    "DELETE",
    "DRY_RUN",
    "EXPIRES",
    "EXPIRES_IN",
    "FORCE",
    "HEADER",
    "IF_MATCH",
    "IF_NONE_MATCH",
    "JSON",
    "MAX_DEPTH",
    "METADATA",
    "POLICY",
    "RECURSIVE",
    "REVERSE",
    "SORT",
    "SSE",
    "TAGGING",
    "TIER",
    "TSV",
    // Read up to v1.12.0.
    "ADDITIONAL_CHECKSUM_ALGORITHM",
    "ALLOW_LUA_OS_LIBRARY",
    "ALLOW_LUA_UNSAFE_VM",
    "ANNOTATION_NAME",
    "ANNOTATION_PAYLOAD",
    "ANNOTATION_PREFIX",
    "AUTO_CHUNKSIZE",
    "BUCKET_LOGGING_STATUS",
    "BUCKET_NAMESPACE",
    "BUCKET_NAME_PREFIX",
    "CHECK_ADDITIONAL_CHECKSUM",
    "CHECK_ETAG",
    "CHECK_MTIME_AND_ADDITIONAL_CHECKSUM",
    "CHECK_MTIME_AND_ETAG",
    "CHECK_SIZE",
    "COPY_SOURCE_IF_MATCH",
    "CORS_CONFIGURATION",
    "CREATE_BUCKET_CONFIGURATION",
    "DELETE_ALL_VERSIONS",
    "DELETE_EXCLUDED",
    "DISABLE_ADDITIONAL_CHECKSUM_VERIFY",
    "DISABLE_CHECK_ANNOTATION_ETAG",
    "DISABLE_CONTENT_MD5_HEADER",
    "DISABLE_DEFAULT_CHECKSUM",
    "DISABLE_ETAG_VERIFY",
    "DISABLE_EXPRESS_ONE_ZONE_ADDITIONAL_CHECKSUM",
    "DISABLE_MULTIPART_SOURCE_IF_MATCH",
    "DISABLE_MULTIPART_VERIFY",
    "DISABLE_PAYLOAD_SIGNING",
    "DISABLE_STALLED_STREAM_PROTECTION",
    "DISABLE_TAGGING",
    "ENABLE_ADDITIONAL_CHECKSUM",
    "ENABLE_SYNC_OBJECT_ANNOTATIONS",
    "ENABLE_VERSIONING",
    "EVENT_CALLBACK_LUA_SCRIPT",
    "FILTER_CALLBACK_LUA_SCRIPT",
    "FILTER_DELETE_MARKER_ONLY",
    "FILTER_EXCLUDE_CONTENT_TYPE_REGEX",
    "FILTER_EXCLUDE_METADATA_REGEX",
    "FILTER_EXCLUDE_REGEX",
    "FILTER_EXCLUDE_TAG_REGEX",
    "FILTER_INCLUDE_CONTENT_TYPE_REGEX",
    "FILTER_INCLUDE_METADATA_REGEX",
    "FILTER_INCLUDE_REGEX",
    "FILTER_INCLUDE_TAG_REGEX",
    "FILTER_LARGER_SIZE",
    "FILTER_MTIME_AFTER",
    "FILTER_MTIME_BEFORE",
    "FILTER_SMALLER_SIZE",
    "FULL_OBJECT_CHECKSUM",
    "HEAD_EACH_TARGET",
    "HIDE_DELETE_MARKERS",
    "HUMAN_READABLE",
    "IF_NOT_EXISTS",
    "IGNORE_GLACIER_WARNINGS",
    "IGNORE_SYMLINKS",
    "KEEP_LATEST_ONLY",
    "LIFECYCLE_CONFIGURATION",
    "LIST_ALL_VERSIONS",
    "LIST_EXPRESS_ONE_ZONE_BUCKETS",
    "LUA_CALLBACK_TIMEOUT",
    "LUA_CALLBACK_TIMEOUT_MILLISECONDS",
    "LUA_VM_MEMORY_LIMIT",
    "MAX_DELETE",
    "MAX_KEYS",
    "MULTIPART_CHUNKSIZE",
    "MULTIPART_THRESHOLD",
    "NOTIFICATION_CONFIGURATION",
    "NO_FAIL_ON_VERIFY_ERROR",
    "NO_GUESS_MIME_TYPE",
    "NO_SORT",
    "NO_SYNC_SYSTEM_METADATA",
    "NO_SYNC_USER_DEFINED_METADATA",
    "ONE_LINE",
    "POINT_IN_TIME",
    "POLICY_ONLY",
    "PREPROCESS_CALLBACK_LUA_SCRIPT",
    "PUBLIC_ACCESS_BLOCK_CONFIGURATION",
    "PUT_LAST_MODIFIED_METADATA",
    "RAW_OUTPUT",
    "REMOVE_MODIFIED_FILTER",
    "REPLICATION_CONFIGURATION",
    "REPORT_ANNOTATIONS_SYNC_STATUS",
    "REPORT_METADATA_SYNC_STATUS",
    "REPORT_SYNC_STATUS",
    "REPORT_TAGGING_SYNC_STATUS",
    "SERVER_SIDE_COPY",
    "SERVER_SIDE_ENCRYPTION_CONFIGURATION",
    "SHOW_BUCKET_ARN",
    "SHOW_CHECKSUM_ALGORITHM",
    "SHOW_CHECKSUM_TYPE",
    "SHOW_ETAG",
    "SHOW_IS_LATEST",
    "SHOW_LOCAL_TIME",
    "SHOW_NO_PROGRESS",
    "SHOW_OBJECTS_ONLY",
    "SHOW_OWNER",
    "SHOW_PROGRESS",
    "SHOW_RELATIVE_PATH",
    "SHOW_RESTORE_STATUS",
    "SHOW_STORAGE_CLASS",
    "SKIP_EXISTING",
    "SOURCE_IF_MATCH",
    "SOURCE_IF_NONE_MATCH",
    "SOURCE_VERSION_ID",
    "STORAGE_CLASS",
    "SUMMARIZE",
    "SYNC_LATEST_OBJECT_ANNOTATIONS",
    "SYNC_LATEST_TAGGING",
    "TARGET_IF_MATCH",
    "TARGET_IF_NONE_MATCH",
    "TARGET_VERSION_ID",
    "TRANSITION_DEFAULT_MINIMUM_OBJECT_SIZE",
    "WARN_AS_ERROR",
    "WEBSITE_CONFIGURATION",
    "WEBSITE_REDIRECT",
];

/// Environment variables that the AWS SDK reads itself, with `~` expanded
/// and a missing file ignored. The pinned releases also read them into the
/// options of the same name, whose path is used as is.
const SDK_FILE_ENV_VARS: &[&str] = &["AWS_CONFIG_FILE", "AWS_SHARED_CREDENTIALS_FILE"];

/// Whether `name` is a removed environment variable of `subcommand`.
///
/// `--storage-class` is a Target Options option of `sync`, `cp` and `mv`,
/// which is still read from the environment, but a filter of `ls`.
fn is_removed_env_var(subcommand: &str, name: &str) -> bool {
    REMOVED_ENV_VARS.contains(&name) && (name != "STORAGE_CLASS" || subcommand == "ls")
}

/// The name of the environment variable of `arg`: the one clap derives from
/// the id, except for the options of `ls` that s3ls-rs names explicitly.
/// Unlike `Arg::get_env`, it is available without an env source as well.
fn env_var_name(arg: &clap::Arg) -> String {
    match arg.get_id().as_str() {
        "all_versions" => "LIST_ALL_VERSIONS".to_string(),
        "human" => "HUMAN_READABLE".to_string(),
        "summary" => "SUMMARIZE".to_string(),
        id => id.to_ascii_uppercase(),
    }
}

/// Clear the env source of every argument that is not read from the
/// environment, so the value can only come from the command line. clap then
/// also stops printing `[env: NAME=]` for it.
///
/// Uses `mut_args` (in place), not `mut_arg`: `mut_arg` removes the arg and
/// re-appends it, and clap numbers positionals by their order in the list.
/// Some of the names belong to positionals (`put-bucket-policy <POLICY>`),
/// which would otherwise land behind the hidden `[SHELL]` positional.
fn clear_removed_env(sub: clap::Command) -> clap::Command {
    let subcommand = sub.get_name().to_string();
    sub.mut_args(|a| {
        let name = env_var_name(&a);
        if is_removed_env_var(&subcommand, &name) || SDK_FILE_ENV_VARS.contains(&name.as_str()) {
            a.env(None::<&'static str>)
        } else {
            a
        }
    })
}

/// Return an error if a removed environment variable of an option of the
/// matched subcommand is set, whatever its value is.
///
/// The variables of the options the subcommand does not have are accepted,
/// because it never read them. Values are not included in the error, because
/// they may be sensitive.
#[allow(dead_code)] // used from main.rs / batch_run; cli_routing test includes this file directly
pub fn check_removed_env_vars(matches: &clap::ArgMatches) -> Result<(), String> {
    match matches
        .subcommand_name()
        .and_then(|name| CLI_COMMAND.find_subcommand(name))
    {
        Some(sub) => check_removed_env_vars_of(sub, |name| std::env::var_os(name).is_some()),
        None => Ok(()),
    }
}

/// [`check_removed_env_vars`] for a command line that clap rejected with
/// `error`: the variable may have supplied the argument that is missing now.
///
/// There are no matches then, so the subcommand is found by a second parse
/// that ignores usage errors. `--help` and `--version` are not errors.
#[allow(dead_code)] // used from main.rs / batch_run; cli_routing test includes this file directly
pub fn check_removed_env_vars_after_error<T>(argv: &[T], error: &clap::Error) -> Result<(), String>
where
    T: AsRef<std::ffi::OsStr>,
{
    if !error.use_stderr() {
        return Ok(());
    }
    match cli_command()
        .ignore_errors(true)
        .try_get_matches_from(argv.iter().map(AsRef::as_ref))
    {
        Ok(matches) => check_removed_env_vars(&matches),
        Err(_) => Ok(()),
    }
}

fn check_removed_env_vars_of(
    sub: &clap::Command,
    is_set: impl Fn(&str) -> bool,
) -> Result<(), String> {
    let specified: Vec<String> = sub
        .get_arguments()
        .map(|arg| (env_var_name(arg), arg))
        .filter(|(name, _)| is_removed_env_var(sub.get_name(), name) && is_set(name))
        .map(|(name, arg)| match arg.get_long() {
            Some(long) => format!("  {name} (--{long})"),
            // Its long name is cleared: only the top-level option remains.
            None if name == "AUTO_COMPLETE_SHELL" => format!("  {name} (--auto-complete-shell)"),
            None => format!("  {name} (<{name}>)"),
        })
        .collect();

    if specified.is_empty() {
        return Ok(());
    }

    Err(format!(
        "the following environment variables are no longer supported:\n{}\n\n\
         Unset them, and specify the options on the command line instead if needed.\n",
        specified.join("\n")
    ))
}

/// Move the options that some subcommands list in another section of `--help`
/// than `sync`, `cp` and `mv` do, so that the section tells whether an option
/// is read from the environment. s3util-rs has the same change (unreleased
/// after 1.13.0); s3rm-rs and s3ls-rs do not.
fn correct_help_headings(sub: clap::Command) -> clap::Command {
    sub.mut_args(|a| match a.get_id().as_str() {
        "disable_stalled_stream_protection" => a.help_heading("Advanced"),
        "source_sse_c" | "source_sse_c_key" | "source_sse_c_key_md5" => {
            a.help_heading("Encryption")
        }
        _ => a,
    })
}

/// Reject an empty `--source-version-id` / `--target-version-id` (e.g. from an
/// unset shell variable): `rm` and others would act on the current version
/// instead of the intended one. s3util-rs has the same change (unreleased
/// after 1.13.0).
fn reject_empty_version_ids(sub: clap::Command) -> clap::Command {
    sub.mut_args(|a| match a.get_id().as_str() {
        "source_version_id" | "target_version_id" => {
            a.value_parser(clap::builder::NonEmptyStringValueParser::new())
        }
        _ => a,
    })
}

/// Mark every env-backed credential argument `hide_env_values` so a secret
/// exported through the environment is not echoed into `--help` output
/// (CI logs, terminal scrollback, pasted bug reports). clap renders the
/// current value of an arg's env var into help text by default; the env var
/// *name* stays visible, only the value is suppressed.
///
/// Upstream fixes this at the derive level: s3sync 1.61.0, s3rm-rs 1.5.0,
/// s3ls-rs 1.2.0, and s3util-rs 1.9.0 (the releases s7cmd pins) all mark
/// their credential args `hide_env_values = true`, so this pass is an
/// idempotent no-op today. It is kept as a guard: a future upstream release
/// that adds a credential arg without the marking (or drops it) is re-hidden
/// here rather than leaking secrets into `--help` output.
///
/// The id predicate matches the exact set upstream hides: access keys,
/// secret access keys, session tokens (`*access_key*`, `*session_token*`)
/// and SSE-C key material (`*sse_c_key*`, which also covers the
/// `*_sse_c_key_md5` digests).
fn hide_credential_env_values(mut sub: clap::Command) -> clap::Command {
    let sensitive_ids: Vec<clap::Id> = sub
        .get_arguments()
        .filter(|a| {
            let id = a.get_id().as_str();
            (id.contains("access_key") || id.contains("session_token") || id.contains("sse_c_key"))
                && a.get_env().is_some()
        })
        .map(|a| a.get_id().clone())
        .collect();
    for id in sensitive_ids {
        sub = sub.mut_arg(id, |a| a.hide_env_values(true));
    }
    sub
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `cli_command()` is now backed by a `LazyLock` cache that returns a
    /// clone per call. This test guards the most basic correctness
    /// invariant after that change: parsing the same argv twice through
    /// successive calls must succeed and produce the same matched
    /// subcommand. A regression here (e.g. accidentally returning a
    /// shared `Arc<Command>` and consuming it) would surface as the
    /// second call failing or giving stale state.
    #[test]
    fn cli_command_repeat_calls_parse_identically() {
        let argv = ["s7cmd", "head-bucket", "s3://b"];
        let m1 = cli_command().try_get_matches_from(argv).unwrap();
        let m2 = cli_command().try_get_matches_from(argv).unwrap();
        assert_eq!(m1.subcommand_name(), Some("head-bucket"));
        assert_eq!(m2.subcommand_name(), Some("head-bucket"));
    }

    /// Each `cli_command()` call returns an independent clone of the
    /// cached tree. `try_get_matches_from` consumes the `Command`, so if
    /// the cache were ever reused as a borrow rather than cloned, the
    /// second call would see a half-consumed tree. Drive both happy and
    /// error paths in close succession to catch a stateful regression.
    #[test]
    fn cli_command_clones_are_independent_across_calls() {
        // First call: a parse error (unknown subcommand). Must not poison
        // the cache for the next caller.
        let err = cli_command()
            .try_get_matches_from(["s7cmd", "no-such-command"])
            .unwrap_err();
        assert!(err.kind() == clap::error::ErrorKind::InvalidSubcommand);
        // Second call: a clean parse, fresh clone.
        let m = cli_command()
            .try_get_matches_from(["s7cmd", "head-bucket", "s3://b"])
            .unwrap();
        assert_eq!(m.subcommand_name(), Some("head-bucket"));
    }

    /// `parse_and_validate`'s `thread::scope` fan-out calls
    /// `cli_command()` from many worker threads concurrently. `LazyLock`
    /// guarantees synchronized initialization, but the test fixes the
    /// invariant in code so accidental migration to a non-thread-safe
    /// primitive (e.g. `OnceCell`) breaks here, not at runtime under load.
    #[test]
    fn cli_command_concurrent_calls_succeed() {
        let argv: [&str; 3] = ["s7cmd", "head-bucket", "s3://b"];
        std::thread::scope(|s| {
            let handles: Vec<_> = (0..16)
                .map(|_| {
                    s.spawn(move || {
                        let m = cli_command().try_get_matches_from(argv).unwrap();
                        assert_eq!(m.subcommand_name(), Some("head-bucket"));
                    })
                })
                .collect();
            for h in handles {
                h.join().expect("worker panicked");
            }
        });
    }

    /// The post-build mutations applied inside `build_cli_command` strip
    /// the long form of `--auto-complete-shell` on every subcommand and
    /// hide it from `--help`. With the `LazyLock` cache those mutations
    /// happen exactly once and must persist on every clone — verify
    /// directly via clap introspection so a regression surfaces here
    /// rather than as an unexpected acceptance of `cp
    /// --auto-complete-shell <SHELL>` at runtime. Spot-check a few
    /// representative subcommands rather than every one — the build is
    /// uniform so coverage of the loop body is what matters.
    #[test]
    fn cli_command_subcommand_auto_complete_shell_long_form_is_cleared() {
        let cmd = cli_command();
        for name in ["cp", "mv", "sync", "head-bucket"] {
            let sub = cmd
                .find_subcommand(name)
                .unwrap_or_else(|| panic!("subcommand `{name}` missing"));
            let arg = sub
                .get_arguments()
                .find(|a| a.get_id().as_str() == "auto_complete_shell")
                .unwrap_or_else(|| panic!("`{name}` lost its `auto_complete_shell` arg"));
            assert!(
                arg.get_long().is_none(),
                "`{name}` still exposes a long form for --auto-complete-shell",
            );
            assert!(
                arg.is_hide_set(),
                "`{name}` does not hide --auto-complete-shell from --help",
            );
        }
    }

    /// The top-level `--auto-complete-shell` is intentionally left alone
    /// (only the per-subcommand inherited copies are stripped). Guard
    /// that the mutation loop didn't accidentally affect the Cli
    /// root-level arg of the same id.
    #[test]
    fn cli_command_top_level_auto_complete_shell_long_form_preserved() {
        let cmd = cli_command();
        let arg = cmd
            .get_arguments()
            .find(|a| a.get_id().as_str() == "auto_complete_shell")
            .expect("top-level --auto-complete-shell is missing");
        assert_eq!(arg.get_long(), Some("auto-complete-shell"));
    }

    /// Every env-backed credential argument across every subcommand must be
    /// `hide_env_values` so `--help` never echoes a secret exported through
    /// the environment. Mirrors the upstream guard test added by s3util-rs
    /// PR#25. The pinned upstream releases (s3sync 1.61.0, s3rm-rs 1.5.0,
    /// s3ls-rs 1.2.0, s3util-rs 1.9.0) now carry their own
    /// `hide_env_values = true` markings; `hide_credential_env_values` backs
    /// them up so a future upstream credential arg that misses the marking
    /// still cannot leak.
    #[test]
    fn credential_args_hide_env_values_in_every_subcommand() {
        fn check(cmd: &clap::Command, path: &str, checked: &mut usize) {
            for arg in cmd.get_arguments() {
                let id = arg.get_id().as_str();
                let sensitive = id.contains("access_key")
                    || id.contains("session_token")
                    || id.contains("sse_c_key");
                if sensitive && arg.get_env().is_some() {
                    *checked += 1;
                    assert!(
                        arg.is_hide_env_values_set() || arg.is_hide_env_set(),
                        "{path} --{id}: env-backed credential arg must hide its env value in help output"
                    );
                }
            }
            for sub in cmd.get_subcommands() {
                check(sub, &format!("{path} {}", sub.get_name()), checked);
            }
        }

        let cmd = cli_command();
        let mut checked = 0;
        check(&cmd, cmd.get_name(), &mut checked);
        // sync and cp/mv alone contribute 10 credential args each, and the
        // ~40 CommonClientArgs-based subcommands 3 each; a low count means
        // the walk (or the mutation loop) went wrong.
        assert!(checked >= 100, "only {checked} credential args found");
    }

    /// The mutation must reach the args embedded from every upstream crate,
    /// not only s3util-rs. Spot-check one representative credential arg per
    /// upstream parser: sync (s3sync), clean (s3rm-rs), ls (s3ls-rs), and
    /// cp (s3util-rs) — including the SSE-C key material on sync/cp.
    #[test]
    fn credential_args_hidden_for_each_upstream_parser() {
        let cmd = cli_command();
        for (sub_name, arg_id) in [
            ("sync", "source_access_key"),
            ("sync", "target_sse_c_key"),
            ("sync", "target_sse_c_key_md5"),
            ("clean", "target_secret_access_key"),
            ("ls", "target_session_token"),
            ("cp", "source_sse_c_key"),
            ("mv", "target_access_key"),
            ("rename", "source_session_token"),
            ("head-object", "source_sse_c_key_md5"),
        ] {
            let sub = cmd
                .find_subcommand(sub_name)
                .unwrap_or_else(|| panic!("subcommand `{sub_name}` missing"));
            let arg = sub
                .get_arguments()
                .find(|a| a.get_id().as_str() == arg_id)
                .unwrap_or_else(|| panic!("`{sub_name}` lost its `{arg_id}` arg"));
            assert!(
                arg.is_hide_env_values_set(),
                "`{sub_name} --{arg_id}` must hide its env value in help output",
            );
        }
    }

    // ---- --parallel value parser (MAX_PARALLEL cap) ----
    //
    // An unbounded `--parallel` reaches `tokio::sync::Semaphore::new`, which
    // panics (aborting the process, exit 101) once the value exceeds
    // `usize::MAX >> 3`. `parse_parallel` rejects out-of-range input at clap
    // parse time (exit 2) instead.

    #[test]
    fn parse_parallel_accepts_zero_one_and_max() {
        // 0 = "all logical CPUs", 1 = sequential, MAX_PARALLEL = the ceiling.
        assert_eq!(parse_parallel("0"), Ok(0));
        assert_eq!(parse_parallel("1"), Ok(1));
        assert_eq!(parse_parallel(&MAX_PARALLEL.to_string()), Ok(MAX_PARALLEL));
    }

    #[test]
    fn parse_parallel_rejects_just_over_max() {
        let err = parse_parallel(&(MAX_PARALLEL + 1).to_string()).unwrap_err();
        assert!(err.contains("no more than"), "got: {err}");
    }

    #[test]
    fn parse_parallel_rejects_semaphore_panic_range() {
        // tokio's Semaphore::new panics above `usize::MAX >> 3`; the value one
        // past that boundary — and `usize::MAX` itself — must be rejected here
        // rather than ever reaching `Semaphore::new`.
        let boundary = (usize::MAX >> 3).wrapping_add(1);
        assert!(parse_parallel(&boundary.to_string()).is_err());
        assert!(parse_parallel(&usize::MAX.to_string()).is_err());
    }

    #[test]
    fn parse_parallel_rejects_overflow_and_non_numeric() {
        // Beyond usize::MAX → clean parse error (no overflow/panic).
        assert!(parse_parallel("99999999999999999999999999").is_err());
        assert!(parse_parallel("abc").is_err());
        assert!(parse_parallel("").is_err());
        assert!(parse_parallel("-1").is_err());
    }

    /// The sections of `--help` whose options are read from the environment.
    const ENV_SECTIONS: &[&str] = &[
        "AWS Configuration",
        "Source Options",
        "Target Options",
        "Performance",
        "Encryption",
        "Tracing/Logging",
        "Retry Options",
        "Timeout Options",
    ];

    /// Only the options in `ENV_SECTIONS` are read from the
    /// environment, and an option that is not must be rejected when its
    /// variable is set, unless it never was read.
    #[test]
    fn only_options_of_allowed_sections_are_read_from_env() {
        const NEVER_REJECTED: &[&str] = &[
            // Read by the AWS SDK.
            "AWS_CONFIG_FILE",
            "AWS_SHARED_CREDENTIALS_FILE",
            // Not read since before the variables were rejected.
            "SOURCE",
            "TARGET",
            // Never read.
            "ALLOW_BOTH_LOCAL_STORAGE",
            "BUCKET_OWNER",
            "ENABLED",
            "OUTFILE",
            "QUIET",
            "REQUESTER",
            "SUSPENDED",
            "VERBOSE",
        ];

        for sub in cli_command().get_subcommands() {
            // None of its options was ever read from the environment.
            if sub.get_name() == "batch-run" {
                assert!(sub.get_arguments().all(|a| a.get_env().is_none()));
                continue;
            }
            for arg in sub.get_arguments() {
                let path = format!("{} --{}", sub.get_name(), arg.get_id());
                let name = env_var_name(arg);
                let removed = is_removed_env_var(sub.get_name(), &name);
                match arg.get_env() {
                    Some(env) => {
                        assert_eq!(env, name.as_str(), "{path}");
                        assert!(!removed, "{path} is read from {name}");
                        let section = arg.get_help_heading().unwrap_or_default();
                        assert!(ENV_SECTIONS.contains(&section), "{path}: {section}");
                    }
                    None => assert!(
                        removed || NEVER_REJECTED.contains(&name.as_str()),
                        "{path}: {name} is ignored without an error"
                    ),
                }
            }
        }
    }

    /// Every option in the sections that are read keeps its variable, except
    /// the documented ones: the pass must not clear more than intended.
    #[test]
    fn options_of_allowed_sections_stay_env_backed() {
        const EXCEPTIONS: &[&str] = &[
            "AWS_CONFIG_FILE",
            "AWS_SHARED_CREDENTIALS_FILE",
            "BATCH_SIZE",
            "DISABLE_STALLED_STREAM_PROTECTION",
            "SSE",
        ];
        let built = cli_command();
        let raw = Cli::command();
        for sub in raw.get_subcommands() {
            let built_sub = built.find_subcommand(sub.get_name()).unwrap();
            for arg in sub.get_arguments().filter(|a| a.get_env().is_some()) {
                let section = arg.get_help_heading().unwrap_or_default();
                let name = env_var_name(arg);
                let expected =
                    ENV_SECTIONS.contains(&section) && !EXCEPTIONS.contains(&name.as_str());
                if expected {
                    let built_arg = built_sub
                        .get_arguments()
                        .find(|a| a.get_id() == arg.get_id())
                        .unwrap();
                    assert!(
                        built_arg.get_env().is_some(),
                        "{}: {name} is no longer read",
                        sub.get_name()
                    );
                }
            }
        }
    }

    /// `env_var_name` must return the names the pinned libraries declare: a
    /// removed variable under another name would be ignored without an error.
    #[test]
    fn env_var_names_match_the_declared_ones() {
        let mut checked = 0;
        for sub in Cli::command().get_subcommands() {
            for arg in sub.get_arguments() {
                if let Some(env) = arg.get_env() {
                    assert_eq!(
                        env,
                        env_var_name(arg).as_str(),
                        "{} --{}",
                        sub.get_name(),
                        arg.get_id()
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 0);
    }

    /// Every subcommand that has a version ID option rejects an empty value.
    #[test]
    fn empty_version_id_is_rejected_in_every_subcommand() {
        let mut checked = 0;
        for sub in cli_command().get_subcommands() {
            for arg in sub.get_arguments() {
                if !arg.get_id().as_str().ends_with("version_id") {
                    continue;
                }
                let option = format!("--{}", arg.get_long().unwrap());
                let error = cli_command()
                    .try_get_matches_from(["s7cmd", sub.get_name(), &option, ""])
                    .unwrap_err();
                assert_eq!(
                    error.kind(),
                    clap::error::ErrorKind::InvalidValue,
                    "{} {option}: {error}",
                    sub.get_name()
                );
                checked += 1;
            }
        }
        assert!(checked > 0);
    }

    #[test]
    fn no_removed_env_var_is_accepted() {
        for sub in cli_command().get_subcommands() {
            assert_eq!(check_removed_env_vars_of(sub, |_| false), Ok(()));
        }
    }

    /// Every listed name must belong to an option, so an option renamed
    /// upstream cannot slip out of the check.
    #[test]
    fn each_removed_env_var_is_rejected() {
        let cmd = cli_command();
        for name in REMOVED_ENV_VARS {
            let errors: Vec<String> = cmd
                .get_subcommands()
                .filter_map(|sub| check_removed_env_vars_of(sub, |env| env == *name).err())
                .collect();
            assert!(!errors.is_empty(), "no subcommand rejects {name}");
            for error in errors {
                assert!(error.contains(&format!("  {name} (")), "{error}");
            }
        }
    }

    #[test]
    fn storage_class_env_var_is_rejected_only_by_ls() {
        let cmd = cli_command();
        for (name, rejected) in [("ls", true), ("sync", false), ("cp", false), ("mv", false)] {
            let sub = cmd.find_subcommand(name).unwrap();
            let result = check_removed_env_vars_of(sub, |env| env == "STORAGE_CLASS");
            assert_eq!(result.is_err(), rejected, "{name}");
        }
    }

    /// Clearing an env source must not move a positional: clap numbers
    /// positionals by list order, so a reordered `<POLICY>` would swap
    /// places with a neighbour. Compare against the unmodified tree,
    /// leaving out the hidden `[SHELL]` (deliberately moved last).
    #[test]
    fn clearing_env_keeps_positional_order() {
        fn positionals(cmd: &clap::Command) -> Vec<String> {
            cmd.get_arguments()
                .filter(|a| a.get_long().is_none() && a.get_short().is_none())
                .map(|a| a.get_id().to_string())
                .collect()
        }
        let raw = Cli::command();
        let built = cli_command();
        for sub in built.get_subcommands() {
            let raw_sub = raw.find_subcommand(sub.get_name()).unwrap();
            let got: Vec<String> = positionals(sub)
                .into_iter()
                .filter(|id| id != "auto_complete_shell")
                .collect();
            assert_eq!(
                got,
                positionals(raw_sub),
                "{}: positional order changed",
                sub.get_name()
            );
        }
    }

    const EXPRESS_AP_ARN: &str =
        "s3://arn:aws:s3express:us-east-1:111111111111:accesspoint/name--use1-az4--xa-s3";

    /// Same table as s3sync's `parse_express_onezone_access_point_arn`: the
    /// access point name becomes the bucket and everything after it is kept.
    #[test]
    fn express_access_point_arn_becomes_the_access_point_name() {
        for (suffix, expected) in [
            ("", "s3://name--use1-az4--xa-s3"),
            ("/", "s3://name--use1-az4--xa-s3/"),
            ("//", "s3://name--use1-az4--xa-s3//"),
            ("/my_key", "s3://name--use1-az4--xa-s3/my_key"),
            ("/dir1/dir2/", "s3://name--use1-az4--xa-s3/dir1/dir2/"),
            (
                "/dir1/--xa-s3/key?x#y",
                "s3://name--use1-az4--xa-s3/dir1/--xa-s3/key?x#y",
            ),
            ("/dir1\nfile", "s3://name--use1-az4--xa-s3/dir1\nfile"),
            ("/\n", "s3://name--use1-az4--xa-s3/\n"),
        ] {
            assert_eq!(
                express_onezone_access_point_path(&format!("{EXPRESS_AP_ARN}{suffix}")).as_deref(),
                Some(expected),
                "suffix {suffix:?}"
            );
        }

        assert_eq!(
            express_onezone_access_point_path(
                "s3://arn:aws-cn:s3express:cn-north-1:111111111111:accesspoint/name--cnn1-az1--xa-s3/key"
            )
            .as_deref(),
            Some("s3://name--cnn1-az1--xa-s3/key")
        );
    }

    #[test]
    fn other_paths_are_not_express_access_point_arns() {
        for path in [
            "s3://bucket/key",
            "s3://name--use1-az4--xa-s3/key",
            "s3://arn:aws",
            // The name does not end with "--xa-s3".
            "s3://arn:aws:s3express:us-east-1:111111111111:accesspoint/name",
            "s3://arn:aws:s3express:us-east-1:111111111111:accesspoint/name--use1-az4--x-s3",
            "s3://arn:aws:s3express:us-east-1:111111111111:accesspoint/name--xa-s3s/key",
            // Nothing before the suffix, or no name at all.
            "s3://arn:aws:s3express:us-east-1:111111111111:accesspoint/--xa-s3",
            "s3://arn:aws:s3express:us-east-1:111111111111:accesspoint//name--xa-s3",
            // Not an access point, not s3express, or a malformed ARN.
            "s3://arn:aws:s3express:us-east-1:111111111111:bucket/name--use1-az4--xa-s3",
            "s3://arn:aws:s3:us-east-1:111111111111:accesspoint/name--use1-az4--xa-s3",
            "s3://arn:aws:s3express::111111111111:accesspoint/name--use1-az4--xa-s3",
            "s3://arn:aws:s3express:us-east-1::accesspoint/name--use1-az4--xa-s3",
            "s3://arn:aws:s3express:us-east-1:accesspoint/name--use1-az4--xa-s3",
            "s3://arn:aws:s3express:us/east:111111111111:accesspoint/name--use1-az4--xa-s3",
            "s3://arn:AWS:s3express:us-east-1:111111111111:accesspoint/name--use1-az4--xa-s3",
            // Without the scheme, or with another spelling of it.
            "arn:aws:s3express:us-east-1:111111111111:accesspoint/name--use1-az4--xa-s3",
            "S3://arn:aws:s3express:us-east-1:111111111111:accesspoint/name--use1-az4--xa-s3",
        ] {
            assert_eq!(express_onezone_access_point_path(path), None, "{path}");
        }
    }

    fn rewrite(argv: &[&str]) -> Option<Vec<String>> {
        rewrite_express_onezone_access_point_arns(argv).map(|argv| {
            argv.into_iter()
                .map(|token| token.into_string().unwrap())
                .collect()
        })
    }

    /// Every subcommand that takes a path gets the rewrite, and the
    /// rewritten argv passes the real parse. Subcommands with a further
    /// positional (a policy file, a status, ...) are covered by the ones
    /// listed in `rewrite_reaches_subcommands_with_other_positionals`.
    #[test]
    fn express_access_point_arn_is_rewritten_in_every_subcommand() {
        let cmd = cli_command();
        let mut covered = 0;
        for sub in cmd.get_subcommands() {
            let positionals: Vec<&str> = sub
                .get_arguments()
                .filter(|a| a.is_positional() && a.get_id() != "auto_complete_shell")
                .map(|a| a.get_id().as_str())
                .collect();
            if sub.get_name() == "batch-run" {
                continue;
            }
            assert!(
                positionals.contains(&"target"),
                "{}: no `target` positional; PATH_POSITIONAL_IDS is out of date",
                sub.get_name()
            );
            if positionals
                .iter()
                .any(|id| !PATH_POSITIONAL_IDS.contains(id))
            {
                continue;
            }

            let arn = format!("{EXPRESS_AP_ARN}/dir/key");
            let mut argv = vec!["s7cmd", sub.get_name()];
            argv.extend(positionals.iter().map(|_| arn.as_str()));
            let rewritten =
                rewrite(&argv).unwrap_or_else(|| panic!("{}: not rewritten", sub.get_name()));
            let mut expected = vec!["s7cmd", sub.get_name()];
            expected.extend(
                positionals
                    .iter()
                    .map(|_| "s3://name--use1-az4--xa-s3/dir/key"),
            );
            assert_eq!(rewritten, expected, "{}", sub.get_name());

            // Without the rewrite the pinned parsers reject the ARN or
            // split it at the first '/'.
            if let Err(e) = cli_command().try_get_matches_from(&rewritten) {
                // Bucket-level subcommands reject a key; the path itself parsed.
                assert_ne!(
                    e.kind(),
                    clap::error::ErrorKind::UnknownArgument,
                    "{}: {e}",
                    sub.get_name()
                );
            }
            covered += 1;
        }
        assert!(covered >= 20, "only {covered} subcommands were checked");
    }

    #[test]
    fn rewrite_reaches_subcommands_with_other_positionals() {
        assert_eq!(
            rewrite(&["s7cmd", "put-bucket-policy", EXPRESS_AP_ARN, "policy.json"]).unwrap(),
            [
                "s7cmd",
                "put-bucket-policy",
                "s3://name--use1-az4--xa-s3",
                "policy.json"
            ]
        );
    }

    /// A usage error elsewhere must not hide the rewrite: the real parse
    /// then reports that error, not "invalid path" for a supported ARN.
    #[test]
    fn rewrite_survives_unrelated_usage_errors() {
        let rewritten = ["s7cmd", "put-object-tagging", "s3://name--use1-az4--xa-s3"];
        // `--tagging` is required.
        let argv = rewrite(&["s7cmd", "put-object-tagging", EXPRESS_AP_ARN]).unwrap();
        assert_eq!(argv, rewritten);
        let err = cli_command().try_get_matches_from(&argv).unwrap_err();
        assert_eq!(
            err.kind(),
            clap::error::ErrorKind::MissingRequiredArgument,
            "{err}"
        );

        let argv = rewrite(&["s7cmd", "ls", EXPRESS_AP_ARN, "--no-such-option"]).unwrap();
        let err = cli_command().try_get_matches_from(&argv).unwrap_err();
        assert_eq!(err.kind(), clap::error::ErrorKind::UnknownArgument, "{err}");
    }

    /// Options, their position and the other path are untouched.
    #[test]
    fn rewrite_changes_only_the_arn_tokens() {
        let arn = format!("{EXPRESS_AP_ARN}/dir/");
        assert_eq!(
            rewrite(&[
                "s7cmd",
                "sync",
                "--dry-run",
                "--target-region",
                "us-east-1",
                "/local/dir/",
                &arn,
                "--delete",
            ])
            .unwrap(),
            [
                "s7cmd",
                "sync",
                "--dry-run",
                "--target-region",
                "us-east-1",
                "/local/dir/",
                "s3://name--use1-az4--xa-s3/dir/",
                "--delete",
            ]
        );
        assert_eq!(
            rewrite(&["s7cmd", "cp", "--", &arn, "-"]).unwrap(),
            ["s7cmd", "cp", "--", "s3://name--use1-az4--xa-s3/dir/", "-"]
        );
    }

    /// Only source/target paths are rewritten: the same text as the value
    /// of another option stays as typed.
    #[test]
    fn arn_shaped_option_value_is_not_rewritten() {
        assert_eq!(
            rewrite(&[
                "s7cmd",
                "sync",
                "--filter-include-regex",
                EXPRESS_AP_ARN,
                "s3://bucket/",
                "/local/dir/",
            ]),
            None
        );
        assert_eq!(
            rewrite(&[
                "s7cmd",
                "cp",
                &format!("--content-type={EXPRESS_AP_ARN}"),
                "/local/file",
                "s3://bucket/key",
            ]),
            None
        );
    }

    /// Nothing to rewrite: argv goes to the real parse unchanged.
    #[test]
    fn rewrite_returns_none_when_there_is_nothing_to_do() {
        assert_eq!(rewrite(&["s7cmd", "ls", "s3://bucket/"]), None);
        assert_eq!(
            rewrite(&["s7cmd", "ls", "s3://name--use1-az4--xa-s3/"]),
            None
        );
        assert_eq!(rewrite(&["s7cmd", "ls", EXPRESS_AP_ARN, "--help"]), None);
        assert_eq!(rewrite(&["s7cmd", "no-such-command", EXPRESS_AP_ARN]), None);
        assert_eq!(rewrite(&[EXPRESS_AP_ARN]), None);
        assert_eq!(rewrite(&[] as &[&str]), None);
    }
}
