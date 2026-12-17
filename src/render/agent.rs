//! A plain-text review brief for AI agents, meant to replace reading the full diff.
//!
//! It carries the issues (with the exact caller line for breaking changes), one line per
//! changed file, and verbatim zero-context hunks only for the risky files. Everything else is
//! summarized, so the agent opens a file only when the brief is not enough.

use std::collections::BTreeSet;
use std::fmt::Write;

use super::plain;
use crate::checks::Severity;
use crate::git::Status;
use crate::graph::Layer;
use crate::parser::{short_params, Change};
use crate::report::{FileChange, Report};

const MAX_FILE_LINES: usize = 60;

/// What the brief includes. `--budget` walks `LADDER` until the brief fits.
#[derive(Clone, Copy)]
struct Limits {
    diff_lines: usize,
    evidence: bool,
    /// List every changed file, or only those with issues or breaking symbol changes.
    all_files: bool,
    issues: usize,
}

const FULL: Limits = Limits { diff_lines: 300, evidence: true, all_files: true, issues: 30 };

/// Least valuable first: diff lines (the agent can read them with `git diff`), evidence
/// lines, file lines without issues, then the least severe issues.
const LADDER: [Limits; 9] = [
    FULL,
    Limits { diff_lines: 150, ..FULL },
    Limits { diff_lines: 60, ..FULL },
    Limits { diff_lines: 0, ..FULL },
    Limits { diff_lines: 0, evidence: false, ..FULL },
    Limits { diff_lines: 0, evidence: false, all_files: false, ..FULL },
    Limits { diff_lines: 0, evidence: false, all_files: false, issues: 15 },
    Limits { diff_lines: 0, evidence: false, all_files: false, issues: 8 },
    Limits { diff_lines: 0, evidence: false, all_files: false, issues: 3 },
];
/// Categories whose evidence line is worth printing even when the file's hunks are shown.
const EVIDENCE_ALWAYS: [&str; 2] = ["breaking-change", "secret"];

/// The brief; with a token `budget`, the fullest version that fits, saying what was cut.
pub fn render(r: &Report, budget: Option<usize>) -> String {
    let Some(budget) = budget else { return render_with(r, FULL, "") };
    let mut out = String::new();
    for limits in LADDER {
        let cuts = limits.cuts();
        let note = if cuts.is_empty() { String::new() } else { format!("budget: {budget} tokens; cut: {}\n", cuts.join(", ")) };
        out = render_with(r, limits, &note);
        // The estimate (four characters per token) runs low for code, which tokenizes
        // closer to 3.3: keep a 10% margin so the brief fits a real tokenizer's count.
        if tokens(&out) * 10 <= budget * 9 {
            return out;
        }
    }
    // Even the shortest brief is over: say so rather than truncate mid-line.
    out.replacen(&format!("budget: {budget} tokens;"), &format!("budget: {budget} tokens (over: this is the shortest brief);"), 1)
}

impl Limits {
    /// What these limits leave out compared to the full brief.
    fn cuts(self) -> Vec<String> {
        let mut out = Vec::new();
        match self.diff_lines {
            0 => out.push("diff".to_string()),
            n if n < FULL.diff_lines => out.push(format!("diff to {n} lines")),
            _ => {}
        }
        if !self.evidence {
            out.push("evidence".to_string());
        }
        if !self.all_files {
            out.push("files without issues".to_string());
        }
        if self.issues < FULL.issues {
            out.push(format!("issues past #{}", self.issues));
        }
        out
    }
}

/// The brief's size estimate: about four characters per token.
fn tokens(text: &str) -> usize {
    text.len() / 4
}

fn render_with(r: &Report, limits: Limits, note: &str) -> String {
    let focus: BTreeSet<&str> = if limits.diff_lines == 0 {
        BTreeSet::new()
    } else {
        r.files.iter().filter(|f| is_focus(r, f)).map(|f| f.path.as_str()).collect()
    };
    let mut body = String::new();

    if !r.findings.is_empty() {
        body.push_str("\nISSUES (most severe first; check each in the code)\n");
        for (i, f) in r.findings.iter().enumerate().take(limits.issues) {
            let at = match (f.file.as_str(), f.line) {
                ("", _) => String::new(),
                (file, 0) => format!(" {file}"),
                (file, line) => format!(" {file}:{line}"),
            };
            let _ = writeln!(body, "#{} {} {}{at} {}", i + 1, f.severity.name().to_uppercase(), f.category, plain(&f.message));
            let show = limits.evidence
                && !f.evidence.is_empty()
                && f.category != "untested-blast-radius"
                && (EVIDENCE_ALWAYS.contains(&f.category) || !focus.contains(f.file.as_str()));
            if show {
                let _ = writeln!(body, "  > {}", f.evidence);
            }
        }
        if r.findings.len() > limits.issues {
            let _ = writeln!(body, "(+{} more issues)", r.findings.len() - limits.issues);
        }
    }
    if !r.accepted.is_empty() {
        body.push_str("\nACCEPTED (suppressed; not counted in risk; mention only if the reason looks wrong)\n");
        for (f, why) in &r.accepted {
            let _ = writeln!(body, "- {} {} {} ({why})", f.severity.name().to_uppercase(), f.category, super::location(f));
        }
    }

    body.push_str("\nFILES\n");
    let listed = |f: &&FileChange| {
        limits.all_files
            || r.findings.iter().take(limits.issues).any(|x| x.file == f.path)
            || f.deltas.iter().any(|d| matches!(d.change, Change::Deleted | Change::SignatureChanged))
    };
    let unlisted = r.files.iter().filter(|f| !listed(f)).count();
    let shown: Vec<&FileChange> = r.files.iter().filter(listed).collect();
    for row in super::rows(r, &shown) {
        let f = match row {
            super::Row::File(f) => f,
            super::Row::Folded { dir, status, files, added, removed } => {
                let _ = writeln!(body, "{} {dir} {} {files} files +{added}/-{removed}", status.letter(), layer(Layer::Docs));
                continue;
            }
        };
        let symbols: String = f.deltas.iter().take(10).map(|d| format!(" {}", delta(d))).collect();
        let more = if f.deltas.len() > 10 { format!(" +{} more", f.deltas.len() - 10) } else { String::new() };
        let deps = if f.impacted.is_empty() { String::new() } else { format!(" | {}", super::plural(f.impacted.len(), "dependent", "dependents")) };
        let nums: Vec<String> =
            r.findings.iter().enumerate().filter(|(_, x)| x.file == f.path).map(|(i, _)| format!("#{}", i + 1)).collect();
        let issues = if nums.is_empty() { String::new() } else { format!(" | {}", nums.join(" ")) };
        let tests = test_hint(r, f);
        let size = if f.binary() { "binary".to_string() } else { format!("+{}/-{}", f.added.len(), f.removed) };
        let _ = writeln!(body, "{} {} {} {size}{symbols}{more}{deps}{tests}{issues}", f.status.letter(), f.path, layer(f.layer));
    }
    if unlisted > 0 {
        let _ = writeln!(body, "(+{} without issues not listed)", super::plural(unlisted, "file", "files"));
    }

    let (diff, skipped_ws) = hunks(r, &focus, limits.diff_lines);
    if !diff.is_empty() {
        let ws = if skipped_ws > 0 { format!("; {skipped_ws} whitespace-only hunks dropped") } else { String::new() };
        let _ = write!(body, "\nDIFF (risky files only, no context lines{ws})\n{diff}");
    }
    // `FILES` has each file's size, so this says how many have no hunk above, not which.
    let shown = |f: &&FileChange| format!("\n{diff}").contains(&format!("\n@@ {}:", f.path));
    let rest = r.files.iter().filter(|f| f.added.len() + f.removed > 0 && !shown(f)).count();
    if rest > 0 {
        let cmd = if r.head == "working tree" { format!("git diff {}", r.base) } else { format!("git diff {}...{}", r.base, r.head) };
        let what = if diff.is_empty() { "every hunk; read a file's".to_string() } else { format!("the hunks of {}; read one", super::plural(rest, "other file", "other files")) };
        let _ = writeln!(body, "\nNOT SHOWN ({what} with `{cmd} -- <path>`)");
    }

    let (adds, dels) = r.files.iter().fold((0, 0), |(a, d), f| (a + f.added.len(), d + f.removed));
    let tests = if r.tests_touched {
        format!("{} test files changed", r.files.iter().filter(|f| f.layer == Layer::Tests).count())
    } else {
        "no test files changed".to_string()
    };
    let mut head = String::new();
    let _ = writeln!(head, "REFRACT BRIEF {}..{} risk={}", r.base, r.head, r.risk.name());
    let _ = writeln!(head, "{} files +{adds}/-{dels} | {} unchanged dependents | {tests}", r.files.len(), r.blast.len());
    if let Some(v) = super::vendored_note(r) {
        let _ = writeln!(head, "also: {v}");
    }
    head.push_str("key: A/M/D/R file status; +n/-n lines; symbols +added ~changed !signature-changed -removed; #n = issue\n");
    head.push_str(note);
    let size = (head.len() + body.len() + 60) / 4;
    let _ = writeln!(head, "size: ~{size} tokens; the full diff is ~{} tokens", r.diff_bytes / 4);
    head + &body
}

/// Files whose hunks an agent should read: anything with a Critical/High issue, a removed or
/// re-signed export, server routes, or code in the auth or data layers. Tests and lockfiles never are.
fn is_focus(r: &Report, f: &FileChange) -> bool {
    if f.layer == Layer::Tests || f.status == Status::Deleted || is_generated(&f.path) {
        return false;
    }
    r.findings.iter().any(|x| x.file == f.path && x.severity <= Severity::High && x.category != "new-dependency")
        || f.deltas.iter().any(|d| matches!(d.change, Change::Deleted | Change::SignatureChanged))
        || matches!(f.layer, Layer::Auth | Layer::Data)
        || !f.head_parsed.routes.is_empty()
}

fn is_generated(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    file.ends_with(".lock") || file.ends_with(".sum") || file.contains("-lock.") || file.contains(".min.") || file.ends_with(".snap")
}

/// Zero-context hunks for the focus files, with secrets masked and whitespace-only hunks dropped.
fn hunks(r: &Report, focus: &BTreeSet<&str>, max_lines: usize) -> (String, usize) {
    let mut out = String::new();
    let (mut total, mut skipped_ws) = (0, 0);
    for f in r.files.iter().filter(|f| focus.contains(f.path.as_str())) {
        let secrets: Vec<(usize, &str)> =
            r.findings.iter().filter(|x| x.file == f.path && x.category == "secret").map(|x| (x.line, x.evidence.as_str())).collect();
        let mut lines = 0;
        for (start, chunk) in &f.chunks {
            if whitespace_only(chunk) {
                skipped_ws += 1;
                continue;
            }
            if total >= max_lines {
                break;
            }
            // Written under its header only if a line of it is: none is once the file's cap is reached.
            let mut shown = String::new();
            let mut n = *start;
            for l in chunk {
                if lines >= MAX_FILE_LINES || total >= max_lines {
                    break;
                }
                // Blank lines carry no review signal.
                if l[1..].trim().is_empty() {
                    n += usize::from(l.starts_with('+'));
                    continue;
                }
                if let Some(code) = l.strip_prefix('+') {
                    match secrets.iter().find(|(line, _)| *line == n) {
                        Some((_, masked)) => {
                            let _ = writeln!(shown, "+{masked}");
                        }
                        None => {
                            let _ = writeln!(shown, "+{code}");
                        }
                    }
                    n += 1;
                } else {
                    let _ = writeln!(shown, "{l}");
                }
                lines += 1;
                total += 1;
            }
            if !shown.is_empty() {
                let _ = write!(out, "@@ {}:{start}\n{shown}", f.path);
            }
        }
        let size: usize = f.chunks.iter().map(|(_, c)| c.len()).sum();
        if lines < size && lines > 0 {
            let _ = writeln!(out, "… {} more lines in {}", size - lines, f.path);
        }
    }
    (out, skipped_ws)
}

fn whitespace_only(chunk: &[String]) -> bool {
    let side = |p: char| -> Vec<String> {
        chunk
            .iter()
            .filter_map(|l| l.strip_prefix(p))
            .map(|l| l.split_whitespace().collect::<String>())
            .filter(|l| !l.is_empty())
            .collect()
    };
    chunk.iter().any(|l| l.starts_with('-')) && side('-') == side('+')
}

fn delta(d: &crate::parser::SymbolDelta) -> String {
    let base = match d.change {
        Change::SignatureChanged => format!("!{}{}->{}", d.name, short_params(&d.old_sig), short_params(&d.new_sig)),
        _ => d.label(),
    };
    if let Some(to) = &d.renamed {
        return format!("{base}(renamed to {to})");
    }
    match (&d.moved, d.change) {
        (Some(to), Change::Deleted) => format!("{base}(moved to {to})"),
        (Some(from), _) => format!("{base}(moved from {from})"),
        _ => base,
    }
}

fn layer(l: Layer) -> &'static str {
    match l {
        Layer::Api => "[api]",
        Layer::Auth => "[auth]",
        Layer::Data => "[data]",
        Layer::Core => "[core]",
        Layer::Infra => "[config]",
        Layer::Tests => "[test]",
        Layer::Docs => "[docs]",
    }
}

/// ` | tests: a.test.ts (updated) | untested: f, g`: test files that use the changed symbols,
/// marked when this change updated them, and the changed symbols no test uses.
pub fn test_hint(r: &Report, f: &FileChange) -> String {
    let mut o = String::new();
    if !f.tests.is_empty() {
        let names: Vec<String> = f
            .tests
            .iter()
            .take(3)
            .map(|t| {
                if t == &f.path {
                    return "in this file".to_string();
                }
                let updated = r.files.iter().any(|c| &c.path == t);
                format!("{}{}", super::basename(t), if updated { " (updated)" } else { "" })
            })
            .collect();
        let more = if f.tests.len() > 3 { format!(" +{}", f.tests.len() - 3) } else { String::new() };
        let _ = write!(o, " | tests: {}{more}", names.join(", "));
    }
    if !f.untested.is_empty() {
        let more = if f.untested.len() > 4 { format!(" +{}", f.untested.len() - 4) } else { String::new() };
        let _ = write!(o, " | untested: {}{more}", f.untested.iter().take(4).cloned().collect::<Vec<_>>().join(", "));
    }
    o
}
