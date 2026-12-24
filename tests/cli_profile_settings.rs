//! Process-level tests for the settings of the AWS profile that s7cmd passes
//! on to the pinned libraries: `endpoint_url` of the profile selected with
//! `--source-profile` / `--target-profile`, and `s3.addressing_style = path`.
//!
//! Each test points a profile at a loopback mock server and gives neither
//! `--*-endpoint-url` nor `--*-force-path-style`. A request that arrives at
//! the mock as `/mock-bucket...` proves both settings: without the endpoint
//! it would go to AWS, and without path-style addressing to the host
//! `mock-bucket.127.0.0.1`. No AWS credentials or network access are needed.

mod common;
use common::{MockResponse, MockS3Server, run, s7cmd_cmd_clean_env};

use std::io::Write;
use std::process::{Command, Stdio};

const EMPTY_LIST_XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
    <ListBucketResult xmlns=\"http://s3.amazonaws.com/doc/2006-03-01/\">\
      <Name>mock-bucket</Name><Prefix></Prefix><KeyCount>0</KeyCount>\
      <MaxKeys>1000</MaxKeys><IsTruncated>false</IsTruncated>\
    </ListBucketResult>";

/// AWS config and credentials files with one profile per `(name, endpoint)`,
/// in a directory whose name contains a space.
struct ProfileFiles {
    _dir: tempfile::TempDir,
    config: String,
    credentials: String,
}

impl ProfileFiles {
    fn new(profiles: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let files_dir = dir.path().join("profile settings");
        std::fs::create_dir(&files_dir).unwrap();
        let mut config = String::new();
        let mut credentials = String::new();
        for (name, endpoint_url) in profiles {
            config.push_str(&format!(
                "[profile {name}]\n\
                 region = us-east-1\n\
                 services = {name}-services\n\
                 s3 =\n  addressing_style = path\n\
                 \n\
                 [services {name}-services]\n\
                 s3 =\n  endpoint_url = {endpoint_url}\n\
                 \n"
            ));
            credentials.push_str(&format!(
                "[{name}]\n\
                 aws_access_key_id = mock-access-key\n\
                 aws_secret_access_key = mock-secret-key\n\
                 \n"
            ));
        }
        let config_path = files_dir.join("config");
        let credentials_path = files_dir.join("credentials");
        std::fs::write(&config_path, config).unwrap();
        std::fs::write(&credentials_path, credentials).unwrap();
        Self {
            config: config_path.to_str().unwrap().to_string(),
            credentials: credentials_path.to_str().unwrap().to_string(),
            _dir: dir,
        }
    }

    fn args(&self) -> [&str; 6] {
        [
            "--aws-config-file",
            &self.config,
            "--aws-shared-credentials-file",
            &self.credentials,
            "--aws-max-attempts",
            "1",
        ]
    }
}

/// `s7cmd_cmd_clean_env()` without the option environment variables that
/// would stand in for the options these tests leave out.
fn s7cmd_cmd() -> Command {
    let mut cmd = s7cmd_cmd_clean_env();
    for name in [
        "AWS_CONFIG_FILE",
        "AWS_SHARED_CREDENTIALS_FILE",
        "AWS_IGNORE_CONFIGURED_ENDPOINT_URLS",
        "SOURCE_PROFILE",
        "TARGET_PROFILE",
        "SOURCE_ENDPOINT_URL",
        "TARGET_ENDPOINT_URL",
        "SOURCE_FORCE_PATH_STYLE",
        "TARGET_FORCE_PATH_STYLE",
    ] {
        cmd.env_remove(name);
    }
    cmd
}

fn assert_first_request(server: &MockS3Server, expected_prefix: &str, output: &str) {
    let requests = server.requests();
    assert!(
        requests
            .first()
            .is_some_and(|request| request.starts_with(expected_prefix)),
        "expected a path-style request to the profile's endpoint; got: {requests:?}; {output}"
    );
}

/// s3util-rs subcommands (`CommonClientArgs`).
#[test]
fn head_bucket_uses_endpoint_and_path_style_of_the_profile() {
    let server = MockS3Server::start(vec![MockResponse::new(200, Vec::new())]);
    let files = ProfileFiles::new(&[("mock", &server.endpoint_url())]);

    let mut cmd = s7cmd_cmd();
    cmd.args(["head-bucket", "--target-profile", "mock"])
        .args(files.args())
        .arg("s3://mock-bucket");
    let (code, stdout, stderr) = run(&mut cmd);

    assert_eq!(code, Some(0), "stdout: {stdout}; stderr: {stderr}");
    assert_eq!(server.requests(), ["HEAD /mock-bucket/"]);
}

/// s3ls-rs.
#[test]
fn ls_uses_endpoint_and_path_style_of_the_profile() {
    let server = MockS3Server::start(vec![MockResponse::new(200, EMPTY_LIST_XML)]);
    let files = ProfileFiles::new(&[("mock", &server.endpoint_url())]);

    let mut cmd = s7cmd_cmd();
    cmd.args(["ls", "--target-profile", "mock"])
        .args(files.args())
        .arg("s3://mock-bucket/");
    let (code, stdout, stderr) = run(&mut cmd);

    assert_eq!(code, Some(0), "stdout: {stdout}; stderr: {stderr}");
    assert_first_request(&server, "GET /mock-bucket", &stderr);
}

/// s3rm-rs.
#[test]
fn clean_uses_endpoint_and_path_style_of_the_profile() {
    let server = MockS3Server::start(vec![MockResponse::new(200, EMPTY_LIST_XML)]);
    let files = ProfileFiles::new(&[("mock", &server.endpoint_url())]);

    let mut cmd = s7cmd_cmd();
    cmd.args(["clean", "--force", "--target-profile", "mock"])
        .args(files.args())
        .arg("s3://mock-bucket/prefix/");
    let (code, stdout, stderr) = run(&mut cmd);

    assert_eq!(code, Some(0), "stdout: {stdout}; stderr: {stderr}");
    assert_first_request(&server, "GET /mock-bucket", &stderr);
}

/// s3sync, on the source side.
#[test]
fn sync_uses_endpoint_and_path_style_of_the_source_profile() {
    let server = MockS3Server::start(vec![MockResponse::new(200, EMPTY_LIST_XML)]);
    let files = ProfileFiles::new(&[("mock", &server.endpoint_url())]);
    let target_dir = tempfile::tempdir().unwrap();

    let mut cmd = s7cmd_cmd();
    cmd.args(["sync", "--source-profile", "mock"])
        .args(files.args())
        .arg("s3://mock-bucket/")
        .arg(target_dir.path());
    let (code, stdout, stderr) = run(&mut cmd);

    assert_eq!(code, Some(0), "stdout: {stdout}; stderr: {stderr}");
    assert_first_request(&server, "GET /mock-bucket", &stderr);
}

/// An option on the command line wins over the profile.
#[test]
fn endpoint_option_takes_precedence_over_the_profile() {
    let server = MockS3Server::start(vec![MockResponse::new(200, Vec::new())]);
    let files = ProfileFiles::new(&[("mock", "http://127.0.0.1:1")]);

    let mut cmd = s7cmd_cmd();
    cmd.args(["head-bucket", "--target-profile", "mock"])
        .args(["--target-endpoint-url", &server.endpoint_url()])
        .args(files.args())
        .arg("s3://mock-bucket");
    let (code, stdout, stderr) = run(&mut cmd);

    assert_eq!(code, Some(0), "stdout: {stdout}; stderr: {stderr}");
    assert_eq!(server.requests(), ["HEAD /mock-bucket/"]);
}

/// `batch-run` lines get the same treatment as a command line.
#[test]
fn batch_run_line_uses_endpoint_and_path_style_of_the_profile() {
    let server = MockS3Server::start(vec![MockResponse::new(200, Vec::new())]);
    let files = ProfileFiles::new(&[("mock", &server.endpoint_url())]);

    let mut cmd = s7cmd_cmd();
    cmd.args(["batch-run", "-"]).stdin(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    // The file paths contain a space. Nothing is special inside single quotes
    // in the batch-run word splitting of any platform.
    let quoted_args: Vec<String> = files
        .args()
        .iter()
        .map(|arg| {
            assert!(!arg.contains('\''), "cannot be single-quoted: {arg}");
            format!("'{arg}'")
        })
        .collect();
    let line = format!(
        "head-bucket --target-profile mock {} s3://mock-bucket\n",
        quoted_args.join(" ")
    );
    child
        .stdin
        .take()
        .unwrap()
        .write_all(line.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();

    assert_eq!(
        output.status.code(),
        Some(0),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(server.requests(), ["HEAD /mock-bucket/"]);
}

const OBJECT: &str = "s3://b/dir/k.txt";

fn run_mv(
    files: &ProfileFiles,
    source_profile: &str,
    target_profile: &str,
) -> (Option<i32>, String) {
    let mut cmd = s7cmd_cmd();
    cmd.args(["mv", "--source-profile", source_profile])
        .args(["--target-profile", target_profile])
        .args(files.args())
        .args([OBJECT, OBJECT]);
    let (code, _stdout, stderr) = run(&mut cmd);
    (code, stderr)
}

/// Two profiles with different endpoints are two services: equal bucket and
/// key names are not rejected as a self-move from the arguments alone. The
/// objects are compared instead, and the absent target lets the transfer
/// start (and report the missing source).
#[test]
fn mv_between_profiles_with_different_endpoints_is_not_a_self_move() {
    let source_server = MockS3Server::start(vec![MockResponse::new(404, Vec::new())]);
    let target_server = MockS3Server::start(vec![MockResponse::new(404, Vec::new())]);
    let files = ProfileFiles::new(&[
        ("source", &source_server.endpoint_url()),
        ("target", &target_server.endpoint_url()),
    ]);

    let (code, stderr) = run_mv(&files, "source", "target");

    assert_eq!(code, Some(1), "stderr={stderr}");
    assert!(
        !stderr.contains("onto itself") && !stderr.contains("cannot verify"),
        "the guard must not fire for two different services; got: {stderr}"
    );
    assert_eq!(target_server.requests(), ["HEAD /b/dir/k.txt"]);
    let source_requests = source_server.requests();
    assert!(
        !source_requests.is_empty() && source_requests.iter().all(|r| r.starts_with("HEAD ")),
        "the transfer must start and nothing may be deleted: {source_requests:?}"
    );
}

/// One endpoint through two profiles is still the same object: rejected
/// before any request is sent.
#[test]
fn mv_onto_itself_through_two_profiles_with_one_endpoint_is_rejected() {
    let server = MockS3Server::start(vec![MockResponse::new(404, Vec::new())]);
    let files = ProfileFiles::new(&[
        ("source", &server.endpoint_url()),
        ("target", &server.endpoint_url()),
    ]);

    let (code, stderr) = run_mv(&files, "source", "target");

    assert_eq!(code, Some(1), "stderr={stderr}");
    assert!(
        stderr.contains("onto itself"),
        "expected the self-move rejection; got: {stderr}"
    );
    assert!(server.requests().is_empty(), "{:?}", server.requests());
}

/// The custom files are read without a profile option as well (every
/// library), with the profile the AWS SDK uses.
#[test]
fn custom_files_are_used_without_a_profile_option() {
    let target_dir = tempfile::tempdir().unwrap();
    let target_dir = target_dir.path().to_str().unwrap();
    for (args, paths) in [
        (&["head-bucket"][..], &["s3://mock-bucket"][..]),
        (&["ls"], &["s3://mock-bucket/"]),
        (&["clean", "--force"], &["s3://mock-bucket/prefix/"]),
        (&["sync"], &["s3://mock-bucket/", target_dir]),
    ] {
        let server = MockS3Server::start(vec![MockResponse::new(200, EMPTY_LIST_XML)]);
        let files = ProfileFiles::new(&[("mock", &server.endpoint_url())]);

        let mut cmd = s7cmd_cmd();
        cmd.env("AWS_PROFILE", "mock")
            .args(args)
            .args(files.args())
            .args(paths);
        let (code, stdout, stderr) = run(&mut cmd);

        assert_eq!(
            code,
            Some(0),
            "{args:?}: stdout: {stdout}; stderr: {stderr}"
        );
        let method = if args == ["head-bucket"] {
            "HEAD"
        } else {
            "GET"
        };
        assert_first_request(&server, &format!("{method} /mock-bucket"), &stderr);
    }
}
