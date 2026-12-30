//! The placeholder engine of spec §5.4. Pure.
//!
//! A template is parsed once into literal and placeholder parts, which
//! validation and rendering then share.

/// Widest zero padding accepted in `{name:0N}`.
const MAX_WIDTH: usize = 20;

/// Variables that hold the session cookie, or say where it is (spec S1).
const SESSION_VARS: [&str; 2] = ["BEFANA_SESSION", "BEFANA_SESSION_FILE"];

/// The session variable that `text` asks for through `{env:..}`, if any.
/// Case is ignored, because Windows ignores it in variable names.
#[must_use]
pub fn session_reference(text: &str) -> Option<&'static str> {
    text.split("{env:").skip(1).find_map(|rest| {
        let var = rest.split([':', '}']).next()?;
        SESSION_VARS.into_iter().find(|secret| var.eq_ignore_ascii_case(secret))
    })
}

/// Why a session variable is refused (amendment A25). It names the variable
/// and never its value.
pub(crate) fn session_refusal(var: &str) -> String {
    format!("{{env:{var}}} is refused: the session is never expanded")
}

/// A placeholder name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Name {
    /// `{year}`
    Year,
    /// `{day}`
    Day,
    /// `{part}`
    Part,
    /// `{lang}`
    Lang,
    /// `{ext}`
    Ext,
    /// `{root}`
    Root,
    /// `{dir}`
    Dir,
    /// `{file}`
    File,
    /// `{stem}`
    Stem,
    /// `{input}`
    Input,
    /// `{example}`
    Example,
    /// `{build_root}`
    BuildRoot,
    /// `{build_dir}`
    BuildDir,
    /// `{exe}`
    Exe,
    /// `{env:NAME}`, optionally with `:-fallback`.
    Env {
        /// The variable to read.
        var: String,
        /// Used when the variable is unset.
        fallback: Option<String>,
    },
}

/// One piece of a parsed template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// Text copied as it is.
    Literal(String),
    /// A value to substitute.
    Placeholder {
        /// Which value.
        name: Name,
        /// Zero-pad to this width; 0 means no padding.
        width: usize,
    },
}

/// A parsed template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template(Vec<Part>);

/// The place a template appears, which decides the placeholders it may use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Context {
    /// `[paths]` `inputs`, `puzzles` and `examples`.
    DataPath,
    /// `[paths].solutions` and a profile's `dir`, `file` and `template`.
    SourcePath,
    /// `[paths].state` and a profile's `check`.
    Workspace,
    /// `build`, `clean`, `stale_check`, `watch` and `cwd`.
    Build,
    /// `run`, `test`, `env` values and `file:` output rules.
    Run,
    /// `[git].commit_message`.
    Commit,
}

impl Context {
    const fn allows(self, name: &Name) -> bool {
        use Name as N;
        match self {
            Self::DataPath => matches!(name, N::Year | N::Day | N::Root | N::Env { .. }),
            Self::SourcePath => {
                matches!(name, N::Year | N::Day | N::Lang | N::Ext | N::Root | N::Env { .. })
            }
            Self::Workspace => matches!(name, N::Root | N::Env { .. }),
            Self::Build => !matches!(name, N::Part | N::Input | N::Example),
            Self::Run => true,
            Self::Commit => matches!(name, N::Year | N::Day | N::Part),
        }
    }
}

impl Template {
    /// Parses `text`.
    ///
    /// # Errors
    ///
    /// Returns a message for an unknown placeholder, a bad width or a brace
    /// that is neither part of a placeholder nor doubled.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut parts = Vec::new();
        let mut literal = String::new();
        let mut rest = text;
        while let Some(at) = rest.find(['{', '}']) {
            let (before, tail) = rest.split_at(at);
            literal.push_str(before);
            if let Some(after) = tail.strip_prefix("{{") {
                literal.push('{');
                rest = after;
            } else if let Some(after) = tail.strip_prefix("}}") {
                literal.push('}');
                rest = after;
            } else if let Some(open) = tail.strip_prefix('{') {
                let (inner, after) =
                    open.split_once('}').ok_or_else(|| format!("unclosed '{{' in \"{text}\""))?;
                if !literal.is_empty() {
                    parts.push(Part::Literal(std::mem::take(&mut literal)));
                }
                parts.push(placeholder(inner)?);
                rest = after;
            } else {
                return Err(format!("unmatched '}}' in \"{text}\"; write '}}}}' for a brace"));
            }
        }
        literal.push_str(rest);
        if !literal.is_empty() {
            parts.push(Part::Literal(literal));
        }
        Ok(Self(parts))
    }

    /// The parsed pieces, in order.
    #[must_use]
    pub fn parts(&self) -> &[Part] {
        &self.0
    }

    /// Whether the template uses this placeholder.
    #[must_use]
    pub fn uses(&self, wanted: &Name) -> bool {
        self.0.iter().any(|part| matches!(part, Part::Placeholder { name, .. } if name == wanted))
    }

    /// Checks that every placeholder is valid in `context`.
    ///
    /// # Errors
    ///
    /// Names the first placeholder that is not.
    pub fn check(&self, context: Context) -> Result<(), String> {
        for part in &self.0 {
            if let Part::Placeholder { name, .. } = part
                && !context.allows(name)
            {
                return Err(format!("placeholder {{{}}} is not valid here", label(name)));
            }
        }
        Ok(())
    }

    /// Substitutes every placeholder. `value` supplies the unpadded text for
    /// each name other than `{env:..}`, and `env` reads the environment.
    ///
    /// # Errors
    ///
    /// Returns a message when a value is unavailable, or when an environment
    /// variable is unset and has no fallback.
    pub fn render(
        &self,
        value: impl Fn(&Name) -> Option<String>,
        env: impl Fn(&str) -> Option<String>,
    ) -> Result<String, String> {
        let mut out = String::new();
        for part in &self.0 {
            match part {
                Part::Literal(text) => out.push_str(text),
                Part::Placeholder { name: Name::Env { var, fallback }, .. } => {
                    let found = env(var).or_else(|| fallback.clone());
                    out.push_str(
                        &found.ok_or_else(|| format!("environment variable {var} is not set"))?,
                    );
                }
                Part::Placeholder { name, width } => {
                    let text = value(name)
                        .ok_or_else(|| format!("{{{}}} has no value here", label(name)))?;
                    out.push_str(&pad(&text, *width));
                }
            }
        }
        Ok(out)
    }
}

/// Left-pads `text` with zeros to `width` characters.
#[must_use]
pub fn pad(text: &str, width: usize) -> String {
    format!("{text:0>width$}")
}

fn placeholder(inner: &str) -> Result<Part, String> {
    if let Some(var) = session_reference(&format!("{{{inner}}}")) {
        return Err(session_refusal(var));
    }
    if let Some(spec) = inner.strip_prefix("env:") {
        let (var, fallback) = match spec.split_once(":-") {
            Some((var, fallback)) => (var, Some(fallback.to_owned())),
            None => (spec, None),
        };
        if var.is_empty() || var.contains([':', '=']) {
            return Err(format!("bad environment placeholder {{{inner}}}"));
        }
        let name = Name::Env { var: var.to_owned(), fallback };
        return Ok(Part::Placeholder { name, width: 0 });
    }
    let (word, format) = match inner.split_once(':') {
        Some((word, format)) => (word, Some(format)),
        None => (inner, None),
    };
    let name = match word {
        "year" => Name::Year,
        "day" => Name::Day,
        "part" => Name::Part,
        "lang" => Name::Lang,
        "ext" => Name::Ext,
        "root" => Name::Root,
        "dir" => Name::Dir,
        "file" => Name::File,
        "stem" => Name::Stem,
        "input" => Name::Input,
        "example" => Name::Example,
        "build_root" => Name::BuildRoot,
        "build_dir" => Name::BuildDir,
        "exe" => Name::Exe,
        _ => return Err(format!("unknown placeholder {{{inner}}}")),
    };
    let Some(format) = format else { return Ok(Part::Placeholder { name, width: 0 }) };
    let numeric = matches!(name, Name::Year | Name::Day | Name::Part | Name::Example);
    let width = format
        .strip_prefix('0')
        .filter(|digits| digits.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|digits| digits.parse::<usize>().ok())
        .filter(|width| (1..=MAX_WIDTH).contains(width));
    match width {
        Some(width) if numeric => Ok(Part::Placeholder { name, width }),
        _ => Err(format!("bad padding in {{{inner}}}")),
    }
}

fn label(name: &Name) -> &str {
    match name {
        Name::Year => "year",
        Name::Day => "day",
        Name::Part => "part",
        Name::Lang => "lang",
        Name::Ext => "ext",
        Name::Root => "root",
        Name::Dir => "dir",
        Name::File => "file",
        Name::Stem => "stem",
        Name::Input => "input",
        Name::Example => "example",
        Name::BuildRoot => "build_root",
        Name::BuildDir => "build_dir",
        Name::Exe => "exe",
        Name::Env { var, .. } => var,
    }
}

#[cfg(test)]
mod tests {
    use super::{Context, Name, Template};

    #[test]
    fn renders_the_forms_of_spec_5_4() {
        let value = |name: &Name| match name {
            Name::Year => Some("2024".to_owned()),
            Name::Day => Some("5".to_owned()),
            _ => None,
        };
        let env = |var: &str| (var == "SET").then(|| "yes".to_owned());
        let cases = [
            ("inputs/{year}/{day:02}.txt", "inputs/2024/05.txt"),
            ("{day}", "5"),
            ("{{year}} }} {{", "{year} } {"),
            ("{env:SET}/{env:UNSET:-fall}/{env:UNSET:-}", "yes/fall/"),
        ];
        for (text, expected) in cases {
            assert_eq!(Template::parse(text).unwrap().render(value, env).unwrap(), expected);
        }
        let unset = Template::parse("{env:UNSET}").unwrap();
        assert!(unset.render(value, env).is_err());
    }

    #[test]
    fn rejects_bad_syntax_and_misplaced_placeholders() {
        for text in ["{nope}", "{", "}", "{lang:02}", "{day:2}", "{day:00}", "{env:}"] {
            assert!(Template::parse(text).is_err(), "{text}");
        }
        let misplaced = [
            ("{lang}", Context::DataPath),
            ("{year}", Context::Workspace),
            ("{part}", Context::Build),
            ("{input}", Context::Build),
            ("{dir}", Context::SourcePath),
        ];
        for (text, context) in misplaced {
            assert!(Template::parse(text).unwrap().check(context).is_err(), "{text}");
        }
    }
}
