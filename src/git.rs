//! Thin wrappers over the `git` CLI.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Added,
    Modified,
    Deleted,
    Renamed,
}

impl Status {
    pub fn letter(self) -> &'static str {
        match self {
            Status::Added => "A",
            Status::Modified => "M",
            Status::Deleted => "D",
            Status::Renamed => "R",
        }
    }
}

pub struct Changed {
    pub status: Status,
    pub path: String,
    pub old_path: Option<String>,
}

/// Added lines (with their line number in the new file), a count of removed lines, and the
/// raw zero-context hunks (`-`/`+` lines) keyed by their first line in the new file.
#[derive(Default)]
pub struct Hunks {
    pub added: Vec<(usize, String)>,
    pub removed: usize,
    pub chunks: Vec<(usize, Vec<String>)>,
}

pub fn run(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["-c", "core.quotepath=off"])
        .args(args)
        .output()
        .map_err(|e| format!("cannot run git: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("`git {}` failed: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()))
    }
}

pub fn repo_root(dir: &Path) -> Result<PathBuf, String> {
    run(dir, &["rev-parse", "--show-toplevel"])
        .map(|s| PathBuf::from(s.trim()))
        .map_err(|_| "not inside a git repository".to_string())
}

pub fn verify(root: &Path, rev: &str) -> bool {
    run(root, &["rev-parse", "--verify", "--quiet", &format!("{rev}^{{commit}}")]).is_ok()
}

/// `origin/main`, then `origin/master`, then `HEAD~1`; `HEAD` for a repo with a single commit.
pub fn default_base(root: &Path) -> Result<String, String> {
    ["origin/main", "origin/master", "HEAD~1", "HEAD"]
        .into_iter()
        .find(|r| verify(root, r))
        .map(str::to_string)
        .ok_or_else(|| "no commits found; pass --base <ref>".to_string())
}

/// The fork point of `head` from `base`, so changes that landed on the base later are not counted.
pub fn merge_base(root: &Path, base: &str, head: &str) -> String {
    run(root, &["merge-base", base, head]).map(|s| s.trim().to_string()).unwrap_or_else(|_| base.to_string())
}

fn diff_args<'a>(extra: &[&'a str], base: &'a str, head: Option<&'a str>) -> Vec<&'a str> {
    let mut a = vec!["diff", "--no-color", "--no-ext-diff", "-M"];
    a.extend_from_slice(extra);
    a.push(base);
    a.extend(head);
    a.push("--");
    a
}

/// Files changed between `base` and `head`, or between `base` and the working tree
/// (untracked files included) when `head` is `None`.
pub fn changed_files(root: &Path, base: &str, head: Option<&str>) -> Result<Vec<Changed>, String> {
    let out = run(root, &diff_args(&["--name-status", "-z"], base, head))?;
    let mut parts = out.split('\0').filter(|s| !s.is_empty());
    let mut files = Vec::new();
    while let (Some(code), Some(path)) = (parts.next(), parts.next()) {
        let (status, old_path, path) = match code.as_bytes()[0] {
            b'R' | b'C' => {
                let Some(new) = parts.next() else { break };
                let status = if code.starts_with('R') { Status::Renamed } else { Status::Added };
                (status, (status == Status::Renamed).then(|| path.to_string()), new.to_string())
            }
            b'A' => (Status::Added, None, path.to_string()),
            b'D' => (Status::Deleted, None, path.to_string()),
            _ => (Status::Modified, None, path.to_string()),
        };
        files.push(Changed { status, path, old_path });
    }
    if head.is_none() {
        let untracked = run(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
        for p in untracked.split('\0').filter(|p| !p.is_empty() && !crate::graph::skipped(p)) {
            if !files.iter().any(|f| f.path == p) {
                files.push(Changed { status: Status::Added, path: p.to_string(), old_path: None });
            }
        }
    }
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(files)
}

/// Added and removed lines per file, keyed by new path (old path for deletions). Vendored and
/// generated directories are left out: git never reads their blobs.
pub fn hunks(root: &Path, base: &str, head: Option<&str>) -> Result<BTreeMap<String, Hunks>, String> {
    let excludes = crate::graph::vendored_excludes();
    let mut args = diff_args(&["--unified=0", "--src-prefix=a/", "--dst-prefix=b/"], base, head);
    args.push(".");
    args.extend(excludes.iter().map(String::as_str));
    let out = run(root, &args)?;
    let mut map: BTreeMap<String, Hunks> = BTreeMap::new();
    let (mut minus, mut cur): (Option<String>, Option<String>) = (None, None);
    let (mut header, mut line_no) = (false, 0usize);
    for l in out.lines() {
        if l.starts_with("diff --git ") {
            (header, minus, cur) = (true, None, None);
            continue;
        }
        if l.starts_with("@@") {
            header = false;
            line_no = l
                .split_whitespace()
                .nth(2)
                .and_then(|s| s.trim_start_matches('+').split(',').next()?.parse().ok())
                .unwrap_or(1);
            if let Some(path) = &cur {
                map.entry(path.clone()).or_default().chunks.push((line_no.max(1), Vec::new()));
            }
            continue;
        }
        if header {
            if let Some(p) = l.strip_prefix("--- ") {
                minus = p.strip_prefix("a/").map(String::from);
            } else if let Some(p) = l.strip_prefix("+++ ") {
                cur = p.strip_prefix("b/").map(String::from).or_else(|| minus.clone());
            }
            continue;
        }
        let Some(path) = &cur else { continue };
        let h = map.entry(path.clone()).or_default();
        match l.as_bytes().first() {
            Some(b'+') => {
                h.added.push((line_no, l[1..].to_string()));
                line_no += 1;
            }
            Some(b'-') => h.removed += 1,
            _ => continue,
        }
        if let Some((_, lines)) = h.chunks.last_mut() {
            lines.push(l.to_string());
        }
    }
    Ok(map)
}

/// Size in bytes of the plain `git diff` an agent would otherwise read (untracked files included).
pub fn diff_bytes(root: &Path, base: &str, head: Option<&str>) -> usize {
    let excludes = crate::graph::vendored_excludes();
    let mut args = diff_args(&[], base, head);
    args.push(".");
    args.extend(excludes.iter().map(String::as_str));
    let tracked = run(root, &args).map_or(0, |s| s.len());
    let untracked = match head {
        Some(_) => 0,
        None => run(root, &["ls-files", "--others", "--exclude-standard", "-z"])
            .unwrap_or_default()
            .split('\0')
            .filter(|p| !p.is_empty() && !crate::graph::skipped(p))
            .filter_map(|p| std::fs::metadata(root.join(p)).ok())
            .map(|m| m.len() as usize)
            .sum(),
    };
    tracked + untracked
}

/// Where file contents come from: a commit's tree, or the working tree (with or without
/// untracked, non-ignored files).
#[derive(Clone, Copy, Debug)]
pub enum Source<'a> {
    Tree(&'a str),
    WorkTree { untracked: bool },
}

impl<'a> Source<'a> {
    /// The tree of `head`, or the working tree when there is no head. When `head` is the
    /// checked-out commit and no tracked file is modified, the working tree has the same
    /// content and is much faster to search.
    pub fn for_head(root: &Path, head: Option<&'a str>) -> Source<'a> {
        let Some(h) = head else { return Source::WorkTree { untracked: true } };
        let ids = run(root, &["rev-parse", &format!("{h}^{{commit}}"), "HEAD^{commit}"]).unwrap_or_default();
        let ids: Vec<&str> = ids.lines().collect();
        let same = ids.len() == 2 && ids[0] == ids[1];
        if same && run(root, &["diff", "--quiet", "HEAD", "--"]).is_ok() {
            Source::WorkTree { untracked: false }
        } else {
            Source::Tree(h)
        }
    }
}

/// Every file path of `source`.
pub fn list_files(root: &Path, source: Source) -> Vec<String> {
    let out = match source {
        Source::Tree(r) => run(root, &["ls-tree", "-r", "-z", "--name-only", r]),
        Source::WorkTree { untracked: true } => run(root, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"]),
        Source::WorkTree { untracked: false } => run(root, &["ls-files", "-z", "--cached"]),
    };
    out.unwrap_or_default().split('\0').filter(|p| !p.is_empty()).map(String::from).collect()
}

/// Files of `source` whose text contains any of `needles`, limited to `pathspecs`.
/// One `git grep` process, which is fast and multi-threaded.
pub fn grep_files(root: &Path, source: Source, needles: &[&str], pathspecs: &[&str]) -> Vec<String> {
    if needles.is_empty() {
        return Vec::new();
    }
    let mut cmd = Command::new("git");
    cmd.arg("-C").arg(root).args(["-c", "core.quotepath=off", "grep", "-l", "-z", "-F", "-I"]);
    if let Source::WorkTree { untracked: true } = source {
        cmd.arg("--untracked");
    }
    for n in needles {
        cmd.arg("-e").arg(n);
    }
    let rev = match source {
        Source::Tree(r) => Some(r),
        Source::WorkTree { .. } => None,
    };
    cmd.args(rev);
    // Vendored and generated directories never join the graph: do not search them.
    cmd.arg("--").args(pathspecs).args(crate::graph::vendored_excludes());
    // Exit status 1 means "no match"; anything unexpected also yields no files.
    let Ok(out) = cmd.output() else { return Vec::new() };
    let prefix = rev.map(|r| format!("{r}:"));
    String::from_utf8_lossy(&out.stdout)
        .split('\0')
        .filter(|p| !p.is_empty())
        .map(|p| prefix.as_deref().and_then(|x| p.strip_prefix(x)).unwrap_or(p).to_string())
        .collect()
}

/// The text of many `rev:path` objects through one `git cat-file --batch`; `None` for
/// missing, binary or oversized (> 1 MiB) blobs.
pub fn cat_files(root: &Path, specs: &[String]) -> Vec<Option<String>> {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::process::Stdio;
    if specs.is_empty() {
        return Vec::new();
    }
    let child = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["cat-file", "--batch"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return vec![None; specs.len()] };
    let mut stdin = child.stdin.take().expect("piped stdin");
    let input: String = specs.iter().map(|s| format!("{s}\n")).collect();
    // Write from another thread so a full stdout pipe cannot deadlock us.
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(input.as_bytes());
    });
    let mut reader = BufReader::new(child.stdout.take().expect("piped stdout"));
    let mut out = Vec::with_capacity(specs.len());
    for _ in specs {
        let mut header = String::new();
        if reader.read_line(&mut header).unwrap_or(0) == 0 {
            out.push(None);
            continue;
        }
        // `<oid> <type> <size>` or `<spec> missing`
        let size = header.split_whitespace().nth(2).and_then(|s| s.parse::<usize>().ok());
        let Some(size) = size else {
            out.push(None);
            continue;
        };
        let mut buf = vec![0u8; size + 1];
        if reader.read_exact(&mut buf).is_err() {
            out.push(None);
            continue;
        }
        buf.pop();
        let text = (size <= 1 << 20 && !buf.contains(&0)).then(|| String::from_utf8_lossy(&buf).into_owned());
        out.push(text);
    }
    let _ = writer.join();
    let _ = child.wait();
    out
}
