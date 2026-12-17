<p align="center">
  <img src="docs/assets/brand/logo.svg#gh-light-mode-only" alt="refract" width="300">
  <img src="docs/assets/brand/logo-light.svg#gh-dark-mode-only" alt="refract" width="300">
</p>

# refract

**Review the change, not the diff: what a pull request touches, what depends on it, and the facts for AI reviewers with 89% fewer tokens.**

<p align="center">
  <a href="https://kirananto.github.io/refract/">Website</a> ·
  <a href="https://kirananto.github.io/refract/demo/report.html">Live report</a> ·
  <a href="#agent-setup-60-seconds">Agent setup</a> ·
  <a href="ROADMAP.md">Roadmap</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="https://kirananto.github.io/refract/brand/">Brand kit</a>
</p>

`refract` is a single Rust binary with **zero dependencies** (only `std`). It shells out to `git`, parses
TypeScript/JavaScript, Python, Rust, Go, Java, Kotlin, C#, PHP, Ruby, Swift, Dart, Scala and Elixir, builds a repo-wide
import graph (following
tsconfig `paths` aliases, monorepo package names and their `exports` maps), and projects the diff into:

| Format | For |
| --- | --- |
| `agent` | A plain-text review brief that replaces the full diff for AI agents |
| `github-md` | PR descriptions and comments: verdict, numbered issues, Mermaid impact map (the default) |
| `svg` | An animated, script-free impact picture that GitHub renders (light/dark aware) |
| `html` | A self-contained page with pan/zoom and clickable issues |
| `sarif` | SARIF 2.1.0 for GitHub code scanning: findings as annotations on the changed lines |
| `json` | The same facts for a workflow or tool to read: files, symbols, dependents, findings |

Output is deterministic: no AI, no network, same refs → byte-identical output.

<p align="center">
  <img src="docs/assets/sample.svg" alt="refract's impact map for the test fixture: changed files on the left, the unchanged files that depend on them on the right, and the numbered issues underneath" width="860">
</p>

## Why: fewer tokens, fewer tool calls

An AI reviewer normally reads the whole `git diff`, then opens and greps other files to find out who
calls what changed. The brief does both jobs up front:

- **Risky hunks verbatim, everything else in one line.** Zero-context hunks only for files with issues,
  removed or re-signed exports, server routes, or auth/data code. Whitespace-only hunks and blank
  lines are dropped, secrets are masked.
- **Callers resolved.** A breaking change names the callers that were not updated and quotes the call
  site, so the agent does not have to open them.

Measured on 6,828 changes that landed in eight public repositories (Django, Rails, Home Assistant,
Flutter, Grafana, Next.js, Kubernetes and Kafka) between September 2025 and December 2026:

| | Tokens (≈ bytes / 4) | Median change |
| --- | --: | --: |
| Full `git diff` | 43,503,954 | 1,277 |
| refract brief | 4,624,251 (**−89%**) | 220 |

That excludes the caller lookups the brief also saves. Per repository the saving runs from 76%
(Rails) to 92% (Kubernetes). On a small change the brief can be *larger* than the diff, because it
adds the caller and issue facts: that happened on 492 of the 6,828 (7%), and the test fixture's is
~866 vs ~640 tokens. [`bench/results/SUMMARY.md`](bench/results/SUMMARY.md) has every table, and
`bench/backtest.sh` reruns it.

One run takes about a second: 1.1 s at the median over 770 of those changes, run one at a time on
an 8-core laptop, with nine in ten under 3.0 s and the slowest at 5.2 s. The median per repository
runs from 0.17 s (Django, Flutter) to 2.8 s (Kubernetes, 32,000 files). A change to a file that
most of a large repository imports is the slow case.

```
REFRACT BRIEF main..feature risk=CRITICAL
7 files +25/-8 | 7 unchanged dependents | no test files changed
...
ISSUES (most severe first; check each in the code)
#1 CRITICAL breaking-change app/utils.py:1 format_name removed but 1 caller not updated: app/api.py:5
  > return {"name": format_name(user.first, user.last)}
#2 CRITICAL secret src/config.ts:1 AWS access key ID committed
  > export const AWS_ACCESS_KEY_ID = 'AKIA…';
...
FILES
M src/lib/pricing.ts [core] +3/-2 !calculatePrice(base)->(base, currency) | 8 dependents | tests: pricing.test.ts | #4 #5
...
DIFF (risky files only, no context lines)
@@ src/lib/pricing.ts:1
-export function calculatePrice(base: number): number {
+export function calculatePrice(base: number, currency: string): number {
...
NOT SHOWN (the hunks of 2 other files; read one with `git diff main...feature -- <path>`)
```

## For humans: the impact map

`refract --format github-md` on the test fixture opens with refract's mark and the two refs, then
the level as a tag and what was found
(<img src="docs/assets/brand/tag/critical.svg" height="20" align="absmiddle" alt="CRITICAL"> **2 breaking changes · 2 leaked secrets · 1 unprotected route · 1 dangerous call**),
then the issues, each with its priority
(<img src="docs/assets/brand/tag/p1-critical.svg" height="20" align="absmiddle" alt="P1 Critical">
<img src="docs/assets/brand/tag/p2-high.svg" height="20" align="absmiddle" alt="P2 High">
<img src="docs/assets/brand/tag/p3-medium.svg" height="20" align="absmiddle" alt="P3 Medium">), then the map.
Its colours are tints that read on GitHub's light and dark pages. When some files have an issue or
a link, a changed file with neither is left to the file list below it, in the picture as well:

```mermaid
flowchart LR
  classDef crit fill:#ef4444,fill-opacity:0.14,stroke:#ef4444,stroke-width:2px
  classDef high fill:#f97316,fill-opacity:0.14,stroke:#f97316,stroke-width:2px
  classDef added fill:#22c55e,fill-opacity:0.12,stroke:#22c55e,stroke-width:1.5px
  classDef modified fill:#f59e0b,fill-opacity:0.12,stroke:#f59e0b,stroke-width:1.5px
  classDef impacted fill:#8b949e,fill-opacity:0.08,stroke:#8b949e,stroke-dasharray:4 3
  classDef broken fill:#ef4444,fill-opacity:0.14,stroke:#ef4444,stroke-width:2px,stroke-dasharray:4 3
  subgraph changed["Changed in this PR"]
    c0["<b>utils.py</b> · edited<br/>− format_name<br/>⚠ issue 1"]
    c1["<b>config.ts</b> · new<br/>+ AWS_ACCESS_KEY_ID<br/>+ RELEASE_TOKEN_SHA<br/>+ REQUEST_NAMESPACE_TOKEN<br/>+1 more<br/>⚠ issues 2, 3"]
    c2["<b>pricing.ts</b> · edited<br/>! calculatePrice(base, currency)<br/>⚠ issues 4, 5"]
    c3["<b>cart.ts</b> · edited<br/>~ cartTotal<br/>⚠ issue 8"]
    c4["<b>admin.ts</b> · new<br/>+ adminRouter<br/>⚠ issues 6, 7"]
    c5["<b>package.json</b> · edited<br/>⚠ issue 9"]
    c6["<b>discount.ts</b> · new<br/>+ discount"]
  end
  subgraph deps["Depend on them · not changed"]
    d0["<b>checkout.ts</b><br/>uses calculatePrice, cartTotal<br/>❌ not updated"]
    d1["<b>api.py</b><br/>uses format_name<br/>❌ not updated"]
    d2["<b>report.ts</b><br/>uses calculatePrice<br/>❌ not updated"]
    d3["<b>orders.ts</b><br/>uses calculatePrice<br/>❌ not updated"]
    d4["<b>invoice.ts</b><br/>uses calculatePrice<br/>❌ not updated"]
    d5["<b>pricing.test.ts</b><br/>uses calculatePrice<br/>❌ not updated"]
    dmore["+1 more file"]
  end
  c2 --> c3
  c3 --> c6
  c6 --> c3
  c2 ==>|"calculatePrice"| d0
  c3 -.->|"cartTotal"| d0
  c0 ==>|"format_name"| d1
  c2 ==>|"calculatePrice"| d2
  c2 ==>|"calculatePrice"| d3
  c2 ==>|"calculatePrice"| d4
  c2 ==>|"calculatePrice"| d5
  class c0,c1 crit
  class c2,c3,c4 high
  class c6 added
  class c5 modified
  class dmore impacted
  class d0,d1,d2,d3,d4,d5 broken
  linkStyle 3,5,6,7,8,9 stroke:#ef4444,stroke-width:2.5px
  style changed fill:none,stroke:#8b949e,stroke-opacity:0.5
  style deps fill:none,stroke:#8b949e,stroke-opacity:0.5
```

The SVG (shown at the top of this page) tells the same story left to right: what changed (each symbol
change in words, numbered issue markers, a language badge per file), which unchanged files depend on
it (red **NOT UPDATED** when a caller will break, with an animated arrow), and the numbered issues
underneath. `--format html` adds pan, zoom and clickable issues: see the
[live report](https://kirananto.github.io/refract/demo/report.html).

## Install

refract needs `git` and nothing else. Each [release](https://github.com/kirananto/refract/releases)
has a prebuilt binary for Linux (x86_64 and arm64, static), macOS (Intel and Apple silicon) and
Windows (x86_64). The install script downloads the one for your machine and checks its SHA-256
before installing anything.

Linux and macOS (installs to `~/.local/bin`):

```bash
curl -fsSL https://raw.githubusercontent.com/kirananto/refract/main/install.sh | sh
```

Windows (PowerShell; installs to `%LOCALAPPDATA%\refract\bin`):

```powershell
irm https://raw.githubusercontent.com/kirananto/refract/main/install.ps1 | iex
```

Set `REFRACT_VERSION` (for example `v0.2.0`) to pin a release, and `REFRACT_INSTALL_DIR` to choose
where the binary goes.

With a Rust toolchain you can build it instead:

```bash
cargo install --locked --git https://github.com/kirananto/refract
```

From a checkout, use `cargo install --path .`.

## Usage

```
refract [--base <ref>] [--head <ref>] [--format agent|github-md|svg|html|sarif|json] [--out <path>] [--fail-on <severity>] [--budget <tokens>]
refract init [--ci[=github|gitlab|bitbucket] [--sarif]] [--hook]
refract backtest [--last <n>] [--since <date>] [--sample <n>] [--head <ref>] [--out <path>]
refract --version | --help
```

- `--format` defaults to `github-md`.
- `--base` defaults to the remote's default branch (`origin` first: its `HEAD`, then `main`, then
  `master`), then a local `main` or `master` you are not on, then `HEAD~1`. The diff starts at the
  merge base. When refract falls back to anything but a remote branch it says so on stderr.
- In a shallow clone that does not hold the base (the default for `actions/checkout`), refract
  stops with exit status 2 and the fetch command to run. It never reports on an empty comparison.
- Without `--head`, refract compares against the working tree: staged, unstaged and untracked files.
- `--budget <tokens>` (agent brief only) fits the brief in about that many tokens, keeping a 10%
  margin because the size is an estimate (4 characters per token). It cuts diff lines
  first, then evidence lines, then files without issues, and only then the least severe issues, and says
  what it cut so the agent can fetch it with `git diff`.
- `--fail-on critical|high|medium|info` exits with status 1 when any issue reaches that severity
  (output is still written). Exit status 2 means refract itself failed.

```bash
refract --format agent                                   # brief for this branch + uncommitted work
refract --base main --head HEAD --format svg --out pr.svg
refract --format github-md --out /tmp/pr.md && gh pr edit 42 --body-file /tmp/pr.md
refract --base origin/main --head HEAD --out /dev/null --fail-on high   # CI gate
```

`--format sarif` writes SARIF 2.1.0 for GitHub code scanning (or any SARIF dashboard). Findings
become annotations on the changed lines; accepted findings are uploaded as suppressed.
`refract init --ci --sarif` writes these steps into the workflow for you. By hand, in a workflow
with `permissions: security-events: write`:

```yaml
- run: refract --base "origin/${{ github.base_ref }}" --head HEAD --format sarif --out refract.sarif
- uses: github/codeql-action/upload-sarif@v4
  with:
    sarif_file: refract.sarif
    category: refract
```

### JSON

`--format json` prints the facts behind every other format, for a workflow or a tool to read
instead of scraping the Markdown. Keys are only ever added, never renamed or removed.
For the test fixture (shortened where marked):

```jsonc
{
  "refract": "0.2.0",
  "base": "main",
  "head": "feature",
  "level": "critical",
  "tests_changed": false,
  "diff_bytes": 2555,
  "files": [
    // … 3 files
    {
      "path": "src/lib/pricing.ts",
      "status": "modified",
      "layer": "Core Logic",
      "added": 3,
      "removed": 2,
      "symbols": [
        { "name": "calculatePrice", "kind": "fn", "change": "signature-changed", "line": 1, "old": "export function calculatePrice(base: number): number", "new": "export function calculatePrice(base: number, currency: string): number" }
      ],
      "dependents": ["src/app.ts", "src/jobs/report.ts", "src/routes/orders.ts", "src/services/cart.ts", "src/services/checkout.ts", "src/services/discount.ts", "src/services/invoice.ts", "tests/pricing.test.ts"],
      "tests": ["tests/pricing.test.ts"],
      "untested": []
    },
    // … 3 files
  ],
  "reached": ["app/api.py", "src/app.ts", "src/jobs/report.ts", "src/routes/orders.ts", "src/services/checkout.ts", "src/services/invoice.ts", "tests/pricing.test.ts"],
  "vendored": {},
  "findings": [
    // … 1 finding
    { "n": 2, "severity": "critical", "rule": "secret", "file": "src/config.ts", "line": 1, "message": "AWS access key ID committed", "evidence": "export const AWS_ACCESS_KEY_ID = 'AKIA…';" },
    // … 3 findings
    { "n": 6, "severity": "high", "rule": "unauth-route", "file": "src/routes/admin.ts", "line": 6, "message": "New route DELETE /admin/users/:id has no auth/guard/middleware nearby", "evidence": "adminRouter.delete('/admin/users/:id', async (req, res) => {" }
    // … 3 findings
  ],
  "accepted": []
}
```

- `level` is the severity of the worst finding (`low` when there is none), the same value
  `--fail-on` compares against.
- `status` is `added`, `modified`, `deleted` or `renamed`; a symbol's `change` is `added`,
  `modified`, `signature-changed` or `deleted`. `old` and `new` are present on a signature change,
  `moved` and `renamed` when the symbol went to another file or name.
- `dependents` are the files that import a changed file, directly or through others; `reached`
  is every unchanged file among them.
- `findings` are numbered as in the other formats. `accepted` holds the ones a `refract-ignore`
  comment or `.refract` accepted, each with its `reason`. Secrets are masked.

Code scanning needs a public repository or GitHub Advanced Security, which is why the upload is
opt-in.

## Try it on your own history

Before you make a check required, see what it would have said about changes your team remembers:

```bash
refract backtest --last 300
```

It scores the last 300 changes that landed on the current branch (a merged pull request, a squashed
commit or a direct push), each against its parent, and marks the ones a later commit reverted. A
revert is recognised by `This reverts commit <sha>` or by a subject that quotes the original
(`Revert "..."`); a reverted commit inside a merged branch counts against the merge. It prints:

- how often each risk level was reverted, with the counts behind each rate;
- the same group sizes filled with the largest changes first. Large changes are reverted more
  often whatever they contain, so this is the line a risk level has to beat;
- the rate for each layer and each kind of finding;
- the brief's size against the diff.

`--since <date>` takes a window instead of a count (both together: the newest `<n>` since then),
`--head <ref>` scores another branch, and `--out changes.tsv` writes one line per change for a
spreadsheet. A revert is the only failure git records, so a change that was fixed forward counts
as fine, and a few hundred changes hold only a handful of reverts: read the counts, not only the
rates. For a year of history, `--sample 10` scores every reverted change and one in ten of the
others (each of which then counts ten times), which keeps every revert for a tenth of the time.

### What it said about eight public repositories

`bench/backtest.sh` ran this on every change that landed in Django, Rails, Home Assistant, Flutter,
Grafana, Next.js, Kubernetes and Kafka between September 2025 and December 2026: 68,756 changes,
of which 411 (0.60%) were later reverted. Every reverted change was scored and one in ten of the
others, so the reverted counts below are exact and the change counts are estimates from that
sample. The list of repositories was fixed before any result was seen.

| | Changes | Reverted | Rate |
| --- | --: | --: | --: |
| Critical | 971 | 11 | 1.13% |
| High | 12,210 | 100 | 0.82% |
| Medium | 2,986 | 26 | 0.87% |
| Low | 52,524 | 274 | 0.52% |

**The risk level does not tell you which changes will be reverted.** Critical and High changes
were reverted 1.6 times as often as Low ones. Ranking the same changes by lines changed alone, in
groups of the same sizes, separates them 2.1 times, and nearly all of that is one repository:
Flutter, where a bot reverts whatever breaks the build and large changes break it most (7.0 times;
between 0 and 1.9 in the other seven). Without Flutter the level does better than size, 1.9 times
against 1.6, and still falls short of two. The fact that comes closest is how many unchanged files
a change reaches: ranked by that alone, the same groups separate 2.4 times without Flutter.

What the tables do show:

- A change to documents and assets only was reverted a third as often as the rest (4 of 2,474).
- A change that reaches five or more unchanged files was reverted twice as often as one that
  reaches fewer; one with no test file changed, about half as often as one with tests.
- `secret` findings were on about 130 changes and none was reverted. The first run had them on
  about 600: some 470 were one false positive, a translation key that names a password, which is
  fixed and not in these tables.
- Findings such as `untested-blast-radius` and `breaking-change` were no more common on reverted
  changes than size alone explains.

So read a finding as something specific to look at, not as a forecast, and do not use the level to
decide how much review a change gets. A revert is also a narrow measure: a change that was fixed
forward, or a secret that leaked, never shows up as one.

## Languages and frameworks

Each language has its own parser for imports, exported symbols and routes, and its imports are
resolved the way that language's build resolves them, so a changed file leads to its callers.

| Language | Imports resolve through | Route and auth checks |
| --- | --- | --- |
| TypeScript, JavaScript | Relative paths, tsconfig `paths` (with `extends` and project `references`), workspace package names and their `exports` maps | Express, Fastify, Next.js, NestJS |
| Python | Packages and relative imports | Flask, FastAPI |
| Rust | `crate::`, `super::` and `mod` paths | actix, axum |
| Go | The `go.mod` module path | gin, chi, net/http |
| Java | Packages mapped to directories, static imports | Spring, JAX-RS, Javalin |
| Kotlin | Packages mapped to directories, top-level functions | Ktor |
| C# | Namespaces (files declaring the namespace whose types the importer names) | ASP.NET controllers and minimal APIs |
| PHP | Composer PSR-4 roots | Laravel, Symfony |
| Ruby | `require_relative`, `require` from `lib/`, Rails/Zeitwerk autoloading | Rails, Sinatra |
| Swift | The module's other files, by the types and functions a file names | Vapor |
| Dart | Relative paths and `package:` URIs (through `pubspec.yaml`), `export` and `part` | shelf_router |
| Scala | Packages mapped to directories, `{A, B}` and `_` imports | http4s |
| Elixir | Module names (`alias`, `import` or the full name) | Phoenix, Plug.Router |

The [website](https://kirananto.github.io/refract/#languages) walks through one import per language.

## What it checks

**Security**
- New routes (Express, Fastify, Next.js, Flask, FastAPI, actix, axum, gin, chi, net/http, NestJS, Spring, JAX-RS, Ktor, Javalin, ASP.NET controllers and minimal APIs, Laravel, Symfony, Rails, Sinatra, Vapor, shelf_router, http4s, Phoenix, Plug.Router) with no `auth`/`guard`/`protect`/`require…`/`middleware`/`jwt`/`session`/`@Secured`/`@RolesAllowed`/`[Authorize]` in the route's own registration call (`router.get('/x', requireAuth, h)`), nearby for decorators and annotations, on the class, or on the router/group (`.use(auth)`, `.Group("/x", Auth())`, Laravel `Route::middleware('auth')->group(...)`, Devise `authenticate :user do`, a Vapor `grouped(...)` builder, http4s `AuthedRoutes.of`, a Phoenix `pipe_through` in the route's `scope`). Rails routes count as guarded when their controller (or `ApplicationController`) has an authentication `before_action` not skipped for that action; `[AllowAnonymous]`/`@PermitAll` overrides a class-level guard
- Hardcoded secrets: AWS keys, private key headers, provider tokens (GitHub, GitLab, Slack, Stripe live,
  OpenAI, Anthropic, Google, npm, SendGrid), JWTs, database/queue URLs with an embedded password,
  bearer tokens, high-entropy values assigned to secret-like names. UUIDs, git SHAs, placeholders, lockfiles and test fixtures are ignored, and evidence is masked.
- Secret files, by name, when added and nothing in them was already flagged: SSH private keys (`id_rsa`, `id_ed25519`…),
  keystores (`*.p12`, `*.pfx`, `*.jks`, `*.keystore`; not Android's public `debug.keystore`), `.env` and `.env*.local`,
  Terraform state, `.netrc`, `.git-credentials`, `.htpasswd`, `.pgpass`. `.env.production`-style mode files are left
  to the content scan, since frameworks commit them with public values.
- Dangerous sinks: `eval(`, `dangerouslySetInnerHTML`, SQL built by interpolation, dynamic shell execution
- Every new package in `package.json`, `Cargo.toml`, `requirements*.txt` or `go.mod` (slopsquatting review)

**Regression**
- Removed or signature-changed exported symbols that still have callers, with the exact call sites
  (a symbol moved to another changed file is reported as a move, with the callers still importing
  the old path; one the old file re-exports is not breaking; one whose body is unchanged under a new
  name is reported as a rename; a destructured parameter names the properties it gained or lost)
- `DROP TABLE`, `DROP COLUMN`, `ALTER COLUMN`, and `NOT NULL` without `DEFAULT`
- Changes reaching ≥ 5 downstream files in a PR with no test changes
- Newly introduced circular imports. In Python an import inside a function or under
  `if TYPE_CHECKING:` does not run when the module loads, so it closes no cycle

**Test hints** (not issues): for each changed function, the test files that use it (`tests:`, marked
`(updated)` when this PR changed them; Go same-package tests, Java `src/test` and Rust `#[cfg(test)]`
count), and the changed functions no test uses (`untested:`). Untested hints appear only in repos
where at least 10% of source files are tests, since elsewhere they would be on every line.

The overall risk is the highest issue severity: `LOW`, `MEDIUM`, `HIGH` or `CRITICAL`.

## Accepting findings

A finding you have reviewed and accept can be suppressed without turning off the gate:

```ts
// refract-ignore: secret -- test account, rotated weekly
export const AWS_ACCESS_KEY_ID = 'AKIA…';
```

The comment goes on the finding's line or the line above; without a category it accepts every
finding there. For repo-wide policy, add a `.refract` file:

```text
ignore generated/**            # drop all findings in these paths
allow new-dependency           # accept a category everywhere
allow secret docs/examples/**  # accept a category in these paths
auth withTenant                # this name also counts as an authentication guard on a route
assume-auth services/api/**    # routes here are guarded globally (a gateway, a filter chain)
severity new-dependency high   # raise or lower a category: critical, high, medium or info
```

`.refract` is read from the **base branch**, never from the pull request, so a PR cannot silence
its own findings; a typo in it is an error, not a silent no-op. A pull request that edits `.refract`
gets a `policy-change` note saying the new policy applies after merge, raised to High when the new
file has an error. Accepted findings do not count toward
the risk or `--fail-on`, but every format still lists them under "accepted" so reviewers can
see what was waved through.

## Agent setup (60 seconds)

Paste this prompt into Claude Code, Cursor, GitHub Copilot, Codex, Windsurf or another coding agent,
in the repository you want reviewed. It installs refract if needed and sets up the skill:

```text
Set up refract (https://github.com/kirananto/refract) for pull request reviews in this repo.
1. If refract --version fails, install it: curl -fsSL https://raw.githubusercontent.com/kirananto/refract/main/install.sh | sh
2. Run refract init in the repo root.
3. For every PR you review or open, run refract --format agent --budget 3000 and read that brief instead of the full diff. Open other hunks only when its summary is not enough.
4. Lead your review with its Critical and High issues, and check each one in the code.
5. Post each review the way the refract skill says: a summary that starts with the refract mark, inline comments with its label line, all in one review.
6. If this repo already has a pull request review skill, command or instructions (.claude/skills, .claude/commands, CLAUDE.md, AGENTS.md), edit it to start from the refract brief and to post in that format.
7. When you create or edit a PR, put the output of refract --format github-md in the description.
```

Or do it yourself: run `refract init` (add `--ci` for the GitHub Action). It writes the Agent Skill to
`.agents/skills/refract/SKILL.md` and links it to `.claude/skills/refract`. The skill asks for the
brief with `--budget 3000`: a ceiling that leaves ordinary briefs untouched and keeps a very large
pull request from producing a very large brief.

The skill also fixes how a review looks on GitHub, so every refract review reads the same:

- **One review per push.** A summary and its inline comments go out together, so the author gets
  one notification.
- **Every point has a priority tag.** An issue refract reported keeps its own (Critical is
  <img src="docs/assets/brand/tag/p1-critical.svg" height="20" align="absmiddle" alt="P1 Critical">, High
  <img src="docs/assets/brand/tag/p2-high.svg" height="20" align="absmiddle" alt="P2 High">, Medium
  <img src="docs/assets/brand/tag/p3-medium.svg" height="20" align="absmiddle" alt="P3 Medium">), and the
  agent grades its own findings the same way, down to
  <img src="docs/assets/brand/tag/p4-note.svg" height="20" align="absmiddle" alt="P4 Note"> for what
  needs no change to merge.
- **The summary** opens with refract's mark and a one-sentence conclusion, then one table of the
  points that stand (tag, place, a few words), then a line naming the issues the agent checked
  and dismissed, then the full report folded away.
- **Each inline comment** opens with a label line, the mark, the tag and the rule, then one or two
  sentences and, where the fix is small, a GitHub suggestion.
- **The animated picture** can sit in the summary. GitHub shows a picture only from an address, so
  the skill has the agent push the SVG to a ref outside the branches (`refs/refract/pr-<number>`)
  in a public repository it may push to. A private repository does not serve that address to a
  comment, and the CI comment's token cannot push, so both keep the Mermaid map.
- No greeting, no retelling of the change, no praise, no emoji.

The mark and the tags are images on refract's site that the comment names; GitHub fetches them
through its own image proxy, and refract itself still makes no network call. Where they cannot be
fetched, the comment shows their text instead (`P1 Critical`). If the repository already has a
review skill or command, the prompt above tells the agent to edit it to work this way.

With `--ci`, `.github/workflows/refract.yml` comments the projection on every PR, then fails the
check when an issue is Critical (set the `REFRACT_FAIL_ON` repository variable to `high` or `medium`
to be stricter). The workflow downloads the prebuilt binary of the refract version that wrote it and
checks its SHA-256, so it needs no toolchain and no configuration. The comment stops listing files
before it reaches GitHub's size limit. Add `--sarif` to also upload the findings to code scanning.

### GitLab and Bitbucket

| Command | Writes | What the pipeline does |
| --- | --- | --- |
| `refract init --ci=gitlab` | `.gitlab/ci/refract.yml`, and a `.gitlab-ci.yml` that includes it when the repository has none (otherwise it tells you the `include:` line to add) | On merge request pipelines: keeps the HTML report as an artifact linked from the merge request, then gates. With a project access token (`api` scope) in the masked variable `REFRACT_GITLAB_TOKEN`, it also posts the Markdown report as a note and updates that note on later pipelines. |
| `refract init --ci=bitbucket` | `bitbucket-pipelines.yml` (or `bitbucket-pipelines.refract.yml` to copy from, when you already have one) | On pull requests: keeps the HTML report as an artifact, then gates. With a repository access token in the secured variable `REFRACT_BITBUCKET_TOKEN`, it also posts the brief as a comment (Bitbucket renders neither Mermaid nor HTML in comments). |

Both gate on Critical by default; set `REFRACT_FAIL_ON` to `high` or `medium` to be stricter. The
scripts in both files are run by refract's tests against a stand-in `curl`, which checks the
requests they build. They have not been run on GitLab or Bitbucket themselves yet: if one
misbehaves there, please open an issue.

### Before you push

`refract init --hook` writes a git `pre-push` hook (where git looks for hooks in this repository,
honoring `core.hooksPath`). It runs the gate on each commit being pushed and stops the push when an
issue is Critical, printing the issues. `REFRACT_FAIL_ON=high git push` is stricter for one push;
`git push --no-verify` skips the hook. An existing hook is left alone.

### In the editor

[`editors/vscode`](editors/vscode) is a small VS Code extension with no dependencies and no build
step. Its command **refract: Show impact map** draws the map for the current diff beside the editor
and redraws it when you save. It is not on the Marketplace; run it from a checkout:

```bash
code --extensionDevelopmentPath="$PWD/editors/vscode" /path/to/your/repo
```

Settings: `refract.path` (the binary, default `refract`) and `refract.base` (the ref to compare
against). The extension is tested against a stand-in for the VS Code API
(`node editors/vscode/test.js target/debug/refract`).

## Limits

- Documents and assets (Markdown, text, images, fonts, PDFs) are their own layer. Four or more of
  them added, changed or deleted in one directory are one line with a count; binary files say
  `binary`, not `+0/-0`. Agent instruction files (`CLAUDE.md`, `AGENTS.md`, skills, prompts) and
  everything under `.github/` are still read as configuration.
- A package's own module (`__init__.py`, `index.ts`, `mod.rs`) is imported from inside the package
  without naming it (`from . import x`, `from '..'`): files up to two directories below it are
  checked for such imports.
- The brief summarizes low-risk files instead of showing them. It cannot judge logic: an agent that
  needs to review a summarized file's behavior must read that file's hunks.
- Changed files inside `node_modules`, `vendor`, `dist`, `build`, `target`, `.next` or
  `__pycache__` directories are counted, not read: the report says how many there were and where,
  and no finding comes from them. A commit that vendors tens of thousands of files stays fast.
- The parser is lexical rather than a full AST: it reads declarations at the start of a line and
  counts brackets. A "caller" is a file that imports the changed module and names the symbol.
  A module whose name is only digits (`0.js`) is not searched for.
- Cycle detection covers TypeScript/JavaScript, Python and Go. In the other languages modules and
  classes may reference each other. In TypeScript, `import type` and `import()` still count as
  imports that run.
- C# namespaces are not paths: a `using` links to the files declaring that namespace whose types the
  importer names, among the files refract reached from the change.
- PHP classes resolve through composer.json PSR-4 roots, or else by matching the namespace's
  trailing segments to directories. `require`/`include` paths are not followed.
- Ruby files link through `require_relative`, `require` from `lib/`, and Rails/Zeitwerk autoloading
  (a file naming `PriceCalculator` depends on `price_calculator.rb`). Rails `resources` and
  `resource` expand to their routes (honoring `only:`/`except:`, `member do`, `collection do`,
  nesting and `namespace`); `shallow:`, `concerns` and a custom `path:` are not followed.
- Java/Kotlin packages are matched to directories (`com/shop/api`), the usual layout. Same-package
  classes count as dependencies when the file names them. Go files of one package are linked the
  same way, by the exported declarations they name. Scala follows the Java rules and reads the
  brace syntax; Scala 3's indentation-only syntax, Play's `conf/routes` file and Akka HTTP
  directives are not read.
- Swift needs no import inside a module, so a Swift file depends on the files whose top-level
  types and functions it names, and Elixir files link through the modules they name. A Swift
  member is public unless marked `private` or `fileprivate`. Vapor routes are judged by the group
  they are registered on (`app.grouped(UserAuthenticator())`); Phoenix routes by the
  `pipe_through` of their own `scope`.
- Dart `package:` imports resolve through the `name` in each `pubspec.yaml`; names starting with
  an underscore are private. Constructors, getters and setters are not listed as symbols.

## Development

```bash
cargo test                                          # unit + end-to-end tests against temp git repos
cargo test -- --ignored --nocapture print_sample    # print the fixture's Markdown
cargo build --release
node editors/vscode/test.js target/release/refract  # the VS Code extension, without VS Code
```

The rules for changing the code (zero dependencies, deterministic output, a test that fails without
the change) are in [CLAUDE.md](CLAUDE.md). What is planned next is in [ROADMAP.md](ROADMAP.md).

### Website and brand

`docs/` is the [website](https://kirananto.github.io/refract/), served by GitHub Pages from `main`,
so a change is live once it is merged. The landing page is built from `site/`. It serves its own
fonts, logos and scripts and makes no third-party requests.

| Path | What it is |
| --- | --- |
| `site/index.tpl.html` | The landing page's source |
| `site/build.py` | Fills the template with real output (Python standard library only) |
| `docs/index.html` | The built landing page |
| `docs/demo/report.html` | A real `--format html` report for the test fixture |
| `docs/assets/sample.svg` | A real `--format svg` map for the test fixture (also shown in this README) |
| `docs/brand/` | The brand kit: logo, colours and type |
| `docs/assets/brand/` | Logo, wordmark and glyph files |
| `docs/assets/fonts/`, `devicon/`, `anime/` | IBM Plex (OFL-1.1), Devicon logos (MIT) and anime.js (MIT), each with its license |

Every sample on the site is real output from the test fixture. When an output format or the
template changes, rebuild:

```bash
mkdir -p /tmp/refract-sample
REFRACT_SAMPLE_DIR=/tmp/refract-sample cargo test -- --ignored print_sample
python3 site/build.py /tmp/refract-sample
```

The test writes the brief, the Markdown, the SVG, the HTML report, the SARIF and the workflows
`refract init` generates; the script puts them into `docs/`.

## License

MIT.
