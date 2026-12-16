//! refract: project a git diff into a risk report, blast radius and diagram.

mod checks;
mod git;
mod graph;
mod init;
mod parser;
mod render;
mod report;

use std::env;
use std::fs;
use std::io::{self, Write};
use std::process::ExitCode;

use render::Format;

const HELP: &str = "\
refract: project a git diff into a risk report, blast radius and diagram

Usage:
  refract [--base <ref>] [--head <ref>] [--format <fmt>] [--out <path>]
  refract init [--ci]

Options:
  --base <ref>     Base to compare against
                   (default: origin/main, then origin/master, then HEAD~1)
  --head <ref>     Head commit (default: the working tree, including staged,
                   unstaged and untracked files)
  --format <fmt>   github-md (default) | svg | agent | html
  --out <path>     Write to a file instead of stdout
  -V, --version    Print the version
  -h, --help       Print this help

Commands:
  init [--ci]      Write the refract Agent Skill to .agents/skills/refract and
                   link it into .claude/skills; --ci also writes
                   .github/workflows/refract.yml
";

fn main() -> ExitCode {
    match run(env::args().skip(1).collect()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("refract: {e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: Vec<String>) -> Result<(), String> {
    if args.first().map(String::as_str) == Some("init") {
        let mut ci = false;
        for a in &args[1..] {
            match a.as_str() {
                "--ci" => ci = true,
                other => return Err(format!("unknown init argument `{other}` (see --help)")),
            }
        }
        return emit(&init::run(ci)?);
    }

    let (mut base, mut head, mut out) = (None, None, None);
    let mut format = Format::GithubMd;
    let mut it = args.into_iter();
    while let Some(arg) = it.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((f, v)) if f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (arg, None),
        };
        match flag.as_str() {
            "-h" | "--help" => return emit(HELP),
            "-V" | "--version" => return emit(&format!("refract {}\n", env!("CARGO_PKG_VERSION"))),
            "--base" => base = Some(value(&flag, inline, &mut it)?),
            "--head" => head = Some(value(&flag, inline, &mut it)?),
            "--format" => format = Format::parse(&value(&flag, inline, &mut it)?)?,
            "--out" => out = Some(value(&flag, inline, &mut it)?),
            other => return Err(format!("unknown argument `{other}` (see --help)")),
        }
    }

    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let root = git::repo_root(&cwd)?;
    let base = match base {
        Some(b) if git::verify(&root, &b) => b,
        Some(b) => return Err(format!("`{b}` is not a commit")),
        None => git::default_base(&root)?,
    };
    if let Some(h) = &head {
        if !git::verify(&root, h) {
            return Err(format!("`{h}` is not a commit"));
        }
    }

    let report = report::analyze(&root, &base, head.as_deref())?;
    let text = render::render(format, &report);
    match out {
        Some(path) => fs::write(&path, text).map_err(|e| format!("cannot write {path}: {e}")),
        None => emit(&text),
    }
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
