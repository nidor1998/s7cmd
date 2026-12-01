//! Tokenize lines from stdin into argv-style command vectors,
//! ready to feed into `Cli::try_parse_from`.

use anyhow::{Result, anyhow};
use std::io::{self, BufRead};

/// Maximum length of a single batch-run input line, in bytes (16 KiB).
/// The cap is enforced incrementally during read so a pathological
/// multi-GB single line cannot exhaust memory before tokenization.
pub(crate) const MAX_LINE_LEN: usize = 16 * 1024;

/// One parsed line: line number (1-based), the original raw text, and
/// either the tokenized argv (with `"s7cmd"` as argv[0]) or a
/// pre-formatted single-line tokenization error message. Per-line
/// tokenization errors are surfaced as `TokenizeError` rather than
/// bailing the whole `read_all` pass so they can be counted toward
/// `--max-errors` / `--continue-on-error` like any other failed line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedLine {
    pub line_no: usize,
    pub raw: String,
    pub kind: ParsedLineKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedLineKind {
    /// Successful tokenization. The vector starts with `"s7cmd"`.
    Ok(Vec<String>),
    /// Tokenization failed (unbalanced quotes, etc.). The string carries
    /// only the underlying error text — no `"line N:"` prefix and no raw
    /// line tail. Both are attached at log time as structured fields.
    TokenizeError(String),
}

/// Split a script line into words under the platform's quoting rules.
/// `None` means the quoting is malformed (an unclosed quote, or on
/// non-Windows a trailing backslash).
///
/// - Everywhere but Windows: POSIX shell rules (`shlex`), where a backslash
///   escapes the next character.
/// - Windows: [`split_words_literal_backslash`]. Under POSIX rules the
///   native path in `cp C:\data\report.csv s3://b/k` lost its backslashes
///   and became `C:datareport.csv` — a different, drive-relative path, with
///   no error. `sync C:\data\ s3://b/ --delete` would then have synced (and
///   deleted against) the wrong directory.
pub(crate) fn split_words(line: &str) -> Option<Vec<String>> {
    if cfg!(windows) {
        split_words_literal_backslash(line)
    } else {
        shlex::split(line)
    }
}

/// Word splitting for Windows scripts: the same as the POSIX rules except
/// that a backslash is always an ordinary character.
///
/// - Words are separated by spaces and tabs. A carriage return is an
///   ordinary character, as it is for `shlex`.
/// - `'...'` and `"..."` group text, including spaces, into the current
///   word. Nothing is special inside either kind of quote, so a word that
///   must contain one kind of quote is written inside the other kind.
/// - `#` at the start of a word starts a comment that runs to the end of
///   the line.
///
/// Returns `None` for an unclosed quote.
pub(crate) fn split_words_literal_backslash(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    // Distinguishes "no word started" from an empty word (`""`).
    let mut in_word = false;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' | '"' => {
                in_word = true;
                loop {
                    match chars.next()? {
                        closing if closing == c => break,
                        quoted => word.push(quoted),
                    }
                }
            }
            ' ' | '\t' | '\n' => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            '#' if !in_word => break,
            other => {
                in_word = true;
                word.push(other);
            }
        }
    }
    if in_word {
        words.push(word);
    }
    Some(words)
}

/// Tokenize a single line. Returns:
///   - `Ok(Some(argv))` if the line is a real command (with `"s7cmd"` prepended)
///   - `Ok(None)` if the line is blank or a comment
///   - `Err` if the quoting is malformed (unbalanced quotes, etc.)
pub fn tokenize_line(line: &str) -> Result<Option<Vec<String>>> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return Ok(None);
    }
    let tokens = split_words(trimmed).ok_or_else(|| anyhow!("malformed quoting"))?;
    if tokens.is_empty() {
        return Ok(None);
    }
    let mut argv = Vec::with_capacity(tokens.len() + 1);
    argv.push("s7cmd".to_string());
    argv.extend(tokens);
    Ok(Some(argv))
}

/// Read the whole reader, returning a Vec of ParsedLine. Read I/O
/// errors (including lines longer than `MAX_LINE_LEN` and non-UTF-8
/// content) still bail out with the line number in the message —
/// recovering past those is not safe. Per-line tokenize errors are
/// surfaced as `ParsedLineKind::TokenizeError` so the executor can
/// count them like any other per-line failure.
pub fn read_all<R: BufRead>(mut reader: R) -> Result<Vec<ParsedLine>> {
    let mut out = Vec::new();
    let mut line_no: usize = 0;
    loop {
        line_no += 1;
        let read = if line_no == 1 {
            read_first_line(&mut reader)
        } else {
            read_line_capped(&mut reader)
        };
        let line = match read {
            Ok(Some(s)) => s,
            Ok(None) => break,
            Err(e) => return Err(anyhow!("read error at line {line_no}: {e}")),
        };
        match tokenize_line(&line) {
            Ok(Some(argv)) => out.push(ParsedLine {
                line_no,
                raw: line,
                kind: ParsedLineKind::Ok(argv),
            }),
            Ok(None) => continue,
            Err(e) => {
                // Reason is the underlying error only; line_no and raw are
                // attached at log time as structured fields.
                out.push(ParsedLine {
                    line_no,
                    raw: line,
                    kind: ParsedLineKind::TokenizeError(e.to_string()),
                });
            }
        }
    }
    Ok(out)
}

/// Strip a leading UTF-8 byte order mark (U+FEFF). Editors such as
/// Windows Notepad prepend one to UTF-8 files; left in place it glues
/// onto the first token (`\u{FEFF}ls` is not a subcommand) and defeats
/// the `#` comment check, because `str::trim` does not treat U+FEFF as
/// whitespace. Call this on the first line of a script only.
pub(crate) fn strip_bom(line: String) -> String {
    match line.strip_prefix('\u{FEFF}') {
        Some(rest) => rest.to_string(),
        None => line,
    }
}

/// UTF-8 encoding of U+FEFF.
const BOM_LEN: usize = '\u{FEFF}'.len_utf8();

/// Read the first line of a script: like [`read_line_capped`], with any
/// leading BOM stripped. The BOM is an encoding marker, not part of the
/// line, so it does not count toward `MAX_LINE_LEN`: the read allows
/// `BOM_LEN` extra bytes and the cap is applied to the stripped line.
pub(crate) fn read_first_line<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    finish_first_line(read_line_capped_to(reader, FIRST_LINE_READ_CAP)?)
}

/// Shared tail of the sync and async first-line readers: strip the BOM
/// from a line read with the `BOM_LEN` allowance, then apply the real cap.
pub(crate) fn finish_first_line(line: Option<String>) -> io::Result<Option<String>> {
    match line.map(strip_bom) {
        Some(l) if l.len() > MAX_LINE_LEN => Err(too_long_err()),
        other => Ok(other),
    }
}

/// Byte cap for reading the first line before its BOM is stripped.
pub(crate) const FIRST_LINE_READ_CAP: usize = MAX_LINE_LEN + BOM_LEN;

/// Read one line from `reader`, capped at `MAX_LINE_LEN` bytes (excluding
/// the terminating `\n`). Returns:
///   - `Ok(Some(line))` for a successfully read line (newline stripped)
///   - `Ok(None)` at EOF before any byte was read
///   - `Err(InvalidData)` if the line exceeds the cap or contains
///     non-UTF-8 bytes
///
/// The cap is enforced incrementally via `BufRead::fill_buf` /
/// `consume`, so a single multi-GB line is rejected after roughly one
/// buffer's worth of memory rather than after fully buffering the line.
pub(crate) fn read_line_capped<R: BufRead>(reader: &mut R) -> io::Result<Option<String>> {
    read_line_capped_to(reader, MAX_LINE_LEN)
}

/// [`read_line_capped`] with an explicit byte cap.
fn read_line_capped_to<R: BufRead>(reader: &mut R, cap: usize) -> io::Result<Option<String>> {
    let mut buf: Vec<u8> = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return if buf.is_empty() {
                Ok(None)
            } else {
                String::from_utf8(buf)
                    .map(Some)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
            };
        }
        match available.iter().position(|&b| b == b'\n') {
            Some(idx) => {
                buf.extend_from_slice(&available[..idx]);
                reader.consume(idx + 1);
                if buf.len() > cap {
                    return Err(too_long_err());
                }
                return String::from_utf8(buf)
                    .map(Some)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e));
            }
            None => {
                buf.extend_from_slice(available);
                let n = available.len();
                reader.consume(n);
                if buf.len() > cap {
                    return Err(too_long_err());
                }
            }
        }
    }
}

pub(crate) fn too_long_err() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("line exceeds {}-byte limit (16 KiB)", MAX_LINE_LEN),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    // ---- Windows word splitting ----

    fn words(line: &str) -> Vec<String> {
        split_words_literal_backslash(line).expect("well-formed line")
    }

    /// The defect: native Windows paths must survive tokenization intact.
    #[test]
    fn literal_backslash_keeps_windows_paths() {
        assert_eq!(
            words(r"cp C:\data\report.csv s3://bucket/report.csv"),
            ["cp", r"C:\data\report.csv", "s3://bucket/report.csv"]
        );
        assert_eq!(
            words(r"sync C:\data\ s3://b/ --delete"),
            ["sync", r"C:\data\", "s3://b/", "--delete"]
        );
        // UNC paths and doubled separators are passed through untouched.
        assert_eq!(
            words(r"cp \\server\share\f.txt s3://b/f.txt"),
            ["cp", r"\\server\share\f.txt", "s3://b/f.txt"]
        );
        assert_eq!(words(r"cp C:\\a\\b s3://b/k")[1], r"C:\\a\\b");
    }

    #[test]
    fn literal_backslash_inside_quotes_is_kept() {
        assert_eq!(
            words(r#"cp "C:\my data\report.csv" s3://b/k"#),
            ["cp", r"C:\my data\report.csv", "s3://b/k"]
        );
        // A directory path ending in a backslash right before the closing
        // quote: the quote still closes.
        assert_eq!(
            words(r#"sync "C:\my data\" s3://b/"#),
            ["sync", r"C:\my data\", "s3://b/"]
        );
        assert_eq!(
            words(r"cp 'C:\my data\f' s3://b/k"),
            ["cp", r"C:\my data\f", "s3://b/k"]
        );
    }

    #[test]
    fn literal_backslash_quote_rules() {
        // Each kind of quote is literal inside the other.
        assert_eq!(
            words(r#"a "it's" 'say "hi"'"#),
            ["a", "it's", r#"say "hi""#]
        );
        // Quoted parts join the word they touch; empty quotes are a word.
        assert_eq!(
            words(r#"pre"mid dle"post "" ''"#),
            ["premid dlepost", "", ""]
        );
        // Unclosed quotes are malformed.
        assert_eq!(split_words_literal_backslash(r#"cp "unterminated"#), None);
        assert_eq!(split_words_literal_backslash("cp 'unterminated"), None);
    }

    #[test]
    fn literal_backslash_whitespace_and_comments() {
        assert_eq!(words("  a \t b  "), ["a", "b"]);
        assert!(words("").is_empty());
        assert!(words("   ").is_empty());
        assert_eq!(words("a b # trailing comment"), ["a", "b"]);
        // `#` inside a word or a quote is not a comment.
        assert_eq!(words("cp a#b 'c #d'"), ["cp", "a#b", "c #d"]);
    }

    /// A carriage return inside a word is an ordinary character, as under
    /// the POSIX rules. (`tokenize_line` trims the one that ends a CRLF
    /// line before splitting.)
    #[test]
    fn literal_backslash_keeps_embedded_carriage_return() {
        assert_eq!(
            words("cp s3://b/a\rb ./out"),
            ["cp", "s3://b/a\rb", "./out"]
        );
    }

    /// Lines without a backslash must tokenize exactly as they do under the
    /// POSIX rules, so scripts behave the same on every platform.
    #[test]
    fn literal_backslash_agrees_with_posix_rules_when_no_backslash() {
        for line in [
            "create-bucket s3://b",
            "cp ./a.txt s3://b/dir/a.txt --storage-class STANDARD_IA",
            r#"put-object-tagging s3://b/k --tagging "a=b&c=d e""#,
            "cp 'my file.txt' s3://b/'my key'",
            r#"cp a"b c"d ''"" x"#,
            "rm s3://b/k # comment",
            "rm s3://b/k#notcomment",
            "  rm\ts3://b/k  ",
            "cp s3://b/a\rb ./out",
            "",
            "# only a comment",
            r#"cp "unterminated"#,
            "cp 'unterminated",
        ] {
            assert_eq!(
                split_words_literal_backslash(line),
                shlex::split(line),
                "line: {line:?}"
            );
        }
    }

    /// The platform switch itself: POSIX escapes stay in force off Windows.
    #[test]
    fn split_words_follows_the_platform() {
        let line = r"cp C:\data\f s3://b/k";
        let expected_source = if cfg!(windows) {
            r"C:\data\f"
        } else {
            "C:dataf"
        };
        assert_eq!(split_words(line).unwrap()[1], expected_source);
    }

    /// A BOM does not count toward the line cap: a first line of exactly
    /// `MAX_LINE_LEN` bytes after the BOM is accepted, one byte more is not,
    /// and without a BOM the first line gets no extra allowance.
    #[test]
    fn first_line_bom_does_not_count_toward_cap() {
        let body = "x".repeat(MAX_LINE_LEN);
        let input = format!("\u{FEFF}{body}\n");
        let mut r = io::BufReader::new(input.as_bytes());
        assert_eq!(read_first_line(&mut r).unwrap(), Some(body.clone()));

        let input = format!("\u{FEFF}{body}x\n");
        let mut r = io::BufReader::new(input.as_bytes());
        assert!(read_first_line(&mut r).is_err());

        let input = format!("{body}xy\n");
        let mut r = io::BufReader::new(input.as_bytes());
        assert!(read_first_line(&mut r).is_err());
    }

    #[test]
    fn read_all_accepts_bom_on_max_length_first_line() {
        let body = format!(
            "ls s3://b/{}",
            "x".repeat(MAX_LINE_LEN - "ls s3://b/".len())
        );
        let input = format!("\u{FEFF}{body}\n");
        let lines = read_all(io::BufReader::new(input.as_bytes())).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].raw, body);
    }

    #[test]
    fn tokenize_simple_command() {
        let argv = tokenize_line("ls s3://bucket").unwrap().unwrap();
        assert_eq!(argv, vec!["s7cmd", "ls", "s3://bucket"]);
    }

    #[test]
    fn tokenize_quoted_argument_with_spaces() {
        let argv = tokenize_line(r#"cp "s3://b/with spaces/key" /tmp/dst"#)
            .unwrap()
            .unwrap();
        assert_eq!(
            argv,
            vec!["s7cmd", "cp", "s3://b/with spaces/key", "/tmp/dst"]
        );
    }

    #[test]
    fn skip_blank_line() {
        assert!(tokenize_line("").unwrap().is_none());
        assert!(tokenize_line("   ").unwrap().is_none());
    }

    #[test]
    fn skip_comment_line() {
        assert!(tokenize_line("# this is a comment").unwrap().is_none());
        assert!(tokenize_line("   # leading spaces ok").unwrap().is_none());
    }

    #[test]
    fn malformed_quoting_errors() {
        let err = tokenize_line(r#"cp "unterminated"#).unwrap_err();
        assert!(err.to_string().contains("malformed"));
    }

    #[test]
    fn read_all_collects_with_line_numbers_and_skips_blanks() {
        let input = "ls s3://b1\n\n# skipme\ncp /a s3://b2/k\n";
        let lines = read_all(input.as_bytes()).unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0].line_no, 1);
        assert!(
            matches!(&lines[0].kind, ParsedLineKind::Ok(a) if a == &vec!["s7cmd".to_string(), "ls".to_string(), "s3://b1".to_string()])
        );
        assert_eq!(lines[1].line_no, 4);
        assert!(
            matches!(&lines[1].kind, ParsedLineKind::Ok(a) if a == &vec!["s7cmd".to_string(), "cp".to_string(), "/a".to_string(), "s3://b2/k".to_string()])
        );
    }

    #[test]
    fn read_all_strips_utf8_bom_from_first_line() {
        let input = "\u{FEFF}ls s3://b1\n# c\n";
        let lines = read_all(input.as_bytes()).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].raw, "ls s3://b1");
        assert!(
            matches!(&lines[0].kind, ParsedLineKind::Ok(a) if a == &vec!["s7cmd".to_string(), "ls".to_string(), "s3://b1".to_string()])
        );
    }

    #[test]
    fn read_all_bom_before_comment_is_still_a_comment() {
        let input = "\u{FEFF}# header\nls s3://b1\n";
        let lines = read_all(input.as_bytes()).unwrap();
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].line_no, 2);
    }

    #[test]
    fn strip_bom_only_strips_a_leading_bom() {
        assert_eq!(strip_bom("\u{FEFF}ls".to_string()), "ls");
        assert_eq!(strip_bom("ls".to_string()), "ls");
        assert_eq!(strip_bom("ls \u{FEFF}".to_string()), "ls \u{FEFF}");
    }

    #[test]
    fn read_all_surfaces_tokenize_error_as_kind_and_continues() {
        // Per-line tokenize errors used to bail the whole pass; now they
        // appear as a `TokenizeError` entry, and the next line still
        // parses. This is what lets `--max-errors` count tokenize
        // failures alongside runtime ones.
        let input = "ls s3://b1\ncp \"oops\nls s3://b2\n";
        let lines = read_all(input.as_bytes()).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].line_no, 1);
        assert!(matches!(lines[0].kind, ParsedLineKind::Ok(_)));
        assert_eq!(lines[1].line_no, 2);
        match &lines[1].kind {
            ParsedLineKind::TokenizeError(msg) => {
                // The reason is the underlying tokenize error text only —
                // no "line N:" prefix and no raw line tail (those are
                // attached at log time as structured fields).
                assert!(msg.contains("malformed"), "msg: {msg}");
                assert!(
                    !msg.starts_with("line "),
                    "reason must not bake line prefix: {msg}"
                );
            }
            other => panic!("expected TokenizeError, got {other:?}"),
        }
        assert_eq!(lines[2].line_no, 3);
        assert!(matches!(lines[2].kind, ParsedLineKind::Ok(_)));
    }

    #[test]
    fn read_all_empty_input_returns_empty() {
        let lines = read_all("".as_bytes()).unwrap();
        assert!(lines.is_empty());
    }

    #[test]
    fn tokenize_unicode_argument() {
        let argv = tokenize_line("rm s3://b/файл").unwrap().unwrap();
        assert_eq!(argv, vec!["s7cmd", "rm", "s3://b/файл"]);
    }

    // ---- line-length cap ----

    #[test]
    fn read_all_accepts_line_at_max_len() {
        // Comment line of exactly MAX_LINE_LEN bytes (`#` + (MAX-1) padding).
        // Tokenize_line skips it as a comment, so output is empty — the
        // assertion is "no error". This is the boundary that must succeed.
        let mut s = String::with_capacity(MAX_LINE_LEN + 1);
        s.push('#');
        s.extend(std::iter::repeat_n('x', MAX_LINE_LEN - 1));
        s.push('\n');
        assert_eq!(s.len(), MAX_LINE_LEN + 1);
        let lines = read_all(s.as_bytes()).unwrap();
        assert!(lines.is_empty(), "comment line should be skipped");
    }

    #[test]
    fn read_all_rejects_line_over_max_len() {
        // MAX_LINE_LEN + 1 bytes before the trailing newline.
        let mut s = String::with_capacity(MAX_LINE_LEN + 3);
        s.push('#');
        s.extend(std::iter::repeat_n('x', MAX_LINE_LEN));
        s.push('\n');
        let err = read_all(s.as_bytes()).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("line 1"), "msg: {msg}");
        assert!(msg.contains("exceeds"), "msg: {msg}");
    }

    #[test]
    fn read_all_rejects_long_line_without_terminator() {
        // No trailing newline — limit must still apply (don't loop forever
        // and don't OOM). MAX_LINE_LEN + 1 raw bytes.
        let mut s = String::with_capacity(MAX_LINE_LEN + 1);
        s.push('#');
        s.extend(std::iter::repeat_n('x', MAX_LINE_LEN));
        let err = read_all(s.as_bytes()).unwrap_err();
        let msg = err.to_string();
        assert!(msg.contains("line 1"), "msg: {msg}");
        assert!(msg.contains("exceeds"), "msg: {msg}");
    }

    #[test]
    fn read_all_long_line_after_short_lines_reports_correct_line_no() {
        let mut s = String::new();
        s.push_str("# ok\n");
        s.push_str("# also ok\n");
        s.push('#');
        s.extend(std::iter::repeat_n('x', MAX_LINE_LEN));
        s.push('\n');
        let err = read_all(s.as_bytes()).unwrap_err();
        assert!(err.to_string().contains("line 3"));
    }

    #[test]
    fn read_line_capped_returns_none_at_eof() {
        let mut r = io::Cursor::new(b"" as &[u8]);
        assert!(read_line_capped(&mut r).unwrap().is_none());
    }

    #[test]
    fn read_line_capped_handles_final_line_without_newline() {
        let mut r = io::Cursor::new(b"hello" as &[u8]);
        assert_eq!(read_line_capped(&mut r).unwrap().unwrap(), "hello");
        assert!(read_line_capped(&mut r).unwrap().is_none());
    }

    #[test]
    fn read_line_capped_rejects_invalid_utf8() {
        let mut r = io::Cursor::new(&[0xff, 0xfe, b'\n'][..]);
        let err = read_line_capped(&mut r).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn read_line_capped_rejects_invalid_utf8_in_a_final_line_without_newline() {
        let mut r = io::Cursor::new(&[b'l', b's', 0xff, 0xfe][..]);
        let err = read_line_capped(&mut r).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn read_line_capped_rejects_long_line_without_terminator() {
        // No newline within the cap: the line is rejected. The cap is checked
        // after each chunk that `fill_buf` returns, so a reader with small
        // chunks stops early; this in-memory reader returns everything as one
        // chunk. (The first line of a script goes through `read_first_line`,
        // which has its own cap.)
        let bytes = vec![b'x'; MAX_LINE_LEN + 1];
        let mut r = io::Cursor::new(&bytes[..]);
        let err = read_line_capped(&mut r).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("16 KiB"), "got: {err}");
    }
}
