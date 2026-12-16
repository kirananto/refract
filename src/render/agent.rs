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
const MAX_DIFF_LINES: usize = 300;
const MAX_ISSUES: usize = 30;
/// Categories whose evidence line is worth printing even when the file's hunks are shown.
const EVIDENCE_ALWAYS: [&str; 2] = ["breaking-change", "secret"];

pub fn render(r: &Report) -> String {
    let focus: BTreeSet<&str> = r.files.iter().filter(|f| is_focus(r, f)).map(|f| f.path.as_str()).collect();
    let mut body = String::new();

    if !r.findings.is_empty() {
        body.push_str("\nISSUES (most severe first; check each in the code)\n");
        for (i, f) in r.findings.iter().enumerate().take(MAX_ISSUES) {
            let at = match (f.file.as_str(), f.line) {
                ("", _) => String::new(),
                (file, 0) => format!(" {file}"),
                (file, line) => format!(" {file}:{line}"),
            };
            let _ = writeln!(body, "#{} {} {}{at} {}", i + 1, f.severity.name().to_uppercase(), f.category, plain(&f.message));
            let show = !f.evidence.is_empty()
                && f.category != "untested-blast-radius"
                && (EVIDENCE_ALWAYS.contains(&f.category) || !focus.contains(f.file.as_str()));
            if show {
                let _ = writeln!(body, "  > {}", f.evidence);
            }
        }
        if r.findings.len() > MAX_ISSUES {
            let _ = writeln!(body, "(+{} more issues)", r.findings.len() - MAX_ISSUES);
        }
    }
    if !r.accepted.is_empty() {
        body.push_str("\nACCEPTED (suppressed; not counted in risk; mention only if the reason looks wrong)\n");
        for (f, why) in &r.accepted {
            let _ = writeln!(body, "- {} {} {} ({why})", f.severity.name().to_uppercase(), f.category, super::location(f));
        }
    }

    body.push_str("\nFILES\n");
    for f in &r.files {
        let symbols: Vec<String> = f.deltas.iter().take(10).map(delta).collect();
        let what = if symbols.is_empty() { format!("+{}/-{} lines", f.added.len(), f.removed) } else { symbols.join(" ") };
        let more = if f.deltas.len() > 10 { format!(" +{} more", f.deltas.len() - 10) } else { String::new() };
        let deps = if f.impacted.is_empty() { String::new() } else { format!(" | {}", super::plural(f.impacted.len(), "dependent", "dependents")) };
        let nums: Vec<String> =
            r.findings.iter().enumerate().filter(|(_, x)| x.file == f.path).map(|(i, _)| format!("#{}", i + 1)).collect();
        let issues = if nums.is_empty() { String::new() } else { format!(" | {}", nums.join(" ")) };
        let tests = test_hint(r, f);
        let _ = writeln!(body, "{} {} {} {what}{more}{deps}{tests}{issues}", f.status.letter(), f.path, layer(f.layer));
    }

    let (diff, skipped_ws) = hunks(r, &focus);
    if !diff.is_empty() {
        let ws = if skipped_ws > 0 { format!("; {skipped_ws} whitespace-only hunks dropped") } else { String::new() };
        let _ = write!(body, "\nDIFF (risky files only, no context lines{ws})\n{diff}");
    }
    let rest: Vec<String> = r
        .files
        .iter()
        .filter(|f| !focus.contains(f.path.as_str()) && (f.added.len() + f.removed) > 0)
        .map(|f| format!("{} +{}/-{}", f.path, f.added.len(), f.removed))
        .collect();
    if !rest.is_empty() {
        let cmd = if r.head == "working tree" { format!("git diff {}", r.base) } else { format!("git diff {}...{}", r.base, r.head) };
        let _ = writeln!(body, "\nNOT SHOWN (summarized above; read with `{cmd} -- <path>`): {}", rest.join(", "));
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
    head.push_str("key: A/M/D/R file status; symbols +added ~changed !signature-changed -removed; #n = issue\n");
    let tokens = (head.len() + body.len() + 60) / 4;
    let _ = writeln!(head, "size: ~{tokens} tokens; the full diff is ~{} tokens", r.diff_bytes / 4);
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
fn hunks(r: &Report, focus: &BTreeSet<&str>) -> (String, usize) {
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
            if total >= MAX_DIFF_LINES {
                break;
            }
            let _ = writeln!(out, "@@ {}:{start}", f.path);
            let mut n = *start;
            for l in chunk {
                if lines >= MAX_FILE_LINES || total >= MAX_DIFF_LINES {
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
                            let _ = writeln!(out, "+{masked}");
                        }
                        None => {
                            let _ = writeln!(out, "+{code}");
                        }
                    }
                    n += 1;
                } else {
                    let _ = writeln!(out, "{l}");
                }
                lines += 1;
                total += 1;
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
    match d.change {
        Change::SignatureChanged => format!("!{}{}->{}", d.name, short_params(&d.old_sig), short_params(&d.new_sig)),
        _ => d.label(),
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
