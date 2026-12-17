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
radius and diagram (GitHub Markdown + Mermaid, animated SVG, agent text brief, HTML, SARIF, JSON).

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
- **No real-looking secrets in the repo.** Tests for the secret checks need
  fake tokens; build them with `concat!("ghp_", "…")` so no committed line
  holds a whole token. GitHub push protection rejects the push otherwise.
- **Secrets are masked in every output**, including evidence lines.

### Layout

| Path | Responsibility |
| --- | --- |
| `src/main.rs` | Arg parsing, orchestration |
| `src/git.rs` | `git` invocations: base detection, diff, file contents |
| `src/parser.rs` | Line-based lexical parser for TS/JS, Python, Rust, Go, Java, Kotlin, C#, PHP, Ruby, Swift, Dart, Scala, Elixir: imports + exported symbols + routes |
| `src/graph.rs` | Repo walk, reverse-import map, blast radius, cycles, layer classification |
| `src/report.rs` | Orchestration: diff → file changes → graph → findings → `Report` |
| `src/checks.rs` | Security / regression findings and the overall risk score |
| `src/workspace.rs` | tsconfig `paths` aliases (with `extends` and `references`), monorepo package names and package.json `exports` maps for TS imports |
| `src/json.rs` | Minimal JSONC reader for config files |
| `src/suppress.rs` | `refract-ignore` comments and the base branch's `.refract` policy |
| `src/render/` | `github_md`, `svg`, `agent`, `html`, `sarif`, `json` renderers |
| `src/backtest.rs` | `refract backtest`: scores the changes already landed on a branch and compares each risk level with later reverts |
| `src/init.rs` | `refract init [--ci[=github\|gitlab\|bitbucket] [--sarif]] [--hook]` scaffolding: skill, CI configuration, pre-push hook |
| `tests/integration.rs` | End-to-end tests against a temp git repo |
| `editors/vscode/` | VS Code extension showing the impact map (plain JS, no dependencies, no build); `test.js` runs it against a stand-in for the editor API |
| `bench/` | `backtest.sh` reruns the published backtest on pinned public repositories, `timing.sh` times single runs on them, `summary.py` pools both into `results/SUMMARY.md` |
| `site/` | The website's template and build script; see "Website" below |
| `docs/` | The built GitHub Pages site and brand kit |
| `CHANGELOG.md` | What changed in each release; add to the top entry with every user-visible change |
| `README.md` | User documentation. The site links to its `#usage`, `#what-it-checks` and `#accepting-findings` headings, so keep those names |
| `ROADMAP.md` | What is planned and what is deliberately out of scope. Check it before proposing a feature; move an item to "Shipped" when it lands |

### Keep the docs in step

A change is not done until the places that describe it agree:

- **New or changed output format:** rebuild the site (below) and update the
  README's examples.
- **New language, framework, check or flag:** update the README tables and
  lists, the `HELP` text in `src/main.rs`, the site's languages section and
  any count the site states (13 languages, 25 frameworks, 17 secret formats).
- **New measurement:** the token, timing and backtest numbers in the README and on the
  site must be the same and must come from a real run. Never estimate them. They are the ones in
  `bench/results/SUMMARY.md`; after a change to a check or to the score, rerun `bench/` and
  update all three places, whatever the numbers say.
- **Roadmap item shipped:** move it to "Shipped" in `ROADMAP.md`.
- **User-visible change:** add it to the top entry of `CHANGELOG.md`.

### Website (`docs/` and `site/`)

GitHub Pages serves `docs/` from `main`, so a merged change is live. `docs/index.html` is
generated: edit `site/index.tpl.html` (one file, CSS and JS inline) and rebuild. Never edit
`docs/index.html` by hand.

| Path | What it is |
| --- | --- |
| `site/index.tpl.html` | The landing page's source, with `{{PLACEHOLDERS}}` for the samples |
| `site/build.py` | Fills the template from `print_sample` output (Python standard library only) |
| `docs/index.html` | The built landing page |
| `docs/demo/report.html` | Real `--format html` output for the test fixture |
| `docs/assets/sample.svg` | Real `--format svg` output for the test fixture (the README shows it too) |
| `docs/brand/index.html` | Brand kit page (edited directly) |
| `docs/assets/brand/` | Logo, wordmark and glyph SVGs; `tag/` holds the level and priority tags that pull request comments show from the live site, so never rename or remove one |
| `docs/assets/fonts/`, `devicon/`, `anime/` | Vendored IBM Plex (Latin subset), Devicon logos and anime.js, each with its license file |

Rules:

- **Samples are real output**, never hand-written. Rebuild with:

  ```
  mkdir -p /tmp/refract-sample
  REFRACT_SAMPLE_DIR=/tmp/refract-sample cargo test -- --ignored print_sample
  python3 site/build.py /tmp/refract-sample
  ```

  That rewrites `docs/index.html`, `docs/assets/sample.svg` and `docs/demo/report.html`.
- **The site makes no third-party requests.** The zero-dependency rule is about the binary, but
  the site serves its own copies of exactly three things: IBM Plex (`docs/assets/fonts/`, from
  Google Fonts), Devicon logos (`devicon@v2.16.0`) and anime.js (`animejs@5.1.0`). `build.py`
  fails if the page references another host. Ask before vendoring anything else, name the
  version, and keep the license file beside it.
- **Design language.** IBM Plex Sans for text, IBM Plex Mono only for code.
  Paper background `#F6F6F3`, white tiles (radius 14) separated by tone, not
  borders or shadows. At most one dark tile per section. Warm neutral
  `#EDEAE1` for tags and quiet tiles. Colour means severity (critical
  `#C8243A`, high `#AD4A08`, medium `#7F5D00`) or language (the palette in
  `lang_badge` in `src/render/svg.rs`), nothing else. Buttons radius 6.
- **No stock "AI landing page" patterns:** no gradient text, glows, emoji as
  icons, pill badges above headings, or rows of identical icon cards. Show
  real output instead of describing it.
- **Motion explains, it does not decorate.** An animation plays once when its
  section scrolls into view and acts out what the section says (links
  drawing, counts running up, an import resolving). Nothing is hidden until
  anime.js has loaded, and `prefers-reduced-motion` turns all of it off. For
  SVG elements animate `translateX`/`translateY`: in anime.js `x` and `y`
  are the element's own attributes there.
- **Accessibility.** Small text has a contrast of at least 4.5:1. Tabs work
  with arrow keys.
- **Check before committing:** serve `docs/` over HTTP (the anime.js module does not load from
  `file://`), then 1440px and 375px wide, no horizontal scroll, no console errors, every image
  loaded, no request to another host.

### Known limits (by design, not bugs)

- The parser is lexical, not a full AST. It reads top-level declarations line
  by line. Keep it that way unless a test shows a real miss.
- "Callers" means files that import the changed module and mention the symbol
  by name.
- Cycle detection covers TS/JS, Python and Go only (module/class cycles are legal elsewhere).
  A Python import inside a function or under `if TYPE_CHECKING:` (`Parsed::deferred`) is an
  edge for the blast radius but never part of a cycle: it does not run when the module loads.
- Go files of one package (a directory) need no import: a `pkg::` edge goes to each sibling
  file whose exported declarations the file names. Those edges never count as cycles.
- Java/Kotlin packages map to directories; same-package classes need no import,
  so `pkg::` edges come from the file naming a sibling class or declaration.
- Swift and Elixir need no file import: a `mod::` edge goes to each file of the language whose
  top-level declarations (Swift) or modules (Elixir) the file names. Scala resolves like Java.
- Dart `package:` URIs resolve through the `name` of each `pubspec.yaml` to that package's `lib/`.
- C# `using`/`ns::` edges go to parsed files declaring that namespace whose
  types the importer names (namespaces are not paths).
- Changed files inside a `SKIP_DIRS` directory (`node_modules`, `vendor`, `dist`, …) are
  counted per directory in `Report::vendored` and never read, diffed or searched.
- The release profile stays at `opt-level = 3`: `s` and `z` were measured (13% and 28% smaller,
  17% and 20% slower on parsing-bound work).
- The graph is built lazily: `git grep` finds files of the same language family
  that mention a changed module's name, and only those are parsed, expanding until no new importer
  joins. With `--head` it reads the commit's tree; otherwise the working tree
  (honoring .gitignore). Keep `deps`/`rdeps` limited to that reached subgraph.
  Each search reads every file of the family, so when one search finds a tenth of the family
  (`WHOLE_SHARE`), or a round has 32 or more names to search for (`MANY_NAMES`), the rest of
  the family is read and parsed once.
  The reached set is the same. C#, Swift and Elixir are only ever searched: their resolution
  looks through every parsed file.
- A file's identifiers are read once (`Words` in `src/graph.rs`) wherever a resolver asks it for
  many names. Do not scan a file's text once per name, or every parsed file once per file: both
  were measured at a minute per change on Rails and Grafana.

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

For performance or brief-size work, measure before and after on real merge
commits and put the numbers in the commit message. When the repositories are
private, print only sizes and timings, never their code or file names.
