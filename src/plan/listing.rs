//! Which files there are of a pattern's names.
//!
//! A plan that states files because a pattern matched them depends on the
//! directory: on which files there are of that pattern's names. A [`Listing`]
//! is that dependency, said once for a pattern however many places of the
//! plan took names from it — the pattern, what is left out of its names, and
//! the names it gave.
//!
//! [`Listing::read`] is the one reader. Whatever writes a plan reads a
//! pattern with it, and so does anything that asks afterwards whether the
//! directory still holds what the plan states.

use std::path::{Path, PathBuf};

/// The files a pattern named when a plan was written.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Listing {
    /// A path from the build directory whose last part may hold `*`, `?` and
    /// `[…]`; a path with none of them names the one file, when it is there.
    pub pattern: String,
    /// Texts a name must not hold: a name holding one of them is left out. A
    /// `.` in a text stands for any one character.
    pub excluding: Vec<String>,
    /// The names, in byte order.
    pub names: Vec<String>,
}

impl Listing {
    /// What `pattern` names under `dir` now, without the names that hold one
    /// of `excluding`.
    pub fn read(pattern: &str, excluding: &[String], dir: Option<&Path>) -> Listing {
        let mut names = matching(pattern, dir);
        names.retain(|name| !excluding.iter().any(|text| holds(name, text)));
        Listing { pattern: pattern.to_string(), excluding: excluding.to_vec(), names }
    }

    /// The names this listing gives under `dir` now that it does not state,
    /// and the names it states that it no longer gives.
    pub fn changes(&self, dir: Option<&Path>) -> (Vec<String>, Vec<String>) {
        let now = Listing::read(&self.pattern, &self.excluding, dir).names;
        let new = now.iter().filter(|n| !self.names.contains(n)).cloned().collect();
        let gone = self.names.iter().filter(|n| !now.contains(n)).cloned().collect();
        (new, gone)
    }

    /// Whether a file at `path` would be one of this listing's names: the
    /// pattern stands for it and it holds none of the excluded texts.
    pub fn would_name(&self, path: &str) -> bool {
        let plain = |p: &str| p.strip_prefix("./").unwrap_or(p).to_string();
        let (path, pattern) = (plain(path), plain(&self.pattern));
        let split = |p: &str| match p.rfind('/') {
            Some(i) => (p[..=i].to_string(), p[i + 1..].to_string()),
            None => (String::new(), p.to_string()),
        };
        let ((within, last), (dir, name)) = (split(&pattern), split(&path));
        let hidden = name.starts_with('.') && !last.starts_with('.');
        within == dir
            && !hidden
            && glob_matches(last.as_bytes(), name.as_bytes())
            && !self.excluding.iter().any(|text| holds(&path, text))
    }

    /// The listing as a message names it.
    pub fn shown(&self) -> String {
        match self.excluding.as_slice() {
            [] => format!("`{}`", self.pattern),
            texts => format!("`{}` without the names holding `{}`", self.pattern, texts.join("`, `")),
        }
    }
}

/// Whether `name` holds `text`, a `.` in `text` standing for any one character.
fn holds(name: &str, text: &str) -> bool {
    let (name, text): (Vec<char>, Vec<char>) = (name.chars().collect(), text.chars().collect());
    text.is_empty() || name.windows(text.len()).any(|w| w.iter().zip(&text).all(|(c, t)| *t == '.' || c == t))
}

/// The files there are of `pattern`'s names under `dir`, in byte order: each
/// as the pattern writes its directory, a name in the build directory itself
/// without one. A name that opens with a dot is given only by a pattern whose
/// last part opens with one.
fn matching(pattern: &str, dir: Option<&Path>) -> Vec<String> {
    let at = |p: &str| match dir {
        Some(d) => d.join(p),
        None => PathBuf::from(p),
    };
    if !pattern.contains(['*', '?', '[']) {
        return if at(pattern).exists() { vec![pattern.to_string()] } else { vec![] };
    }
    let (within, last) = match pattern.rfind('/') {
        Some(i) => (&pattern[..=i], &pattern[i + 1..]),
        None => ("", pattern),
    };
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(at(if within.is_empty() { "." } else { within })) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            let hidden = name.starts_with('.') && !last.starts_with('.');
            if !hidden && glob_matches(last.as_bytes(), name.as_bytes()) {
                out.push(format!("{within}{name}"));
            }
        }
    }
    out.sort();
    out
}

/// Whether `name` is one of the names the pattern `pat` stands for: `*` for
/// any run of characters, `?` for any one, `[a-z]` for one of a set (`[!…]`
/// or `[^…]` for one outside it), and any other character for itself.
fn glob_matches(pat: &[u8], name: &[u8]) -> bool {
    match pat.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|skip| glob_matches(rest, &name[skip..])),
        Some((b'?', rest)) => !name.is_empty() && glob_matches(rest, &name[1..]),
        Some((b'[', rest)) => {
            let Some(close) = rest.iter().skip(1).position(|b| *b == b']').map(|p| p + 1) else {
                return name.first() == Some(&b'[') && glob_matches(rest, &name[1..]);
            };
            let Some((c, name_rest)) = name.split_first() else { return false };
            let (negated, set) = match rest[..close].split_first() {
                Some((b'!' | b'^', set)) => (true, set),
                _ => (false, &rest[..close]),
            };
            let mut inside = false;
            let mut i = 0;
            while i < set.len() {
                if i + 2 < set.len() && set[i + 1] == b'-' {
                    inside |= set[i] <= *c && *c <= set[i + 2];
                    i += 3;
                } else {
                    inside |= set[i] == *c;
                    i += 1;
                }
            }
            inside != negated && glob_matches(&rest[close + 1..], name_rest)
        }
        Some((c, rest)) => name.first() == Some(c) && glob_matches(rest, &name[1..]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pattern_names_the_files_there_are_in_byte_order() {
        let dir = std::env::temp_dir().join(format!("owlmake_listing_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dir = dir.as_path();
        std::fs::create_dir_all(dir.join("parts")).unwrap();
        for name in ["parts/b.txt", "parts/a.txt", "parts/.hidden.txt", "parts/skip-me.txt", "parts/c.md", "top.txt"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let read = |pattern: &str, excluding: &[&str]| {
            let excluding: Vec<String> = excluding.iter().map(|t| t.to_string()).collect();
            Listing::read(pattern, &excluding, Some(dir)).names
        };
        assert_eq!(read("parts/*.txt", &[]), ["parts/a.txt", "parts/b.txt", "parts/skip-me.txt"]);
        assert_eq!(read("parts/*.txt", &["skip"]), ["parts/a.txt", "parts/b.txt"]);
        assert_eq!(read("parts/*.txt", &["s.ip", "/b"]), ["parts/a.txt"]);
        assert_eq!(read("parts/[ab].*", &[]), ["parts/a.txt", "parts/b.txt"]);
        assert_eq!(read("parts/.*.txt", &[]), ["parts/.hidden.txt"]);
        assert_eq!(read("*.txt", &[]), ["top.txt"]);
        assert_eq!(read("top.txt", &[]), ["top.txt"]);
        assert_eq!(read("none.txt", &[]), Vec::<String>::new());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_listing_says_whether_it_would_name_a_file_that_is_not_there() {
        let listing = Listing {
            pattern: "bridge/to-*.owl".to_string(),
            excluding: vec!["emap.owl".to_string()],
            names: vec![],
        };
        assert!(listing.would_name("bridge/to-mba.owl"));
        assert!(listing.would_name("./bridge/to-mba.owl"));
        assert!(!listing.would_name("bridge/to-emap.owl"));
        assert!(!listing.would_name("bridge/sub/to-mba.owl"));
        assert!(!listing.would_name("other/to-mba.owl"));
        assert!(!listing.would_name("bridge/from-mba.owl"));
        let one = Listing { pattern: "flag.txt".to_string(), excluding: vec![], names: vec![] };
        assert!(one.would_name("flag.txt") && !one.would_name("flag.txt.bak"));
    }

    #[test]
    fn a_listing_says_which_names_are_new_and_which_are_gone() {
        let dir = std::env::temp_dir().join(format!("owlmake_listing_changes_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.as_path();
        std::fs::write(dir.join("a.txt"), "").unwrap();
        std::fs::write(dir.join("b.txt"), "").unwrap();
        let listing = Listing::read("*.txt", &[], Some(dir));
        assert_eq!(listing.changes(Some(dir)), (vec![], vec![]));
        std::fs::remove_file(dir.join("a.txt")).unwrap();
        std::fs::write(dir.join("c.txt"), "").unwrap();
        assert_eq!(listing.changes(Some(dir)), (vec!["c.txt".to_string()], vec!["a.txt".to_string()]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
