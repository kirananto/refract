# Roadmap

What refract will grow into, in rough order. Nothing here has a date. Items move down the page as
they get closer: **Considering → Later → Next → Now → Shipped**.

To propose something, open an [issue](https://github.com/kirananto/refract/issues) that says what a
reviewer could not see or do without it. Real pull requests where refract missed something, or flagged
something it should not have, are the most useful input.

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

Everything the first release needs is merged: the release workflow, the install scripts and the
workflows `refract init` writes. Pushing the tag builds the binaries and publishes them. Until
then `install.sh`, `install.ps1` and the generated CI configurations have nothing to download.

## Next

Nothing is queued. The last round shipped everything that was listed here, so what comes next
should come from use: open an issue with a pull request where refract missed something or flagged
something it should not have.

## Not planned

These would break a ground rule.

- Calling an AI model, or any network service, from the binary.
- Third-party crates, or `libgit2` in place of the `git` CLI.
- Full AST parsing, type resolution or data-flow analysis.
- JavaScript inside the SVG output (GitHub would stop rendering it).
- Judging whether a change's logic is correct. refract reports facts for a reviewer to judge.

## Shipped

**Outputs**

- Agent brief, with `--budget` to fit a token limit (with a 10% margin, since the size is an
  estimate) and a note of what was cut.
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
