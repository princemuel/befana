//! The error type shared by every command, and the exit codes of spec §12.

use std::error::Error;

/// A cause kept for `-v` output.
type Source = Box<dyn Error + Send + Sync>;

/// Class of failure. The discriminant is the process exit code (spec §12.1).
///
/// Success (exit 0) is not listed because it is not an error.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// Unexpected failure, unparseable site response or unexpected HTTP status.
    Internal = 1,
    /// Bad target or flags, or a confirmation that cannot be asked.
    Usage = 2,
    /// Session missing, rejected or expired.
    Auth = 3,
    /// Puzzle or part is not unlocked yet.
    Locked = 4,
    /// Rate limit, cooldown or pending attempt blocks a submission.
    Cooldown = 5,
    /// Answer rejected.
    Rejected = 6,
    /// Examples or `verify` comparisons failed.
    Verification = 7,
    /// A solution or build crashed, timed out or printed no answer.
    Solution = 8,
    /// Network failure, or the network is needed while offline.
    Network = 9,
    /// Invalid or missing configuration, profile or workspace.
    Config = 10,
    /// Interrupted by Ctrl-C.
    Interrupted = 130,
}

impl ErrorKind {
    /// The process exit code.
    #[must_use]
    pub const fn code(self) -> u8 {
        self as u8
    }

    /// The stable name used in `--json` error objects.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Internal => "internal",
            Self::Usage => "usage",
            Self::Auth => "auth",
            Self::Locked => "locked",
            Self::Cooldown => "cooldown",
            Self::Rejected => "rejected",
            Self::Verification => "verification",
            Self::Solution => "solution",
            Self::Network => "network",
            Self::Config => "config",
            Self::Interrupted => "interrupted",
        }
    }
}

/// A failure to report to the user.
///
/// Messages and hints are lower-case without a trailing period (spec §12.2).
/// They must never contain the session cookie (spec S1).
#[derive(Debug, thiserror::Error)]
#[error("{}", .lines.join("\n"))]
pub struct BefanaError {
    kind: ErrorKind,
    /// The message. Only these breaks between lines are printed as breaks.
    lines: Vec<String>,
    hint: Option<String>,
    #[source]
    source: Option<Source>,
}

impl BefanaError {
    /// Creates an error with no hint and no cause.
    #[must_use]
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self { kind, lines: vec![message.into()], hint: None, source: None }
    }

    /// Like [`BefanaError::new`], for several problems reported one per line.
    #[must_use]
    pub const fn listing(kind: ErrorKind, lines: Vec<String>) -> Self {
        Self { kind, lines, hint: None, source: None }
    }

    /// The message, one entry per line. An entry may hold text from a
    /// repository, so it is escaped before it reaches a terminal.
    #[must_use]
    pub fn lines(&self) -> &[String] {
        &self.lines
    }

    /// Adds the line that tells the user how to fix the problem.
    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// Records the underlying cause.
    #[must_use]
    pub fn with_source(mut self, source: impl Into<Source>) -> Self {
        self.source = Some(source.into());
        self
    }

    /// The class of this failure.
    #[must_use]
    pub const fn kind(&self) -> ErrorKind {
        self.kind
    }

    /// How to fix the problem, when a fix exists.
    #[must_use]
    pub fn hint(&self) -> Option<&str> {
        self.hint.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::ErrorKind;

    #[test]
    fn exit_codes_and_names_match_the_spec_table() {
        let table = [
            (ErrorKind::Internal, 1, "internal"),
            (ErrorKind::Usage, 2, "usage"),
            (ErrorKind::Auth, 3, "auth"),
            (ErrorKind::Locked, 4, "locked"),
            (ErrorKind::Cooldown, 5, "cooldown"),
            (ErrorKind::Rejected, 6, "rejected"),
            (ErrorKind::Verification, 7, "verification"),
            (ErrorKind::Solution, 8, "solution"),
            (ErrorKind::Network, 9, "network"),
            (ErrorKind::Config, 10, "config"),
            (ErrorKind::Interrupted, 130, "interrupted"),
        ];
        for (kind, code, name) in table {
            assert_eq!((kind.code(), kind.as_str()), (code, name));
        }
    }
}
