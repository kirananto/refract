//! `refract init [--ci[=<host>] [--sarif]] [--hook]`: scaffolds the Agent Skill and, optionally,
//! the CI configuration for GitHub, GitLab or Bitbucket and a `pre-push` hook.

use std::env;
use std::fs;
use std::io;
use std::path::Path;

use crate::git;

const SKILL: &str = r#"---
name: refract
description: Deterministic facts about the current git diff (changed symbols, the files that depend on them, security and regression findings, a Mermaid impact map) and the format for posting them. Use when reviewing a pull request or branch, writing or updating a PR description, or posting PR review comments, summary or inline.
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

## 2. Check every issue before you repeat it

Open the code at each `CRITICAL` and `HIGH` issue's `file:line`. Either confirm
it, or call it a false positive and say why. Then do your own review.

## 3. Post the review

One review per push: a summary, and inline comments on the lines they are about.
Keep both in exactly this shape, so every refract review reads the same.

**Priorities.** Every point carries one of four tags. An issue refract reported
keeps its own: Critical is P1, High is P2, Medium is P3. Grade your own findings
the same way:

| Tag | In a table | On a label line | Means |
| :-- | :-- | :-- | :-- |
| P1 Critical | `p1.svg` | `p1-critical.svg` | Do not merge: it breaks a caller, leaks a secret or loses data |
| P2 High | `p2.svg` | `p2-high.svg` | Fix before merging: a likely bug, regression or missing check |
| P3 Medium | `p3.svg` | `p3-medium.svg` | Should be fixed, here or in a follow-up: an edge case, a missing test |
| P4 Note | `p4.svg` | `p4-note.svg` | No change needed to merge: docs, naming, a question |

The images are at `https://kirananto.github.io/refract/assets/brand/tag/`. Use
the short one in a table: GitHub shrinks a wider image there.

**The summary.** Start it with this line, unchanged except for the conclusion:

```markdown
<a href="https://github.com/kirananto/refract"><img src="https://kirananto.github.io/refract/assets/brand/mark.svg" width="20" height="20" align="absmiddle" alt="refract"></a>&nbsp; **refract review** · <your conclusion in one sentence>
```

Then, in this order, leaving out a part that would be empty:

```markdown
| Priority | Where | What |
| :-- | :-- | :-- |
| <img src="https://kirananto.github.io/refract/assets/brand/tag/p1.svg" height="20" alt="P1 Critical"> | `src/config.ts:1` | AWS access key ID committed · `secret` |
| <img src="https://kirananto.github.io/refract/assets/brand/tag/p3.svg" height="20" alt="P3 Medium"> | `src/services/cart.ts:14` | The total is rounded before the discount is applied |

<sub>Not an issue: `src/routes/admin.ts:6` `unauth-route`, the router is guarded in `src/app.ts:12`.</sub>

<details open>
<summary>Impact map</summary>

<img src="<the picture's address>" alt="Impact map">

</details>

<details>
<summary>Full refract report</summary>

(the whole output of `refract --format github-md`, unchanged)

</details>
```

- The table has one row for each point that stands: the issues refract reported
  that you confirmed, then your own, most urgent first. `What` is a few words,
  ending with refract's rule when the issue is refract's; the inline comment
  carries the detail.
- "Not an issue" names each issue refract reported that you checked and
  dismissed, with the reason in a few words.
- The picture is optional: see "The picture" below. Without it, leave that
  block out; the folded report has the same map as a diagram.
- When nothing stands, the conclusion is "no issues found" and the summary is
  that line, the picture and the folded report.
- No greeting, no retelling of what the change does, no praise, no sign-off,
  and no emoji.

**Inline comments.** One for each row of the table whose line is part of the
diff. Each starts with a label line: the mark, the tag, and refract's rule when
the issue is refract's.

```markdown
<img src="https://kirananto.github.io/refract/assets/brand/mark.svg" width="20" height="20" align="absmiddle" alt="refract">&nbsp; <img src="https://kirananto.github.io/refract/assets/brand/tag/p2-high.svg" height="20" align="absmiddle" alt="P2 High">&nbsp; `unauth-route`

`DELETE /admin/users/:id` has no auth check, so anyone can delete a user.
```

- Then one or two sentences: what is wrong and what it breaks. Do not quote the
  line; the comment already sits on it.
- When the fix is a few lines on exactly the commented lines, end with a
  GitHub `suggestion` block.
- At most ten. Never one for a dismissed issue, and never the same point twice.

**The picture.** `refract --format svg` draws the same map as an animated
picture. GitHub shows a picture only from an address, so it has to be pushed.
Do this only in a public repository you may push to; it adds one ref outside
the branches, replaced on each push, and touches no branch:

```bash
refract --format svg --out /tmp/refract.svg
blob=$(git hash-object -w /tmp/refract.svg)
tree=$(printf '100644 blob %s\tmap.svg\n' "$blob" | git mktree)
commit=$(git commit-tree "$tree" -m "refract: impact map for #<number>")
git push --force origin "${commit}:refs/refract/pr-<number>"
```

The picture's address is
`https://raw.githubusercontent.com/<owner>/<repo>/<the commit's full hash>/map.svg`.
A private repository does not serve that address to a comment: leave the
picture out there.

**Send it as one review**, so the author gets one notification:

```bash
refract --format json --out /tmp/refract.json    # the exact file and line of every issue
gh api repos/{owner}/{repo}/pulls/<number>/reviews --input /tmp/review.json
```

`/tmp/review.json` is
`{"event": "COMMENT", "body": "<the summary>", "comments": [{"path": "<file>", "line": <line>, "side": "RIGHT", "body": "<inline comment>"}]}`.
GitHub rejects the whole review if a `line` is not in the diff: an issue with
line 0, or on a line the change did not touch, goes in the summary table only.
With no inline comments, post the summary with
`gh pr comment <number> --body-file <file>`.

## 4. Put the report in the PR description

```bash
refract --format github-md --out /tmp/refract.md
gh pr create --title "<title>" --body-file /tmp/refract.md     # new PR
gh pr edit <number> --body-file /tmp/refract.md                # existing PR
```

Write your own summary above the refract section. Leave refract's first line
(its mark and the refs), its tags and its last line as they are.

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
