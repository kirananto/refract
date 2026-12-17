//! The report's facts as JSON, for workflows and tools to read instead of scraping Markdown.
//! The shape is documented in the README ("JSON") and only ever gains keys.

use std::fmt::Write;

use super::plain;
use super::sarif::json;
use crate::checks::Finding;
use crate::git::Status;
use crate::parser::Change;
use crate::report::Report;

pub fn render(r: &Report) -> String {
    let mut o = String::from("{\n");
    let _ = writeln!(o, "  \"refract\": {},", json(env!("CARGO_PKG_VERSION")));
    let _ = writeln!(o, "  \"base\": {},", json(&r.base));
    let _ = writeln!(o, "  \"head\": {},", json(&r.head));
    let _ = writeln!(o, "  \"level\": {},", json(&r.risk.name().to_ascii_lowercase()));
    let _ = writeln!(o, "  \"tests_changed\": {},", r.tests_touched);
    let _ = writeln!(o, "  \"diff_bytes\": {},", r.diff_bytes);

    o.push_str("  \"files\": [");
    for (i, f) in r.files.iter().enumerate() {
        let status = match f.status {
            Status::Added => "added",
            Status::Modified => "modified",
            Status::Deleted => "deleted",
            Status::Renamed => "renamed",
        };
        let _ = write!(
            o,
            "{}\n    {{\n      \"path\": {},\n      \"status\": \"{status}\",\n      \"layer\": {},\n      \"added\": {},\n      \"removed\": {},\n      \"symbols\": [",
            if i == 0 { "" } else { "," },
            json(&f.path),
            json(f.layer.name()),
            f.added.len(),
            f.removed,
        );
        for (j, d) in f.deltas.iter().enumerate() {
            let change = match d.change {
                Change::Added => "added",
                Change::Modified => "modified",
                Change::SignatureChanged => "signature-changed",
                Change::Deleted => "deleted",
            };
            let _ = write!(
                o,
                "{}\n        {{ \"name\": {}, \"kind\": {}, \"change\": \"{change}\", \"line\": {}",
                if j == 0 { "" } else { "," },
                json(&d.name),
                json(d.kind),
                d.line,
            );
            if d.change == Change::SignatureChanged {
                let _ = write!(o, ", \"old\": {}, \"new\": {}", json(&d.old_sig), json(&d.new_sig));
            }
            if let Some(to) = &d.moved {
                let _ = write!(o, ", \"moved\": {}", json(to));
            }
            if let Some(to) = &d.renamed {
                let _ = write!(o, ", \"renamed\": {}", json(to));
            }
            o.push_str(" }");
        }
        o.push_str(if f.deltas.is_empty() { "],\n" } else { "\n      ],\n" });
        let _ = write!(
            o,
            "      \"dependents\": {},\n      \"tests\": {},\n      \"untested\": {}\n    }}",
            list(&f.impacted),
            list(&f.tests),
            list(&f.untested),
        );
    }
    o.push_str(if r.files.is_empty() { "],\n" } else { "\n  ],\n" });

    let _ = writeln!(o, "  \"reached\": {},", list(&r.blast));
    o.push_str("  \"vendored\": {");
    for (i, (dir, n)) in r.vendored.iter().enumerate() {
        let _ = write!(o, "{}{}: {n}", if i == 0 { " " } else { ", " }, json(dir));
    }
    o.push_str(if r.vendored.is_empty() { "},\n" } else { " },\n" });

    o.push_str("  \"findings\": [");
    for (i, f) in r.findings.iter().enumerate() {
        let _ = write!(o, "{}\n    {{ \"n\": {}, {} }}", if i == 0 { "" } else { "," }, i + 1, finding(f));
    }
    o.push_str(if r.findings.is_empty() { "],\n" } else { "\n  ],\n" });
    o.push_str("  \"accepted\": [");
    for (i, (f, why)) in r.accepted.iter().enumerate() {
        let _ = write!(o, "{}\n    {{ {}, \"reason\": {} }}", if i == 0 { "" } else { "," }, finding(f), json(why));
    }
    o.push_str(if r.accepted.is_empty() { "]\n}\n" } else { "\n  ]\n}\n" });
    o
}

fn finding(f: &Finding) -> String {
    format!(
        "\"severity\": {}, \"rule\": {}, \"file\": {}, \"line\": {}, \"message\": {}, \"evidence\": {}",
        json(&f.severity.name().to_ascii_lowercase()),
        json(f.category),
        json(&f.file),
        f.line,
        json(&plain(&f.message)),
        json(&f.evidence),
    )
}

fn list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|s| json(s)).collect();
    format!("[{}]", quoted.join(", "))
}
