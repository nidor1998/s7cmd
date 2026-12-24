//! Process-level tests for the environment variables that are no longer read
//! into options: s7cmd must exit with an error instead of ignoring them.
//!
//! No AWS access is needed: the commands are rejected before any request is
//! sent, and the S3 endpoint is a closed local port in case they are not.

mod common;

use std::process::Command;

use common::{create_temp_dir, create_test_file, run, s7cmd_cmd_clean_env};

const BUCKET: &str = "s3://nonexistent-bucket-for-s7cmd-removed-env-tests";

fn offline_cmd(envs: &[(&str, &str)]) -> Command {
    let mut cmd = s7cmd_cmd_clean_env();
    cmd.env("AWS_ENDPOINT_URL", "http://127.0.0.1:9")
        .env("AWS_MAX_ATTEMPTS", "1")
        .envs(envs.iter().copied());
    cmd
}

fn s7cmd(args: &[&str], envs: &[(&str, &str)]) -> (Option<i32>, String, String) {
    run(offline_cmd(envs).args(args))
}

/// Run a local-to-local sync with the environment variables, and return the
/// exit code, stderr and whether the object was transferred.
fn sync_with_env(envs: &[(&str, &str)]) -> (Option<i32>, String, bool) {
    let dir = create_temp_dir();
    let source = dir.join("source");
    let target = dir.join("target");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&target).unwrap();
    create_test_file(&source, "data.dat", b"hello world");

    let (code, _stdout, stderr) = s7cmd(
        &[
            "sync",
            "--allow-both-local-storage",
            source.to_str().unwrap(),
            target.to_str().unwrap(),
        ],
        envs,
    );
    let transferred = target.join("data.dat").exists();
    std::fs::remove_dir_all(&dir).unwrap();
    (code, stderr, transferred)
}

fn assert_rejected(args: &[&str], envs: &[(&str, &str)], expected: &[&str]) {
    let (code, stdout, stderr) = s7cmd(args, envs);
    assert_eq!(code, Some(2), "{args:?}: {stderr}");
    assert!(stdout.is_empty(), "{args:?}: {stdout}");
    for line in expected {
        assert!(
            stderr.contains(&format!("  {line}\n")),
            "{args:?}: `{line}` not found in: {stderr}"
        );
    }
}

/// Run a script through `batch-run` and return the exit code and stderr.
fn batch_run(options: &[&str], script: &str, envs: &[(&str, &str)]) -> (Option<i32>, String) {
    let dir = create_temp_dir();
    let file = create_test_file(&dir, "script.txt", script.as_bytes());
    let (code, _stdout, stderr) = run(offline_cmd(envs).arg("batch-run").args(options).arg(&file));
    std::fs::remove_dir_all(&dir).unwrap();
    (code, stderr)
}

#[test]
fn removed_env_vars_exit_with_error() {
    let (code, stderr, transferred) = sync_with_env(&[
        ("MAX_DELETE", "10"),
        ("FILTER_EXCLUDE_REGEX", "secret-pattern"),
    ]);

    assert_eq!(code, Some(2), "{stderr}");
    assert!(!transferred);
    assert!(stderr.contains("  MAX_DELETE (--max-delete)\n"), "{stderr}");
    assert!(
        stderr.contains("  FILTER_EXCLUDE_REGEX (--filter-exclude-regex)\n"),
        "{stderr}"
    );
    assert!(!stderr.contains("secret-pattern"), "{stderr}");
}

#[test]
fn removed_env_var_with_empty_value_exits_with_error() {
    let (code, stderr, transferred) = sync_with_env(&[("FILTER_INCLUDE_REGEX", "")]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(!transferred);
}

/// The names v1.12.0 already ignored are rejected as well.
#[test]
fn removed_env_vars_with_generic_names_exit_with_error() {
    let sync = &["sync", "--dry-run", "/tmp/", BUCKET][..];
    let ls = &["ls", BUCKET][..];
    let clean = &["clean", "--dry-run", BUCKET][..];
    let key = &format!("{BUCKET}/key");
    let restore = &["restore", "--dry-run", "--days", "1", key][..];

    for (args, name, option) in [
        (sync, "DRY_RUN", "--dry-run"),
        (sync, "DELETE", "--delete"),
        (sync, "IF_MATCH", "--if-match"),
        (sync, "IF_NONE_MATCH", "--if-none-match"),
        (sync, "CONTENT_TYPE", "--content-type"),
        (sync, "CONTENT_ENCODING", "--content-encoding"),
        (sync, "CONTENT_LANGUAGE", "--content-language"),
        (sync, "CONTENT_DISPOSITION", "--content-disposition"),
        (sync, "CACHE_CONTROL", "--cache-control"),
        (sync, "EXPIRES", "--expires"),
        (sync, "METADATA", "--metadata"),
        (sync, "TAGGING", "--tagging"),
        (sync, "ACL", "--acl"),
        (sync, "SSE", "--sse"),
        (clean, "FORCE", "--force"),
        (clean, "BATCH_SIZE", "--batch-size"),
        (ls, "RECURSIVE", "--recursive"),
        (ls, "MAX_DEPTH", "--max-depth"),
        (ls, "SORT", "--sort"),
        (ls, "REVERSE", "--reverse"),
        (ls, "HEADER", "--header"),
        (ls, "JSON", "--json"),
        (ls, "TSV", "--tsv"),
        (&["presign", key], "EXPIRES_IN", "--expires-in"),
        (restore, "DAYS", "--days"),
        (restore, "TIER", "--tier"),
    ] {
        assert_rejected(args, &[(name, "true")], &[&format!("{name} ({option})")]);
    }
}

#[test]
fn removed_env_var_is_rejected_even_with_the_option() {
    let key = format!("{BUCKET}/key");
    assert_rejected(
        &["rm", "--dry-run", "--source-version-id", "v1", &key],
        &[("SOURCE_VERSION_ID", "v2")],
        &["SOURCE_VERSION_ID (--source-version-id)"],
    );
}

#[test]
fn removed_env_var_of_a_positional_exits_with_error() {
    assert_rejected(
        &["put-bucket-policy", "--dry-run", BUCKET, "policy.json"],
        &[("POLICY", "other.json")],
        &["POLICY (<POLICY>)"],
    );
}

/// The long name differs from the variable name.
#[test]
fn removed_env_vars_of_ls_name_the_actual_options() {
    assert_rejected(
        &["ls", BUCKET],
        &[
            ("LIST_ALL_VERSIONS", "true"),
            ("ONE_LINE", "true"),
            ("STORAGE_CLASS", "GLACIER"),
        ],
        &[
            "LIST_ALL_VERSIONS (--all-versions)",
            "ONE_LINE (--one)",
            "STORAGE_CLASS (--storage-class)",
        ],
    );
}

/// The variable supplied a required argument in v1.12.0, so parsing fails
/// without it: the variable must be reported along with the usage error.
#[test]
fn removed_env_var_of_a_missing_argument_is_reported_with_the_usage_error() {
    let key = format!("{BUCKET}/key");
    for (args, name, option) in [
        (
            &["put-bucket-cors", "--dry-run", BUCKET][..],
            "CORS_CONFIGURATION",
            "<CORS_CONFIGURATION>",
        ),
        (
            &["get-object-annotation", &key, "-"],
            "ANNOTATION_NAME",
            "--annotation-name",
        ),
        (
            &["ls", "--hide-delete-markers", BUCKET],
            "LIST_ALL_VERSIONS",
            "--all-versions",
        ),
        (
            &["clean", "--dry-run", "--keep-latest-only", BUCKET],
            "DELETE_ALL_VERSIONS",
            "--delete-all-versions",
        ),
    ] {
        assert_rejected(args, &[(name, "secret")], &[&format!("{name} ({option})")]);

        let (_code, _stdout, stderr) = s7cmd(args, &[(name, "secret")]);
        assert!(
            stderr.contains("required arguments were not provided"),
            "{args:?}: {stderr}"
        );
        assert!(!stderr.contains("secret"), "{args:?}: {stderr}");

        // Without the variable, only the usage error is reported.
        let (code, _stdout, stderr) = s7cmd(args, &[]);
        assert_eq!(code, Some(2), "{args:?}: {stderr}");
        assert!(!stderr.contains("no longer supported"), "{stderr}");
    }
}

/// `sync` without its paths fails after clap's own parsing.
#[test]
fn removed_env_var_is_reported_when_the_paths_are_missing() {
    assert_rejected(
        &["sync", "--dry-run"],
        &[("MAX_DELETE", "10")],
        &["MAX_DELETE (--max-delete)"],
    );
}

/// A variable is rejected only by the subcommands that have the option.
#[test]
fn env_vars_of_other_subcommands_are_accepted() {
    let key = format!("{BUCKET}/key");
    let (code, _stdout, stderr) = s7cmd(
        &["rm", "--dry-run", &key],
        &[
            ("FORCE", "true"),
            ("MAX_DELETE", "10"),
            ("FILTER_EXCLUDE_REGEX", ".*"),
            ("POLICY", "policy.json"),
        ],
    );
    assert_eq!(code, Some(0), "{stderr}");
    assert!(stderr.contains("[dry-run]"), "{stderr}");
}

#[test]
fn supported_and_aws_sdk_env_vars_are_accepted() {
    let (code, stderr, transferred) = sync_with_env(&[
        ("WORKER_SIZE", "4"),
        // Read by the AWS SDK.
        ("AWS_CONFIG_FILE", "/nonexistent/config"),
        ("AWS_SHARED_CREDENTIALS_FILE", "/nonexistent/credentials"),
        ("JSON_TRACING", "true"),
        ("AWS_MAX_ATTEMPTS", "5"),
        ("READ_TIMEOUT_MILLISECONDS", "1000"),
    ]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(transferred);
}

/// `--storage-class` is a filter of `ls`, but a Target Options option here.
#[test]
fn storage_class_env_var_is_read_by_cp() {
    let (code, _stdout, stderr) = s7cmd(
        &[
            "cp",
            "--dry-run",
            &format!("{BUCKET}/a"),
            &format!("{BUCKET}/b"),
        ],
        &[("STORAGE_CLASS", "not-a-storage-class")],
    );
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("not-a-storage-class"), "{stderr}");
    assert!(!stderr.contains("no longer supported"), "{stderr}");
}

#[test]
fn completion_and_help_ignore_removed_env_vars() {
    for args in [
        &["--auto-complete-shell", "bash"][..],
        &["sync", "--help"],
        &["--version"],
    ] {
        let (code, stdout, stderr) = s7cmd(args, &[("MAX_DELETE", "10")]);
        assert_eq!(code, Some(0), "{args:?}: {stderr}");
        assert!(!stdout.is_empty(), "{args:?}");
    }
}

/// `batch-run` rejects the lines whose subcommand has the option, and the
/// reason names the variable.
#[test]
fn batch_run_rejects_lines_affected_by_a_removed_env_var() {
    let script = format!("rm --dry-run {BUCKET}/key\n");
    let envs = [("SOURCE_VERSION_ID", "secret-version")];
    for (options, expected_code) in [
        (&[][..], 2),
        (&["--streaming"][..], 2),
        (&["--check-format"][..], 1),
    ] {
        let (code, stderr) = batch_run(options, &script, &envs);
        assert_eq!(code, Some(expected_code), "{options:?}: {stderr}");
        assert!(
            stderr.contains("SOURCE_VERSION_ID (--source-version-id)"),
            "{options:?}: {stderr}"
        );
        assert!(!stderr.contains("[dry-run]"), "{options:?}: {stderr}");
        assert!(!stderr.contains("secret-version"), "{options:?}: {stderr}");
    }

    let (code, stderr) = batch_run(&[], &script, &[("MAX_DELETE", "10")]);
    assert_eq!(code, Some(0), "{stderr}");
}

/// As on the command line, the reason names the variable when the line lacks
/// the argument it supplied.
#[test]
fn batch_run_names_the_removed_env_var_of_a_missing_argument() {
    let script = format!("put-bucket-cors --dry-run {BUCKET}\n");
    let envs = [("CORS_CONFIGURATION", "secret.json")];
    for (options, expected_code) in [
        (&[][..], 2),
        (&["--streaming"][..], 2),
        (&["--check-format"][..], 1),
    ] {
        let (code, stderr) = batch_run(options, &script, &envs);
        assert_eq!(code, Some(expected_code), "{options:?}: {stderr}");
        for expected in [
            "CORS_CONFIGURATION (<CORS_CONFIGURATION>)",
            "required arguments were not provided",
        ] {
            assert!(stderr.contains(expected), "{options:?}: {stderr}");
        }
        assert!(!stderr.contains("secret.json"), "{options:?}: {stderr}");
    }
}
