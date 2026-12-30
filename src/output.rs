//! Pure renderers: they take plain data and return text.

use core::error::Error as _;
use core::fmt::Write as _;

use crate::error::BefanaError;

/// Whether `c` can drive a terminal, break a line or reorder the text on it.
const fn is_control(c: char) -> bool {
    // Beyond Unicode's controls: the line and paragraph separators and the
    // bidirectional controls.
    c.is_control()
        || matches!(
            c,
            '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}'
        )
}

/// `text` with control characters escaped, so that what a repository wrote
/// cannot move the cursor, hide text or forge a line (spec S4).
#[must_use]
pub fn escape_controls(text: &str) -> String {
    text.chars().fold(String::new(), |mut out, c| {
        if is_control(c) {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
        out
    })
}

/// Renders an error for stderr. With `verbose` the cause chain follows.
#[must_use]
pub fn human_error(error: &BefanaError, verbose: bool) -> String {
    let lines: Vec<_> = error.lines().iter().map(|line| escape_controls(line)).collect();
    let mut out = format!("error: {}\n", lines.join("\n"));
    if let Some(hint) = error.hint() {
        out.push_str("hint: ");
        out.push_str(&escape_controls(hint));
        out.push('\n');
    }
    if verbose {
        let mut cause = error.source();
        while let Some(current) = cause {
            // Writing to a `String` cannot fail.
            _ = writeln!(out, "  caused by: {}", escape_controls(&current.to_string()));
            cause = current.source();
        }
    }
    out
}

/// Renders the error object of spec §11.4, printed to stdout under `--json`.
#[must_use]
pub fn json_error(error: &BefanaError) -> String {
    let kind = error.kind();
    format!(
        r#"{{"error":{{"kind":"{}","code":{},"message":{},"hint":{}}}}}"#,
        kind.as_str(),
        kind.code(),
        json_string(&error.to_string()),
        error.hint().map_or_else(|| "null".to_owned(), json_string),
    )
}

/// Quotes and escapes `text` as a JSON string.
fn json_string(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            // Writing to a `String` cannot fail.
            // Each is below U+10000, so one `\u` escape holds it.
            c if is_control(c) => _ = write!(out, "\\u{:04x}", u32::from(c)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::{human_error, json_error};
    use crate::error::{BefanaError, ErrorKind};

    fn rejected_session() -> BefanaError {
        BefanaError::new(ErrorKind::Auth, "session rejected")
            .with_hint("run 'befana auth login'")
            .with_source(io::Error::other("status 400"))
    }

    #[test]
    fn human_form_shows_causes_only_when_verbose() {
        let short = "error: session rejected\nhint: run 'befana auth login'\n";
        assert_eq!(human_error(&rejected_session(), false), short);
        assert_eq!(
            human_error(&rejected_session(), true),
            format!("{short}  caused by: status 400\n")
        );
    }

    #[test]
    fn json_form_matches_the_spec_shape_and_escapes() {
        assert_eq!(
            json_error(&rejected_session()),
            r#"{"error":{"kind":"auth","code":3,"message":"session rejected","hint":"run 'befana auth login'"}}"#
        );
        let awkward = BefanaError::new(ErrorKind::Config, "a \"b\" \\ c\nd\u{1b}");
        assert_eq!(
            json_error(&awkward),
            r#"{"error":{"kind":"config","code":10,"message":"a \"b\" \\ c\nd\u001b","hint":null}}"#
        );
    }
}
