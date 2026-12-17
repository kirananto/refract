//! Output formats and the impact view they share.

pub mod agent;
pub mod github_md;
pub mod html;
pub mod json;
pub mod sarif;
pub mod svg;

use std::collections::{BTreeMap, BTreeSet};

use crate::checks::Severity;
use crate::git::Status;
use crate::graph::{self, Layer};
use crate::parser::{short_params, Change, SymbolDelta};
use crate::report::{FileChange, Report};

/// Where refract lives, and its mark as an image a pull request comment can show. A comment
/// only names the image: GitHub fetches it through its own proxy, refract fetches nothing.
pub const HOME: &str = env!("CARGO_PKG_REPOSITORY");
pub const MARK: &str = "https://kirananto.github.io/refract/assets/brand/mark.svg";
/// The level tags (`critical.svg` to `low.svg`) and the priority tags: `p1.svg` to `p4.svg` for
/// a table cell, and the wider `p1-critical.svg` to `p4-note.svg` for a label line.
pub const TAGS: &str = "https://kirananto.github.io/refract/assets/brand/tag";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    GithubMd,
    Svg,
    Agent,
    Html,
    Sarif,
    Json,
}

impl Format {
    pub fn parse(s: &str) -> Result<Format, String> {
        match s {
            "github-md" | "md" => Ok(Format::GithubMd),
            "svg" => Ok(Format::Svg),
            "agent" => Ok(Format::Agent),
            "html" => Ok(Format::Html),
            "sarif" => Ok(Format::Sarif),
            "json" => Ok(Format::Json),
            _ => Err(format!("unknown format `{s}`; use github-md, svg, agent, html, sarif or json")),
        }
    }
}

/// `budget` (tokens) applies to the agent brief only.
pub fn render(format: Format, r: &Report, budget: Option<usize>) -> String {
    match format {
        Format::GithubMd => github_md::render(r),
        Format::Svg => svg::render(r),
        Format::Agent => agent::render(r, budget),
        Format::Html => html::render(r),
        Format::Sarif => sarif::render(r),
        Format::Json => json::render(r),
    }
}

/// A changed file, with the numbers (1-based, into `Report::findings`) of its issues.
pub struct Card<'a> {
    pub file: &'a FileChange,
    pub issues: Vec<(usize, Severity)>,
    /// The most severe Critical/High issue, if any.
    pub alarm: Option<Severity>,
}

/// An unchanged file that imports a changed one.
pub struct Dependent {
    pub path: String,
    /// Symbols of the changed files that it mentions.
    pub uses: Vec<String>,
    /// It uses a symbol that was removed or whose signature changed.
    pub broken: bool,
}

/// `cards[from]` is imported by `dependents[to]`.
pub struct Link {
    pub from: usize,
    pub to: usize,
    pub symbols: Vec<String>,
    pub broken: bool,
}

/// Changed files, the files that depend on them, and how they connect.
pub struct View<'a> {
    pub cards: Vec<Card<'a>>,
    pub dependents: Vec<Dependent>,
    pub links: Vec<Link>,
    /// `cards[a]` is imported by `cards[b]` (both changed).
    pub inner: Vec<(usize, usize)>,
    pub hidden_cards: usize,
    pub hidden_dependents: usize,
}

pub fn view(r: &Report, max_cards: usize, max_dependents: usize) -> View<'_> {
    // Files with issues first, then by blast radius.
    let mut files: Vec<&FileChange> = r.files.iter().collect();
    let rank = |f: &FileChange| {
        let worst = r.findings.iter().filter(|x| x.file == f.path).map(|x| x.severity).min().unwrap_or(Severity::Info);
        (worst, std::cmp::Reverse(f.impacted.len()))
    };
    files.sort_by_key(|f| rank(f));
    // When some files have an issue or a link, one with neither would only be a box beside the
    // picture: it is counted with the files not drawn. The file list still names it.
    let changed: BTreeSet<&str> = r.files.iter().map(|f| f.path.as_str()).collect();
    let mut linked: BTreeSet<&str> = BTreeSet::new();
    for f in &r.files {
        for importer in r.graph.rdeps.get(&f.path).into_iter().flatten() {
            linked.insert(f.path.as_str());
            if let Some(c) = changed.get(importer.as_str()) {
                linked.insert(c);
            }
        }
    }
    let drawn = |f: &&FileChange| linked.contains(f.path.as_str()) || r.findings.iter().any(|x| x.file == f.path);
    if files.iter().any(drawn) {
        files.retain(drawn);
    }
    files.truncate(max_cards);
    let hidden_cards = r.files.len() - files.len();

    let cards: Vec<Card> = files
        .iter()
        .map(|f| {
            let issues: Vec<(usize, Severity)> = r
                .findings
                .iter()
                .enumerate()
                .filter(|(_, x)| x.file == f.path)
                .map(|(i, x)| (i + 1, x.severity))
                .collect();
            let alarm = issues.iter().map(|(_, s)| *s).filter(|s| *s <= Severity::High).min();
            Card { file: f, issues, alarm }
        })
        .collect();

    let index: BTreeMap<&str, usize> = cards.iter().enumerate().map(|(i, c)| (c.file.path.as_str(), i)).collect();
    let mut per_dep: BTreeMap<&str, Vec<(usize, Vec<String>, bool)>> = BTreeMap::new();
    let mut inner = Vec::new();
    for (ci, c) in cards.iter().enumerate() {
        let f = c.file;
        let names: BTreeSet<&str> = f
            .head_parsed
            .symbols
            .iter()
            .chain(&f.base_parsed.symbols)
            .map(|s| s.name.as_str())
            .collect();
        for importer in r.graph.rdeps.get(&f.path).into_iter().flatten() {
            if let Some(&to) = index.get(importer.as_str()) {
                inner.push((ci, to));
                continue;
            }
            if changed.contains(importer.as_str()) {
                continue;
            }
            let content = r.graph.nodes.get(importer).map_or("", |n| n.content.as_str());
            let uses: Vec<String> = names
                .iter()
                .filter(|n| graph::mentions(content, n.rsplit([':', '.']).next().unwrap_or(n)))
                .map(|n| n.to_string())
                .collect();
            let broken = f
                .deltas
                .iter()
                .any(|d| matches!(d.change, Change::Deleted | Change::SignatureChanged) && uses.contains(&d.name));
            per_dep.entry(importer.as_str()).or_default().push((ci, uses, broken));
        }
    }

    // Broken dependents first, then the most connected.
    let mut deps: Vec<(&str, Vec<(usize, Vec<String>, bool)>)> = per_dep.into_iter().collect();
    deps.sort_by_key(|(path, links)| (!links.iter().any(|l| l.2), std::cmp::Reverse(links.len()), *path));
    deps.truncate(max_dependents);

    let mut dependents = Vec::new();
    let mut links = Vec::new();
    for (to, (path, ls)) in deps.into_iter().enumerate() {
        let mut uses: Vec<String> = ls.iter().flat_map(|l| l.1.clone()).collect();
        uses.sort();
        uses.dedup();
        let broken = ls.iter().any(|l| l.2);
        for (from, symbols, b) in ls {
            links.push(Link { from, to, symbols, broken: b });
        }
        dependents.push(Dependent { path: path.to_string(), uses, broken });
    }
    // Everything the change reaches that is not drawn: dependents past the limit, files that
    // import only through another dependent, and importers of cards past the limit. Drawn plus
    // hidden always equals the count in the headline.
    let hidden_dependents = r.blast.len().saturating_sub(dependents.len());
    View { cards, dependents, links, inner, hidden_cards, hidden_dependents }
}

/// One plain-English line: what the reviewer should worry about.
pub fn headline(r: &Report) -> String {
    const PHRASES: [(&str, &str, &str); 10] = [
        ("breaking-change", "breaking change", "breaking changes"),
        ("secret", "leaked secret", "leaked secrets"),
        ("unauth-route", "unprotected route", "unprotected routes"),
        ("dangerous-sink", "dangerous call", "dangerous calls"),
        ("destructive-migration", "destructive migration", "destructive migrations"),
        ("circular-import", "import cycle", "import cycles"),
        ("untested-blast-radius", "wide change without tests", "wide changes without tests"),
        ("new-dependency", "new package to vet", "new packages to vet"),
        ("policy-change", "policy change", "policy changes"),
        ("no-tests", "no test changes", "no test changes"),
    ];
    // Order by the most severe finding in each category.
    let mut seen: Vec<(Severity, usize, String)> = Vec::new();
    for (i, (cat, one, many)) in PHRASES.iter().enumerate() {
        let hits: Vec<Severity> = r.findings.iter().filter(|f| f.category == *cat).map(|f| f.severity).collect();
        if let Some(worst) = hits.iter().min() {
            let n = hits.len();
            let text = if *cat == "no-tests" { one.to_string() } else { format!("{n} {}", if n == 1 { one } else { many }) };
            seen.push((*worst, i, text));
        }
    }
    seen.sort();
    if seen.is_empty() {
        return "No issues found".to_string();
    }
    seen.into_iter().take(4).map(|s| s.2).collect::<Vec<_>>().join(" · ")
}

/// What happened to a symbol, in words.
pub fn change_words(d: &SymbolDelta) -> String {
    if let Some(to) = &d.renamed {
        return format!("renamed to {to}");
    }
    let words = match (d.change, &d.moved) {
        (Change::Deleted, Some(to)) => return format!("moved to {to}"),
        (Change::Added, Some(from)) => return format!("moved from {from}"),
        (Change::Added, None) => "added".to_string(),
        (Change::Modified, _) => "changed".into(),
        (Change::SignatureChanged, _) => format!("now {}", short_params(&d.new_sig)),
        (Change::Deleted, None) => "removed".into(),
    };
    match &d.moved {
        Some(from) => format!("{words}, moved from {from}"),
        None => words,
    }
}

/// `60000 vendored or generated files not read (node_modules/ 59800, dist/ 200)`: the changed
/// files refract counted without opening, or `None` when there are none.
pub fn vendored_note(r: &Report) -> Option<String> {
    let total: usize = r.vendored.values().sum();
    if total == 0 {
        return None;
    }
    let mut dirs: Vec<String> = r.vendored.iter().take(3).map(|(d, n)| format!("{d}/ {n}")).collect();
    if r.vendored.len() > 3 {
        dirs.push(format!("+{}", plural(r.vendored.len() - 3, "more directory", "more directories")));
    }
    Some(format!("{} not read ({})", plural(total, "vendored or generated file", "vendored or generated files"), dirs.join(", ")))
}

/// Documents and assets of one directory are one line of a file list once there are this many.
const FOLD: usize = 4;

/// A line of a file list.
pub enum Row<'a> {
    File(&'a FileChange),
    /// The documents and assets with one status in one directory, none of them with an issue.
    Folded { dir: String, status: Status, files: usize, added: usize, removed: usize },
}

/// `files` as list rows, in order, with each directory's documents and assets folded into the
/// row of the first one. A vendored logo set is one line, not thirty.
pub fn rows<'a>(r: &Report, files: &[&'a FileChange]) -> Vec<Row<'a>> {
    let dir = |f: &FileChange| f.path.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
    let foldable = |f: &FileChange| f.layer == Layer::Docs && !r.findings.iter().any(|x| x.file == f.path);
    let mut groups: BTreeMap<(String, &str), Vec<&FileChange>> = BTreeMap::new();
    for f in files.iter().filter(|f| foldable(f)) {
        groups.entry((dir(f), f.status.letter())).or_default().push(f);
    }
    let mut out = Vec::new();
    for f in files {
        match groups.get(&(dir(f), f.status.letter())).filter(|g| foldable(f) && g.len() >= FOLD) {
            Some(g) if g[0].path == f.path => out.push(Row::Folded {
                dir: dir(f),
                status: f.status,
                files: g.len(),
                added: g.iter().map(|f| f.added.len()).sum(),
                removed: g.iter().map(|f| f.removed).sum(),
            }),
            Some(_) => {}
            None => out.push(Row::File(f)),
        }
    }
    out
}

pub fn status_word(s: Status) -> &'static str {
    match s {
        Status::Added => "NEW",
        Status::Modified => "EDITED",
        Status::Deleted => "DELETED",
        Status::Renamed => "RENAMED",
    }
}

pub fn sev_color(s: Severity) -> &'static str {
    match s {
        Severity::Critical => "#ef4444",
        Severity::High => "#f97316",
        Severity::Medium => "#f59e0b",
        Severity::Info => "#3b82f6",
    }
}

pub fn basename(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

pub fn dirname(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}

pub fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `1 file depends on this`, `3 files depend on this`.
pub fn depend(n: usize, noun: &str, object: &str) -> String {
    if n == 1 {
        format!("1 {noun} depends on {object}")
    } else {
        format!("{n} {noun}s depend on {object}")
    }
}

/// `file:line`, `file` for file-level findings, or nothing.
pub fn location(f: &crate::checks::Finding) -> String {
    match (f.file.as_str(), f.line) {
        ("", _) => String::new(),
        (file, 0) => file.to_string(),
        (file, line) => format!("{file}:{line}"),
    }
}

/// Drops the backticks used for inline code in finding messages.
pub fn plain(s: &str) -> String {
    s.replace('`', "")
}

pub fn xml(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            c => o.push(c),
        }
    }
    o
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        format!("{}…", s.chars().take(max.saturating_sub(1)).collect::<String>())
    } else {
        s.to_string()
    }
}
