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

The next things to build.

### 1. Install without a Rust toolchain

Today installing means `cargo install`, and the CI workflow compiles refract on every run.

- A release workflow that builds binaries for Linux, macOS and Windows on each tag.
- An install script, and a first tagged release (`v0.1.0`).
- The generated workflow downloads the binary instead of compiling, which also removes the
  `REFRACT_GIT_URL` repository variable.
- A `LICENSE` file. `Cargo.toml` says MIT, but the repository has no license text yet.

### 2. Team policy in `.refract`

The unprotected-route check only knows common guard words, so a team with its own wrapper
(`withTenant`) or with global security (Spring's `SecurityFilterChain`) gets false positives.

- `auth <word>`: extra names that count as a guard.
- `assume-auth <glob>`: paths where routes are guarded globally.
- `severity <category> <level>`: raise or lower a category for this repository.
- An Info finding when a pull request edits `.refract`, since the policy only applies after merge.

### 3. Dangerous calls in the newer languages

`eval(` and SQL built by interpolation are matched in any language, but the shell-execution patterns
only know JavaScript, TypeScript, Python, Rust and Go. Add each newer language's own forms:

- Java and Kotlin: `Runtime.exec`, `ProcessBuilder`, JDBC statements and `@Query` built by concatenation.
- C#: `Process.Start`, `SqlCommand` built by concatenation.
- PHP: `shell_exec`, `system`, `passthru`, backticks.
- Ruby: `system`, backticks, `where("…#{}")`.

### 4. Dependent count in the PR comment

On refract's own first pull request, the Markdown header said "3 other files depend on them" while
the Mermaid map drew 2. Find out which is right and make them agree.

## Next

Understood well enough to build, waiting their turn.

**Sharper change descriptions**

- **Renamed symbols.** Same body, different name, reported as "renamed `a` → `b`" instead of one
  removal and one addition (moves across files already work this way).
- **Class changes.** A class is marked changed when only one member changed. Hash the class header
  alone, so the report shows just the member.
- **Destructured parameters.** For `({ a, b })`, name the properties that were removed or renamed
  instead of quoting the whole parameter list.

**Wider reach**

- **Rails `resources`.** `resources :orders` expands to 7 routes that are not listed today, along with
  `member do` and `collection do` blocks. Apply the same controller `before_action` auth check.
- **Go same-package callers.** Files in one Go package need no import, so only `_test.go` files are
  linked today. Link the others when they name the changed symbol.
- **TypeScript packages.** `exports` maps in `package.json` (conditions, subpath patterns) and
  tsconfig project `references`.

**Setup**

- **`refract init --ci --sarif`.** Add the code-scanning upload step. Opt-in, because code scanning
  needs a public repository or GitHub Advanced Security.
- **A default budget.** Have the skill and the workflow pass `--budget`, so a huge pull request never
  produces a surprise 5,000-token brief.

## Later

Worth doing, not urgent.

**Speed**

- **Very large commits.** A commit that vendors 60,000 files takes about 34 seconds, mostly reading
  files refract then skips. Skip vendored and generated paths before reading their hunks, and list
  them in one summary line.
- **Fewer `git grep` rounds.** Each round of graph expansion costs one grep over the tree (about
  150 ms in a large monorepo, and one merge needed 5). Grep all tokens of a round at once, or only
  the files not yet parsed.
- **A byte-based lexer.** The parser allocates a `Vec<char>` per line.
- **Numeric module names.** Vendored code outside the skipped directories can seed the graph with
  tokens like `0`. Ignore purely numeric ones.

**Accuracy**

- **Token estimate.** The budget assumes 4 characters per token; code runs closer to 3.3. Calibrate
  it, or make the budget 10% conservative.
- **Comments inside route calls.** An apostrophe in a `//` comment within a multi-line route
  registration can hide its closing bracket, so the route is skipped.

**Size**

- The binary is about 1 MB. Measure `opt-level = "s"` and `"z"` against the benchmark and switch
  only if the size drops a lot for under 5% more time.

## Website and docs

- **Keep the site's source in the repository.** The landing page is edited as one HTML file, and its
  inlined samples are replaced by hand. Add a template and a small script that fills in the samples
  from `print_sample`.
- **Self-host fonts, logos and anime.js**, so the site makes no third-party requests.
- **A changelog**, once there are tagged releases.
- **SARIF in `print_sample`**, so every sample on the site comes from one command.

## Considering

Ideas with no evidence of demand yet. Each needs a real use case before it moves up.

- More languages: Swift, Dart, Scala, Elixir.
- Other hosts: GitLab merge request comments, Bitbucket.
- A `pre-push` hook that runs the gate locally.
- An editor view of the impact map.

## Not planned

These would break a ground rule.

- Calling an AI model, or any network service, from the binary.
- Third-party crates, or `libgit2` in place of the `git` CLI.
- Full AST parsing, type resolution or data-flow analysis.
- JavaScript inside the SVG output (GitHub would stop rendering it).
- Judging whether a change's logic is correct. refract reports facts for a reviewer to judge.

## Shipped

**Outputs**

- Agent brief, with `--budget` to fit a token limit and a note of what was cut.
- GitHub Markdown with a Mermaid impact map.
- Animated, script-free SVG impact map with a language badge on each file.
- Self-contained HTML report with pan, zoom and clickable issues.
- SARIF 2.1.0 for GitHub code scanning, with accepted findings as suppressions.

**Languages**

- TypeScript and JavaScript, including tsconfig `paths` (with `extends`) and workspace packages.
- Python, Rust and Go.
- Java and Kotlin, C#, PHP (Composer PSR-4) and Ruby (Zeitwerk).
- Route and auth checks for 20 frameworks.

**Checks**

- Breaking changes: removed or re-signed exports with the callers left behind; moved symbols and
  re-exports are understood.
- Secrets: 17 provider token formats, JWTs, database URLs with passwords, and secret files by name.
- Unprotected routes, judged by each route's own registration, class or router group.
- Dangerous calls, destructive migrations, new packages, new import cycles, untested reach.
- Test hints: which tests use each changed function, and which changed functions no test uses.

**Workflow**

- `--fail-on` gate with distinct exit codes.
- `refract-ignore` comments and a `.refract` policy read from the base branch.
- `refract init [--ci]`: an Agent Skill and a GitHub workflow.

**Speed**

- Lazy import graph through `git grep`, parallel parsing, and no graph seeding from vendored files.
  16 real merges run in about 4 seconds in total.

**Project**

- Brand kit and the [website](https://kirananto.github.io/refract/), with real samples, a
  per-language import walkthrough and motion that explains each section.
