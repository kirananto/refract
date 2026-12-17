# Roadmap

Where refract is going, in rough order. Nothing here has a date. Items move down the page as they
get closer: **Considering → Later → Next → Now → Shipped**.

To propose something, open an [issue](https://github.com/kirananto/refract/issues) that says what a
reviewer could not see or do without it. Real pull requests where refract missed something, or flagged
something it should not have, are the most useful input.

## Direction

Today refract writes a report about a pull request. A report nobody asked for is read for a week
and then scrolled past, and each of its checks has a specialist that goes deeper: secret scanners,
AST-based security tools, and the compiler, which already fails the build when a caller is left
behind in a typed language.

What no specialist does is answer the question a team asks of every pull request: **how much
review does this change need, and from whom?** That is where changes queue, more so as more of the
code is written by AI. refract already computes the inputs: how far a change reaches, which layer
it touches, whether tests moved with it, what it does that a compiler does not check. Being
deterministic, explainable and offline is a weakness in a bug finder and a strength in a gate: the
same change always gets the same answer, the answer names its reasons, and nothing leaves the
team's CI.

So the aim changes from **a report** to **a check that routes review**: a risk level per pull
request with the reasons for it, the owners of the code it reaches, and a policy the team writes.
The report, the map and the agent brief stay, as ways to read the same facts.

This is a bet, and the first item under "Now" after the release is the test of it. If the risk
levels do not predict which changes go wrong, the rest of this page is to be rewritten, not built.

### What the test said

It ran in December 2026 on every change that landed in eight public repositories since September
2025 (68,756 changes, 411 of them later reverted; [`bench/results/SUMMARY.md`](bench/results/SUMMARY.md)).
**The bet did not hold.** Critical and High changes were reverted 1.6 times as often as Low ones,
short of the two times this page asked for, and ranking by lines changed alone did as well or
better (2.1 times, almost all of it from one repository).

The fix this page prescribed was tried too. One false positive that the run exposed was removed
(a translation key that names a password, on some 470 Home Assistant changes). Then a level built
from size, the number of files touched, the files reached and the layer was designed on four of
the repositories and checked on the other four: there it separated 1.7 times, and the number of
files reached alone 1.8 times, where the current level manages 1.6. Reach is the best single fact
refract has, and it is not enough. Nothing refract measures predicts a revert well enough to route
review by it.

So "Next" below is **on hold**, and this page is due the rewrite it promised. What the same run
did support: the brief is 89% smaller than the diff across 6,828 changes, changes to documents
alone are rarely reverted, and one run takes about a second. A revert is a narrow measure of a change going wrong, which
is a limit of the test, not a reason to build on the level anyway.

## Ground rules

Every item has to fit these. They are why refract is fast, safe to run in CI and easy to trust.

- **Zero dependencies.** Only Rust's `std`, and `git` through its CLI.
- **Deterministic.** The same refs give byte-identical output. No AI, no network.
- **Lexical parsing.** Line-based parsers per language, not full ASTs or type checkers.
- **Evidence over opinion.** A finding names a file, a line and the code. refract does not judge logic.
- **Measured.** A check ships with a test that fails without it, and with before/after numbers on
  real merge commits when it affects speed, noise or brief size.

## Now

### Tag `v0.1.0`

No release exists, so `install.sh`, `install.ps1` and every CI configuration `refract init` writes
download a file that is not there. Pushing the tag builds and publishes the binaries.

*Done when:* the install command on the website works on a clean Linux, macOS and Windows machine.

## Next

**On hold.** The routing check was to be built only if the backtest supported it, and it did not
(see "What the test said"). The items stay listed until the page is rewritten. Three of them do
not rest on the level and may move up on their own: the `json` format, the owners of the files a
change reaches, and counting callers where they call.

### The level, with its reasons, for a machine to read

A `json` format with the risk level, each reason that raised it (the rule, the file, the line),
the changed symbols and the files the change reaches, in a documented shape. Workflows, the editor
extension and other tools read it instead of scraping the Markdown.

### A routing policy

`.refract` already accepts findings, names guard words and sets severities. Let it also say what
moves a change between levels: paths that always need care (`billing/`, migrations), paths that
never do (documentation, tests on their own), and how many dependents is too many. Every rule that
fires is named in the output, so nobody has to guess why a pull request got its level. The policy
is still read from the base branch, so a pull request cannot lower its own level.

### Who has to look

Read `CODEOWNERS` and name the owners of the unchanged files the change reaches, not only of the
files it edits, which GitHub already does. A change to a shared function then brings in the teams
that call it.

### A workflow that acts on it

`refract init --ci` writes a workflow that posts a comment. Extend it to set one label per risk
level, request review from the owners reached, keep one comment with the reasons, and report a
status the team can make required. The workflow does this with the host's own CLI; the binary
still makes no network call. What a level means (one reviewer, two, a named team) is the team's
branch rules to decide.

### One policy for many repositories

A flag that reads the policy from a given file, so an organization keeps one policy in one
repository and each workflow checks it out. A repository's own `.refract` can tighten it, not
loosen it.

### What raises a level that a compiler does not check

Added one at a time, each only if it shows up on reverted changes in the backtest:

- A new environment variable that `.env.example`, the compose file or the deployment manifests do
  not define.
- Changes to CI workflows, Dockerfiles and infrastructure files, such as a workflow that gains
  write permissions.
- A removed or renumbered protobuf field, a removed GraphQL field or OpenAPI path: breaks that
  land in other repositories, where the import graph cannot see them.
- A removed or re-signed export on a published package's entry point, which is Low risk today when
  nothing in the repository calls it.
- New packages in every supported ecosystem. Only `package.json`, `Cargo.toml`, `go.mod` and
  `requirements*.txt` are read today.

### Callers counted where they call

A function called `run` reported "all 3 callers changed" when it has one call site: a caller is
any file that imports the module and contains the word. Count the places where the name is called
or imported. A level built on reach has to count reach correctly.

## Later

### Depth where teams are

No new languages until someone asks with a pull request in hand. Instead, close the gaps in the
ones most teams run:

- Vue and Svelte components: `.vue` and `.svelte` files are not parsed, so a changed module shows
  no callers among the components that import it.
- Django `urls.py`, Django REST framework `@api_view` and tRPC procedures are not seen as routes.
- Koa, Hono, Echo, Fiber, Rocket and Micronaut routes are found only because they look like
  frameworks refract knows. Their own guard idioms are not understood and nothing tests them.
- Scala 3's indentation-only syntax, Play's `conf/routes`, Akka or Pekko HTTP; Rails `shallow:`,
  `concerns` and custom `path:` routes.
- Java: with 8,000 files depending on one class, about 2 of the run's 6.7 seconds go to resolving
  same-package references twice.

### Monorepos

A policy per package, the report grouped by package, and a way to limit a run to one package's
paths.

### GitLab and Bitbucket

Their pipelines have only run against a stand-in for `curl`. Run each on a real project, then give
them the labels and reviewer requests the GitHub workflow has. Until then the README should call
them experimental.

### Easier to install and keep current

- A Homebrew tap.
- crates.io, under another name: the crate `refract` there is an unrelated project, so
  `cargo install refract` installs something else. Until then the README should say so.
- A GitHub Action wrapping the install, for people who look for one in the Marketplace.
- `refract init` keeps any file that already exists, so an early adopter's skill and workflow go
  stale. Stamp each written file with the version that wrote it; on a later run replace the ones
  nobody edited and name the ones that were.

### Findings on the diff, in private repositories too

GitHub code scanning needs a public repository or a paid plan. A `github-annotations` format that
prints workflow commands (`::warning file=…,line=…::`) puts findings on the changed lines of any
repository. GitHub shows a limited number per step, so the most severe go first.

### Help for contributors

A guide to adding a check or a language, issue forms for a missed finding and a false alarm that
ask for a brief with the code removed, a security policy, and one page per rule for the output to
link to.

## Considering

Unproven. Each needs a real pull request, or a number, that shows the need.

- **Tests to run for a change.** The import graph already names the tests that use each changed
  function. Printing them would shorten CI, but a test left out by a lexical graph is a bug let
  through, so it needs its own backtest.
- **A brief that improves AI review.** The brief saves tokens; nobody has shown that a review
  written from it finds more real problems. Worth more work only with that measurement.
- **A tool server for agents.** A stdio server would let an agent ask for one file's callers or
  hunks on demand. It earns its place only if that beats the brief, measured.
- **Review order.** List the changed files dependencies first, and point out when a large change
  splits into parts that do not touch each other.
- **C and C++.** Headers give the edges and the exported declarations. C is within reach of a
  line-based parser; C++ templates, overloads and namespaces are not.
- **An npm wrapper**, and publishing the VS Code extension, which has not yet run inside VS Code.

## Not investing in for now

These work and stay. They do not decide whether a team adopts refract, so they get fixes only.

- The animated SVG map and the HTML report.
- The website's design.
- More languages, more secret formats.

## Not planned

These would break a ground rule, or put refract where it should not be.

- Calling an AI model, or any network service, from the binary.
- Third-party crates, or `libgit2` in place of the `git` CLI.
- Full AST parsing, type resolution or data-flow analysis.
- JavaScript inside the SVG output (GitHub would stop rendering it).
- Judging whether a change's logic is correct. refract reports facts for a reviewer to judge.
- Approving or merging a pull request. refract says what a change is; the team's rules decide what
  happens to it.

## Shipped

**Outputs**

- Documents and assets as their own layer: a directory of them folds into one line, and binary
  files are shown as binary.
- Agent brief, with `--budget` to fit a token limit (with a 10% margin, since the size is an
  estimate) and a note of what was cut. Each file line carries its size; files without hunks are
  counted, not listed twice.
- GitHub Markdown with a Mermaid impact map, kept under GitHub's comment size limit. The map
  accounts for every dependent the headline counts.
- Animated, script-free SVG impact map with a language badge on each file.
- Self-contained HTML report with pan, zoom and clickable issues.
- SARIF 2.1.0 for GitHub code scanning, with accepted findings as suppressions.

**Languages**

- TypeScript and JavaScript, including tsconfig `paths` (with `extends` and project `references`),
  workspace packages and their `exports` maps.
- Python, Rust and Go (files of one Go package are linked without an import).
- Java and Kotlin, C#, PHP (Composer PSR-4) and Ruby (Zeitwerk, Rails `resources`).
- Swift, Dart, Scala and Elixir.
- Route and auth checks for 25 frameworks.

**Checks**

- Breaking changes: removed or re-signed exports with the callers left behind. Moves, re-exports
  and renames are understood; a changed member marks the member, not its class; a destructured
  parameter names the properties that changed.
- Secrets: 17 provider token formats, JWTs, database URLs with passwords, and secret files by name.
  A key that points at a secret (`[%key:common::data::password%]`) is not one.
- Unprotected routes, judged by each route's own registration, class or router group.
- Dangerous calls in every supported language's own idiom, destructive migrations, new packages,
  new import cycles, untested reach.
- Test hints: which tests use each changed function, and which changed functions no test uses.

**Workflow**

- `refract backtest`: scores the changes that already landed on a branch and compares each risk
  level, and size alone, with what was later reverted. `--sample` keeps every revert of a long
  history for a tenth of the scoring. `bench/` runs it on eight public repositories at pinned
  commits and keeps the results.
- `--fail-on` gate with distinct exit codes.
- A base that is found or reported, never guessed silently: the remote's default branch, then a
  local `main` or `master`, then the previous commit, with a note on stderr for each fallback. A
  shallow clone that does not hold the base is an error naming the `git fetch` that brings it,
  not an empty Low-risk report. (The branch's upstream is not consulted: it is usually the
  branch's own remote copy, which would hide the commits already pushed.)
- `refract-ignore` comments and a `.refract` policy read from the base branch: allow rules, extra
  guard words (`auth`), globally guarded paths (`assume-auth`) and per-category `severity`.
- `refract init`: an Agent Skill that asks for the brief with a budget; `--ci` for GitHub (with
  `--sarif` for code scanning), GitLab or Bitbucket; `--hook` for a `pre-push` gate.
- A VS Code extension that shows the impact map beside the editor (`editors/vscode`).

**Install**

- A release workflow that builds binaries for Linux, macOS and Windows on each tag, with SHA-256
  checksums, and `install.sh` / `install.ps1` that verify them.
- The generated CI configurations download that binary instead of compiling.
- An MIT `LICENSE` file.

**Speed**

- Lazy import graph through `git grep`, parallel parsing, and no graph seeding from vendored files.
  16 real merges run in about 4 seconds in total.
- Vendored and generated files are counted, never read: a synthetic commit that vendors 60,000
  files went from 218 s to 11 s. Each round of graph expansion greps every language family at
  once and never repeats a token.
- A change that reaches most of a large repository is scored in seconds, where it took up to a
  minute: a file's identifiers are read once, Go packages are looked up by directory, and a
  language family is read whole when searching it again would cost more. One Rails change went
  from 78.6 s to 2.5 s with the same output.
- A byte-based lexer.
- The release profile stays at `opt-level = 3`: `s` is 13% smaller and 17% slower, `z` 28% smaller
  and 20% slower.

**Project**

- Brand kit and the [website](https://kirananto.github.io/refract/), with real samples, a
  per-language import walkthrough and motion that explains each section. The site is built from
  `site/` and serves its own fonts, logos and scripts: it makes no third-party requests.
- A [changelog](CHANGELOG.md).
