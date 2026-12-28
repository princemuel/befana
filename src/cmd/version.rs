//! `befana version`

use std::io::{self, Write};

use crate::error::{BefanaError, ErrorKind};

/// Writes the version to `out`, as text or as a JSON object.
///
/// A reader that closes the pipe early, as `head` does, is not an error.
pub(super) fn run(json: bool, out: &mut impl Write) -> Result<(), BefanaError> {
    const VERSION: &str = env!("CARGO_PKG_VERSION");
    let written = if json {
        writeln!(out, r#"{{"version":"{VERSION}"}}"#)
    } else {
        writeln!(out, "befana {VERSION}")
    };
    match written {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            Err(BefanaError::new(ErrorKind::Internal, "cannot write to stdout").with_source(error))
        }
        _ => Ok(()),
    }
}
