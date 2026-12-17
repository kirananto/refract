//! GitHub Markdown: verdict, numbered issues, a Mermaid impact map, and every changed file.

use std::collections::BTreeSet;
use std::fmt::Write;

use super::{basename, change_words, depend, headline, plural, status_word, truncate, view, Card, HOME, MARK, TAGS};
use crate::checks::Severity;
use crate::git::Status;
use crate::graph::Layer;
use crate::parser::{short_params, Change};
use crate::report::{FileChange, Report};

const MAX_CARDS: usize = 12;
const MAX_DEPS: usize = 10;
/// GitHub rejects comments over 65,536 characters; the file list stops short of that.
const MAX_BYTES: usize = 58_000;

pub fn render(r: &Report) -> String {
    let mut o = String::new();
    let _ = writeln!(
        o,
        "<a href=\"{HOME}\"><img src=\"{MARK}\" width=\"20\" height=\"20\" align=\"absmiddle\" alt=\"refract\"></a>&nbsp; **refract** · `{}` → `{}`\n",
        r.base, r.head
    );
    let level = r.risk.name();
    let _ = writeln!(
        o,
        "### <img src=\"{TAGS}/{}.svg\" height=\"20\" align=\"absmiddle\" alt=\"{level}\">&nbsp; {}\n",
        level.to_lowercase(),
        headline(r)
    );
    let (adds, dels) = r.files.iter().fold((0, 0), |(a, d), f| (a + f.added.len(), d + f.removed));
    let tests = if r.tests_touched { "tests changed" } else { "**no tests changed**" };
    let _ = writeln!(
        o,
        "{} changed (+{adds} −{dels}) · {} · {tests}\n",
        plural(r.files.len(), "file", "files"),
        depend(r.blast.len(), "other file", "them"),
    );
    if let Some(v) = super::vendored_note(r) {
        let _ = writeln!(o, "_Also in this change: {v}._\n");
    }
    if r.files.is_empty() {
        o.push_str("No changes.\n");
        return o;
    }

    if !r.findings.is_empty() {
        let counts: Vec<String> = Severity::ALL
            .iter()
            .filter(|s| r.count(**s) > 0)
            .map(|s| format!("{} {}", r.count(*s), s.key()))
            .collect();
        let _ = writeln!(o, "### Issues ({})\n\n| # | Priority | Where | What |\n| --: | :-- | :-- | :-- |", counts.join(" · "));
        for (i, f) in r.findings.iter().enumerate().take(50) {
            let at = match (f.file.as_str(), f.line) {
                ("", _) => "—".to_string(),
                (file, 0) => format!("`{file}`"),
                (file, line) => format!("`{file}:{line}`"),
            };
            let _ = writeln!(o, "| {} | {} | {at} | {} |", i + 1, tag(f.severity), cell(&f.message));
        }
        if r.findings.len() > 50 {
            let _ = writeln!(o, "\n_…and {} more._", r.findings.len() - 50);
        }
        o.push('\n');
    }

    if !r.accepted.is_empty() {
        let _ = writeln!(
            o,
            "<details>\n<summary>{} (not counted in the risk)</summary>\n\n| Priority | Where | What | Accepted by |\n| :-- | :-- | :-- | :-- |",
            plural(r.accepted.len(), "accepted issue", "accepted issues")
        );
        for (f, why) in &r.accepted {
            let _ = writeln!(o, "| {} | `{}` | {} | {} |", tag(f.severity), super::location(f), cell(&f.message), cell(why));
        }
        o.push_str("\n</details>\n\n");
    }

    o.push_str("### Impact map\n\n");
    let unlinked = mermaid(r, &mut o);
    o.push_str("<sub><code>+</code> added · <code>~</code> changed · <code>!</code> new signature · <code>−</code> removed. Arrows point from a changed file to the files that import it; thick red arrows reach callers that were not updated.");
    if !r.findings.is_empty() {
        o.push_str(" Issue numbers refer to the table above.");
    }
    if unlinked > 0 {
        let _ = write!(o, " {} with no link to another file {} only in the list below.", plural(unlinked, "changed file", "changed files"), if unlinked == 1 { "is" } else { "are" });
    }
    o.push_str("</sub>\n\n");

    let layers: Vec<Layer> = Layer::ALL.into_iter().filter(|l| r.files.iter().any(|f| f.layer == *l)).collect();
    let _ = writeln!(o, "<details>\n<summary><b>All {} changed files by layer</b></summary>\n", r.files.len());
    let mut listed = 0;
    for layer in layers {
        if o.len() > MAX_BYTES {
            break;
        }
        let _ = writeln!(o, "#### {}\n", layer.name());
        let in_layer: Vec<&FileChange> = r.files.iter().filter(|f| f.layer == layer).collect();
        for row in super::rows(r, &in_layer) {
            if o.len() > MAX_BYTES {
                break;
            }
            let f = match row {
                super::Row::File(f) => f,
                super::Row::Folded { dir, status, files, added, removed } => {
                    listed += files;
                    let _ = writeln!(o, "- `{dir}` · {files} files · {} · +{added} −{removed} lines", status_word(status).to_lowercase());
                    continue;
                }
            };
            listed += 1;
            let symbols: Vec<String> = f.deltas.iter().take(8).map(|d| format!("`{}` {}", d.name, change_words(d))).collect();
            let what = match symbols.is_empty() {
                true if f.binary() => "binary".to_string(),
                true => format!("+{} −{} lines", f.added.len(), f.removed),
                false => symbols.join(", "),
            };
            let deps = if f.impacted.is_empty() { String::new() } else { format!(" · {}", depend(f.impacted.len(), "file", "it")) };
            let tests = super::agent::test_hint(r, f).replace(" | tests: ", " · tested by ").replace(" | untested: ", " · no test uses ");
            let _ = writeln!(o, "- `{}` · {} · {what}{deps}{tests}", f.path, status_word(f.status).to_lowercase());
        }
        o.push('\n');
    }
    if listed < r.files.len() {
        let _ = writeln!(o, "_…and {} not listed, to keep this comment within GitHub's size limit._\n", plural(r.files.len() - listed, "more file", "more files"));
    }
    o.push_str("</details>\n\n");
    let _ = writeln!(o, "<sub><a href=\"{HOME}\">refract</a> v{} · deterministic static analysis of the diff</sub>", env!("CARGO_PKG_VERSION"));
    o
}

/// Writes the map and returns how many changed files it left out: when some files are linked,
/// one that has no issue and no arrow would only be a box beside the picture.
fn mermaid(r: &Report, o: &mut String) -> usize {
    let v = view(r, MAX_CARDS, MAX_DEPS);
    let linked: BTreeSet<usize> = v.inner.iter().flat_map(|&(a, b)| [a, b]).chain(v.links.iter().map(|l| l.from)).collect();
    let mut drawn: Vec<bool> = v.cards.iter().enumerate().map(|(i, c)| !c.issues.is_empty() || linked.contains(&i)).collect();
    if !drawn.contains(&true) {
        drawn.fill(true);
    }
    // A tint of each stroke and the page's own text colour, so it reads on light and dark.
    o.push_str("```mermaid\nflowchart LR\n");
    o.push_str("  classDef crit fill:#ef4444,fill-opacity:0.14,stroke:#ef4444,stroke-width:2px\n");
    o.push_str("  classDef high fill:#f97316,fill-opacity:0.14,stroke:#f97316,stroke-width:2px\n");
    o.push_str("  classDef added fill:#22c55e,fill-opacity:0.12,stroke:#22c55e,stroke-width:1.5px\n");
    o.push_str("  classDef modified fill:#f59e0b,fill-opacity:0.12,stroke:#f59e0b,stroke-width:1.5px\n");
    o.push_str("  classDef impacted fill:#8b949e,fill-opacity:0.08,stroke:#8b949e,stroke-dasharray:4 3\n");
    o.push_str("  classDef broken fill:#ef4444,fill-opacity:0.14,stroke:#ef4444,stroke-width:2px,stroke-dasharray:4 3\n");

    o.push_str("  subgraph changed[\"Changed in this PR\"]\n");
    for (i, c) in v.cards.iter().enumerate().filter(|(i, _)| drawn[*i]) {
        let _ = writeln!(o, "    c{i}[\"{}\"]", card_label(c));
    }
    if v.hidden_cards > 0 {
        let _ = writeln!(o, "    cmore[\"+{}\"]", plural(v.hidden_cards, "more file", "more files"));
    }
    o.push_str("  end\n");

    if !v.dependents.is_empty() {
        o.push_str("  subgraph deps[\"Depend on them · not changed\"]\n");
        for (i, d) in v.dependents.iter().enumerate() {
            let uses = if d.uses.is_empty() { "imports a changed file".to_string() } else { format!("uses {}", d.uses.join(", ")) };
            let mut label = format!("<b>{}</b><br/>{}", esc(basename(&d.path)), esc(&truncate(&uses, 40)));
            if d.broken {
                label.push_str("<br/>❌ not updated");
            }
            let _ = writeln!(o, "    d{i}[\"{label}\"]");
        }
        if v.hidden_dependents > 0 {
            let _ = writeln!(o, "    dmore[\"+{}\"]", plural(v.hidden_dependents, "more file", "more files"));
        }
        o.push_str("  end\n");
    }

    for &(a, b) in &v.inner {
        let _ = writeln!(o, "  c{a} --> c{b}");
    }
    for l in &v.links {
        let arrow = if l.broken { "==>" } else { "-.->" };
        // A file with one arrow already says what it uses; the label tells several arrows apart,
        // and on a red arrow it names what broke.
        let only = !l.broken && v.links.iter().filter(|x| x.to == l.to).count() == 1;
        let label = if only { String::new() } else { esc(&truncate(&l.symbols.join(", "), 30)) };
        if label.is_empty() {
            let _ = writeln!(o, "  c{} {arrow} d{}", l.from, l.to);
        } else {
            let _ = writeln!(o, "  c{} {arrow}|\"{label}\"| d{}", l.from, l.to);
        }
    }

    let mut classes: Vec<(&str, Vec<String>)> = vec![("crit", vec![]), ("high", vec![]), ("added", vec![]), ("modified", vec![]), ("impacted", vec![]), ("broken", vec![])];
    let mut put = |class: &str, id: String| classes.iter_mut().find(|(c, _)| *c == class).unwrap().1.push(id);
    for (i, c) in v.cards.iter().enumerate().filter(|(i, _)| drawn[*i]) {
        let class = match (c.alarm, c.file.status) {
            (Some(Severity::Critical), _) => "crit",
            (Some(_), _) => "high",
            (None, Status::Added) => "added",
            _ => "modified",
        };
        put(class, format!("c{i}"));
    }
    for (i, d) in v.dependents.iter().enumerate() {
        put(if d.broken { "broken" } else { "impacted" }, format!("d{i}"));
    }
    if v.hidden_cards > 0 {
        put("modified", "cmore".into());
    }
    if v.hidden_dependents > 0 {
        put("impacted", "dmore".into());
    }
    for (class, ids) in classes.iter().filter(|(_, ids)| !ids.is_empty()) {
        let _ = writeln!(o, "  class {} {class}", ids.join(","));
    }
    // Thick red arrows for links that reach a broken caller.
    let broken: Vec<String> = v
        .links
        .iter()
        .enumerate()
        .filter(|(_, l)| l.broken)
        .map(|(i, _)| (v.inner.len() + i).to_string())
        .collect();
    if !broken.is_empty() {
        let _ = writeln!(o, "  linkStyle {} stroke:#ef4444,stroke-width:2.5px", broken.join(","));
    }
    o.push_str("  style changed fill:none,stroke:#8b949e,stroke-opacity:0.5\n");
    if !v.dependents.is_empty() {
        o.push_str("  style deps fill:none,stroke:#8b949e,stroke-opacity:0.5\n");
    }
    o.push_str("```\n");
    drawn.iter().filter(|d| !**d).count()
}

/// `<b>pricing.ts</b> · edited` then up to three symbol lines and the issue numbers.
fn card_label(c: &Card) -> String {
    let f = c.file;
    let mut s = format!("<b>{}</b> · {}", esc(basename(&f.path)), status_word(f.status).to_lowercase());
    for d in f.deltas.iter().take(3) {
        let line = match d.change {
            Change::Added => format!("+ {}", d.name),
            Change::Modified => format!("~ {}", d.name),
            Change::SignatureChanged => format!("! {}{}", d.name, short_params(&d.new_sig)),
            Change::Deleted => match &d.renamed {
                Some(to) => format!("{} → {to}", d.name),
                None => format!("− {}", d.name),
            },
        };
        let _ = write!(s, "<br/>{}", esc(&truncate(&line, 34)));
    }
    if f.deltas.len() > 3 {
        let _ = write!(s, "<br/>+{} more", f.deltas.len() - 3);
    }
    if !c.issues.is_empty() {
        let nums: Vec<String> = c.issues.iter().map(|(n, _)| n.to_string()).collect();
        let _ = write!(s, "<br/>⚠ {} {}", if nums.len() == 1 { "issue" } else { "issues" }, nums.join(", "));
    }
    s
}

/// Mermaid label text: entity-escape the characters that break a quoted label.
fn esc(s: &str) -> String {
    s.replace('#', "#35;").replace('"', "#quot;").replace('<', "#lt;").replace('>', "#gt;")
}

fn cell(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

/// The priority tag: Critical is P1, down to P4 for a note. It is narrower than its column's
/// heading, because GitHub shrinks an image in a table to the width the text beside it needs.
fn tag(s: Severity) -> String {
    let (p, name) = match s {
        Severity::Critical => (1, "Critical"),
        Severity::High => (2, "High"),
        Severity::Medium => (3, "Medium"),
        Severity::Info => (4, "Note"),
    };
    format!("<img src=\"{TAGS}/p{p}.svg\" height=\"20\" alt=\"P{p} {name}\">")
}
