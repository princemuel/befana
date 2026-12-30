//! Infers year, day and profile from a directory (spec §2.1, rule 3) by
//! matching it against each profile's source path template.

use std::path::{Component, Path};

use super::schema::{Layout, Profile};
use super::template::{self, Name, Part, Template};
use crate::target::{DirMatch, FIRST_YEAR, MAX_DAYS};
use crate::workspace::{self, Env, Workspace};

#[derive(Debug, PartialEq)]
enum Token {
    Literal(String),
    Year(usize),
    Day(usize),
}

/// One path component of a template.
type Segment = Vec<Token>;

/// The first match of `cwd` or one of its ancestors inside the workspace.
/// A profile whose directory includes `{lang}` wins over one that does not.
#[must_use]
pub fn infer(workspace: &Workspace, cwd: &Path, env: Env<'_>) -> DirMatch {
    let Ok(cwd) = cwd.canonicalize() else { return DirMatch::default() };
    let config = &workspace.loaded.config;
    let patterns: Vec<_> = config
        .profiles
        .iter()
        .filter_map(|(name, profile)| {
            compile(&workspace.root, &config.paths.solutions, name, profile, env)
        })
        .collect();
    for dir in cwd.ancestors().take_while(|dir| dir.starts_with(&workspace.root)) {
        let mut matches = patterns.iter().filter_map(|pattern| pattern.matches(dir));
        if let Some(first) = matches.next() {
            if first.lang.is_some() {
                return first;
            }
            return matches.find(|other| other.lang.is_some()).unwrap_or(first);
        }
    }
    DirMatch::default()
}

struct Pattern {
    segments: Vec<Segment>,
    /// The profile, when the directory names it.
    lang: Option<String>,
}

impl Pattern {
    fn matches(&self, dir: &Path) -> Option<DirMatch> {
        let parts: Vec<_> = dir
            .components()
            .filter_map(|part| match part {
                Component::Normal(name) => Some(name),
                _ => None,
            })
            .collect();
        if parts.len() != self.segments.len() {
            return None;
        }
        let mut found = DirMatch { lang: self.lang.clone(), ..DirMatch::default() };
        for (segment, name) in self.segments.iter().zip(parts) {
            if !matches_segment(segment, name.to_str()?, &mut found) {
                return None;
            }
        }
        // A directory that names neither says nothing about the target.
        (found.year.is_some() || found.day.is_some()).then_some(found)
    }
}

fn matches_segment(tokens: &[Token], text: &str, found: &mut DirMatch) -> bool {
    let Some((token, rest)) = tokens.split_first() else { return text.is_empty() };
    let (width, is_year) = match token {
        Token::Literal(literal) => {
            return text
                .strip_prefix(literal.as_str())
                .is_some_and(|tail| matches_segment(rest, tail, found));
        }
        Token::Year(width) => (*width, true),
        Token::Day(width) => (*width, false),
    };
    let digits = text.bytes().take_while(u8::is_ascii_digit).count();
    // Longest first; back off when what follows does not match.
    for length in (1..=digits).rev() {
        let Some((head, tail)) = text.split_at_checked(length) else { continue };
        let Ok(number) = head.parse::<u16>() else { continue };
        // Only the exact text the template would render.
        if template::pad(&number.to_string(), width) != head {
            continue;
        }
        let before = found.clone();
        let fits = if is_year {
            let valid = head.len() == 4 && number >= FIRST_YEAR;
            valid && *found.year.get_or_insert(number) == number
        } else {
            u8::try_from(number).is_ok_and(|day| {
                (1..=MAX_DAYS).contains(&day) && *found.day.get_or_insert(day) == day
            })
        };
        if fits && matches_segment(rest, tail, found) {
            return true;
        }
        *found = before;
    }
    false
}

/// Turns a profile's template into an absolute pattern. For the `file` layout
/// it describes the directory that holds the file. `None` when the template
/// cannot be evaluated.
fn compile(
    root: &Path,
    solutions: &str,
    name: &str,
    profile: &Profile,
    env: Env<'_>,
) -> Option<Pattern> {
    let text = match profile.layout {
        Layout::Dir => profile.dir.as_deref().unwrap_or(solutions),
        Layout::File => profile.file.as_deref()?,
    };
    let (base, rest) = match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            (workspace::directory(env, "HOME")?, rest)
        }
        Some(_) => return None,
        None => (root.to_owned(), text),
    };

    let mut segments: Vec<Segment> = vec![Vec::new()];
    let mut lang_in = Vec::new();
    let mut absolute = false;
    for (index, part) in Template::parse(rest).ok()?.parts().iter().enumerate() {
        let literal = match part {
            Part::Literal(literal) => literal.clone(),
            Part::Placeholder { name: placeholder, width } => match placeholder {
                Name::Year => {
                    segments.last_mut()?.push(Token::Year(*width));
                    continue;
                }
                Name::Day => {
                    segments.last_mut()?.push(Token::Day(*width));
                    continue;
                }
                Name::Lang => {
                    lang_in.push(segments.len() - 1);
                    name.to_owned()
                }
                Name::Ext => profile.ext.clone()?,
                Name::Root => root.to_str()?.to_owned(),
                Name::Env { var, fallback } => {
                    env(var).and_then(|v| v.into_string().ok()).or_else(|| fallback.clone())?
                }
                _ => return None,
            },
        };
        // A template that starts with an absolute path ignores the root.
        if index == 0 && base == root && Path::new(&literal).is_absolute() {
            absolute = true;
        }
        for (position, piece) in literal.split('/').enumerate() {
            if position > 0 {
                segments.push(Vec::new());
            }
            if !piece.is_empty() {
                segments.last_mut()?.push(Token::Literal(piece.to_owned()));
            }
        }
    }
    // The last segment of a file template is the file itself.
    let file_segment = (profile.layout == Layout::File).then(|| segments.len() - 1);
    if file_segment.is_some() {
        segments.pop();
    }
    let lang = lang_in.iter().any(|&at| Some(at) != file_segment).then(|| name.to_owned());

    let mut full: Vec<Segment> = Vec::new();
    if !absolute {
        for part in base.components() {
            if let Component::Normal(part) = part {
                full.push(vec![Token::Literal(part.to_str()?.to_owned())]);
            }
        }
    }
    for segment in segments {
        match segment.as_slice() {
            [] => {}
            [Token::Literal(dot)] if dot == "." => {}
            [Token::Literal(up)] if up == ".." => return None,
            _ => full.push(segment),
        }
    }
    Some(Pattern { segments: full, lang })
}

#[cfg(test)]
mod tests {
    use std::ffi::OsString;
    use std::fs;

    use super::infer;
    use crate::target::DirMatch;
    use crate::workspace::Workspace;

    #[test]
    fn infers_from_each_layout() {
        let by_year = "{year}/day{day:02}/{lang}/";
        let by_lang = "{lang}/{year}/day{day:02}/";
        let flat = "{year}/day{day:02}-{lang}.{ext}";
        let dir = |template: &str| format!("[profiles.py]\nrun = \"x\"\ndir = \"{template}\"\n");
        let file = |template: &str| {
            format!(
                "[profiles.py]\nrun = \"x\"\nlayout = \"file\"\next = \"py\"\nfile = \"{template}\"\n"
            )
        };
        let py = Some("py");
        let cases = [
            (dir(by_year), "2024/day05/py", Some(2024), Some(5), py),
            (dir(by_year), "2024/day05/py/src/bin", Some(2024), Some(5), py),
            (dir(by_year), "2024/day05", None, None, None),
            (dir(by_year), "2024/day5/py", None, None, None),
            (dir(by_year), "2024/day26/py", None, None, None),
            (dir(by_lang), "py/2024/day12", Some(2024), Some(12), py),
            (dir("{year}/{year}-{day}/{lang}"), "2024/2023-1/py", None, None, None),
            (file(flat), "2024", Some(2024), None, None),
            (file("{year}/day{day:02}/{lang}.{ext}"), "2024/day05", Some(2024), Some(5), None),
        ];
        for (config, cwd, year, day, lang) in cases {
            let temp = tempfile::tempdir().unwrap();
            fs::write(temp.path().join("befana.toml"), &config).unwrap();
            let cwd = temp.path().join(cwd);
            fs::create_dir_all(&cwd).unwrap();
            let none = |_: &str| None;
            let workspace = Workspace::open(temp.path(), None, &none).unwrap();
            let got = infer(&workspace, &cwd, &none);
            assert_eq!((got.year, got.day, got.lang.as_deref()), (year, day, lang), "{cwd:?}");
        }
    }

    #[test]
    fn inference_stops_at_the_workspace_root() {
        // The user's template is anchored in the home directory, so it can
        // match a directory above a workspace that sits below one of its days.
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().canonicalize().unwrap();
        let user = home.join(".config/befana");
        fs::create_dir_all(&user).unwrap();
        fs::write(
            user.join("config.toml"),
            "[profiles.py]\nrun = \"x\"\ndir = \"~/{year}/day{day:02}/{lang}\"\n",
        )
        .unwrap();
        let day = home.join("2024/day05/py");
        let root = day.join("inner");
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("befana.toml"), "").unwrap();
        let env = |name: &str| (name == "HOME").then(|| OsString::from(&home));
        let workspace = Workspace::open(&root, None, &env).unwrap();
        assert_eq!(infer(&workspace, &root, &env), DirMatch::default());
    }
}
