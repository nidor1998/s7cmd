//! Process-level tests for the second stage of `mv`'s self-move guard.
//!
//! When the argument check cannot prove that source and target are different
//! objects (same bucket and key on two endpoint spellings that may be one
//! server), `mv` compares the two objects before transferring anything.
//! These tests drive that comparison against a loopback mock server reached
//! as `127.0.0.1` on the source side and `localhost` on the target side.
//! No AWS credentials or network access are needed.

mod common;
use common::s7cmd_cmd_clean_env;
use common::{MockResponse, MockS3Server, mock_source_args, mock_target_args, run};

const OBJECT: &str = "s3://b/dir/k.txt";

/// `mv s3://b/dir/k.txt s3://b/dir/k.txt` with the mock reached under two
/// host spellings. Path-style is forced so `localhost` is not turned into a
/// `b.localhost` virtual host.
fn run_aliased_mv(server: &MockS3Server) -> (Option<i32>, String) {
    let source_endpoint = server.endpoint_url();
    let target_endpoint = source_endpoint.replace("127.0.0.1", "localhost");
    assert_ne!(source_endpoint, target_endpoint);

    let mut cmd = s7cmd_cmd_clean_env();
    cmd.arg("mv")
        // `--aws-max-attempts` is shared by both sides: keep the target's.
        .args(
            mock_source_args(&source_endpoint)
                .into_iter()
                .take_while(|arg| arg != "--aws-max-attempts"),
        )
        .args(mock_target_args(&target_endpoint))
        .args(["--source-force-path-style", "--target-force-path-style"])
        .args([OBJECT, OBJECT]);
    let (code, _stdout, stderr) = run(&mut cmd);
    (code, stderr)
}

fn object_head(e_tag: &str) -> MockResponse {
    MockResponse::new(200, Vec::new()).with_headers(&[
        ("ETag", e_tag),
        ("Last-Modified", "Tue, 01 Sep 2026 10:00:00 GMT"),
    ])
}

fn assert_nothing_written_or_deleted(requests: &[String]) {
    assert!(
        requests.iter().all(|r| r.starts_with("HEAD ")),
        "only HEAD requests may be sent; got: {requests:?}"
    );
}

/// The data-loss case: both names lead to one object. The copy must not run
/// and the object must not be deleted.
#[test]
fn mv_onto_same_object_through_two_endpoint_spellings_is_rejected() {
    // Same response for the target HEAD and the source HEAD.
    let server = MockS3Server::start(vec![object_head("\"abc\"")]);

    let (code, stderr) = run_aliased_mv(&server);

    assert_eq!(code, Some(1), "stderr={stderr}");
    assert!(
        stderr.contains("onto itself"),
        "expected the self-move rejection; got: {stderr}"
    );
    let requests = server.requests();
    assert_eq!(requests.len(), 2, "target HEAD + source HEAD: {requests:?}");
    assert_nothing_written_or_deleted(&requests);
}

/// When the target cannot be inspected, the move is refused rather than
/// allowed: an unverified delete is the hazard the guard exists for.
/// A 403 is what write-only target credentials get, for a missing key
/// too, so the refusal says which permissions the check needs.
#[test]
fn mv_is_refused_when_the_target_cannot_be_inspected() {
    let server = MockS3Server::start(vec![MockResponse::new(403, Vec::new())]);

    let (code, stderr) = run_aliased_mv(&server);

    assert_eq!(code, Some(1), "stderr={stderr}");
    assert!(
        stderr.contains("cannot verify"),
        "expected the could-not-verify refusal; got: {stderr}"
    );
    assert!(
        stderr.contains("s3:GetObject") && stderr.contains("s3:ListBucket"),
        "a 403 must name the permissions the check needs; got: {stderr}"
    );
    let requests = server.requests();
    assert_eq!(requests.len(), 1, "only the target HEAD: {requests:?}");
    assert_nothing_written_or_deleted(&requests);
}

/// An absent target proves the names address different objects, so the
/// guard steps aside and the transfer itself runs (and here reports the
/// missing source, since the mock keeps answering 404).
#[test]
fn mv_proceeds_to_the_transfer_when_the_target_is_absent() {
    let server = MockS3Server::start(vec![MockResponse::new(404, Vec::new())]);

    let (code, stderr) = run_aliased_mv(&server);

    assert_eq!(code, Some(1), "stderr={stderr}");
    assert!(
        !stderr.contains("onto itself") && !stderr.contains("cannot verify"),
        "the guard must not fire for an absent target; got: {stderr}"
    );
    assert!(
        stderr.contains("object not found"),
        "the transfer should report the missing source; got: {stderr}"
    );
    assert_nothing_written_or_deleted(&server.requests());
}

/// A target that differs from the source is a different object (the
/// two-servers-sharing-a-bucket-name migration), so the transfer starts.
#[test]
fn mv_proceeds_to_the_transfer_when_the_objects_differ() {
    let server = MockS3Server::start(vec![object_head("\"target\""), object_head("\"source\"")]);

    let (_code, stderr) = run_aliased_mv(&server);

    assert!(
        !stderr.contains("onto itself") && !stderr.contains("cannot verify"),
        "the guard must not fire for two different objects; got: {stderr}"
    );
    let requests = server.requests();
    assert!(
        requests.len() > 2,
        "the transfer must start after the two guard HEADs: {requests:?}"
    );
}
