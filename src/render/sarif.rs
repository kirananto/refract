//! SARIF 2.1.0, the format GitHub code scanning and most security dashboards ingest.
//! Accepted findings are kept with a `suppressions` entry so dashboards show them as
//! dismissed. Findings without a file (such as no-tests) have no location to annotate
//! and are left out.

use std::collections::BTreeSet;
use std::fmt::Write;

use super::plain;
use crate::checks::{Finding, Severity};
use crate::report::Report;

/// (category, short description, security severity for GitHub's 0-10 scale, if a security rule).
const RULES: [(&str, &str, Option<&str>); 10] = [
    ("unauth-route", "Route without an authentication check", Some("8.0")),
    ("secret", "Hardcoded secret", Some("9.0")),
    ("dangerous-sink", "Dangerous call with dynamic input", Some("7.5")),
    ("new-dependency", "New third-party dependency", Some("4.0")),
    ("breaking-change", "Changed or removed symbol that callers still use", None),
    ("destructive-migration", "Destructive database migration", None),
    ("untested-blast-radius", "Wide impact without test changes", None),
    ("circular-import", "New circular import", None),
    ("no-tests", "No tests changed", None),
    ("policy-change", "The `.refract` policy changed", None),
];

pub fn render(r: &Report) -> String {
    let all: Vec<(&Finding, Option<&str>)> = r
        .findings
        .iter()
        .map(|f| (f, None))
        .chain(r.accepted.iter().map(|(f, why)| (f, Some(why.as_str()))))
        .filter(|(f, _)| !f.file.is_empty())
        .collect();
    let used: BTreeSet<&str> = all.iter().map(|(f, _)| f.category).collect();
    let rules: Vec<_> = RULES.iter().filter(|(id, ..)| used.contains(id)).collect();

    let mut o = String::from("{\n  \"$schema\": \"https://json.schemastore.org/sarif-2.1.0.json\",\n  \"version\": \"2.1.0\",\n  \"runs\": [\n    {\n");
    let _ = write!(
        o,
        "      \"tool\": {{\n        \"driver\": {{\n          \"name\": \"refract\",\n          \"version\": {},\n          \"rules\": [",
        json(env!("CARGO_PKG_VERSION"))
    );
    for (i, (id, desc, sec)) in rules.iter().enumerate() {
        let tags = if sec.is_some() { "\"security\"" } else { "\"maintainability\"" };
        let sev = sec.map(|s| format!(", \"security-severity\": {}", json(s))).unwrap_or_default();
        let _ = write!(
            o,
            "{}\n            {{ \"id\": {}, \"name\": {}, \"shortDescription\": {{ \"text\": {} }}, \"properties\": {{ \"tags\": [{tags}]{sev} }} }}",
            if i == 0 { "" } else { "," },
            json(id),
            json(id),
            json(desc),
        );
    }
    o.push_str(if rules.is_empty() { "]\n        }\n      },\n      \"results\": [" } else { "\n          ]\n        }\n      },\n      \"results\": [" });

    for (i, (f, why)) in all.iter().enumerate() {
        let rule = rules.iter().position(|r| r.0 == f.category).unwrap_or(0);
        let region = if f.line > 0 { format!(", \"region\": {{ \"startLine\": {} }}", f.line) } else { String::new() };
        let suppressed = why
            .map(|w| {
                let kind = if w.starts_with(".refract") { "external" } else { "inSource" };
                format!(", \"suppressions\": [{{ \"kind\": \"{kind}\", \"justification\": {} }}]", json(w))
            })
            .unwrap_or_default();
        let _ = write!(
            o,
            "{}\n        {{ \"ruleId\": {}, \"ruleIndex\": {}, \"level\": \"{}\", \"message\": {{ \"text\": {} }}, \"locations\": [{{ \"physicalLocation\": {{ \"artifactLocation\": {{ \"uri\": {} }}{region} }} }}], \"partialFingerprints\": {{ \"refract/v1\": \"{}\" }}{suppressed} }}",
            if i == 0 { "" } else { "," },
            json(f.category),
            rule,
            level(f.severity),
            json(&plain(&f.message)),
            json(&f.file),
            fingerprint(f),
        );
    }
    o.push_str(if all.is_empty() { "]\n    }\n  ]\n}\n" } else { "\n      ]\n    }\n  ]\n}\n" });
    o
}

fn level(s: Severity) -> &'static str {
    match s {
        Severity::Critical | Severity::High => "error",
        Severity::Medium => "warning",
        Severity::Info => "note",
    }
}

/// Stable across runs and line shifts: category, file and message, FNV-1a hashed.
fn fingerprint(f: &Finding) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in f.category.bytes().chain([0]).chain(f.file.bytes()).chain([0]).chain(f.message.bytes()) {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// A JSON string literal.
pub(super) fn json(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}
