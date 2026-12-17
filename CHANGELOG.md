# Changelog

What changed in each release of refract. Newest first.

## 0.1.0 (not tagged yet)

The first release.

### Outputs

- `--format agent`: a plain-text brief that replaces the diff for an AI reviewer. Risky hunks are
  quoted, everything else is one line per file, and callers of a broken symbol are named with the
  call site. `--budget <tokens>` fits it to a limit, keeps a 10% margin and says what it cut.
  Each file line carries its size, so the files without hunks are counted and not named a second
  time, and a file whose hunks are cut at its line cap leaves no empty hunk headers.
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
  Every output masks them.
- New routes with no authentication on the route, its class or its router group.
- Dangerous calls: `eval`, raw HTML, SQL built by interpolation, shell commands built from input,
  in each language's own idiom.
- Destructive migrations, new packages, new import cycles, changes that reach many files with no
  test change.
- Test hints: which tests use each changed function, and which changed functions no test uses.

### Workflow

- `--fail-on <severity>` gates CI: exit 0 clean, 1 gated, 2 refract failed.
- `// refract-ignore: <category> -- reason` accepts one finding. `.refract`, read from the base
  branch, holds the team's policy: `allow`, `auth`, `assume-auth` and `severity` rules.
- `refract init` writes an Agent Skill for coding agents. `--ci` adds the pull request check for
  GitHub (`--sarif` uploads to code scanning), `--ci=gitlab` for GitLab, `--ci=bitbucket` for
  Bitbucket. `--hook` adds a `pre-push` gate.
- `editors/vscode`: a VS Code extension that shows the impact map beside the editor.

### Install

- Prebuilt binaries for Linux (x86-64, arm64), macOS (x86-64, arm64) and Windows (x86-64), with
  SHA-256 checksums that `install.sh` and `install.ps1` verify.
- Zero dependencies: only Rust's `std`, and `git` through its CLI.

### Not verified outside the tests

- The GitLab and Bitbucket pipelines: their scripts are run against a stand-in `curl`, not on
  those hosts.
- The VS Code extension: it is run against a stand-in for the editor's API, not inside VS Code.
