//! Redact secret argument values from a batch-run line before it is echoed
//! into logs.
//!
//! `batch-run` logs each line's raw text as the `raw` structured field on
//! per-line events (`start` / `success` / `warning` / `skipped` / `failure`
//! / `invalid` / `panicked`) so the user can tell which subcommand each
//! event belongs to. `log_end`'s failure/warning arms and every `invalid`
//! entry emit at `warn`/`error` level — visible at the default verbosity
//! with no `-v` — and `--json-tracing` writes `raw` into machine-readable
//! JSON. A line may legally carry a credential inline (e.g.
//! `cp /f s3://b/k --target-secret-access-key wJalr...` or
//! `--source-sse-c-key <base64-key>`), so without masking the secret would
//! be copied verbatim to stderr / JSON on any non-success outcome.
//!
//! [`redact_secrets`] masks the value of every known secret flag — the same
//! set `hide_credential_env_values` (cli.rs) hides from `--help`: access
//! keys, secret access keys, session tokens, and SSE-C key material.

use std::borrow::Cow;

/// Placeholder written in place of a redacted secret value.
const REDACTED: &str = "****";

/// Flag-name substrings that mark a `--flag` whose value is a credential /
/// secret. Mirrors the id predicate in `hide_credential_env_values`
/// (cli.rs): `access-key` covers `--*-access-key` and
/// `--*-secret-access-key`; `session-token` covers `--*-session-token`;
/// `sse-c-key` covers `--*-sse-c-key` and the `--*-sse-c-key-md5` digests.
const SECRET_FLAG_SUBSTRINGS: [&str; 3] = ["access-key", "session-token", "sse-c-key"];

/// True when `flag` (a token beginning with `-`, minus any trailing
/// `=value`) names a credential/secret argument whose value must not be
/// logged.
///
/// Quoting characters in `flag` are ignored. A token can keep one — on
/// Windows a backslash is an ordinary character, so
/// `--target-secret-access\-key` stays as written — and such a token is not
/// a flag clap accepts, so the line is logged as invalid. The value after it
/// is still a credential and is masked like any other.
fn is_secret_flag(flag: &str) -> bool {
    let has_substring = |name: &str| SECRET_FLAG_SUBSTRINGS.iter().any(|s| name.contains(s));
    if !flag.contains(is_quoting_char) {
        return has_substring(flag);
    }
    let bare: String = flag.chars().filter(|c| !is_quoting_char(*c)).collect();
    has_substring(&bare)
}

/// Characters that can be written inside a flag name without becoming part
/// of it: `--target-secret-access-'key'` and, under POSIX rules,
/// `--target-secret-access\-key` both tokenize to
/// `--target-secret-access-key`.
fn is_quoting_char(c: char) -> bool {
    matches!(c, '\'' | '"' | '\\')
}

/// Fast-path test for [`redact_secrets`]: false only when no word of `raw`
/// can tokenize to a secret flag.
///
/// A secret-flag substring is looked for in the line as written and, when
/// the line has any quoting character, in the line with those characters
/// removed. A flag name contains none of them, so removing them from a word
/// that tokenizes to a secret flag always leaves the flag name.
fn may_contain_secret_flag(raw: &str) -> bool {
    let has_substring = |s: &str| SECRET_FLAG_SUBSTRINGS.iter().any(|f| s.contains(f));
    if has_substring(raw) {
        return true;
    }
    if !raw.contains(is_quoting_char) {
        return false;
    }
    let bare: String = raw.chars().filter(|c| !is_quoting_char(*c)).collect();
    has_substring(&bare)
}

/// Redact secret values from a raw batch-run line before logging.
///
/// Returns [`Cow::Borrowed`] unchanged when the line carries no secret flag
/// (the overwhelmingly common case — a cheap substring scan, see
/// [`may_contain_secret_flag`], and no tokenization). When a secret *is* present the line is
/// tokenized and every secret flag's value is replaced with `****`, then
/// space-joined; exact original spacing/quoting is not preserved for those
/// lines, but the command stays identifiable and no secret survives. A line
/// that cannot be tokenized (unbalanced quotes) but still contains a secret
/// flag is cut at the first secret flag's value (see [`redact_whitespace`]),
/// so the secret is masked even on a malformed line.
pub(crate) fn redact_secrets(raw: &str) -> Cow<'_, str> {
    // Fast path: no secret-flag substring anywhere → nothing to redact.
    // Skips tokenization for the ~all lines that carry no credential.
    if !may_contain_secret_flag(raw) {
        return Cow::Borrowed(raw);
    }
    // Same word splitting as the parser, so the flag/value pairing matches
    // what the line would actually run with.
    match super::parser::split_words(raw) {
        // Substring matched but no token was actually a secret *flag* value
        // (e.g. a key literally named `access-key.txt`): nothing masked, so
        // return the original line untouched.
        Some(tokens) => match redact_tokens(&tokens) {
            Some(redacted) => Cow::Owned(redacted),
            None => Cow::Borrowed(raw),
        },
        // Unbalanced quoting: shlex can't tokenize. Best-effort scrub so a
        // secret on an otherwise-malformed line still does not leak.
        None => match redact_whitespace(raw) {
            Some(redacted) => Cow::Owned(redacted),
            None => Cow::Borrowed(raw),
        },
    }
}

/// Mask in `reason` every value that [`redact_secrets`] masks in `raw`.
///
/// `reason` is the error text logged next to `raw` on an `invalid` entry,
/// and it can quote the line: clap names the argument it rejects
/// (`unexpected argument '<token>' found`, `invalid value '<value>' for
/// ...`). A token that is masked in `raw` must not be readable there.
/// Returns [`Cow::Borrowed`] when the line has nothing to mask or `reason`
/// quotes none of it. A line that cannot be tokenized is left alone: its
/// reason is the tokenizer's own message, which quotes nothing.
pub(crate) fn redact_reason<'a>(reason: &'a str, raw: &str) -> Cow<'a, str> {
    if !may_contain_secret_flag(raw) {
        return Cow::Borrowed(reason);
    }
    let Some(tokens) = super::parser::split_words(raw) else {
        return Cow::Borrowed(reason);
    };
    let mut values = Vec::new();
    redact_tokens_collecting(&tokens, &mut values);
    let mut out = Cow::Borrowed(reason);
    for value in values {
        if !value.is_empty() && out.contains(value) {
            out = Cow::Owned(out.replace(value, REDACTED));
        }
    }
    out
}

/// True when `tok` reads as a secret flag written without `=value`.
fn is_space_form_secret_flag(tok: &str) -> bool {
    tok.starts_with('-') && !tok.contains('=') && is_secret_flag(tok)
}

/// Mask secret-flag values in a shlex token vector. Returns `Some(rejoined)`
/// when at least one value was masked, `None` when no token was a secret
/// flag (so the caller can keep the original line verbatim).
fn redact_tokens(tokens: &[String]) -> Option<String> {
    redact_tokens_collecting(tokens, &mut Vec::new())
}

/// [`redact_tokens`], also appending every value it masks to `values`.
fn redact_tokens_collecting<'a>(tokens: &'a [String], values: &mut Vec<&'a str>) -> Option<String> {
    let mut out: Vec<Cow<str>> = Vec::with_capacity(tokens.len());
    let mut masked = false;
    let mut i = 0;
    while i < tokens.len() {
        let tok = tokens[i].as_str();
        // `--flag=value` form: mask everything after the first `=`.
        if tok.starts_with('-')
            && let Some(eq) = tok.find('=')
            && is_secret_flag(&tok[..eq])
        {
            out.push(Cow::Owned(format!("{}={REDACTED}", &tok[..eq])));
            values.push(&tok[eq + 1..]);
            masked = true;
            i += 1;
            continue;
        }
        // `--flag value` form: keep the flag, mask the following token.
        if tok.starts_with('-') && is_secret_flag(tok) {
            out.push(Cow::Borrowed(tok));
            // Mask the token after the flag as its value. If that token
            // itself reads as a secret flag in the `--flag value` form, it
            // is ambiguous: it may be this flag's value
            // (`"--target-session-token-VALUE"`, quotes gone after
            // tokenization) or a second flag whose own value follows
            // (`--target-secret-access-key --target-session-token VALUE`).
            // Both readings are covered by masking it and the token after
            // it as well, and so on for a longer run.
            let mut next = i + 1;
            while let Some(value) = tokens.get(next) {
                out.push(Cow::Borrowed(REDACTED));
                values.push(value);
                masked = true;
                next += 1;
                if !is_space_form_secret_flag(value) {
                    break;
                }
            }
            // A secret flag that ends the line has no value: nothing was
            // masked for it and `next` is just past the flag.
            i = next;
            continue;
        }
        out.push(Cow::Borrowed(tok));
        i += 1;
    }
    masked.then(|| join_tokens(&out))
}

/// Fallback used when a line cannot be tokenized (unbalanced quotes) but
/// still contains a secret-flag substring. Finds the first
/// whitespace-separated word that is a secret flag, in the `--flag value` or
/// the `--flag=value` form, and replaces everything from its value to the
/// end of the line with `****`. Returns `Some` only when a value was masked.
///
/// - Quote characters and backslashes are ignored when matching the flag,
///   so `"--target-secret-access-key" SECRET` and
///   `--target-secret-access-'key' SECRET` are recognised.
/// - The rest of the line is dropped, not only the next word: with an
///   unclosed quote the end of the value is unknown
///   (`--target-secret-access-key "first SECRET`).
/// - The text before the flag is kept as written, so the log entry still
///   shows which subcommand the line was.
fn redact_whitespace(raw: &str) -> Option<String> {
    let mut offset = 0;
    loop {
        let rest = &raw[offset..];
        let word_start = offset + (rest.len() - rest.trim_start().len());
        let word_text = &raw[word_start..];
        if word_text.is_empty() {
            return None;
        }
        let word_len = word_text
            .find(char::is_whitespace)
            .unwrap_or(word_text.len());
        let bare: String = word_text[..word_len]
            .chars()
            .filter(|c| !is_quoting_char(*c))
            .collect();
        if bare.starts_with('-') {
            let before = &raw[..word_start];
            match bare.split_once('=') {
                Some((flag, _)) if is_secret_flag(flag) => {
                    return Some(format!("{before}{flag}={REDACTED}"));
                }
                Some(_) => {}
                None if is_secret_flag(&bare) => {
                    // A secret flag with nothing after it has no value to
                    // mask.
                    let has_value = !word_text[word_len..].trim().is_empty();
                    return has_value.then(|| format!("{before}{bare} {REDACTED}"));
                }
                None => {}
            }
        }
        offset = word_start + word_len;
    }
}

/// Re-join redacted tokens into a single space-separated line. The result is
/// used only as the human-readable `raw` field on a log event — it is never
/// re-parsed or executed — so exact shell quoting is unnecessary (and shell
/// quoting would wrap the `****` placeholder in quotes). A value that
/// originally contained spaces simply appears as separate words; per the
/// [`redact_secrets`] contract, exact spacing/quoting is not preserved for a
/// redacted line.
fn join_tokens(tokens: &[Cow<str>]) -> String {
    tokens
        .iter()
        .map(|c| c.as_ref())
        .collect::<Vec<&str>>()
        .join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- is_secret_flag ----

    #[test]
    fn is_secret_flag_matches_every_credential_variant() {
        for flag in [
            "--target-access-key",
            "--source-access-key",
            "--target-secret-access-key",
            "--source-secret-access-key",
            "--target-session-token",
            "--source-session-token",
            "--source-sse-c-key",
            "--target-sse-c-key",
            "--source-sse-c-key-md5",
            "--target-sse-c-key-md5",
        ] {
            assert!(is_secret_flag(flag), "{flag} should be treated as secret");
        }
    }

    #[test]
    fn is_secret_flag_rejects_non_credential_flags() {
        for flag in [
            "--target-region",
            "--target-endpoint-url",
            "--dry-run",
            "--tagging",
            "--target-profile",
            "--json-tracing",
            "--",
            "-v",
        ] {
            assert!(!is_secret_flag(flag), "{flag} must not be masked");
        }
    }

    // ---- redact_secrets: nothing to redact ----

    #[test]
    fn no_secret_flag_returns_borrowed_unchanged() {
        let raw = "cp s3://b/key /tmp/dst --target-region us-east-1";
        let out = redact_secrets(raw);
        assert!(
            matches!(out, Cow::Borrowed(_)),
            "expected zero-alloc borrow"
        );
        assert_eq!(out, raw);
    }

    #[test]
    fn empty_line_is_borrowed_unchanged() {
        let out = redact_secrets("");
        assert!(matches!(out, Cow::Borrowed(_)));
        assert_eq!(out, "");
    }

    #[test]
    fn substring_in_non_flag_token_is_not_masked() {
        // A positional key that merely contains "access-key" must survive:
        // it is not a `--flag`, so nothing is redacted and the original line
        // is returned untouched.
        let raw = "cp s3://b/my-access-key-notes.txt /tmp/out";
        let out = redact_secrets(raw);
        assert_eq!(out, raw);
    }

    // ---- redact_secrets: `--flag value` form ----

    #[test]
    fn masks_secret_access_key_space_form() {
        let out = redact_secrets(
            "head-bucket s3://b --target-secret-access-key wJalrXUtnFEMISECRET --target-region us-east-1",
        );
        assert!(!out.contains("wJalrXUtnFEMISECRET"), "secret leaked: {out}");
        assert!(
            out.contains("--target-secret-access-key ****"),
            "got: {out}"
        );
        // Non-secret parts survive.
        assert!(out.contains("head-bucket"));
        assert!(out.contains("s3://b"));
        assert!(out.contains("--target-region us-east-1"));
    }

    #[test]
    fn masks_access_key_id_session_token_and_sse_c_key() {
        for (flag, value) in [
            ("--target-access-key", "AKIAIOSFODNN7EXAMPLE"),
            ("--source-session-token", "FQoGZXIvYXdzSESSIONTOKEN"),
            ("--source-sse-c-key", "MDEyMzQ1Njc4OTAxMjM0NTY3ODkwMTI="),
            ("--target-sse-c-key-md5", "abcdEXAMPLEmd5=="),
        ] {
            let raw = format!("cp s3://b/k /tmp/o {flag} {value}");
            let out = redact_secrets(&raw);
            assert!(!out.contains(value), "{flag}: secret leaked: {out}");
            assert!(out.contains(&format!("{flag} ****")), "{flag}: got: {out}");
        }
    }

    #[test]
    fn masks_multiple_secrets_in_one_line() {
        let out = redact_secrets(
            "cp /f s3://b/k --target-access-key AKIAEXAMPLEID --target-secret-access-key SECRETVAL --target-session-token TOKVAL",
        );
        assert!(!out.contains("AKIAEXAMPLEID"), "got: {out}");
        assert!(!out.contains("SECRETVAL"), "got: {out}");
        assert!(!out.contains("TOKVAL"), "got: {out}");
        assert_eq!(out.matches("****").count(), 3, "all three masked: {out}");
    }

    #[test]
    fn secret_flag_as_last_token_without_value_does_not_panic_or_change() {
        // Missing value (malformed line): there is no secret to mask, so the
        // line is returned unchanged rather than reconstructed.
        let raw = "create-bucket s3://b --target-secret-access-key";
        let out = redact_secrets(raw);
        assert_eq!(out, raw);
    }

    // ---- redact_secrets: `--flag=value` form ----

    #[test]
    fn masks_secret_equals_form() {
        let out = redact_secrets("head-bucket s3://b --target-secret-access-key=wJalrSECRETeq");
        assert!(!out.contains("wJalrSECRETeq"), "got: {out}");
        assert!(
            out.contains("--target-secret-access-key=****"),
            "got: {out}"
        );
    }

    #[test]
    fn masks_empty_equals_value() {
        // `--flag=` with an empty value still gets the placeholder; harmless
        // (no secret was present) and keeps the branch uniform.
        let out = redact_secrets("head-bucket s3://b --target-secret-access-key=");
        assert!(
            out.contains("--target-secret-access-key=****"),
            "got: {out}"
        );
    }

    // ---- redact_secrets: quoted values with spaces ----

    #[test]
    fn masks_quoted_value_with_spaces() {
        // Real AWS secrets never contain spaces, but a quoted value must not
        // slip through the token boundary: the whole quoted token is masked.
        let out = redact_secrets(r#"head-bucket s3://b --source-sse-c-key "a b c secret""#);
        assert!(!out.contains("a b c secret"), "got: {out}");
        assert!(out.contains("****"), "got: {out}");
    }

    // ---- redact_secrets: malformed (unbalanced quote) fallback ----

    #[test]
    fn masks_secret_even_when_line_cannot_be_tokenized() {
        // Unbalanced quote → shlex::split returns None → whitespace fallback.
        let out = redact_secrets(r#"cp --target-secret-access-key SECRETUNBALANCED "unterminated"#);
        assert!(!out.contains("SECRETUNBALANCED"), "secret leaked: {out}");
        assert!(out.contains("****"), "got: {out}");
    }

    #[test]
    fn malformed_line_without_secret_flag_is_unchanged() {
        // Substring present (in a non-flag token) AND unbalanced quotes: the
        // fallback finds no secret flag, so the line is returned as-is.
        let raw = r#"cp "unterminated s3://b/access-key-thing"#;
        let out = redact_secrets(raw);
        assert_eq!(out, raw);
    }

    // ---- identifiability: the subcommand token survives redaction ----

    #[test]
    fn redacted_line_keeps_leading_subcommand_token() {
        let out = redact_secrets("cp s3://b/k /tmp/o --target-secret-access-key SECRET");
        assert!(
            out.starts_with("cp "),
            "command must stay identifiable: {out}"
        );
    }

    #[test]
    fn non_secret_equals_flag_passes_through_while_secret_is_masked() {
        // A non-secret `--flag=value` (has `=` but is not a credential) must
        // survive untouched on a line that also carries a masked secret —
        // covers the `is_secret_flag(&tok[..eq]) == false` fall-through in the
        // `--flag=value` branch.
        let out = redact_secrets(
            "cp s3://b/k --target-region=us-east-1 --target-secret-access-key SECRETXYZ",
        );
        assert!(out.contains("--target-region=us-east-1"), "got: {out}");
        assert!(!out.contains("SECRETXYZ"), "secret leaked: {out}");
        assert!(
            out.contains("--target-secret-access-key ****"),
            "got: {out}"
        );
    }

    #[test]
    fn masks_equals_form_secret_when_line_cannot_be_tokenized() {
        // Malformed (unbalanced quote) line carrying the `--flag=value` secret
        // form: the whitespace fallback must still mask it (covers the
        // equals-form branch of `redact_whitespace`).
        let out = redact_secrets(r#"cp --target-secret-access-key=SECRETEQMALF "unterminated"#);
        assert!(!out.contains("SECRETEQMALF"), "secret leaked: {out}");
        assert!(
            out.contains("--target-secret-access-key=****"),
            "got: {out}"
        );
    }

    // ---- malformed-line fallback: quoted flags and values with spaces ----

    #[test]
    fn masks_secret_after_quoted_flag_when_line_cannot_be_tokenized() {
        let out = redact_secrets(r#"cp "--target-secret-access-key" SECRETQF "unterminated"#);
        assert!(!out.contains("SECRETQF"), "secret leaked: {out}");
        assert!(out.contains("****"), "got: {out}");
    }

    #[test]
    fn masks_quoted_equals_form_when_line_cannot_be_tokenized() {
        let out = redact_secrets(r#"cp "--target-secret-access-key=SECRETQE" "unterminated"#);
        assert!(!out.contains("SECRETQE"), "secret leaked: {out}");
        assert!(out.contains("****"), "got: {out}");
    }

    #[test]
    fn masks_whole_value_with_spaces_in_unclosed_quote() {
        // The value's quote never closes, so where the value ends is
        // unknown: every word after the flag has to go.
        let out = redact_secrets(r#"cp --target-secret-access-key "first SECRETSP"#);
        assert!(!out.contains("first"), "secret leaked: {out}");
        assert!(!out.contains("SECRETSP"), "secret leaked: {out}");
    }

    #[test]
    fn malformed_line_keeps_text_before_flag_and_drops_the_rest() {
        let out = redact_secrets(
            r#"cp s3://b/k /tmp/o --source-sse-c-key "a b" --target-session-token TOK "x"#,
        );
        assert_eq!(out, "cp s3://b/k /tmp/o --source-sse-c-key ****");
    }

    #[test]
    fn malformed_line_with_secret_flag_but_no_value_is_unchanged() {
        let raw = r#"cp "unterminated --target-secret-access-key"#;
        assert_eq!(redact_secrets(raw), raw);
    }

    // ---- flag names written with quotes or escapes inside them ----

    #[test]
    fn masks_secret_when_flag_name_contains_quoted_fragment() {
        // `access-'key'` is `access-key` once tokenized, but the raw line
        // has no contiguous `access-key` for the fast path to find.
        let out = redact_secrets("cp /f s3://b/k --target-secret-access-'key' SECRETQFRAG");
        assert!(!out.contains("SECRETQFRAG"), "secret leaked: {out}");
        assert!(
            out.contains("--target-secret-access-key ****"),
            "got: {out}"
        );
    }

    #[test]
    fn masks_secret_when_flag_name_contains_quoted_fragment_on_malformed_line() {
        let out = redact_secrets(r#"cp --target-secret-access-'key' SECRETQFRAGM "unterminated"#);
        assert!(!out.contains("SECRETQFRAGM"), "secret leaked: {out}");
        assert!(out.contains("****"), "got: {out}");
    }

    /// POSIX rules only: `\-` is an escaped `-`. On Windows the backslash
    /// stays in the word, which is then not a flag clap knows.
    #[cfg(not(windows))]
    #[test]
    fn masks_secret_when_flag_name_contains_escape() {
        let out = redact_secrets(r"cp /f s3://b/k --target-secret-access\-key SECRETESC");
        assert!(!out.contains("SECRETESC"), "secret leaked: {out}");
        assert!(
            out.contains("--target-secret-access-key ****"),
            "got: {out}"
        );
    }

    #[test]
    fn masks_secret_when_flag_name_contains_escape_on_malformed_line() {
        let out = redact_secrets(r#"cp --target-secret-access\-key SECRETESCM "unterminated"#);
        assert!(!out.contains("SECRETESCM"), "secret leaked: {out}");
        assert!(out.contains("****"), "got: {out}");
    }

    #[test]
    fn quoted_line_without_secret_flag_is_borrowed_unchanged() {
        let raw = r#"cp "my file.txt" 's3://b/my key'"#;
        let out = redact_secrets(raw);
        assert!(matches!(out, Cow::Borrowed(_)));
        assert_eq!(out, raw);
    }

    // ---- a secret flag directly after a secret flag that has no value ----

    #[test]
    fn masks_value_of_secret_flag_that_follows_a_valueless_secret_flag() {
        // clap rejects this line (the first flag has no value), so it is
        // logged as invalid: the second flag's value must not be in it.
        let out = redact_secrets(
            "cp --target-secret-access-key --target-session-token SESSIONSECRET /f s3://b/k",
        );
        assert!(!out.contains("SESSIONSECRET"), "secret leaked: {out}");
        // The second flag is masked too: it may be the first flag's value.
        assert_eq!(out, "cp --target-secret-access-key **** **** /f s3://b/k");
    }

    #[test]
    fn masks_value_that_looks_like_a_secret_flag() {
        // The token after the flag is its value, whatever it looks like.
        // Tokenization has removed the quotes, so it cannot be told apart
        // from a second secret flag.
        let out = redact_secrets(
            r#"head-bucket --target-secret-access-key "--target-session-token-PRIVATEVALUE" --bogus-unknown-flag s3://b"#,
        );
        assert!(!out.contains("PRIVATEVALUE"), "secret leaked: {out}");
        assert!(out.starts_with("head-bucket --target-secret-access-key ****"));
        assert!(out.ends_with("s3://b"), "got: {out}");
    }

    #[test]
    fn masks_value_after_a_run_of_four_valueless_secret_flags() {
        let out = redact_secrets(
            "cp --target-access-key --target-secret-access-key --target-session-token --source-sse-c-key KEYRUN /f",
        );
        assert!(!out.contains("KEYRUN"), "secret leaked: {out}");
        assert_eq!(out, "cp --target-access-key **** **** **** **** /f");
    }

    #[test]
    fn masks_last_value_in_a_run_of_valueless_secret_flags() {
        let out = redact_secrets(
            "cp --target-access-key --target-secret-access-key --target-session-token TOKRUN",
        );
        assert!(!out.contains("TOKRUN"), "secret leaked: {out}");
    }

    // ---- a quoting character left inside a tokenized flag name ----

    /// On Windows a backslash is an ordinary character, so this is how
    /// `--target-secret-access\-key SECRET` tokenizes there. clap rejects
    /// the flag and the line is logged as invalid: the value after it must
    /// still be masked.
    #[test]
    fn masks_value_after_flag_token_that_kept_a_backslash() {
        let tokens: Vec<String> = [
            "cp",
            "/f",
            "s3://b/k",
            r"--target-secret-access\-key",
            "SECRETTOK",
        ]
        .map(String::from)
        .to_vec();
        let out = redact_tokens(&tokens).expect("a value must be masked");
        assert!(!out.contains("SECRETTOK"), "secret leaked: {out}");
        assert_eq!(out, r"cp /f s3://b/k --target-secret-access\-key ****");
    }

    #[test]
    fn masks_equals_value_after_flag_token_that_kept_a_backslash() {
        let tokens: Vec<String> = ["cp", r"--target-secret-access\-key=SECRETTOKEQ"]
            .map(String::from)
            .to_vec();
        let out = redact_tokens(&tokens).expect("a value must be masked");
        assert!(!out.contains("SECRETTOKEQ"), "secret leaked: {out}");
    }

    /// The same through `redact_secrets`, under each platform's own
    /// tokenization.
    #[test]
    fn escaped_flag_name_never_leaks_its_value_on_any_platform() {
        let out = redact_secrets(r"cp /f s3://b/k --target-secret-access\-key SECRETANY");
        assert!(!out.contains("SECRETANY"), "secret leaked: {out}");
        assert!(out.contains("****"), "got: {out}");
    }

    // ---- redact_reason ----

    #[test]
    fn reason_masks_a_token_that_raw_masks() {
        // clap names the token it rejects; when that token is masked in
        // `raw` it must not be readable in `reason` either.
        let raw = r#"head-bucket --target-secret-access-key "--target-session-token-PRIVATEVALUE" s3://b"#;
        let reason = "unexpected argument '--target-session-token-PRIVATEVALUE' found";
        let out = redact_reason(reason, raw);
        assert!(!out.contains("PRIVATEVALUE"), "secret leaked: {out}");
        assert_eq!(out, "unexpected argument '****' found");
    }

    #[test]
    fn reason_masks_an_equals_form_value() {
        let raw = "cp /f s3://b/k --source-sse-c-key=BADKEYVALUE";
        let out = redact_reason("invalid value 'BADKEYVALUE' for '--source-sse-c-key'", raw);
        assert_eq!(out, "invalid value '****' for '--source-sse-c-key'");
    }

    #[test]
    fn reason_is_borrowed_unchanged_when_nothing_is_masked() {
        for raw in [
            "cp /f s3://b/k --bogus",
            "cp /f s3://b/k --target-secret-access-key SECRET --bogus",
        ] {
            let reason = "unexpected argument '--bogus' found";
            let out = redact_reason(reason, raw);
            assert!(matches!(out, Cow::Borrowed(_)), "raw: {raw}");
            assert_eq!(out, reason);
        }
    }
}
