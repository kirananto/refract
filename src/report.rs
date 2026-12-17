//! Turns a git diff into a `Report`: changed files, symbol deltas, blast radius and findings.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::checks::{self, Finding, Risk, Severity};
use crate::git::{self, Status};
use crate::graph::{self, Graph, Layer};
use crate::parser::{self, Change, Lang, Parsed, SymbolDelta};
use crate::suppress;

/// Changes reaching at least this many downstream files count as high blast radius.
pub const HIGH_BLAST: usize = 5;

/// Below this share of test files among source files, changed functions are not marked untested.
const TESTED_REPO_SHARE: f64 = 0.10;

pub struct FileChange {
    pub path: String,
    pub status: Status,
    pub layer: Layer,
    pub base: Option<String>,
    pub head: Option<String>,
    pub base_parsed: Parsed,
    pub head_parsed: Parsed,
    /// Added lines with their line number in the head version.
    pub added: Vec<(usize, String)>,
    pub removed: usize,
    /// Zero-context hunks: first line in the head version, then raw `-`/`+` lines.
    pub chunks: Vec<(usize, Vec<String>)>,
    pub deltas: Vec<SymbolDelta>,
    /// Files that transitively import this one.
    pub impacted: Vec<String>,
    /// Test files that use a changed (added, modified or re-signed) function of this file.
    pub tests: Vec<String>,
    /// Changed functions and methods that no test file uses.
    pub untested: Vec<String>,
}

impl FileChange {
    /// No text on the side that exists: a binary (or oversized) file, which has no lines to count.
    pub fn binary(&self) -> bool {
        let side = if self.status == Status::Deleted { &self.base } else { &self.head };
        side.is_none() && self.added.is_empty() && self.removed == 0
    }
}

pub struct Report {
    pub base: String,
    pub head: String,
    pub files: Vec<FileChange>,
    pub findings: Vec<Finding>,
    /// Findings accepted by a `refract-ignore` comment or `.refract`, with the reason.
    /// They do not count toward the risk or `--fail-on`.
    pub accepted: Vec<(Finding, String)>,
    pub risk: Risk,
    /// Changed files in vendored or generated directories, counted per directory
    /// (`web/node_modules` → 60000). They are not read and not in `files`.
    pub vendored: BTreeMap<String, usize>,
    pub tests_touched: bool,
    /// Unchanged files reached by the change.
    pub blast: Vec<String>,
    /// Size of the plain `git diff`, for comparing against the brief.
    pub diff_bytes: usize,
    pub graph: Graph,
}

impl Report {
    pub fn count(&self, s: Severity) -> usize {
        self.findings.iter().filter(|f| f.severity == s).count()
    }
}

pub fn analyze(root: &Path, base_ref: &str, head_ref: Option<&str>) -> Result<Report, String> {
    let fork = git::merge_base(root, base_ref, head_ref.unwrap_or("HEAD"))?;
    let source = git::Source::for_head(root, head_ref);
    // Independent git calls run side by side; the file list and diff size are only needed later.
    let (changed, hunks, paths, diff_bytes) = std::thread::scope(|s| {
        let hunks = s.spawn(|| git::hunks(root, &fork, head_ref));
        let paths = s.spawn(|| git::list_files(root, source));
        let diff_bytes = s.spawn(|| git::diff_bytes(root, &fork, head_ref));
        let changed = git::changed_files(root, &fork, head_ref);
        (changed, hunks.join().expect("git thread"), paths.join().expect("git thread"), diff_bytes.join().expect("git thread"))
    });
    let (mut changed, mut hunks) = (changed?, hunks?);
    // Vendored and generated files are counted, not read: a commit that vendors a package can
    // touch tens of thousands of them.
    let mut vendored: BTreeMap<String, usize> = BTreeMap::new();
    changed.retain(|c| match graph::vendored_dir(&c.path) {
        Some(dir) => {
            *vendored.entry(dir.to_string()).or_default() += 1;
            false
        }
        None => true,
    });

    // All base and head versions in one `git cat-file` (the working tree is read from disk).
    let mut specs = Vec::new();
    for c in &changed {
        if c.status != Status::Added {
            specs.push(format!("{fork}:{}", c.old_path.as_deref().unwrap_or(&c.path)));
        }
        if let (Some(h), true) = (head_ref, c.status != Status::Deleted) {
            specs.push(format!("{h}:{}", c.path));
        }
    }
    let mut blobs = git::cat_files(root, &specs).into_iter();

    let mut overrides = BTreeMap::new();
    let mut files = Vec::new();
    for c in changed {
        let base_path = c.old_path.as_deref().unwrap_or(&c.path);
        let base = if c.status == Status::Added { None } else { blobs.next().flatten() };
        let head = match (c.status, head_ref) {
            (Status::Deleted, _) => None,
            (_, Some(_)) => blobs.next().flatten(),
            (_, None) => graph::read_text(&root.join(&c.path)),
        };
        let (added, removed, chunks) = match hunks.remove(&c.path) {
            Some(h) => (h.added, h.removed, h.chunks),
            // Untracked files have no hunks: every line is new.
            None if c.status == Status::Added => {
                let text = head.as_deref().unwrap_or("");
                let added: Vec<(usize, String)> = text.lines().enumerate().map(|(i, l)| (i + 1, l.to_string())).collect();
                let chunk = added.iter().map(|(_, l)| format!("+{l}")).collect();
                (added, 0, vec![(1, chunk)])
            }
            None => (Vec::new(), 0, Vec::new()),
        };
        if let Some(text) = head.as_ref().or(base.as_ref()) {
            overrides.insert(c.path.clone(), text.clone());
        }
        let parse = |text: &Option<String>, path: &str| match (Lang::of(path), text) {
            (Some(lang), Some(t)) => parser::parse(lang, path, t),
            _ => Parsed::default(),
        };
        let base_parsed = parse(&base, base_path);
        let head_parsed = parse(&head, &c.path);
        let deltas = parser::diff_symbols(&base_parsed, &head_parsed);
        let layer = graph::classify(&c.path, if head.is_some() { &head_parsed } else { &base_parsed });
        files.push(FileChange {
            path: c.path,
            status: c.status,
            layer,
            base,
            head,
            base_parsed,
            head_parsed,
            added,
            removed,
            chunks,
            deltas,
            impacted: Vec::new(),
            tests: Vec::new(),
            untested: Vec::new(),
        });
    }

    mark_moves(&mut files);
    let graph = Graph::build(root, source, paths, &overrides);
    // "Untested" only says something where the codebase does test: in a repo with almost
    // no tests it would be on every line.
    let tested_repo = graph.test_share() >= TESTED_REPO_SHARE;
    for f in &mut files {
        f.impacted = graph.impacted(&f.path);
        (f.tests, f.untested) = test_hints(f, &graph);
        if !tested_repo {
            f.untested.clear();
        }
    }
    let changed_paths: BTreeSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
    let blast: BTreeSet<String> =
        files.iter().flat_map(|f| &f.impacted).filter(|p| !changed_paths.contains(p.as_str())).cloned().collect();
    let tests_touched = files.iter().any(|f| f.layer == Layer::Tests);
    let base_deps: Vec<_> = files.iter().map(|f| (f.path.clone(), graph.resolve_at_load(&f.path, &f.base_parsed))).collect();
    let cycles = graph.new_cycles(&base_deps);

    // Rails routes are guarded in their controllers: read the ones new routes name.
    let mut wanted: BTreeSet<String> = BTreeSet::new();
    for f in files.iter().filter(|f| f.path.ends_with("routes.rb")) {
        for r in &f.head_parsed.routes {
            if let Some((ctrl, _)) = checks::rails_target(r) {
                wanted.insert(ctrl);
                wanted.insert(checks::RAILS_APP_CONTROLLER.to_string());
            }
        }
    }
    let mut extra = BTreeMap::new();
    let wanted: Vec<String> = wanted.into_iter().collect();
    let texts: Vec<Option<String>> = match head_ref {
        Some(h) => git::cat_files(root, &wanted.iter().map(|p| format!("{h}:{p}")).collect::<Vec<_>>()),
        None => wanted.iter().map(|p| graph::read_text(&root.join(p))).collect(),
    };
    for (p, t) in wanted.into_iter().zip(texts) {
        if let Some(t) = t {
            extra.insert(p, t);
        }
    }
    // `.refract` comes from the base branch (its tip, so policy updates apply to open pull
    // requests), never from the change itself: a pull request cannot silence its own findings.
    let config = match git::cat_files(root, &[format!("{base_ref}:.refract")]).pop().flatten() {
        Some(text) => suppress::Config::parse(&text)?,
        None => suppress::Config::default(),
    };
    let mut findings = checks::run(&files, &graph, &cycles, tests_touched, &extra, &config.auth);
    let accepted;
    (findings, accepted) = suppress::apply(findings, &files, &config);
    // Added after the policy is applied, so a policy cannot hide its own replacement.
    findings.extend(files.iter().find(|f| f.path == ".refract").map(policy_change));
    findings.sort_by(|a, b| (a.severity, &a.file, a.line, a.category).cmp(&(b.severity, &b.file, b.line, b.category)));
    let risk = checks::risk(&findings);

    Ok(Report {
        base: base_ref.to_string(),
        head: head_ref.unwrap_or("working tree").to_string(),
        files,
        findings,
        accepted,
        risk,
        vendored,
        tests_touched,
        blast: blast.into_iter().collect(),
        diff_bytes,
        graph,
    })
}

/// A pull request that edits `.refract` is still judged by the base branch's copy. Say so, and
/// catch a mistake in the new one before it is merged and every later run fails on it.
fn policy_change(f: &FileChange) -> Finding {
    let (severity, message) = match f.head.as_deref().map(suppress::Config::parse) {
        Some(Err(e)) => (Severity::High, format!("`.refract` has an error and refract will fail on every pull request once this merges: {e}")),
        Some(Ok(_)) => (Severity::Info, "`.refract` changed: this pull request is judged by the base branch's policy; the new one applies after merge".to_string()),
        None => (Severity::Info, "`.refract` removed: its policy still applies to this pull request and stops after merge".to_string()),
    };
    Finding { severity, category: "policy-change", file: f.path.clone(), line: 0, message, evidence: String::new() }
}

/// Which test files use the file's changed functions and methods (by name, among the files that import it
/// directly or transitively), and which changed symbols no test uses. Rust tests in the same
/// file (`#[cfg(test)]`) count too.
fn test_hints(f: &FileChange, graph: &Graph) -> (Vec<String>, Vec<String>) {
    if f.layer == Layer::Tests || f.status == Status::Deleted {
        return (Vec::new(), Vec::new());
    }
    let tests: Vec<(&str, &str)> = f
        .impacted
        .iter()
        .filter_map(|p| graph.nodes.get(p).map(|n| (p.as_str(), n)))
        .filter(|(p, n)| graph::classify(p, &n.parsed) == Layer::Tests)
        .map(|(p, n)| (p, n.content.as_str()))
        .chain(
            f.head
                .as_deref()
                .filter(|_| Lang::of(&f.path) == Some(Lang::Rs))
                .and_then(|h| h.find("#[cfg(test)]").map(|i| (f.path.as_str(), &h[i..]))),
        )
        .collect();
    let (mut used, mut untested) = (BTreeSet::new(), Vec::new());
    // Functions and methods hold the logic tests cover; types and constants are left out.
    for d in f.deltas.iter().filter(|d| d.change != Change::Deleted && matches!(d.kind, "fn" | "method")) {
        let short = d.name.rsplit(['.', ':']).next().unwrap_or(&d.name);
        let users: Vec<&str> = tests.iter().filter(|(_, text)| graph::mentions(text, short)).map(|(p, _)| *p).collect();
        if users.is_empty() {
            untested.push(d.name.clone());
        }
        used.extend(users.into_iter().map(String::from));
    }
    (used.into_iter().collect(), untested)
}

/// A symbol deleted from one changed file and added, with the same name and kind, to exactly
/// one other is a move: both deltas point at the other file. A function whose signature also
/// changed on the way becomes a signature change at its new home.
fn mark_moves(files: &mut [FileChange]) {
    let find = |files: &[FileChange], change: Change| -> Vec<(usize, usize)> {
        files
            .iter()
            .enumerate()
            .flat_map(|(fi, f)| f.deltas.iter().enumerate().filter(|(_, d)| d.change == change && d.renamed.is_none()).map(move |(di, _)| (fi, di)))
            .collect()
    };
    let (deleted, added) = (find(files, Change::Deleted), find(files, Change::Added));
    let same = |files: &[FileChange], a: (usize, usize), b: (usize, usize)| {
        let (x, y) = (&files[a.0].deltas[a.1], &files[b.0].deltas[b.1]);
        a.0 != b.0 && x.name == y.name && x.kind == y.kind
    };
    for &d in &deleted {
        let to: Vec<(usize, usize)> = added.iter().copied().filter(|&a| same(files, d, a)).collect();
        let [a] = to[..] else { continue };
        // Unique both ways: no other file lost a symbol of that name.
        if deleted.iter().filter(|&&o| same(files, o, a)).count() != 1 {
            continue;
        }
        let (from_path, to_path) = (files[d.0].path.clone(), files[a.0].path.clone());
        let old_sig = files[d.0].deltas[d.1].old_sig.clone();
        files[d.0].deltas[d.1].moved = Some(to_path);
        let moved = &mut files[a.0].deltas[a.1];
        moved.moved = Some(from_path);
        let compact = |s: &str| s.split_whitespace().collect::<String>();
        if matches!(moved.kind, "fn" | "method") && compact(&old_sig) != compact(&moved.new_sig) {
            moved.change = Change::SignatureChanged;
            moved.old_sig = old_sig;
        }
    }
}
