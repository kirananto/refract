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

### Backtest the risk levels

The test of the direction. Take a fixed list of well-known public repositories at pinned commits,
score every merged pull request in a window of their history, and record which ones were later
reverted (a commit that says `This reverts commit <sha>`). Then compare:

- how often each risk level was reverted, with the counts behind each rate;
- the same comparison when pull requests are ranked by lines changed alone. Large changes are
  reverted more often whatever they contain, so a risk level that does no better than size adds
  nothing;
- which findings and facts were present on the reverted changes, and which never were.

The same run gives the brief's size against the diff and the time per pull request, which replace
the README's figures from private repositories. The script and its output live in the repository,
so anyone can rerun it.

*Done when:* the numbers are published in the README, whatever they say.

*Then:* if High and Critical changes are reverted at least twice as often as Low ones, and the
levels beat ranking by size, build "Next". If not, fix the score first: drop the facts that never
appear on reverted changes, add the ones that do, and run it again.

### A check that cannot pass without looking

A required check that passes silently is worse than none. Two cases do that today:

- In a shallow clone the base cannot be found and the report says "No changes" with a Low risk, so
  a CI job cloned with the default depth passes every pull request. Report an error that names the
  missing ref and the `git fetch` that brings it.
- On a branch with several commits and no `origin` remote, the base falls back to `HEAD~1` and the
  report covers only the last commit. Use `origin/HEAD`, then the branch's upstream, then a local
  `main` or `master`, and compare against the merge base.

Say which base was chosen whenever it was not given.

*Done when:* each case has a test, and no run prints an empty report because the base was missing.

### Know a document from code

Licences, fonts, logos and Markdown are labelled "Core Logic" today. A pull request that only
changes documentation has to be recognizable as one before anything can route it. Give documents
and assets their own layer, fold a directory of assets into one line, and show binary files as
binary, not `+0/-0`.

## Next

The routing check. Built only if the backtest supports it, and in this order.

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

### Try it on your own history

A command that scores a repository's last few hundred merged pull requests and prints the share at
each level and which were reverted: the backtest, run locally in a minute. A team sees what the
check would have said about changes they remember before they turn it on, and tunes the policy
against that.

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
- Unprotected routes, judged by each route's own registration, class or router group.
- Dangerous calls in every supported language's own idiom, destructive migrations, new packages,
  new import cycles, untested reach.
- Test hints: which tests use each changed function, and which changed functions no test uses.

**Workflow**

- `--fail-on` gate with distinct exit codes.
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
- A byte-based lexer.
- The release profile stays at `opt-level = 3`: `s` is 13% smaller and 17% slower, `z` 28% smaller
  and 20% slower.

**Project**

- Brand kit and the [website](https://kirananto.github.io/refract/), with real samples, a
  per-language import walkthrough and motion that explains each section. The site is built from
  `site/` and serves its own fonts, logos and scripts: it makes no third-party requests.
- A [changelog](CHANGELOG.md).
