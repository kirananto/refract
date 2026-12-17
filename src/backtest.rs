//! `refract backtest`: scores the changes that already landed on a branch and compares each
//! risk level with what happened next. A change counts as having gone wrong when a later
//! commit reverts it; ranking the same changes by size alone is the baseline to beat.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::checks::Risk;
use crate::git;
use crate::graph::Layer;
use crate::render;
use crate::report::{self, HIGH_BLAST};

/// Most severe first, as the tables print them.
const LEVELS: [Risk; 4] = [Risk::Critical, Risk::High, Risk::Medium, Risk::Low];

pub struct Options {
    /// The branch whose history is scored.
    pub head: String,
    /// At most this many landed changes, newest first.
    pub last: Option<usize>,
    /// Only changes landed since this date (anything `git log --since` accepts).
    pub since: Option<String>,
    /// Score every change that was reverted and every n-th of the others, which then count
    /// n times: reverts are rare and scoring is the slow part.
    pub sample: Option<usize>,
}

struct Commit {
    sha: String,
    parents: Vec<String>,
    date: String,
    subject: String,
    body: String,
}

/// One landed change and what refract says about it.
struct Row {
    sha: String,
    date: String,
    risk: Risk,
    /// The commit that reverted it.
    reverted_by: Option<String>,
    /// How many landed changes this one stands for.
    weight: usize,
    files: usize,
    lines: usize,
    blast: usize,
    tests_touched: bool,
    docs_only: bool,
    diff_bytes: usize,
    brief_bytes: usize,
    layers: BTreeSet<&'static str>,
    findings: BTreeMap<&'static str, usize>,
}

/// The summary for stdout and one tab-separated line per change (for `--out`).
pub fn run(root: &Path, o: &Options) -> Result<(String, String), String> {
    let landed = landed(root, o)?;
    let Some(oldest) = landed.last() else { return Err(format!("no commits on `{}` in that range", o.head)) };
    // Every commit the window holds, merged branches included: reverts name those too.
    let range = match oldest.parents.first() {
        Some(parent) => format!("{parent}..{}", o.head),
        None => o.head.clone(),
    };
    let all = log(root, &[&range])?;
    let History { reverted, undoes } = history(&landed, &all);

    // A revert is not a change to score: it undoes one.
    let changes: Vec<&Commit> = landed.iter().filter(|c| !c.parents.is_empty() && !undoes.contains(c.sha.as_str())).collect();
    let scored: Vec<(&Commit, usize)> = changes
        .iter()
        .enumerate()
        .filter_map(|(i, c)| match o.sample {
            Some(_) if reverted.contains_key(c.sha.as_str()) => Some((*c, 1)),
            Some(n) => (i % n == 0).then_some((*c, n)),
            None => Some((*c, 1)),
        })
        .collect();
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(scored.len().max(1));
    let mut rows: Vec<(usize, Option<Row>)> = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                s.spawn(|| {
                    let mut out = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((c, weight)) = scored.get(i) else { break out };
                        out.push((i, score(root, c, reverted.get(c.sha.as_str()).copied(), *weight)));
                    }
                })
            })
            .collect();
        workers.into_iter().flat_map(|w| w.join().expect("scoring thread")).collect()
    });
    rows.sort_by_key(|(i, _)| *i);
    let unreadable = rows.iter().filter(|(_, r)| r.is_none()).count();
    let rows: Vec<Row> = rows.into_iter().filter_map(|(_, r)| r).collect();
    if rows.is_empty() {
        return Err(format!("no changes on `{}` could be scored", o.head));
    }
    let counts = Counts { changes: changes.len() - unreadable, reverts: landed.len() - changes.len(), unreadable, sample: o.sample };
    Ok((summary(&o.head, &rows, &counts), table(&rows)))
}

/// The commits that landed on the branch itself, newest first: one per merged pull request,
/// squashed commit or direct push.
fn landed(root: &Path, o: &Options) -> Result<Vec<Commit>, String> {
    let limits = [o.last.map(|n| format!("--max-count={n}")), o.since.as_ref().map(|date| format!("--since={date}"))];
    let mut args = vec!["--first-parent"];
    args.extend(limits.iter().flatten().map(String::as_str));
    args.push(&o.head);
    log(root, &args)
}

fn log(root: &Path, args: &[&str]) -> Result<Vec<Commit>, String> {
    let mut full = vec!["log", "--format=%H%x1f%P%x1f%cs%x1f%s%x1f%b%x1e"];
    full.extend_from_slice(args);
    let out = git::run(root, &full)?;
    Ok(out
        .split('\x1e')
        .filter_map(|record| {
            let mut f = record.trim_start_matches('\n').split('\x1f');
            let sha = f.next().filter(|s| !s.is_empty())?.to_string();
            let parents = f.next()?.split_whitespace().map(str::to_string).collect();
            Some(Commit { sha, parents, date: f.next()?.to_string(), subject: f.next()?.to_string(), body: f.next().unwrap_or("").to_string() })
        })
        .collect())
}

/// What a revert says it undoes: `Revert "<subject>"` as git writes it, the `Reverts "…"` and
/// `Reverted "…"` some projects use, and `Revert: <subject>` without quotes.
fn revert_subject(subject: &str) -> Option<&str> {
    if let Some(rest) = ["Revert \"", "Reverts \"", "Reverted \"", "revert \""].iter().find_map(|p| subject.strip_prefix(p)) {
        return rest.rfind('"').map(|end| &rest[..end]);
    }
    ["Revert: ", "Reverts: "].iter().find_map(|p| subject.strip_prefix(p))
}

/// A subject without the pull request number a squash merge appends: the revert of
/// `Add export (#12)` may quote it whole or name `Add export` under its own number.
fn title(subject: &str) -> &str {
    let subject = subject.trim_end();
    match subject.strip_suffix(')').and_then(|s| s.rsplit_once(" (#")) {
        Some((title, number)) if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) => title.trim_end(),
        _ => subject,
    }
}

struct History<'a> {
    /// Landed changes that a later change reverted, each with the commit that did it.
    reverted: BTreeMap<&'a str, &'a str>,
    /// Landed changes that are themselves reverts: a revert commit, or a merge of nothing else.
    undoes: BTreeSet<&'a str>,
}

/// A revert names its target by hash (`This reverts commit <sha>`) or, when a squash merge
/// dropped that line, by its subject (`Revert "<subject>"`). A reverted commit inside a merged
/// branch counts against the merge that landed it.
fn history<'a>(landed: &'a [Commit], all: &'a [Commit]) -> History<'a> {
    // Which landed change brought each commit in. Oldest first, so that a commit reachable
    // from two merges belongs to the one that landed it.
    let parents: BTreeMap<&str, &[String]> = all.iter().map(|c| (c.sha.as_str(), c.parents.as_slice())).collect();
    let on_branch: BTreeSet<&str> = landed.iter().map(|c| c.sha.as_str()).collect();
    let mut home: BTreeMap<&str, &str> = on_branch.iter().map(|s| (*s, *s)).collect();
    for c in landed.iter().rev() {
        let mut stack: Vec<&str> = c.parents.iter().skip(1).map(String::as_str).collect();
        while let Some(sha) = stack.pop() {
            if home.contains_key(sha) {
                continue;
            }
            let Some((key, ps)) = parents.get_key_value(sha) else { continue };
            home.insert(*key, c.sha.as_str());
            stack.extend(ps.iter().map(String::as_str));
        }
    }

    let mut reverted = BTreeMap::new();
    // Commits that are reverts: the subject says so, or the hash in the body is a commit here.
    // (A squashed pull request lists its own commits in its body, reverts among them, with
    // hashes that exist nowhere: that is a change, not a revert.)
    let mut reverts: BTreeSet<&str> = BTreeSet::new();
    // `all` is newest first: a revert can only undo what is listed after it.
    for (i, c) in all.iter().enumerate() {
        let named = revert_subject(&c.subject);
        if named.is_none() && !c.body.contains("This reverts commit ") {
            continue;
        }
        let older = &all[i + 1..];
        let mut targets: Vec<&str> = c
            .body
            .split("This reverts commit ")
            .skip(1)
            .filter_map(|rest| {
                let hex: String = rest.chars().take_while(char::is_ascii_hexdigit).collect();
                let mut hits = older.iter().filter(|o| hex.len() >= 7 && o.sha.starts_with(&hex));
                hits.next().filter(|_| hits.next().is_none()).map(|o| o.sha.as_str())
            })
            .collect();
        if targets.is_empty() {
            targets.extend(named.and_then(|subject| older.iter().find(|o| title(&o.subject) == title(subject))).map(|o| o.sha.as_str()));
        }
        if named.is_some() || !targets.is_empty() {
            reverts.insert(c.sha.as_str());
        }
        // A commit and its revert inside one merged branch never landed apart: that merge
        // was not reverted.
        let mine = home.get(c.sha.as_str()).copied();
        reverted.extend(targets.into_iter().filter_map(|t| home.get(t).copied()).filter(|landing| Some(*landing) != mine).map(|landing| (landing, c.sha.as_str())));
    }

    // A merge that brings in only reverts is a revert landing, not a change of its own.
    let mut brought: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
    for c in all.iter().filter(|c| !on_branch.contains(c.sha.as_str())) {
        if let Some(landing) = home.get(c.sha.as_str()) {
            let (undone, of) = brought.entry(*landing).or_default();
            *undone += usize::from(reverts.contains(c.sha.as_str()));
            *of += 1;
        }
    }
    let undoes = landed
        .iter()
        .filter(|c| reverts.contains(c.sha.as_str()) || brought.get(c.sha.as_str()).is_some_and(|(undone, of)| undone == of))
        .map(|c| c.sha.as_str())
        .collect();
    History { reverted, undoes }
}

fn score(root: &Path, c: &Commit, reverted_by: Option<&str>, weight: usize) -> Option<Row> {
    let r = report::analyze(root, &c.parents[0], Some(&c.sha)).ok()?;
    let mut findings: BTreeMap<&'static str, usize> = BTreeMap::new();
    for f in &r.findings {
        *findings.entry(f.category).or_default() += 1;
    }
    Some(Row {
        sha: c.sha.clone(),
        date: c.date.clone(),
        risk: r.risk,
        reverted_by: reverted_by.map(String::from),
        weight,
        files: r.files.len(),
        lines: r.files.iter().map(|f| f.added.len() + f.removed).sum(),
        blast: r.blast.len(),
        tests_touched: r.tests_touched,
        docs_only: !r.files.is_empty() && r.files.iter().all(|f| f.layer == Layer::Docs),
        diff_bytes: r.diff_bytes,
        brief_bytes: render::agent::render(&r, None).len(),
        layers: r.files.iter().map(|f| f.layer.name()).collect(),
        findings,
    })
}

fn rate(reverted: usize, of: usize) -> String {
    if of == 0 {
        "-".to_string()
    } else {
        format!("{:.1}%", reverted as f64 * 100.0 / of as f64)
    }
}

/// `3.2x as often as`, or the plain fact when one side has no reverts to compare.
fn times(top: (usize, usize), bottom: (usize, usize), top_name: &str, bottom_name: &str) -> String {
    let share = |(reverted, of): (usize, usize)| if of == 0 { 0.0 } else { reverted as f64 / of as f64 };
    match (top, bottom) {
        ((_, 0), _) | (_, (_, 0)) => format!("no changes in {top_name} or in {bottom_name} to compare"),
        ((0, _), (0, _)) => format!("neither {top_name} nor {bottom_name} were reverted"),
        (_, (0, _)) => format!("{top_name} were reverted, {bottom_name} never"),
        _ => format!("{top_name} were reverted {:.1}x as often as {bottom_name}", share(top) / share(bottom)),
    }
}

struct Counts {
    /// Changes in the window, scored or not.
    changes: usize,
    /// Landed commits that are reverts, or have no parent to compare with.
    reverts: usize,
    unreadable: usize,
    sample: Option<usize>,
}

fn summary(head: &str, rows: &[Row], counts: &Counts) -> String {
    // (reverted, changes): a sampled change counts for all the changes it stands for.
    let count = |keep: &dyn Fn(&Row) -> bool| -> (usize, usize) {
        let kept: Vec<&Row> = rows.iter().filter(|r| keep(r)).collect();
        (kept.iter().filter(|r| r.reverted_by.is_some()).count(), kept.iter().map(|r| r.weight).sum())
    };
    let (gone, total) = (count(&|_| true).0, counts.changes);
    let (first, last) = (rows.iter().map(|r| r.date.as_str()).min().unwrap_or(""), rows.iter().map(|r| r.date.as_str()).max().unwrap_or(""));
    let mut o = String::new();
    let _ = writeln!(o, "BACKTEST {head}: {total} changes landed {first} to {last}; {gone} were later reverted ({})", rate(gone, total));
    let _ = writeln!(o, "left out: {} reverts and first commits, {} changes that could not be read", counts.reverts, counts.unreadable);
    if let Some(n) = counts.sample {
        let _ = writeln!(o, "scored: {} changes, every reverted one and 1 in {n} of the others; each of those counts {n} times below", rows.len());
    }

    let _ = writeln!(o, "\nby refract's risk level\n  {:<10}{:>8}{:>10}{:>8}", "level", "changes", "reverted", "rate");
    let by_level: Vec<(usize, usize)> = LEVELS.iter().map(|l| count(&|r| r.risk == *l)).collect();
    for (level, (reverted, of)) in LEVELS.iter().zip(&by_level) {
        let _ = writeln!(o, "  {:<10}{of:>8}{reverted:>10}{:>8}", level.name(), rate(*reverted, *of));
    }
    let sum = |a: (usize, usize), b: (usize, usize)| (a.0 + b.0, a.1 + b.1);
    let _ = writeln!(o, "  {}", times(sum(by_level[0], by_level[1]), by_level[3], "CRITICAL and HIGH changes", "LOW ones"));

    // The baseline: the same group sizes, filled with the largest changes first.
    let mut by_size: Vec<&Row> = rows.iter().collect();
    by_size.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.sha.cmp(&b.sha)));
    let _ = writeln!(o, "\nby lines changed alone (groups of the same sizes, largest changes first)\n  {:<10}{:>8}{:>10}{:>8}", "group", "changes", "reverted", "rate");
    let mut groups = vec![(0, 0); LEVELS.len()];
    let mut group = 0;
    for r in by_size {
        while group + 1 < groups.len() && groups[group].1 >= by_level[group].1 {
            group += 1;
        }
        groups[group].0 += usize::from(r.reverted_by.is_some());
        groups[group].1 += r.weight;
    }
    for (i, (reverted, of)) in groups.iter().enumerate() {
        let _ = writeln!(o, "  {:<10}{of:>8}{reverted:>10}{:>8}", i + 1, rate(*reverted, *of));
    }
    let _ = writeln!(o, "  {}", times(sum(groups[0], groups[1]), groups[3], "the largest changes (groups 1 and 2)", "the smallest (group 4)"));

    let _ = writeln!(o, "\nwhat was on the changes\n  {:<28}{:>8}{:>10}{:>8}", "fact", "changes", "reverted", "rate");
    let mut facts: Vec<(String, (usize, usize))> = vec![
        ("no test files changed".to_string(), count(&|r| !r.tests_touched)),
        ("test files changed".to_string(), count(&|r| r.tests_touched)),
        ("docs and assets only".to_string(), count(&|r| r.docs_only)),
        (format!("reaches {HIGH_BLAST}+ unchanged files"), count(&|r| r.blast >= HIGH_BLAST)),
        ("reaches no unchanged file".to_string(), count(&|r| r.blast == 0)),
    ];
    for layer in Layer::ALL {
        facts.push((format!("touches {}", layer.name()), count(&|r| r.layers.contains(layer.name()))));
    }
    let categories: BTreeSet<&str> = rows.iter().flat_map(|r| r.findings.keys().copied()).collect();
    for c in categories {
        facts.push((format!("finding: {c}"), count(&|r| r.findings.contains_key(c))));
    }
    for (name, (reverted, of)) in facts.iter().filter(|(_, (_, of))| *of > 0) {
        let _ = writeln!(o, "  {name:<28}{of:>8}{reverted:>10}{:>8}", rate(*reverted, *of));
    }

    let (diff, brief): (usize, usize) = rows.iter().fold((0, 0), |(d, b), r| (d + r.diff_bytes * r.weight, b + r.brief_bytes * r.weight));
    let _ = writeln!(o, "\nbrief against diff: {} tokens of diff, {} of brief ({:+.0}%), at four bytes a token", diff / 4, brief / 4, (brief as f64 / diff.max(1) as f64 - 1.0) * 100.0);
    o
}

fn table(rows: &[Row]) -> String {
    let mut o = String::from("sha\tdate\tlevel\treverted\tfiles\tlines\treach\ttests_changed\tdocs_only\tdiff_bytes\tbrief_bytes\tlayers\tfindings\treverted_by\tweight\n");
    for r in rows {
        let findings: Vec<String> = r.findings.iter().map(|(c, n)| format!("{c}:{n}")).collect();
        let _ = writeln!(
            o,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.sha,
            r.date,
            r.risk.name(),
            u8::from(r.reverted_by.is_some()),
            r.files,
            r.lines,
            r.blast,
            u8::from(r.tests_touched),
            u8::from(r.docs_only),
            r.diff_bytes,
            r.brief_bytes,
            r.layers.iter().copied().collect::<Vec<_>>().join(","),
            findings.join(","),
            r.reverted_by.as_deref().unwrap_or(""),
            r.weight
        );
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(sha: &str, parents: &[&str], subject: &str, body: &str) -> Commit {
        Commit { sha: sha.to_string(), parents: parents.iter().map(|p| p.to_string()).collect(), date: String::new(), subject: subject.to_string(), body: body.to_string() }
    }

    #[test]
    fn reverts_are_matched_by_hash_subject_and_through_merges() {
        // Newest first. `m1` merged a branch holding `b1`; `s1` was squashed with its PR number.
        let all = vec![
            commit("r3aaaaaa", &["r2aaaaaa"], "Revert \"Add export (#12)\" (#15)", "Reverts shop/app#12"),
            commit("r2aaaaaa", &["r1aaaaaa"], "Revert \"Tune cache\"", "This reverts commit b1aaaaaa."),
            commit("r1aaaaaa", &["s1aaaaaa"], "Revert \"Revert \"Fix login\"\"", "This reverts commit r0aaaaaa."),
            commit("s1aaaaaa", &["m1aaaaaa"], "Add export (#12)", ""),
            commit("m1aaaaaa", &["r0aaaaaa", "b1aaaaaa"], "Merge pull request #9", ""),
            commit("b1aaaaaa", &["a1aaaaaa"], "Tune cache", ""),
            commit("r0aaaaaa", &["a1aaaaaa"], "Revert \"Fix login\"", "This reverts commit a1aaaaaa."),
            commit("a1aaaaaa", &["a0aaaaaa"], "Fix login", ""),
        ];
        let landed: Vec<Commit> =
            ["r3aaaaaa", "r2aaaaaa", "r1aaaaaa", "s1aaaaaa", "m1aaaaaa", "r0aaaaaa", "a1aaaaaa"].iter().map(|s| all.iter().find(|c| c.sha == *s).map(|c| commit(&c.sha, &c.parents.iter().map(String::as_str).collect::<Vec<_>>(), &c.subject, &c.body)).unwrap()).collect();
        let h = history(&landed, &all);
        // `a1` by hash, the merge `m1` through its inner commit, `s1` by its quoted subject, and
        // `r0`: the revert that was itself reverted is listed, and is not scored anyway.
        assert_eq!(h.reverted.into_iter().collect::<Vec<_>>(), [("a1aaaaaa", "r0aaaaaa"), ("m1aaaaaa", "r2aaaaaa"), ("r0aaaaaa", "r1aaaaaa"), ("s1aaaaaa", "r3aaaaaa")]);
        assert_eq!(h.undoes.into_iter().collect::<Vec<_>>(), ["r0aaaaaa", "r1aaaaaa", "r2aaaaaa", "r3aaaaaa"]);
        assert_eq!(revert_subject("Revert \"Add \"x\" flag (#3)\" (#4)"), Some("Add \"x\" flag (#3)"));
        assert_eq!(revert_subject("Reverted \"Fixed #12 -- Added x.\""), Some("Fixed #12 -- Added x."));
        assert_eq!(revert_subject("Revert: [tools] Add a locator (#31)"), Some("[tools] Add a locator (#31)"));
        assert_eq!(revert_subject("Revert the apt cache action"), None);
        assert_eq!((title("[tools] Add a locator (#31)"), title("Add (a) thing"), title("Fix (#x)")), ("[tools] Add a locator", "Add (a) thing", "Fix (#x)"));

        // `Revert: <subject> (#its own number)`, and a squashed change whose body lists a revert
        // that happened on its own branch: the first is a revert, the second is a change.
        let all = vec![
            commit("r5aaaaaa", &["q1aaaaaa"], "Revert: [tools] Add a locator (#31)", "Reverts: [tools] Add a locator"),
            commit("q1aaaaaa", &["l1aaaaaa"], "Rework the cache (#28)", "* Try LRU\n* Revert \"Try LRU\"\n\nThis reverts commit 0123456789abcdef."),
            commit("l1aaaaaa", &["a0aaaaaa"], "[tools] Add a locator (#27)", ""),
        ];
        let landed: Vec<Commit> = all.iter().map(|c| commit(&c.sha, &c.parents.iter().map(String::as_str).collect::<Vec<_>>(), &c.subject, &c.body)).collect();
        let h = history(&landed, &all);
        assert_eq!((h.reverted.into_iter().collect::<Vec<_>>(), h.undoes.into_iter().collect::<Vec<_>>()), (vec![("l1aaaaaa", "r5aaaaaa")], vec!["r5aaaaaa"]));

        // A merge whose branch holds nothing but a revert lands that revert.
        let all = vec![
            commit("m2aaaaaa", &["a1aaaaaa", "r9aaaaaa"], "Merge pull request #20 from shop/revert-12", ""),
            commit("r9aaaaaa", &["a1aaaaaa"], "Revert \"Fix login\"", "This reverts commit a1aaaaaa."),
            commit("a1aaaaaa", &["a0aaaaaa"], "Fix login", ""),
        ];
        let landed = vec![commit("m2aaaaaa", &["a1aaaaaa", "r9aaaaaa"], "Merge pull request #20 from shop/revert-12", ""), commit("a1aaaaaa", &["a0aaaaaa"], "Fix login", "")];
        let h = history(&landed, &all);
        assert_eq!((h.reverted.into_iter().collect::<Vec<_>>(), h.undoes.into_iter().collect::<Vec<_>>()), (vec![("a1aaaaaa", "r9aaaaaa")], vec!["m2aaaaaa"]));

        // A commit undone inside its own branch: the merge that landed both was not reverted.
        let all = vec![
            commit("m3aaaaaa", &["a1aaaaaa", "x3aaaaaa"], "Merge pull request #30 from shop/search", ""),
            commit("x3aaaaaa", &["x2aaaaaa"], "Search by name", ""),
            commit("x2aaaaaa", &["x1aaaaaa"], "Revert \"Try a trigram index\"", "This reverts commit x1aaaaaa."),
            commit("x1aaaaaa", &["a1aaaaaa"], "Try a trigram index", ""),
            commit("a1aaaaaa", &["a0aaaaaa"], "Fix login", ""),
        ];
        let landed = vec![commit("m3aaaaaa", &["a1aaaaaa", "x3aaaaaa"], "Merge pull request #30 from shop/search", ""), commit("a1aaaaaa", &["a0aaaaaa"], "Fix login", "")];
        let h = history(&landed, &all);
        assert!(h.reverted.is_empty() && h.undoes.is_empty(), "{:?}", h.reverted);
    }
}
