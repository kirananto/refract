//! `refract init [--ci[=<host>] [--sarif]] [--hook]`: scaffolds the Agent Skill and, optionally,
//! the CI configuration for GitHub, GitLab or Bitbucket and a `pre-push` hook.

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
- `FILES`: one line per changed file: status (`A`/`M`/`D`/`R`), layer, lines
  added and removed (`+3/-2`), symbol changes
  (`+added ~changed !signature-changed -removed`), dependents, issues.
- `DIFF`: zero-context hunks, only for risky files (issues, removed or
  re-signed exports, server routes, auth and data code). Secrets are masked.
- `NOT SHOWN`: how many files have no hunk under `DIFF`. Read one with the
  `git diff` command the brief prints, and only if its `FILES` line is not enough.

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

/// GitLab keeps one `.gitlab-ci.yml`, so the job lives in its own file to be included.
const GITLAB: &str = r#"# Written by `refract init --ci=gitlab`. Include it from .gitlab-ci.yml:
#
#   include:
#     - local: .gitlab/ci/refract.yml
#
# On each merge request pipeline it keeps the HTML report as an artifact, linked from the merge
# request, and fails when an issue is Critical (set the REFRACT_FAIL_ON CI/CD variable to high
# or medium to be stricter).
#
# To also post the report as a merge request note, add a project access token with the `api`
# scope as the masked CI/CD variable REFRACT_GITLAB_TOKEN. The note is updated on later pipelines.
refract:
  stage: test
  image: alpine:3
  rules:
    - if: $CI_PIPELINE_SOURCE == "merge_request_event"
  variables:
    GIT_DEPTH: 0
    REFRACT_VERSION: v{VERSION}
  before_script:
    - apk add --no-cache curl git >/dev/null
    # Downloads the prebuilt binary for this refract version and checks its SHA-256.
    - curl -fsSL "https://raw.githubusercontent.com/{REPO}/$REFRACT_VERSION/install.sh" | sh
    - export PATH="$HOME/.local/bin:$PATH"
  script:
    - BASE="$CI_MERGE_REQUEST_DIFF_BASE_SHA"
    - refract --base "$BASE" --head HEAD --format html --out refract.html
    - refract --base "$BASE" --head HEAD --format github-md --out refract.md
    - |
      if [ -n "$REFRACT_GITLAB_TOKEN" ]; then
        api="$CI_API_V4_URL/projects/$CI_PROJECT_ID/merge_requests/$CI_MERGE_REQUEST_IID/notes"
        # The first line marks the note as refract's; Markdown does not render it.
        { echo '[//]: # (refract)'; echo; cat refract.md; } > note.md
        # The note an earlier pipeline left, if any: in the API's JSON its id comes just before its body.
        id=$(curl -fsS -H "PRIVATE-TOKEN: $REFRACT_GITLAB_TOKEN" "$api?sort=desc&per_page=100" | tr '{' '\n' | grep -F '"body":"[//]: # (refract)' | sed -n 's/^"id":\([0-9]*\),.*/\1/p' | head -n 1)
        if [ -n "$id" ]; then
          curl -fsS -o /dev/null -X PUT -H "PRIVATE-TOKEN: $REFRACT_GITLAB_TOKEN" --data-urlencode "body@note.md" "$api/$id" || echo "refract: could not update the merge request note"
        else
          curl -fsS -o /dev/null -H "PRIVATE-TOKEN: $REFRACT_GITLAB_TOKEN" --data-urlencode "body@note.md" "$api" || echo "refract: could not post the merge request note"
        fi
      fi
    # Fails the job when an issue reaches the threshold.
    - refract --base "$BASE" --head HEAD --format agent --out /dev/null --fail-on "${REFRACT_FAIL_ON:-critical}"
  artifacts:
    when: always
    expose_as: refract report
    paths:
      - refract.html
"#;

/// Written only when the repository has no `.gitlab-ci.yml` yet.
const GITLAB_ROOT: &str = "include:\n  - local: .gitlab/ci/refract.yml\n";

/// Bitbucket Cloud renders neither Mermaid nor HTML in comments, so the comment is the brief.
const BITBUCKET: &str = r#"# Written by `refract init --ci=bitbucket`.
#
# On each pull request it keeps the HTML report as an artifact and fails when an issue is
# Critical (set the REFRACT_FAIL_ON repository variable to high or medium to be stricter).
#
# To also post the brief as a pull request comment, add a repository access token with the
# pull request write scope as the secured repository variable REFRACT_BITBUCKET_TOKEN.
# Each pipeline adds one comment.
image: atlassian/default-image:4

pipelines:
  pull-requests:
    '**':
      - step:
          name: refract
          clone:
            depth: full
          script:
            # Downloads the prebuilt binary for this refract version and checks its SHA-256.
            - curl -fsSL "https://raw.githubusercontent.com/{REPO}/v{VERSION}/install.sh" | sh
            - export PATH="$HOME/.local/bin:$PATH"
            - git fetch -q origin "+refs/heads/$BITBUCKET_PR_DESTINATION_BRANCH:refs/remotes/origin/$BITBUCKET_PR_DESTINATION_BRANCH"
            - BASE="origin/$BITBUCKET_PR_DESTINATION_BRANCH"
            - refract --base "$BASE" --head HEAD --format html --out refract.html
            - refract --base "$BASE" --head HEAD --format agent --budget 3000 --out refract.txt
            - |
              if [ -n "$REFRACT_BITBUCKET_TOKEN" ]; then
                # The brief as one JSON string, shown as a code block.
                body=$(tr '\t' ' ' < refract.txt | tr -d '\000-\010\013-\037' | sed -e 's/\\/\\\\/g' -e 's/"/\\"/g' | awk '{ printf "%s\\n", $0 }')
                printf '{"content":{"raw":"```\\n%s```"}}' "$body" > comment.json
                curl -fsS -o /dev/null -X POST -H "Authorization: Bearer $REFRACT_BITBUCKET_TOKEN" -H "Content-Type: application/json" --data-binary @comment.json "https://api.bitbucket.org/2.0/repositories/$BITBUCKET_REPO_FULL_NAME/pullrequests/$BITBUCKET_PR_ID/comments" || echo "refract: could not post the pull request comment"
              fi
            # Fails the step when an issue reaches the threshold.
            - refract --base "$BASE" --head HEAD --format agent --out /dev/null --fail-on "${REFRACT_FAIL_ON:-critical}"
          artifacts:
            - refract.html
"#;

/// Runs the gate on each commit being pushed. Without refract on PATH it lets the push through.
const HOOK: &str = r#"#!/bin/sh
# Written by `refract init --hook`. Stops a push that carries a Critical issue.
# Push anyway with `git push --no-verify`; set REFRACT_FAIL_ON to high or medium to be stricter.
command -v refract >/dev/null 2>&1 || exit 0
level="${REFRACT_FAIL_ON:-critical}"
status=0
# One line per ref being pushed: <local ref> <local sha> <remote ref> <remote sha>.
while read -r _ sha _ _; do
  # All zeros: the ref is being deleted.
  case "$sha" in *[!0]*) ;; *) continue ;; esac
  if ! refract --head "$sha" --format agent --out /dev/null --fail-on "$level"; then
    refract --head "$sha" --format agent | sed -n '/^ISSUES/,/^$/p' >&2
    status=1
  fi
done
exit $status
"#;

/// Which host's CI configuration `--ci` writes.
#[derive(Clone, Copy, PartialEq)]
pub enum Ci {
    Github,
    Gitlab,
    Bitbucket,
}

fn pinned(template: &str) -> String {
    let repo = env!("CARGO_PKG_REPOSITORY").trim_start_matches("https://github.com/");
    template.replace("{VERSION}", env!("CARGO_PKG_VERSION")).replace("{REPO}", repo)
}

/// The workflow installs the same refract version that wrote it, from this crate's repository.
fn workflow(sarif: bool) -> String {
    pinned(WORKFLOW)
        .replace("{SARIF_PERMISSION}", if sarif { "  security-events: write\n" } else { "" })
        .replace("{SARIF_STEPS}", if sarif { SARIF_STEPS } else { "" })
}

pub fn run(ci: Option<Ci>, sarif: bool, hook: bool) -> Result<String, String> {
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

    match ci {
        Some(Ci::Github) => write_new(&root, ".github/workflows/refract.yml", &workflow(sarif), &mut log)?,
        Some(Ci::Gitlab) => {
            write_new(&root, ".gitlab/ci/refract.yml", &pinned(GITLAB), &mut log)?;
            if root.join(".gitlab-ci.yml").exists() {
                log.push_str("kept   .gitlab-ci.yml: add `- local: .gitlab/ci/refract.yml` to its `include:` list\n");
            } else {
                write_new(&root, ".gitlab-ci.yml", GITLAB_ROOT, &mut log)?;
            }
        }
        Some(Ci::Bitbucket) => {
            if root.join("bitbucket-pipelines.yml").exists() {
                // Bitbucket has no include: the step has to be merged by hand.
                log.push_str("kept   bitbucket-pipelines.yml: copy the `pull-requests` step from bitbucket-pipelines.refract.yml into it\n");
                write_new(&root, "bitbucket-pipelines.refract.yml", &pinned(BITBUCKET), &mut log)?;
            } else {
                write_new(&root, "bitbucket-pipelines.yml", &pinned(BITBUCKET), &mut log)?;
            }
        }
        None => {}
    }
    if hook {
        // Where git looks for hooks here: `.git/hooks`, a worktree's own, or `core.hooksPath`.
        let path = git::run(&root, &["rev-parse", "--git-path", "hooks/pre-push"])?;
        let path = path.trim();
        let rel = Path::new(path).strip_prefix(&root).map_or(path.to_string(), |p| p.to_string_lossy().replace('\\', "/"));
        let existed = root.join(&rel).exists();
        write_new(&root, &rel, HOOK, &mut log)?;
        if !existed {
            executable(&root.join(&rel)).map_err(|e| format!("cannot make {rel} executable: {e}"))?;
        }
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
fn executable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

/// Git for Windows runs hooks through its own `sh`, whatever the file's mode.
#[cfg(not(unix))]
fn executable(_path: &Path) -> io::Result<()> {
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
