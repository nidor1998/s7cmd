//! Settings of the AWS profile, passed on as command-line options.
//!
//! This was written when s3sync, s3util-rs, s3rm-rs and s3ls-rs used
//! `--source-profile` / `--target-profile` only for the credentials and the
//! region and did not read `s3.addressing_style`. The pinned releases
//! (s3sync 1.66.0, s3util-rs 1.13.0, s3rm-rs 1.9.0, s3ls-rs 1.5.0) apply the
//! selected profile to the whole SDK config and read `s3.addressing_style`
//! themselves; s7cmd still reads the profile and passes what it finds on as
//! the options the libraries have:
//!
//! - `endpoint_url` of the selected profile (also in the `[services ...]`
//!   section the profile refers to) becomes `--source-endpoint-url` /
//!   `--target-endpoint-url`;
//! - `s3.addressing_style = path` becomes `--source-force-path-style` /
//!   `--target-force-path-style`. This one is read from the selected profile,
//!   otherwise from the profile the AWS SDK uses (`AWS_PROFILE` or `default`)
//!   in the SDK's default files: `--aws-config-file` /
//!   `--aws-shared-credentials-file` apply only with a selected profile.
//!   It is ignored with `--source-accelerate` / `--target-accelerate`, for
//!   a bucket given as an ARN and for an access point alias, where
//!   path-style addressing cannot be used.
//!
//! An option given on the command line (or through its environment variable)
//! always wins. The other settings of the selected profile (e.g.
//! `use_fips_endpoint`) are applied by the libraries.
//!
//! The options make the endpoint visible to `mv`'s self-move guard, which
//! compares the endpoint options of the two sides.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::LazyLock;

use aws_runtime::env_config::EnvConfigValue;
use aws_runtime::env_config::file::{EnvConfigFileKind, EnvConfigFiles};
use aws_types::os_shim_internal::{Env, Fs};

use crate::cli::{cli_command, rewrite_express_onezone_access_point_arns};

/// Parse `argv` the way every s7cmd command line and `batch-run` line is
/// parsed: after the access point ARN rewrite, and with the profile settings
/// described in the module documentation passed on as options.
pub fn try_get_matches<T>(argv: &[T]) -> clap::error::Result<clap::ArgMatches>
where
    T: AsRef<OsStr>,
{
    try_get_matches_with_env(argv, &Env::real())
}

fn try_get_matches_with_env<T>(argv: &[T], env: &Env) -> clap::error::Result<clap::ArgMatches>
where
    T: AsRef<OsStr>,
{
    let argv = rewrite_express_onezone_access_point_arns(argv)
        .unwrap_or_else(|| argv.iter().map(|t| t.as_ref().to_os_string()).collect());
    let matches = cli_command().try_get_matches_from(&argv)?;

    let options = profile_options(&matches, env);
    if options.is_empty() {
        return Ok(matches);
    }

    // A value the libraries reject (e.g. an `endpoint_url` that is not an
    // http(s) URL) must not turn a valid command line into a usage error
    // about an option the user did not type: the command line is then used
    // as it was given.
    Ok(insert_options(&argv, &matches, options)
        .and_then(|argv| cli_command().try_get_matches_from(argv).ok())
        .unwrap_or(matches))
}

/// The options to add for the profile settings of the S3 sides of `matches`.
fn profile_options(matches: &clap::ArgMatches, env: &Env) -> Vec<OsString> {
    let mut options = Vec::new();
    let Some((name, sub_matches)) = matches.subcommand() else {
        return options;
    };
    let Some(command) = COMMAND.find_subcommand(name) else {
        return options;
    };

    let id_of = |long: &str| {
        command
            .get_arguments()
            .find(|arg| arg.get_long() == Some(long))
            .map(|arg| arg.get_id().as_str())
    };
    let value_of = |id: &str| -> Option<&OsStr> {
        sub_matches
            .try_get_raw(id)
            .ok()
            .flatten()
            .and_then(|mut values| values.next())
    };
    let option_value = |long: &str| id_of(long).and_then(value_of);

    let config_file = option_value("aws-config-file").map(Path::new);
    let credentials_file = option_value("aws-shared-credentials-file").map(Path::new);

    for side in ["source", "target"] {
        // A subcommand has the options of a side only when it has that side
        // (`ls`: target only, `rename`: source only), and they apply only to
        // an S3 path: the libraries reject an endpoint for a local one.
        let force_path_style = format!("{side}-force-path-style");
        let Some(force_path_style_id) = id_of(&force_path_style) else {
            continue;
        };
        let path = value_of(side).and_then(OsStr::to_str).unwrap_or_default();
        // `ls` without a path lists the buckets, which is an S3 request too.
        let is_bucket_listing = name == "ls" && path.is_empty();
        let bucket = match path.strip_prefix("s3://") {
            Some(bucket_and_key) => bucket_and_key,
            None if is_bucket_listing => "",
            None => continue,
        };

        let profile = option_value(&format!("{side}-profile")).and_then(OsStr::to_str);
        // The custom file locations apply only with a selected profile, as
        // in the SDK config of the libraries: without one the SDK reads its
        // default locations, and so the addressing style must not come from
        // a different file than the endpoint URL and the region.
        let (config_file, credentials_file) = match profile {
            Some(_) => (config_file, credentials_file),
            None => (None, None),
        };
        let settings = load_profile_settings(profile, config_file, credentials_file, env);

        // `s3.addressing_style` is a preference shared by every command that
        // uses the profile, so it is ignored where path-style addressing
        // cannot be used: with Transfer Acceleration and with a bucket given
        // as an ARN, which the AWS SDK rejects (as s3sync does, and the other
        // libraries with it), and with an access point alias, as access
        // points support only virtual-hosted-style addressing (as s3util-rs
        // does). The option would be explicit, so the library could not
        // ignore it there itself.
        let is_flag_set = |long: &str| {
            id_of(long)
                .is_some_and(|id| matches!(sub_matches.try_get_one::<bool>(id), Ok(Some(true))))
        };
        let is_path_style_forced = !matches!(
            sub_matches.try_get_one::<bool>(force_path_style_id),
            Ok(Some(false))
        );
        if settings.path_style
            && !is_path_style_forced
            && !is_flag_set(&format!("{side}-accelerate"))
            && !is_arn_bucket(bucket)
            && !is_access_point_alias(bucket)
        {
            options.push(format!("--{force_path_style}").into());
        }

        let endpoint_url = format!("{side}-endpoint-url");
        if let Some(url) = settings.endpoint_url
            && id_of(&endpoint_url).is_some()
            && option_value(&endpoint_url).is_none()
        {
            options.push(format!("--{endpoint_url}={url}").into());
        }
    }
    options
}

/// Returns true if the bucket is given as an ARN, e.g. a Multi-Region Access
/// Point. `bucket` is the path without `s3://`.
fn is_arn_bucket(bucket: &str) -> bool {
    bucket.starts_with("arn:")
}

/// Returns true if the bucket is an access point alias: S3 reserves the
/// `-s3alias` suffix for the aliases of access points and `--ol-s3` for
/// those of Object Lambda Access Points (the same check as s3util-rs).
/// `bucket` is the path without `s3://`, so only the part before the first
/// `/` is the bucket name.
fn is_access_point_alias(bucket: &str) -> bool {
    let bucket = bucket.split('/').next().unwrap_or_default();
    bucket.ends_with("-s3alias") || bucket.ends_with("--ol-s3")
}

/// `argv` with `options` right after the subcommand name, where they are
/// options even when the command line contains `--`.
fn insert_options(
    argv: &[OsString],
    matches: &clap::ArgMatches,
    options: Vec<OsString>,
) -> Option<Vec<OsString>> {
    let name = matches.subcommand_name()?;
    // argv[0] is the binary name.
    let subcommand_index = 1 + argv.iter().skip(1).position(|token| {
        COMMAND
            .find_subcommand(token)
            .is_some_and(|command| command.get_name() == name)
    })?;

    let mut argv = argv.to_vec();
    argv.splice(subcommand_index + 1..subcommand_index + 1, options);
    Some(argv)
}

/// The s7cmd command tree, for looking up subcommands and their options.
static COMMAND: LazyLock<clap::Command> = LazyLock::new(cli_command);

#[derive(Debug, Default, PartialEq, Eq)]
struct ProfileSettings {
    /// The endpoint URL the AWS SDK resolves for S3 with the profile
    /// selected. Always `None` without a selected profile: the libraries
    /// resolve it themselves then.
    endpoint_url: Option<String>,
    /// `s3.addressing_style = path`.
    path_style: bool,
}

/// Read the settings from the profile `profile`, or from the profile the AWS
/// SDK uses when `None`. The files are the ones the libraries read:
/// `--aws-config-file` / `--aws-shared-credentials-file` when given (the
/// caller gives them only with a selected profile), otherwise the SDK
/// defaults.
///
/// A config file that is missing, unreadable or invalid gives no settings;
/// the SDK reports it when it matters.
fn load_profile_settings(
    profile: Option<&str>,
    config_file: Option<&Path>,
    credentials_file: Option<&Path>,
    env: &Env,
) -> ProfileSettings {
    let mut files = EnvConfigFiles::builder();
    files = match config_file {
        Some(path) => files.with_file(EnvConfigFileKind::Config, path),
        None => files.include_default_config_file(true),
    };
    files = match credentials_file {
        Some(path) => files.with_file(EnvConfigFileKind::Credentials, path),
        None => files.include_default_credentials_file(true),
    };

    // The loader is async only by signature: it reads the files with
    // `std::fs`, so it needs no runtime. `batch-run` parses its lines on
    // plain threads.
    let Ok(profile_set) = futures::executor::block_on(aws_config::profile::load(
        &Fs::real(),
        env,
        &files.build(),
        profile.map(|profile| Cow::Owned(profile.to_string())),
    )) else {
        return ProfileSettings::default();
    };

    let path_style = profile_set
        .get("s3")
        .and_then(parse_s3_addressing_style)
        .is_some_and(|addressing_style| addressing_style.eq_ignore_ascii_case("path"));

    // Same sources and order as the AWS SDK: `AWS_ENDPOINT_URL_S3`,
    // `AWS_ENDPOINT_URL`, `endpoint_url` of the `s3` entry in the profile's
    // `[services ...]` section, `endpoint_url` of the profile; none of them
    // with `ignore_configured_endpoint_urls`.
    let ignores_endpoint_urls = EnvConfigValue::new()
        .env("AWS_IGNORE_CONFIGURED_ENDPOINT_URLS")
        .profile("ignore_configured_endpoint_urls")
        .load(env, Some(&profile_set))
        .is_some_and(|(value, _)| value.eq_ignore_ascii_case("true"));
    let endpoint_url = if profile.is_some() && !ignores_endpoint_urls {
        EnvConfigValue::new()
            .env("AWS_ENDPOINT_URL")
            .profile("endpoint_url")
            .service_id("S3")
            .load(env, Some(&profile_set))
            .map(|(value, _)| value.into_owned())
    } else {
        None
    };

    ProfileSettings {
        endpoint_url,
        path_style,
    }
}

/// Extracts `addressing_style` from the nested `s3` settings of a profile,
/// which the SDK keeps as raw `key = value` lines.
fn parse_s3_addressing_style(s3_settings: &str) -> Option<&str> {
    s3_settings.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "addressing_style").then(|| value.trim())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "\
[default]
region = us-east-1
endpoint_url = https://default.endpoint.local

[profile plain]
region = eu-west-1

[profile with_endpoint]
region = eu-west-1
endpoint_url = https://profile.endpoint.local

[profile with_services]
region = eu-west-1
endpoint_url = https://profile.endpoint.local
services = custom-services

[services custom-services]
s3 =
  endpoint_url = https://services.endpoint.local

[profile with_path_style]
region = eu-west-1
s3 =
  max_concurrent_requests = 20
  addressing_style = path

[profile with_virtual_style]
region = eu-west-1
s3 =
  addressing_style = virtual

[profile minio]
region = us-east-1
services = minio-services
s3 =
  addressing_style = path

[services minio-services]
s3 =
  endpoint_url = http://127.0.0.1:9000

[profile ignores_endpoints]
ignore_configured_endpoint_urls = true
endpoint_url = https://profile.endpoint.local

[profile not_a_url]
endpoint_url = not-a-url
";

    /// A config file and an empty credentials file, so that no file of the
    /// machine the tests run on is read.
    struct Files {
        _dir: tempfile::TempDir,
        config: String,
        credentials: String,
    }

    fn files_with(config: &str) -> Files {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config");
        let credentials_path = dir.path().join("credentials");
        std::fs::write(&config_path, config).unwrap();
        std::fs::write(&credentials_path, "").unwrap();
        Files {
            config: config_path.to_str().unwrap().to_string(),
            credentials: credentials_path.to_str().unwrap().to_string(),
            _dir: dir,
        }
    }

    fn files() -> Files {
        files_with(CONFIG)
    }

    fn no_env() -> Env {
        Env::from_slice(&[])
    }

    /// An environment whose default file locations are the test files, as
    /// `AWS_CONFIG_FILE` / `AWS_SHARED_CREDENTIALS_FILE` set them.
    fn env_with_default_files(files: &Files, vars: &[(&str, &str)]) -> Env {
        let mut all = vec![
            ("AWS_CONFIG_FILE", files.config.as_str()),
            ("AWS_SHARED_CREDENTIALS_FILE", files.credentials.as_str()),
        ];
        all.extend_from_slice(vars);
        Env::from_slice(&all)
    }

    fn settings(files: &Files, profile: Option<&str>, env: &Env) -> ProfileSettings {
        load_profile_settings(
            profile,
            Some(Path::new(&files.config)),
            Some(Path::new(&files.credentials)),
            env,
        )
    }

    /// `s7cmd <args>` with the test config files.
    fn argv(files: &Files, args: &[&str]) -> Vec<String> {
        let mut argv = vec!["s7cmd".to_string(), args[0].to_string()];
        argv.extend(
            [
                "--aws-config-file",
                &files.config,
                "--aws-shared-credentials-file",
                &files.credentials,
            ]
            .map(String::from),
        );
        argv.extend(args[1..].iter().map(|arg| arg.to_string()));
        argv
    }

    fn options(files: &Files, args: &[&str], env: &Env) -> Vec<String> {
        let matches = cli_command()
            .try_get_matches_from(argv(files, args))
            .unwrap();
        profile_options(&matches, env)
            .into_iter()
            .map(|option| option.into_string().unwrap())
            .collect()
    }

    fn raw_value(matches: &clap::ArgMatches, id: &str) -> Option<String> {
        let (_, sub_matches) = matches.subcommand().unwrap();
        sub_matches
            .get_raw(id)
            .and_then(|mut values| values.next())
            .map(|value| value.to_str().unwrap().to_string())
    }

    #[test]
    fn endpoint_url_of_the_services_section_of_the_selected_profile() {
        let files = files();
        assert_eq!(
            settings(&files, Some("with_services"), &no_env()).endpoint_url,
            Some("https://services.endpoint.local".to_string())
        );
    }

    #[test]
    fn endpoint_url_of_the_selected_profile() {
        let files = files();
        assert_eq!(
            settings(&files, Some("with_endpoint"), &no_env()).endpoint_url,
            Some("https://profile.endpoint.local".to_string())
        );
    }

    /// A selected profile without `endpoint_url`, or one that does not
    /// exist, does not fall back to the default profile.
    #[test]
    fn no_endpoint_url_from_another_profile() {
        let files = files();
        assert_eq!(
            settings(&files, Some("plain"), &no_env()).endpoint_url,
            None
        );
        assert_eq!(
            settings(&files, Some("no_such_profile"), &no_env()).endpoint_url,
            None
        );
    }

    /// Without a selected profile the libraries resolve the endpoint
    /// themselves, from the same default profile.
    #[test]
    fn no_endpoint_url_without_a_selected_profile() {
        let files = files();
        assert_eq!(settings(&files, None, &no_env()).endpoint_url, None);

        let env = Env::from_slice(&[("AWS_PROFILE", "with_endpoint")]);
        assert_eq!(settings(&files, None, &env).endpoint_url, None);
    }

    /// The environment variables win over the profile, as in the AWS SDK.
    #[test]
    fn endpoint_url_environment_variables_take_precedence() {
        let files = files();

        let env = Env::from_slice(&[("AWS_ENDPOINT_URL", "https://env.endpoint.local")]);
        assert_eq!(
            settings(&files, Some("with_services"), &env).endpoint_url,
            Some("https://env.endpoint.local".to_string())
        );

        let env = Env::from_slice(&[
            ("AWS_ENDPOINT_URL", "https://env.endpoint.local"),
            ("AWS_ENDPOINT_URL_S3", "https://env-s3.endpoint.local"),
        ]);
        assert_eq!(
            settings(&files, Some("with_services"), &env).endpoint_url,
            Some("https://env-s3.endpoint.local".to_string())
        );
    }

    #[test]
    fn ignore_configured_endpoint_urls_is_honored() {
        let files = files();
        assert_eq!(
            settings(&files, Some("ignores_endpoints"), &no_env()).endpoint_url,
            None
        );

        let env = Env::from_slice(&[("AWS_IGNORE_CONFIGURED_ENDPOINT_URLS", "true")]);
        assert_eq!(
            settings(&files, Some("with_services"), &env).endpoint_url,
            None
        );
    }

    #[test]
    fn path_style_from_addressing_style_of_the_selected_profile() {
        let files = files();
        assert!(settings(&files, Some("with_path_style"), &no_env()).path_style);
    }

    #[test]
    fn path_style_not_set_by_other_addressing_styles() {
        let files = files();
        // `virtual` (and `auto`) keep the SDK default.
        assert!(!settings(&files, Some("with_virtual_style"), &no_env()).path_style);
        // No `s3` settings in the profile.
        assert!(!settings(&files, Some("plain"), &no_env()).path_style);
        // The profile does not exist.
        assert!(!settings(&files, Some("no_such_profile"), &no_env()).path_style);
        // The default profile.
        assert!(!settings(&files, None, &no_env()).path_style);
    }

    /// Without a selected profile the setting is read from the profile the
    /// AWS SDK uses.
    #[test]
    fn path_style_from_the_profile_the_sdk_uses() {
        let files = files();
        let env = Env::from_slice(&[("AWS_PROFILE", "with_path_style")]);
        assert!(settings(&files, None, &env).path_style);

        let files = files_with("[default]\ns3 =\n  addressing_style = PATH\n");
        assert!(settings(&files, None, &no_env()).path_style);
    }

    #[test]
    fn missing_or_invalid_config_file_gives_no_settings() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("missing");
        assert_eq!(
            load_profile_settings(Some("p"), Some(&missing), Some(&missing), &no_env()),
            ProfileSettings::default()
        );

        let files = files_with("[profile p\nendpoint_url = https://profile.endpoint.local\n");
        assert_eq!(
            settings(&files, Some("p"), &no_env()),
            ProfileSettings::default()
        );
    }

    #[test]
    fn parse_addressing_style_from_s3_settings() {
        assert_eq!(
            parse_s3_addressing_style("\naddressing_style = path"),
            Some("path")
        );
        assert_eq!(
            parse_s3_addressing_style("\nmax_concurrent_requests = 20\naddressing_style=virtual"),
            Some("virtual")
        );
        assert_eq!(
            parse_s3_addressing_style("\nmax_concurrent_requests = 20"),
            None
        );
        assert_eq!(parse_s3_addressing_style(""), None);
    }

    /// Every subcommand with profile options gets both settings, on the side
    /// the options belong to.
    #[test]
    fn profile_settings_become_options_in_every_subcommand() {
        let files = files();
        let mut covered = 0;
        for command in COMMAND.get_subcommands() {
            let longs: Vec<&str> = command
                .get_arguments()
                .filter_map(|arg| arg.get_long())
                .collect();
            let sides: Vec<&str> = ["source", "target"]
                .into_iter()
                .filter(|side| longs.contains(&format!("{side}-profile").as_str()))
                .collect();
            if sides.is_empty() {
                assert_eq!(command.get_name(), "batch-run");
                continue;
            }
            for side in &sides {
                for option in ["endpoint-url", "force-path-style"] {
                    assert!(
                        longs.contains(&format!("{side}-{option}").as_str()),
                        "{}: no --{side}-{option}",
                        command.get_name()
                    );
                }
            }

            let positionals = command
                .get_arguments()
                .filter(|arg| arg.is_positional() && arg.get_id() != "auto_complete_shell")
                .count();
            if positionals > 2 || command.get_name() == "rename" {
                // A further positional (a policy file, ...) or a key name:
                // covered by `profile_settings_in_subcommands_with_other_positionals`.
                continue;
            }

            let mut args = vec![command.get_name().to_string()];
            for side in &sides {
                args.extend([format!("--{side}-profile"), "minio".to_string()]);
            }
            args.extend((0..positionals).map(|_| "s3://bucket/key".to_string()));
            let args: Vec<&str> = args.iter().map(String::as_str).collect();

            let mut expected: Vec<OsString> = Vec::new();
            for side in &sides {
                expected.push(format!("--{side}-force-path-style").into());
                expected.push(format!("--{side}-endpoint-url=http://127.0.0.1:9000").into());
            }
            let argv = argv(&files, &args);
            match cli_command().try_get_matches_from(&argv) {
                Ok(matches) => {
                    assert_eq!(
                        profile_options(&matches, &no_env()),
                        expected,
                        "{}",
                        command.get_name()
                    );
                    let matches = try_get_matches_with_env(&argv, &no_env()).unwrap();
                    for side in &sides {
                        assert_eq!(
                            raw_value(&matches, &format!("{side}_endpoint_url")).as_deref(),
                            Some("http://127.0.0.1:9000"),
                            "{}",
                            command.get_name()
                        );
                        assert_eq!(
                            raw_value(&matches, &format!("{side}_force_path_style")).as_deref(),
                            Some("true"),
                            "{}",
                            command.get_name()
                        );
                    }
                    covered += 1;
                }
                // A required option of the subcommand is missing.
                Err(e) => assert_eq!(
                    e.kind(),
                    clap::error::ErrorKind::MissingRequiredArgument,
                    "{}: {e}",
                    command.get_name()
                ),
            }
        }
        assert!(covered >= 20, "only {covered} subcommands were checked");
    }

    #[test]
    fn profile_settings_in_subcommands_with_other_positionals() {
        let files = files();
        assert_eq!(
            options(
                &files,
                &[
                    "put-bucket-policy",
                    "--target-profile",
                    "minio",
                    "s3://bucket",
                    "policy.json"
                ],
                &no_env()
            ),
            [
                "--target-force-path-style",
                "--target-endpoint-url=http://127.0.0.1:9000"
            ]
        );
        assert_eq!(
            options(
                &files,
                &[
                    "rename",
                    "--source-profile",
                    "minio",
                    "s3://bucket--use1-az4--x-s3/key",
                    "s3://bucket--use1-az4--x-s3/key2"
                ],
                &no_env()
            ),
            [
                "--source-force-path-style",
                "--source-endpoint-url=http://127.0.0.1:9000"
            ]
        );
    }

    /// Each side gets the settings of its own profile, and a local side gets
    /// none: the libraries reject an endpoint for a local path.
    #[test]
    fn each_s3_side_gets_the_settings_of_its_own_profile() {
        let files = files();
        assert_eq!(
            options(
                &files,
                &[
                    "sync",
                    "--source-profile",
                    "with_services",
                    "--target-profile",
                    "with_path_style",
                    "s3://source/",
                    "s3://target/"
                ],
                &no_env()
            ),
            [
                "--source-endpoint-url=https://services.endpoint.local",
                "--target-force-path-style"
            ]
        );
        assert_eq!(
            options(
                &files,
                &[
                    "cp",
                    "--source-profile",
                    "minio",
                    "--target-profile",
                    "minio",
                    "/local/file",
                    "s3://target/key"
                ],
                &no_env()
            ),
            [
                "--target-force-path-style",
                "--target-endpoint-url=http://127.0.0.1:9000"
            ]
        );
        assert_eq!(
            options(
                &files,
                &["cp", "--target-profile", "minio", "s3://source/key", "-"],
                &no_env()
            ),
            [] as [&str; 0]
        );
    }

    /// The options given on the command line win over the profile.
    #[test]
    fn options_on_the_command_line_take_precedence() {
        let files = files();
        let args = [
            "ls",
            "--target-profile",
            "minio",
            "--target-endpoint-url",
            "http://127.0.0.1:9999",
            "--target-force-path-style",
            "s3://bucket/",
        ];
        assert_eq!(options(&files, &args, &no_env()), [] as [&str; 0]);

        let matches = try_get_matches_with_env(&argv(&files, &args), &no_env()).unwrap();
        assert_eq!(
            raw_value(&matches, "target_endpoint_url").as_deref(),
            Some("http://127.0.0.1:9999")
        );
    }

    /// Nothing is added for a profile without these settings, and the
    /// default profile's `endpoint_url` is left to the libraries.
    #[test]
    fn no_options_without_profile_settings() {
        let files = files();
        assert_eq!(
            options(
                &files,
                &["ls", "--target-profile", "plain", "s3://bucket/"],
                &no_env()
            ),
            [] as [&str; 0]
        );
        assert_eq!(
            options(
                &files,
                &["ls", "s3://bucket/"],
                &env_with_default_files(&files, &[])
            ),
            [] as [&str; 0]
        );
    }

    /// `s3.addressing_style = path` applies without a profile option as
    /// well, e.g. with access keys. It is then read from the SDK's default
    /// file locations.
    #[test]
    fn path_style_of_the_sdk_profile_applies_without_a_profile_option() {
        let files = files();
        let other_files = files_with("");
        let env = env_with_default_files(&files, &[("AWS_PROFILE", "minio")]);
        assert_eq!(
            options(
                &other_files,
                &[
                    "ls",
                    "--target-access-key",
                    "key",
                    "--target-secret-access-key",
                    "secret",
                    "s3://bucket/"
                ],
                &env
            ),
            ["--target-force-path-style"]
        );
    }

    /// `--aws-config-file` / `--aws-shared-credentials-file` apply only with
    /// a selected profile, as in the SDK config of the libraries (s3sync).
    #[test]
    fn custom_files_are_not_read_without_a_profile_option() {
        let files = files();
        let default_files = files_with("");
        let env = env_with_default_files(&default_files, &[("AWS_PROFILE", "minio")]);
        assert_eq!(
            options(
                &files,
                &[
                    "ls",
                    "--target-access-key",
                    "key",
                    "--target-secret-access-key",
                    "secret",
                    "s3://bucket/"
                ],
                &env
            ),
            [] as [&str; 0]
        );
    }

    /// The AWS SDK rejects path-style addressing with Transfer Acceleration,
    /// so the profile setting is ignored; the endpoint still applies.
    #[test]
    fn path_style_of_the_profile_is_ignored_with_accelerate() {
        let files = files();
        assert_eq!(
            options(
                &files,
                &[
                    "sync",
                    "--source-profile",
                    "with_path_style",
                    "--target-profile",
                    "minio",
                    "--target-accelerate",
                    "s3://source/",
                    "s3://target/"
                ],
                &no_env()
            ),
            [
                "--source-force-path-style",
                "--target-endpoint-url=http://127.0.0.1:9000"
            ]
        );
    }

    /// The AWS SDK rejects path-style addressing with a bucket given as an
    /// ARN, so the profile setting is ignored; the endpoint still applies.
    #[test]
    fn path_style_of_the_profile_is_ignored_with_an_arn_bucket() {
        let files = files();
        for bucket in [
            "arn:aws:s3:us-east-1:111111111111:accesspoint/my-ap",
            "arn:aws:s3::111111111111:accesspoint/xxxx.mrap",
        ] {
            assert_eq!(
                options(
                    &files,
                    &[
                        "cp",
                        "--target-profile",
                        "minio",
                        "/local/file",
                        &format!("s3://{bucket}/key")
                    ],
                    &no_env()
                ),
                ["--target-endpoint-url=http://127.0.0.1:9000"],
                "{bucket}"
            );
        }
    }

    /// Access points support only virtual-hosted-style addressing, so the
    /// profile setting is ignored for an access point alias, as s3util-rs
    /// does; the endpoint still applies. Only the bucket name counts: a key
    /// that ends like an alias does not.
    #[test]
    fn path_style_of_the_profile_is_ignored_with_an_access_point_alias() {
        let files = files();
        for bucket in [
            "my-ap-abcdefghijklmnopqrstuvwxyz0123-s3alias",
            "my-olap-abcdefghijklmnopqrstuvwxyz0123--ol-s3",
        ] {
            assert_eq!(
                options(
                    &files,
                    &[
                        "cp",
                        "--target-profile",
                        "minio",
                        "/local/file",
                        &format!("s3://{bucket}/dir/key")
                    ],
                    &no_env()
                ),
                ["--target-endpoint-url=http://127.0.0.1:9000"],
                "{bucket}"
            );
        }

        assert_eq!(
            options(
                &files,
                &[
                    "cp",
                    "--target-profile",
                    "minio",
                    "/local/file",
                    "s3://bucket/dir-s3alias"
                ],
                &no_env()
            ),
            [
                "--target-force-path-style",
                "--target-endpoint-url=http://127.0.0.1:9000"
            ]
        );
    }

    /// The explicit option is not overridden.
    #[test]
    fn force_path_style_option_is_kept_with_accelerate_and_an_arn_bucket() {
        let files = files();
        let argv = argv(
            &files,
            &[
                "cp",
                "--target-profile",
                "with_path_style",
                "--target-force-path-style",
                "--target-accelerate",
                "/local/file",
                "s3://arn:aws:s3::111111111111:accesspoint/xxxx.mrap/key",
            ],
        );
        let matches = try_get_matches_with_env(&argv, &no_env()).unwrap();
        assert_eq!(
            raw_value(&matches, "target_force_path_style").as_deref(),
            Some("true")
        );
    }

    /// `ls` without a path lists the buckets of the profile's endpoint.
    #[test]
    fn profile_settings_apply_to_a_bucket_listing() {
        let files = files();
        let args = ["ls", "--target-profile", "minio"];
        assert_eq!(
            options(&files, &args, &no_env()),
            [
                "--target-force-path-style",
                "--target-endpoint-url=http://127.0.0.1:9000"
            ]
        );

        let matches = try_get_matches_with_env(&argv(&files, &args), &no_env()).unwrap();
        assert_eq!(
            raw_value(&matches, "target_endpoint_url").as_deref(),
            Some("http://127.0.0.1:9000")
        );
    }

    /// The options are placed where they are options: a `--` on the command
    /// line turns everything after it into positionals.
    #[test]
    fn options_are_inserted_after_the_subcommand_name() {
        let files = files();
        let argv = argv(
            &files,
            &[
                "cp",
                "--target-profile",
                "minio",
                "--",
                "/local/file",
                "s3://bucket/key",
            ],
        );
        let matches = cli_command().try_get_matches_from(&argv).unwrap();
        let inserted = insert_options(
            &argv.iter().map(OsString::from).collect::<Vec<_>>(),
            &matches,
            vec!["--target-force-path-style".into()],
        )
        .unwrap();
        assert_eq!(inserted[1], "cp");
        assert_eq!(inserted[2], "--target-force-path-style");
        assert_eq!(inserted.len(), argv.len() + 1);

        let matches = try_get_matches_with_env(&argv, &no_env()).unwrap();
        assert_eq!(
            raw_value(&matches, "target_endpoint_url").as_deref(),
            Some("http://127.0.0.1:9000")
        );
        assert_eq!(
            raw_value(&matches, "target").as_deref(),
            Some("s3://bucket/key")
        );
    }

    /// An `endpoint_url` the libraries reject leaves the command line as it
    /// was given; the AWS SDK ignores such a value with a warning.
    #[test]
    fn rejected_profile_value_leaves_the_command_line_unchanged() {
        let files = files();
        let argv = argv(
            &files,
            &["ls", "--target-profile", "not_a_url", "s3://bucket/"],
        );
        let matches = try_get_matches_with_env(&argv, &no_env()).unwrap();
        assert_eq!(raw_value(&matches, "target_endpoint_url"), None);
    }

    /// Usage errors and `--help` are reported by the parse as before.
    #[test]
    fn parse_errors_are_returned_unchanged() {
        let files = files();
        for (args, kind) in [
            (
                vec!["ls", "--target-profile", "minio", "--no-such-option"],
                clap::error::ErrorKind::UnknownArgument,
            ),
            (
                vec!["ls", "--target-profile", "minio", "--help"],
                clap::error::ErrorKind::DisplayHelp,
            ),
        ] {
            let err = try_get_matches_with_env(&argv(&files, &args), &no_env()).unwrap_err();
            assert_eq!(err.kind(), kind, "{err}");
        }
    }

    /// The access point ARN rewrite still happens, together with the
    /// profile options.
    #[test]
    fn access_point_arn_is_rewritten_with_profile_options() {
        let files = files();
        let argv = argv(
            &files,
            &[
                "ls",
                "--target-profile",
                "minio",
                "s3://arn:aws:s3express:us-east-1:111111111111:accesspoint/name--use1-az4--xa-s3/dir/",
            ],
        );
        let matches = try_get_matches_with_env(&argv, &no_env()).unwrap();
        assert_eq!(
            raw_value(&matches, "target").as_deref(),
            Some("s3://name--use1-az4--xa-s3/dir/")
        );
        assert_eq!(
            raw_value(&matches, "target_endpoint_url").as_deref(),
            Some("http://127.0.0.1:9000")
        );
    }
}
