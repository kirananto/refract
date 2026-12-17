//! Accepting findings: inline `refract-ignore` comments and the repo's `.refract` file.
//!
//! `.refract` is read from the base commit, so a pull request cannot silence its own
//! findings by editing it. One directive per line, `#` starts a comment:
//!
//! ```text
//! ignore generated/**           # drop all findings in these paths
//! allow new-dependency          # accept a category everywhere
//! allow secret docs/examples/** # accept a category in these paths
//! auth withTenant               # this name also counts as an authentication guard
//! assume-auth services/api/**   # routes here are guarded globally: never flag them
//! severity new-dependency high  # raise or lower a category
//! ```

use crate::checks::{Finding, Severity};
use crate::report::FileChange;

pub const CATEGORIES: [&str; 9] = [
    "unauth-route",
    "secret",
    "dangerous-sink",
    "new-dependency",
    "breaking-change",
    "destructive-migration",
    "untested-blast-radius",
    "circular-import",
    "no-tests",
];

#[derive(Debug, Default, PartialEq)]
pub struct Config {
    /// Paths whose findings are dropped.
    pub ignore: Vec<String>,
    /// (category, optional path glob) pairs that are accepted.
    pub allow: Vec<(String, Option<String>)>,
    /// Extra names, lowercased, that count as an authentication guard on a route.
    pub auth: Vec<String>,
    /// Paths whose routes are guarded globally (a gateway, a security filter chain): routes
    /// there are never reported as unauthenticated.
    pub assume_auth: Vec<String>,
    /// Severity overrides per category; the last one for a category wins.
    pub severity: Vec<(String, Severity)>,
}

impl Config {
    /// Parses `.refract`; unknown directives and categories are reported as errors so a typo
    /// does not silently stop suppressing.
    pub fn parse(text: &str) -> Result<Config, String> {
        let mut c = Config::default();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.split('#').next().unwrap_or("").trim();
            let words: Vec<&str> = line.split_whitespace().collect();
            match words.as_slice() {
                [] => {}
                ["ignore", glob] => c.ignore.push(glob.to_string()),
                ["allow", cat] | ["allow", cat, _] | ["severity", cat, _] if !CATEGORIES.contains(cat) => {
                    return Err(format!(".refract:{}: unknown category `{cat}`", n + 1))
                }
                ["allow", cat] => c.allow.push((cat.to_string(), None)),
                ["allow", cat, glob] => c.allow.push((cat.to_string(), Some(glob.to_string()))),
                ["auth", word] => c.auth.push(word.to_ascii_lowercase()),
                ["assume-auth", glob] => c.assume_auth.push(glob.to_string()),
                ["severity", cat, level] => {
                    let level = Severity::parse(level).map_err(|e| format!(".refract:{}: {e}", n + 1))?;
                    c.severity.push((cat.to_string(), level));
                }
                _ => {
                    return Err(format!(
                        ".refract:{}: expected `ignore <glob>`, `allow <category> [<glob>]`, `auth <word>`, `assume-auth <glob>` or `severity <category> <level>`",
                        n + 1
                    ))
                }
            }
        }
        Ok(c)
    }
}

/// Splits findings into (kept, accepted with the reason), after applying severity overrides.
/// Findings in ignored paths are dropped, and so are route findings in `assume-auth` paths.
pub fn apply(findings: Vec<Finding>, files: &[FileChange], config: &Config) -> (Vec<Finding>, Vec<(Finding, String)>) {
    let mut kept = Vec::new();
    let mut accepted = Vec::new();
    for mut f in findings {
        if config.ignore.iter().any(|g| glob(g, &f.file)) {
            continue;
        }
        if f.category == "unauth-route" && config.assume_auth.iter().any(|g| glob(g, &f.file)) {
            continue;
        }
        if let Some((_, level)) = config.severity.iter().rev().find(|(c, _)| *c == f.category) {
            f.severity = *level;
        }
        if let Some((cat, g)) = config.allow.iter().find(|(c, g)| *c == f.category && g.as_ref().is_none_or(|g| glob(g, &f.file))) {
            let why = match g {
                Some(g) => format!(".refract: allow {cat} {g}"),
                None => format!(".refract: allow {cat}"),
            };
            accepted.push((f, why));
        } else if inline(files, &f) {
            accepted.push((f, "refract-ignore comment".to_string()));
        } else {
            kept.push(f);
        }
    }
    (kept, accepted)
}

/// A `refract-ignore[: categories]` comment on the finding's line or the line above.
fn inline(files: &[FileChange], f: &Finding) -> bool {
    if f.line == 0 {
        return false;
    }
    let Some(text) = files.iter().find(|c| c.path == f.file).and_then(|c| c.head.as_deref()) else { return false };
    let lines: Vec<&str> = text.lines().collect();
    [f.line.checked_sub(2), Some(f.line - 1)].into_iter().flatten().filter_map(|i| lines.get(i)).any(|l| {
        let Some(at) = l.find("refract-ignore") else { return false };
        let named: Vec<&str> = l[at + "refract-ignore".len()..]
            .split(|c: char| !(c.is_ascii_lowercase() || c == '-'))
            .filter(|w| CATEGORIES.contains(w))
            .collect();
        named.is_empty() || named.contains(&f.category)
    })
}

/// Glob match on `/`-separated paths: `*` and `?` stay within a segment, `**` spans segments,
/// and a trailing `/` matches everything below a directory.
pub fn glob(pattern: &str, path: &str) -> bool {
    if let Some(dir) = pattern.strip_suffix('/') {
        return glob(&format!("{dir}/**"), path);
    }
    fn go(p: &[u8], s: &[u8]) -> bool {
        match p.first() {
            None => s.is_empty(),
            // `**/` spans zero or more whole directories; a bare `**` spans anything.
            Some(b'*') if p.get(1) == Some(&b'*') => match p.get(2) {
                Some(b'/') => (0..=s.len()).any(|i| (i == 0 || s[i - 1] == b'/') && go(&p[3..], &s[i..])),
                _ => (0..=s.len()).any(|i| go(&p[2..], &s[i..])),
            },
            Some(b'*') => (0..=s.len()).take_while(|&i| i == 0 || s[i - 1] != b'/').any(|i| go(&p[1..], &s[i..])),
            Some(b'?') => s.first().is_some_and(|&c| c != b'/') && go(&p[1..], &s[1..]),
            Some(c) => s.first() == Some(c) && go(&p[1..], &s[1..]),
        }
    }
    go(pattern.as_bytes(), path.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs() {
        assert!(glob("generated/**", "generated/a/b.ts"));
        assert!(glob("generated/", "generated/a.ts"));
        assert!(glob("**/fixtures/**", "src/fixtures/x.json"));
        assert!(glob("**/fixtures/**", "fixtures/x.json"));
        assert!(glob("src/*.ts", "src/a.ts"));
        assert!(!glob("src/*.ts", "src/lib/a.ts"));
        assert!(glob("src/**/*.ts", "src/a.ts") && glob("src/**/*.ts", "src/lib/a.ts"));
        assert!(glob("package.json", "package.json") && !glob("package.json", "web/package.json"));
        assert!(glob("**/package.json", "web/package.json"));
        assert!(glob("a?.ts", "ab.ts") && !glob("a?.ts", "a/.ts"));
    }

    #[test]
    fn config() {
        let c = Config::parse("# accepted risks\nignore generated/**\nallow new-dependency\nallow secret docs/** # samples\n\n").unwrap();
        assert_eq!(c.ignore, vec!["generated/**"]);
        assert_eq!(c.allow, vec![("new-dependency".into(), None), ("secret".into(), Some("docs/**".into()))]);
        assert!(Config::parse("allow secrets").unwrap_err().contains("unknown category `secrets`"));
        assert!(Config::parse("deny secret").unwrap_err().contains(".refract:1:"));
        let c = Config::parse("auth withTenant\nassume-auth services/api/**\nseverity new-dependency high\nseverity new-dependency info\n").unwrap();
        assert_eq!((c.auth, c.assume_auth), (vec!["withtenant".to_string()], vec!["services/api/**".to_string()]));
        assert_eq!(c.severity, vec![("new-dependency".into(), Severity::High), ("new-dependency".into(), Severity::Info)]);
        assert!(Config::parse("severity secret severe").unwrap_err().contains(".refract:1: unknown severity `severe`"));
        assert!(Config::parse("severity secrets high").unwrap_err().contains("unknown category `secrets`"));
    }
}
