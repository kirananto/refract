# Changelog

What changed in each release of refract. Newest first.

## 0.2.0 (2026-12-17)

- `install.sh` and `install.ps1` say what to do when a release has no file for the platform:
  where the releases are, and the `cargo install` command that builds it instead.
- `circular-import` no longer counts a Python import that does not run when the module loads:
  one inside a function, or under `if TYPE_CHECKING:`. That is how Python code avoids a cycle,
  and the check reported it as one. Moving such an import to module level is still reported.
- `--format json`: the files, symbols, dependents and findings in a documented shape, for
  workflows and tools to read.
- `--format github-md` opens with refract's mark and the two refs, shows the level as a tag
  instead of an emoji heading, and its last line links to the project, so a pull request comment
  or description says whose it is.
- Each issue in that comment carries a priority tag: Critical is P1, High P2, Medium P3.
- The Mermaid map reads on GitHub's dark pages as well as its light ones, and labels an arrow
  only where the box it points at does not already say the same.
- Every map (Mermaid, SVG, HTML) leaves out a changed file that has no issue and no link when
  other files have one, and counts it under "more changed files". The file list still names it.
- The Agent Skill says how a review is posted: one review per push, a summary that opens with the
  mark and a one-sentence conclusion, one table of the points that stand with a priority tag each
  (P1 to P4), and inline comments that each open with the mark and the tag. It can also show the
  animated picture, pushed to a ref outside the branches. The setup prompt tells the agent to
  bring an existing review skill or command into the same shape.

## 0.1.0 (2026-12-17)

The first release.

### Outputs

- `--format agent`: a plain-text brief that replaces the diff for an AI reviewer. Risky hunks are
  quoted, everything else is one line per file, and callers of a broken symbol are named with the
  call site. `--budget <tokens>` fits it to a limit, keeps a 10% margin and says what it cut.
  Each file line carries its size, so the files without hunks are counted and not named a second
  time, and a file whose hunks are cut at its line cap leaves no empty hunk headers.
  Documents and assets are a layer of their own: four or more in one directory fold into one
  line, and a binary file says `binary`.
- `--format github-md`: a verdict, a numbered issue table, a Mermaid impact map and a file list,
  kept under GitHub's comment size limit.
- `--format svg`: an animated impact map with no scripts, so GitHub renders it inline.
- `--format html`: a self-contained report with pan, zoom and clickable issues.
- `--format sarif`: SARIF 2.1.0 for code scanning, with accepted findings as suppressions.

### Languages

- TypeScript and JavaScript (tsconfig `paths`, `extends` and `references`; workspace packages and
  `exports` maps), Python, Rust, Go, Java, Kotlin, C#, PHP, Ruby, Swift, Dart, Scala and Elixir.
- Each has its own import resolution, so a changed file leads to the files that use it.
- Route and auth checks for 25 frameworks: Express, Fastify, Next.js, NestJS, Flask, FastAPI,
  actix, axum, gin, chi, net/http, Spring, JAX-RS, Javalin, Ktor, ASP.NET, Laravel, Symfony, Rails,
  Sinatra, Vapor, shelf_router, http4s, Phoenix and Plug.Router.

### Checks

- Breaking changes: removed or re-signed exported symbols that still have callers. Moves,
  re-exports and renames are recognised; a changed class member marks the member, not the class.
- Secrets: 17 provider token formats, JWTs, database URLs with passwords, secret files by name.
  Every output masks them. A translation reference or dotted message key that names a password
  is not reported.
- New routes with no authentication on the route, its class or its router group.
- Dangerous calls: `eval`, raw HTML, SQL built by interpolation, shell commands built from input,
  in each language's own idiom.
- Destructive migrations, new packages, new import cycles, changes that reach many files with no
  test change.
- Test hints: which tests use each changed function, and which changed functions no test uses.

### Workflow

- `--base` defaults to the remote's default branch, then a local `main` or `master`, then the
  previous commit, and refract says on stderr when it fell back. A shallow clone that does not
  hold the base is an error with the fetch command to run, not an empty report.
- `--fail-on <severity>` gates CI: exit 0 clean, 1 gated, 2 refract failed.
- `// refract-ignore: <category> -- reason` accepts one finding. `.refract`, read from the base
  branch, holds the team's policy: `allow`, `auth`, `assume-auth` and `severity` rules.
- `refract init` writes an Agent Skill for coding agents. `--ci` adds the pull request check for
  GitHub (`--sarif` uploads to code scanning), `--ci=gitlab` for GitLab, `--ci=bitbucket` for
  Bitbucket. `--hook` adds a `pre-push` gate.
- `refract backtest` scores the changes that already landed on a branch and shows how often each
  risk level was later reverted, against ranking the same changes by size alone. `--sample <n>`
  scores every reverted change and one in n of the others; `--out` writes one line per change.
  `bench/` runs it on eight public repositories, and the result is in the README: the level does
  not predict reverts (1.6 times as many among Critical and High changes as among Low ones,
  against 2.1 times for size alone), and the brief is 89% smaller than the diff.
- `editors/vscode`: a VS Code extension that shows the impact map beside the editor.

### Speed

- With `--head`, a change that reaches most of a large repository is scored in seconds where it
  took up to a minute (one Rails change: 78.6 s to 2.5 s, same output).
- Importers that reach a package's own module without naming it (`from . import x`,
  `from '..'`) are found.

### Install

- Prebuilt binaries for Linux (x86-64, arm64), macOS (x86-64, arm64) and Windows (x86-64), with
  SHA-256 checksums that `install.sh` and `install.ps1` verify.
- Zero dependencies: only Rust's `std`, and `git` through its CLI.

### Not verified outside the tests

- The GitLab and Bitbucket pipelines: their scripts are run against a stand-in `curl`, not on
  those hosts.
- The VS Code extension: it is run against a stand-in for the editor's API, not inside VS Code.
