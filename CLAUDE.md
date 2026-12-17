# CLAUDE.md

Behavioral guidelines to reduce common LLM coding mistakes, merged with the
project rules for `refract`.

**Tradeoff:** These guidelines bias toward caution over speed. For trivial
tasks, use judgment.

## 1. Think Before Coding

Don't assume. Don't hide confusion. Surface tradeoffs.

Before implementing:

- State your assumptions explicitly. If uncertain, ask.
- If multiple interpretations exist, present them; don't pick silently.
- If a simpler approach exists, say so. Push back when warranted.
- If something is unclear, stop. Name what's confusing. Ask.

## 2. Simplicity First

Minimum code that solves the problem. Nothing speculative.

- No features beyond what was asked.
- No abstractions for single-use code.
- No "flexibility" or "configurability" that wasn't requested.
- No error handling for impossible scenarios.
- If you write 200 lines and it could be 50, rewrite it.

Ask yourself: "Would a senior engineer say this is overcomplicated?" If yes,
simplify.

## 3. Surgical Changes

Touch only what you must. Clean up only your own mess.

When editing existing code:

- Don't "improve" adjacent code, comments, or formatting.
- Don't refactor things that aren't broken.
- Match existing style, even if you'd do it differently.
- If you notice unrelated dead code, mention it; don't delete it.

When your changes create orphans:

- Remove imports/variables/functions that YOUR changes made unused.
- Don't remove pre-existing dead code unless asked.

The test: every changed line should trace directly to the user's request.

## 4. Goal-Driven Execution

Define success criteria. Loop until verified.

Transform tasks into verifiable goals:

- "Add validation" → "Write tests for invalid inputs, then make them pass"
- "Fix the bug" → "Write a test that reproduces it, then make it pass"
- "Refactor X" → "Ensure tests pass before and after"

For multi-step tasks, state a brief plan:

```
1. [Step] → verify: [check]
2. [Step] → verify: [check]
3. [Step] → verify: [check]
```

Strong success criteria let you loop independently. Weak criteria ("make it
work") require constant clarification.

These guidelines are working if: fewer unnecessary changes in diffs, fewer
rewrites due to overcomplication, and clarifying questions come before
implementation rather than after mistakes.

---

## Project rules: `refract`

`refract` is a Rust CLI that projects a git diff into a risk report, blast
radius and diagram (GitHub Markdown + Mermaid, animated SVG, agent text brief, HTML, SARIF).

### Hard constraints

- **Zero dependencies.** `[dependencies]` and `[dev-dependencies]` in
  `Cargo.toml` stay empty. Use only `std`. Need JSON, a temp dir or an arg
  parser? Write the few lines it takes.
- **Git through the CLI only.** Shell out with `std::process::Command`; no libgit.
- **No `todo!()`, `unimplemented!()` or stubbed functions** in committed code.
- **SVG output never contains `<script>`.** Animation is CSS `@keyframes` only,
  so GitHub renders it.
- **Output is deterministic.** Same repo + same refs → byte-identical output.
  Sort with `BTreeMap`/`BTreeSet` or explicit sorts; never iterate a `HashMap`
  into output.

### Layout

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Arg parsing, orchestration |
| `src/git.rs` | `git` invocations: base detection, diff, file contents |
| `src/parser.rs` | Line-based lexical parser for TS/JS, Python, Rust, Go, Java, Kotlin, C#, PHP, Ruby: imports + exported symbols |
| `src/graph.rs` | Repo walk, reverse-import map, blast radius, cycles, layer classification |
| `src/report.rs` | Orchestration: diff → file changes → graph → findings → `Report` |
| `src/checks.rs` | Security / regression findings and the overall risk score |
| `src/workspace.rs` | tsconfig `paths` aliases (with `extends`) and monorepo package names for TS imports |
| `src/json.rs` | Minimal JSONC reader for config files |
| `src/suppress.rs` | `refract-ignore` comments and the base branch's `.refract` policy |
| `src/render/` | `github_md`, `svg`, `agent`, `html`, `sarif` renderers |
| `src/init.rs` | `refract init [--ci]` scaffolding |
| `tests/integration.rs` | End-to-end tests against a temp git repo |
| `docs/` | GitHub Pages site and brand kit (static HTML, no build). Its samples are real output from the test fixture; regenerate them when an output format changes |

### Known limits (by design, not bugs)

- The parser is lexical, not a full AST. It reads top-level declarations line
  by line. Keep it that way unless a test shows a real miss.
- "Callers" means files that import the changed module and mention the symbol
  by name.
- Cycle detection skips Rust, Java, Kotlin, C#, PHP and Ruby (module/class cycles are legal).
- Java/Kotlin packages map to directories; same-package classes need no import,
  so `pkg::` edges come from the file naming a sibling class or declaration.
- C# `using`/`ns::` edges go to parsed files declaring that namespace whose
  types the importer names (namespaces are not paths).
- The graph is built lazily: `git grep` finds files of the same language family
  that mention a changed module's name, and only those are parsed, expanding until no new importer
  joins. With `--head` it reads the commit's tree; otherwise the working tree
  (honoring .gitignore). Keep `deps`/`rdeps` limited to that reached subgraph.

### Local toolchain note

If `git`/`cc` fail with "You have not agreed to the Xcode license agreements",
either run `sudo xcodebuild -license accept` once, or prefix commands with
`DEVELOPER_DIR=/Library/Developer/CommandLineTools`.

### Verify before you call it done

```
cargo test            # must be 100% green, zero warnings
cargo build --release
```

When a check rule changes, add or update a test in `tests/integration.rs` that
fails without the change.
