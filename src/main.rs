//! refract: project a git diff into a risk report, blast radius and diagram.

mod backtest;
mod checks;
mod git;
mod graph;
mod init;
mod json;
mod parser;
mod render;
mod report;
mod suppress;
mod workspace;

use std::env;
use std::fs;
use std::io::{self, Write};
use std::process::ExitCode;

use checks::Severity;
use render::Format;

const HELP: &str = "\
refract: project a git diff into a risk report, blast radius and diagram

Usage:
  refract [--base <ref>] [--head <ref>] [--format <fmt>] [--out <path>] [--budget <n>]
  refract init [--ci[=<host>] [--sarif]] [--hook]
  refract backtest [--last <n>] [--since <date>] [--sample <n>] [--head <ref>] [--out <path>]

Options:
  --base <ref>     Base to compare against (default: the remote's default
                   branch, else a local main or master, else HEAD~1)
  --head <ref>     Head commit (default: the working tree, including staged,
                   unstaged and untracked files)
  --format <fmt>   github-md (default) | svg | agent | html | sarif | json
  --out <path>     Write to a file instead of stdout
  --budget <n>     With --format agent: fit the brief in about n tokens (with a
                   10% margin, as the size is an estimate), cutting diff lines,
                   evidence, then low-priority lines (it says what)
  --fail-on <sev>  Exit with status 1 when any issue is at or above <sev>:
                   critical | high | medium | info (output is still written)
  -V, --version    Print the version
  -h, --help       Print this help

Exit status: 0 = done, 1 = issues at or above --fail-on, 2 = error.

Commands:
  init [--ci[=<host>] [--sarif]] [--hook]
                   Write the refract Agent Skill to .agents/skills/refract and
                   link it into .claude/skills.
                   --ci also writes the pull request check for <host>:
                     github (default)  .github/workflows/refract.yml
                     gitlab            .gitlab/ci/refract.yml
                     bitbucket         bitbucket-pipelines.yml
                   --sarif adds steps to the GitHub workflow that upload the
                   findings to code scanning (public repositories, or GitHub
                   Advanced Security)
                   --hook writes a git pre-push hook that stops a push
                   carrying a Critical issue (REFRACT_FAIL_ON sets the level)
  backtest [--last <n>] [--since <date>] [--sample <n>] [--head <ref>] [--out <path>]
                   Score the changes that already landed on a branch (default:
                   the last 300 on HEAD) and show how often each risk level
                   was later reverted, against ranking them by size alone.
                   --since takes what `git log --since` takes; with --last it
                   is the newest <n> changes since then
                   --sample <n> scores every reverted change and every n-th
                   of the others, counting each of those n times: for a long
                   history, where reverts are rare and scoring is the slow part
                   --out writes one tab-separated line per change scored
";

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(Gate::Pass) => ExitCode::SUCCESS,
        Ok(Gate::Fail) => ExitCode::from(1),
        Err(e) => {
            eprintln!("refract: {e}");
            ExitCode::from(2)
        }
    }
}

/// Whether `--fail-on` tripped.
enum Gate {
    Pass,
    Fail,
}

fn run(args: Vec<String>) -> Result<Gate, String> {
    if args.first().map(String::as_str) == Some("init") {
        let (mut ci, mut sarif, mut hook) = (None, false, false);
        for a in &args[1..] {
            match a.as_str() {
                "--ci" | "--ci=github" => ci = Some(init::Ci::Github),
                "--ci=gitlab" => ci = Some(init::Ci::Gitlab),
                "--ci=bitbucket" => ci = Some(init::Ci::Bitbucket),
                "--sarif" => sarif = true,
                "--hook" => hook = true,
                other if other.starts_with("--ci=") => return Err(format!("unknown CI host `{}` (github, gitlab or bitbucket)", &other[5..])),
                other => return Err(format!("unknown init argument `{other}` (see --help)")),
            }
        }
        if sarif && ci != Some(init::Ci::Github) {
            return Err("--sarif adds steps to the GitHub workflow, so it needs --ci".to_string());
        }
        return emit(&init::run(ci, sarif, hook)?).map(|_| Gate::Pass);
    }

    if args.first().map(String::as_str) == Some("backtest") {
        return backtest(args.into_iter().skip(1)).map(|_| Gate::Pass);
    }

    let (mut base, mut head, mut out, mut fail_on, mut budget) = (None, None, None, None, None);
    let mut format = Format::GithubMd;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (arg, None),
        };
        match flag.as_str() {
            "-h" | "--help" => return emit(HELP).map(|_| Gate::Pass),
            "-V" | "--version" => return emit(&format!("refract {}\n", env!("CARGO_PKG_VERSION"))).map(|_| Gate::Pass),
            "--base" => base = Some(value(&flag, inline, &mut it)?),
            "--head" => head = Some(value(&flag, inline, &mut it)?),
            "--format" => format = Format::parse(&value(&flag, inline, &mut it)?)?,
            "--out" => out = Some(value(&flag, inline, &mut it)?),
            "--budget" => {
                let v = value(&flag, inline, &mut it)?;
                budget = Some(v.parse::<usize>().ok().filter(|n| *n > 0).ok_or_else(|| format!("--budget needs a positive number of tokens, not `{v}`"))?);
            }
            "--fail-on" => fail_on = Some(Severity::parse(&value(&flag, inline, &mut it)?)?),
            other => return Err(format!("unknown argument `{other}` (see --help)")),
        }
    }

    if budget.is_some() && format != Format::Agent {
        return Err("--budget applies to --format agent".to_string());
    }
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let root = git::repo_root(&cwd)?;
    let base = match base {
        Some(b) if git::verify(&root, &b) => b,
        Some(b) => return Err(git::missing_ref(&root, &b)),
        None => {
            let (base, note) = git::default_base(&root)?;
            if let Some(note) = note {
                eprintln!("refract: {note}");
            }
            base
        }
    };
    if let Some(h) = &head {
        if !git::verify(&root, h) {
            return Err(git::missing_ref(&root, h));
        }
    }

    let report = report::analyze(&root, &base, head.as_deref())?;
    let text = render::render(format, &report, budget);
    match out {
        Some(path) => fs::write(&path, text).map_err(|e| format!("cannot write {path}: {e}"))?,
        None => emit(&text)?,
    }

    let Some(threshold) = fail_on else { return Ok(Gate::Pass) };
    let hits = report.findings.iter().filter(|f| f.severity <= threshold).count();
    if hits == 0 {
        return Ok(Gate::Pass);
    }
    eprintln!(
        "refract: {hits} issue{} at or above {} (--fail-on {}), risk {}",
        if hits == 1 { "" } else { "s" },
        threshold.key(),
        threshold.key(),
        report.risk.name()
    );
    Ok(Gate::Fail)
}

fn backtest(mut it: impl Iterator<Item = String>) -> Result<(), String> {
    let mut o = backtest::Options { head: "HEAD".to_string(), last: None, since: None, sample: None };
    let mut out = None;
    while let Some(arg) = it.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) => (f.to_string(), Some(v.to_string())),
            None => (arg, None),
        };
        match flag.as_str() {
            "--last" => {
                let v = value(&flag, inline, &mut it)?;
                o.last = Some(v.parse::<usize>().ok().filter(|n| *n > 0).ok_or_else(|| format!("--last needs a positive number of changes, not `{v}`"))?);
            }
            "--since" => o.since = Some(value(&flag, inline, &mut it)?),
            "--sample" => {
                let v = value(&flag, inline, &mut it)?;
                o.sample = Some(v.parse::<usize>().ok().filter(|n| *n > 1).ok_or_else(|| format!("--sample needs a number above 1 (score every n-th change), not `{v}`"))?);
            }
            "--head" => o.head = value(&flag, inline, &mut it)?,
            "--out" => out = Some(value(&flag, inline, &mut it)?),
            other => return Err(format!("unknown backtest argument `{other}` (see --help)")),
        }
    }
    if o.since.is_none() {
        o.last = o.last.or(Some(300));
    }
    let root = git::repo_root(&env::current_dir().map_err(|e| e.to_string())?)?;
    if !git::verify(&root, &o.head) {
        return Err(git::missing_ref(&root, &o.head));
    }
    let started = std::time::Instant::now();
    let (summary, table) = backtest::run(&root, &o)?;
    let changes = table.lines().count() - 1;
    let secs = started.elapsed().as_secs_f64();
    eprintln!("refract: scored {changes} changes in {secs:.1} s ({:.0} ms each)", secs * 1000.0 / changes as f64);
    if let Some(path) = out {
        fs::write(&path, table).map_err(|e| format!("cannot write {path}: {e}"))?;
    }
    emit(&summary)
}

fn value(flag: &str, inline: Option<String>, it: &mut impl Iterator<Item = String>) -> Result<String, String> {
    inline.or_else(|| it.next()).ok_or_else(|| format!("{flag} needs a value"))
}

/// Writes to stdout, treating a closed pipe (`refract | head`) as success.
fn emit(text: &str) -> Result<(), String> {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|_| out.flush()) {
        Err(e) if e.kind() != io::ErrorKind::BrokenPipe => Err(e.to_string()),
        _ => Ok(()),
    }
}
