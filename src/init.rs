//! `refract init [--ci [--sarif]]`: scaffolds the Agent Skill and, optionally, a GitHub Action.

use std::env;
use std::fs;
use std::io;
use std::path::Path;

use crate::git;

const SKILL: &str = r#"---
name: refract
description: Deterministic PR projection (risk score, blast radius, symbol changes, security and regression findings, Mermaid diagram) for the current git diff. Use when reviewing a pull request or branch, writing or updating a PR description, or posting PR review comments.
---

# refract: ground PR reviews in facts

`refract` reads the git diff and reports, without guessing: changed exported
symbols, downstream blast radius, architectural layers, and Critical/High/Medium
findings (unauthenticated routes, hardcoded secrets, dangerous sinks, new
dependencies, breaking exported-API changes, destructive migrations, circular
imports).

If `refract` is not on `PATH`, stop and tell the user to install it. Do not
substitute your own analysis for its output.

## 1. Read the brief instead of the full diff

```bash
refract --format agent --budget 3000                  # current branch + working tree vs origin/main
refract --base <ref> --format agent --budget 3000     # explicit base
refract --base <ref> --head <ref> --format agent --budget 3000   # two commits, ignoring the working tree
```

The brief is plain text, usually a fraction of the diff's tokens. `--budget`
is a ceiling for very large changes: most briefs are far smaller and are not
cut. When one is, a `budget:` line says what was left out; read those parts
with the `git diff` command the brief prints.

- `ISSUES`: numbered findings, most severe first, each with `file:line`. For a
  breaking change it names the callers that were not updated and quotes the
  call site (`> ...`), so you do not need to open those files.
- `FILES`: one line per changed file: status (`A`/`M`/`D`/`R`), layer, symbol
  changes (`+added ~changed !signature-changed -removed`), dependents, issues.
- `DIFF`: zero-context hunks, only for risky files (issues, removed or
  re-signed exports, server routes, auth and data code). Secrets are masked.
- `NOT SHOWN`: files summarized in `FILES` only. Read one with the `git diff`
  command the brief prints, and only if its summary is not enough.

Do not run `git diff` over the whole change before reading the brief.

## 2. Lead with Critical and High issues

Put every `CRITICAL` and `HIGH` issue at the top of your review, each with its
`file:line`. Check the code at that location before you repeat an issue; if it
is a false positive, say so and why. Then add your own review below.

## 3. Embed the visual projection

For a PR description:

```bash
refract --format github-md --out /tmp/refract.md
gh pr create --title "<title>" --body-file /tmp/refract.md     # new PR
gh pr edit <number> --body-file /tmp/refract.md                # existing PR
```

Put your own summary above the refract section when you write the body.

For a review comment:

```bash
refract --format github-md --out /tmp/refract.md
gh pr comment <number> --body-file /tmp/refract.md
```

## Rules

- Never print or paste secret values; refract masks them in its evidence.
- Do not claim a change is safe because refract found nothing: it checks
  specific patterns, not program behavior.
"#;

const WORKFLOW: &str = r#"name: refract

on:
  pull_request:
    types: [opened, synchronize, reopened]

permissions:
  contents: read
  pull-requests: write
{SARIF_PERMISSION}
jobs:
  projection:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
        with:
          fetch-depth: 0
          ref: ${{ github.event.pull_request.head.sha }}

      # Downloads the prebuilt binary for this refract version and checks its SHA-256.
      - name: Install refract
        env:
          REFRACT_VERSION: v{VERSION}
        run: |
          curl -fsSL "https://raw.githubusercontent.com/{REPO}/$REFRACT_VERSION/install.sh" | sh
          echo "$HOME/.local/bin" >> "$GITHUB_PATH"

      - name: Project the PR
        env:
          BASE_REF: ${{ github.base_ref }}
        run: refract --base "origin/$BASE_REF" --head HEAD --format github-md --out refract.md

      # Pull requests from forks get a read-only token, so this step fails for them.
      - name: Comment on the PR
        env:
          GH_TOKEN: ${{ github.token }}
          PR: ${{ github.event.pull_request.number }}
        run: gh pr comment "$PR" --body-file refract.md --edit-last || gh pr comment "$PR" --body-file refract.md

{SARIF_STEPS}      # Fails the check when an issue reaches the threshold. Set the REFRACT_FAIL_ON
      # repository variable to high or medium to be stricter, or delete this step.
      - name: Gate on severity
        env:
          BASE_REF: ${{ github.base_ref }}
          FAIL_ON: ${{ vars.REFRACT_FAIL_ON || 'critical' }}
        run: refract --base "origin/$BASE_REF" --head HEAD --format agent --out /dev/null --fail-on "$FAIL_ON"
"#;

/// Code scanning needs a public repository or GitHub Advanced Security, so these are opt-in.
const SARIF_STEPS: &str = r#"      # Findings appear as annotations on the changed lines and under Security > Code scanning.
      - name: Write SARIF
        env:
          BASE_REF: ${{ github.base_ref }}
        run: refract --base "origin/$BASE_REF" --head HEAD --format sarif --out refract.sarif

      - name: Upload to code scanning
        uses: github/codeql-action/upload-sarif@v4
        with:
          sarif_file: refract.sarif
          category: refract

"#;

/// The workflow installs the same refract version that wrote it, from this crate's repository.
fn workflow(sarif: bool) -> String {
    let repo = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/");
    WORKFLOW
        .replace("{VERSION}", env!("CARGO_PKG_VERSION"))
        .replace("{REPO}", repo)
        .replace("{SARIF_PERMISSION}", if sarif { "  security-events: write\n" } else { "" })
        .replace("{SARIF_STEPS}", if sarif { SARIF_STEPS } else { "" })
}

pub fn run(ci: bool, sarif: bool) -> Result<String, String> {
    let cwd = env::current_dir().map_err(|e| e.to_string())?;
    let root = git::repo_root(&cwd).unwrap_or(cwd);
    let mut log = String::new();

    write_new(&root, ".agents/skills/refract/SKILL.md", SKILL, &mut log)?;

    let skills = root.join(".claude/skills");
    fs::create_dir_all(&skills).map_err(|e| e.to_string())?;
    let link = skills.join("refract");
    if link.symlink_metadata().is_ok() {
        log.push_str("kept   .claude/skills/refract (already exists)\n");
    } else if symlink("../../.agents/skills/refract", &link).is_ok() {
        log.push_str("linked .claude/skills/refract -> ../../.agents/skills/refract\n");
    } else {
        write_new(&root, ".claude/skills/refract/SKILL.md", SKILL, &mut log)?;
    }

    if ci {
        write_new(&root, ".github/workflows/refract.yml", &workflow(sarif), &mut log)?;
    }
    Ok(log)
}

/// Writes `rel` under `root` unless it already exists.
fn write_new(root: &Path, rel: &str, content: &str, log: &mut String) -> Result<(), String> {
    let path = root.join(rel);
    if path.exists() {
        log.push_str(&format!("kept   {rel} (already exists)\n"));
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    fs::write(&path, content).map_err(|e| format!("cannot write {rel}: {e}"))?;
    log.push_str(&format!("wrote  {rel}\n"));
    Ok(())
}

#[cfg(unix)]
fn symlink(target: &str, link: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// Directory symlinks need extra privileges on Windows; the caller falls back to a copy.
#[cfg(not(unix))]
fn symlink(_target: &str, _link: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "symlinks unavailable"))
}
