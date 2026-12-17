//! End-to-end tests: build a temporary git repo, run the refract binary, check every format.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

/// A path that discards what is written to it.
const NULL: &str = if cfg!(windows) { "NUL" } else { "/dev/null" };

struct Repo {
    dir: PathBuf,
}

impl Repo {
    fn new(name: &str) -> Repo {
        let dir = std::env::temp_dir().join(format!("refract-it-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let r = Repo { dir };
        r.git(&["init", "-q", "-b", "main"]);
        r.git(&["config", "user.email", "test@example.com"]);
        r.git(&["config", "user.name", "refract test"]);
        r.git(&["config", "commit.gpgsign", "false"]);
        r
    }

    /// Runs with the user's global and system git config ignored.
    fn cmd(&self, program: &str) -> Command {
        let mut c = Command::new(program);
        c.current_dir(&self.dir).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
        c
    }

    fn git(&self, args: &[&str]) -> String {
        let o = self.cmd("git").args(args).output().unwrap();
        assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).into_owned()
    }

    fn write(&self, path: &str, content: &str) {
        let p = self.dir.join(path);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, content).unwrap();
    }

    fn commit(&self, msg: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "--no-verify", "-m", msg]);
    }

    fn refract(&self, args: &[&str]) -> Output {
        self.cmd(env!("CARGO_BIN_EXE_refract")).args(args).output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let o = self.refract(args);
        assert!(o.status.success(), "refract {args:?} failed: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8(o.stdout).unwrap()
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// A TypeScript + Python shop on `main`, and a `feature` branch with: a new unauthenticated
/// route with raw SQL, a breaking signature change with five callers, a removed Python
/// function that is still called, committed secrets (plus a UUID and a git SHA that must
/// not be flagged), a new npm package, a new circular import, and no test changes.
fn feature_repo(name: &str) -> Repo {
    let r = Repo::new(name);
    r.write("package.json", "{\n  \"name\": \"shop\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": {\n    \"express\": \"^4.19.2\"\n  }\n}\n");
    r.write(
        "src/lib/pricing.ts",
        "export function calculatePrice(base: number): number {\n  return Math.round(base * 1.2);\n}\n\nexport const CURRENCY = 'USD';\n",
    );
    r.write(
        "src/middleware/auth.ts",
        "export function requireAuth(req: any, res: any, next: () => void) {\n  if (!req.user) return res.sendStatus(401);\n  next();\n}\n",
    );
    r.write(
        "src/services/cart.ts",
        "import { calculatePrice } from '../lib/pricing';\n\nexport function cartTotal(items: number[]): number {\n  return items.reduce((s, i) => s + calculatePrice(i), 0);\n}\n",
    );
    r.write(
        "src/services/checkout.ts",
        "import { calculatePrice } from '../lib/pricing';\nimport { cartTotal } from './cart';\n\nexport function checkout(items: number[]) {\n  return { total: cartTotal(items), shipping: calculatePrice(5) };\n}\n",
    );
    r.write(
        "src/services/invoice.ts",
        "import { calculatePrice } from '../lib/pricing';\n\nexport function invoiceLine(amount: number) {\n  return `Total: ${calculatePrice(amount)}`;\n}\n",
    );
    r.write(
        "src/routes/orders.ts",
        "import { Router } from 'express';\nimport { requireAuth } from '../middleware/auth';\nimport { calculatePrice } from '../lib/pricing';\n\nexport const ordersRouter = Router();\n\nordersRouter.get('/orders', requireAuth, (req, res) => {\n  res.json({ price: calculatePrice(10) });\n});\n",
    );
    r.write(
        "src/jobs/report.ts",
        "import { calculatePrice } from '../lib/pricing';\n\nexport function nightlyReport(values: number[]) {\n  return values.map(calculatePrice);\n}\n",
    );
    r.write("src/app.ts", "import express from 'express';\nimport { ordersRouter } from './routes/orders';\n\nconst app = express();\napp.use(ordersRouter);\napp.listen(3000);\n");
    r.write(
        "tests/pricing.test.ts",
        "import { calculatePrice } from '../src/lib/pricing';\n\ntest('adds tax', () => {\n  expect(calculatePrice(10)).toBe(12);\n});\n",
    );
    r.write("app/__init__.py", "");
    r.write(
        "app/utils.py",
        "def format_name(first, last):\n    return f\"{first} {last}\"\n\n\ndef slugify(text):\n    return text.lower().replace(\" \", \"-\")\n",
    );
    r.write(
        "app/api.py",
        "from app.utils import format_name\n\n\ndef profile(user):\n    return {\"name\": format_name(user.first, user.last)}\n",
    );
    r.commit("baseline");

    r.git(&["checkout", "-q", "-b", "feature"]);
    r.write(
        "package.json",
        "{\n  \"name\": \"shop\",\n  \"version\": \"1.0.0\",\n  \"dependencies\": {\n    \"express\": \"^4.19.2\",\n    \"left-padx\": \"^0.0.1\"\n  }\n}\n",
    );
    r.write(
        "src/lib/pricing.ts",
        "export function calculatePrice(base: number, currency: string): number {\n  const rate = currency === 'EUR' ? 1.19 : 1.2;\n  return Math.round(base * rate);\n}\n\nexport const CURRENCY = 'USD';\n",
    );
    r.write(
        "src/routes/admin.ts",
        "import { Router } from 'express';\nimport { db } from '../db';\n\nexport const adminRouter = Router();\n\nadminRouter.delete('/admin/users/:id', async (req, res) => {\n  await db.query(`DELETE FROM users WHERE id = ${req.params.id}`);\n  res.sendStatus(204);\n});\n",
    );
    r.write(
        "src/config.ts",
        "export const AWS_ACCESS_KEY_ID = 'AKIAZ4X7Q2LM9RT3VWPA';\nexport const REQUEST_NAMESPACE_TOKEN = '550e8400-e29b-41d4-a716-446655440000';\nexport const RELEASE_TOKEN_SHA = 'e83c5163316f89bfbde7d9ab23ca2e25604af290';\nexport const stripeSecret = 'sk_9fQ2xL7pVz3Kw8RtYb1MnC4d';\n",
    );
    r.write(
        "src/services/discount.ts",
        "import { cartTotal } from './cart';\n\nexport function discount(items: number[]): number {\n  return cartTotal(items) > 100 ? 10 : 0;\n}\n",
    );
    r.write(
        "src/services/cart.ts",
        "import { calculatePrice } from '../lib/pricing';\nimport { discount } from './discount';\n\nexport function cartTotal(items: number[]): number {\n  return items.reduce((s, i) => s + calculatePrice(i, 'USD'), 0) - discount(items);\n}\n",
    );
    r.write("app/utils.py", "def slugify(text):\n    return text.lower().replace(\" \", \"-\")\n");
    r.commit("feature work");
    r
}

#[test]
fn github_md_has_verdict_issues_mermaid_and_file_list() {
    let r = feature_repo("md");
    let md = r.ok(&["--base", "main", "--head", "feature", "--format", "github-md"]);

    // The mark and the refs lead, so a comment says at a glance whose it is and what it covers.
    assert!(
        md.starts_with("<a href=\"https://github.com/kirananto/refract\"><img src=\"https://kirananto.github.io/refract/assets/brand/mark.svg\" width=\"20\" height=\"20\" align=\"absmiddle\" alt=\"refract\"></a>&nbsp; **refract** · `main` → `feature`\n\n### <img src=\"https://kirananto.github.io/refract/assets/brand/tag/critical.svg\" height=\"20\" align=\"absmiddle\" alt=\"CRITICAL\">&nbsp; 2 breaking changes · 2 leaked secrets"),
        "{md}"
    );
    assert!(md.contains("\n7 files changed (+25 −8) · 7 other files depend on them · **no tests changed**\n"), "{md}");
    assert!(md.ends_with(&format!("<sub><a href=\"https://github.com/kirananto/refract\">refract</a> v{} · deterministic static analysis of the diff</sub>\n", env!("CARGO_PKG_VERSION"))), "{md}");
    assert!(md.contains("### Issues (2 critical · 6 high · 1 medium)"));
    // Each issue carries its priority tag: Critical is P1, High P2, Medium P3.
    let tag = |p: u8, name: &str| format!("<img src=\"https://kirananto.github.io/refract/assets/brand/tag/p{p}.svg\" height=\"20\" alt=\"P{p} {name}\">");
    assert!(md.contains(&format!("| 1 | {} | `app/utils.py:1` | `format_name` removed but 1 caller not updated: `app/api.py:5` |", tag(1, "Critical"))), "{md}");
    assert!(md.contains(&format!("| {} | `", tag(2, "High"))) && md.contains(&format!("| {} | `", tag(3, "Medium"))), "{md}");
    // The map takes the page's own text colour, so it reads on a light and a dark page.
    assert!(md.contains("  classDef crit fill:#ef4444,fill-opacity:0.14,stroke:#ef4444,stroke-width:2px\n") && !md.contains("color:#"), "{md}");
    assert!(md.contains("  style changed fill:none,stroke:#8b949e,stroke-opacity:0.5\n"), "{md}");
    // Issues come before the map, so the action items are read first.
    assert!(md.find("### Issues").unwrap() < md.find("```mermaid").unwrap());

    let start = md.find("```mermaid\nflowchart LR\n").expect("mermaid block");
    let block = &md[start..start + md[start..][3..].find("```").unwrap() + 6];
    for color in ["stroke:#22c55e", "stroke:#f59e0b", "stroke:#ef4444", "stroke:#8b949e"] {
        assert!(block.contains(color), "missing {color}");
    }
    assert!(block.contains("subgraph changed[\"Changed in this PR\"]") && block.contains("subgraph deps["));
    assert!(block.contains("! calculatePrice(base, currency)"), "{block}");
    assert!(block.contains("==>|\"format_name\"| ") && block.contains("❌ not updated"), "{block}");
    assert!(block.contains("linkStyle ") && block.contains("class "), "{block}");
    assert_eq!(block.matches("subgraph").count(), block.matches("\n  end\n").count(), "unbalanced subgraphs");

    assert!(md.contains("<details>") && md.contains("All 7 changed files by layer"));
    assert!(md.contains("#### API/Routes") && md.contains("`calculatePrice` now (base, currency)"));
    for secret in ["sk_9fQ2xL7pVz3Kw8RtYb1MnC4d", "AKIAZ4X7Q2LM9RT3VWPA"] {
        assert!(!md.contains(secret), "secret leaked into output");
    }
}

/// Issue lines of the agent brief: `#n SEVERITY category file:line message`.
fn issue(brief: &str, cat: &str, at: &str) -> bool {
    brief.lines().any(|l| l.starts_with('#') && l.contains(&format!(" {cat} ")) && l.contains(at))
}

#[test]
fn findings_cover_security_supply_chain_and_regressions() {
    let r = feature_repo("findings");
    let b = r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);

    assert!(issue(&b, "unauth-route", "src/routes/admin.ts:6"), "{b}");
    assert!(issue(&b, "dangerous-sink", "src/routes/admin.ts:7"), "{b}");
    assert!(issue(&b, "secret", "src/config.ts:1"), "AWS key: {b}");
    assert!(issue(&b, "secret", "src/config.ts:4"), "high-entropy secret: {b}");
    assert!(!issue(&b, "secret", "src/config.ts:2"), "UUID flagged: {b}");
    assert!(!issue(&b, "secret", "src/config.ts:3"), "git SHA flagged: {b}");
    assert!(issue(&b, "new-dependency", "left-padx"), "{b}");
    assert!(!issue(&b, "new-dependency", "express"), "{b}");
    assert!(issue(&b, "breaking-change", "calculatePrice signature changed (base) → (base, currency)"), "{b}");
    assert!(issue(&b, "breaking-change", "format_name removed but 1 caller not updated: app/api.py:5"), "{b}");
    assert!(issue(&b, "untested-blast-radius", "src/lib/pricing.ts"), "{b}");
    assert!(issue(&b, "circular-import", "src/services/cart.ts → src/services/discount.ts"), "{b}");
    assert!(!issue(&b, "unauth-route", "orders"), "authenticated route flagged: {b}");
    assert!(b.contains("| 8 dependents |"), "blast radius of pricing.ts: {b}");
    assert!(b.contains("7 unchanged dependents"), "{b}");
}

#[test]
fn agent_brief_replaces_the_diff() {
    let r = feature_repo("agent");
    let b = r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);
    let mut lines = b.lines();
    assert_eq!(lines.next(), Some("REFRACT BRIEF main..feature risk=CRITICAL"));
    assert_eq!(lines.next(), Some("7 files +25/-8 | 7 unchanged dependents | no test files changed"));
    assert!(b.contains("\nsize: ~") && b.contains(" tokens; the full diff is ~"), "{b}");
    for section in ["\nISSUES ", "\nFILES\n", "\nDIFF ", "\nNOT SHOWN "] {
        assert!(b.contains(section), "missing {section:?}: {b}");
    }
    // The exact caller line, so the agent need not open app/api.py.
    assert!(b.contains("  > return {\"name\": format_name(user.first, user.last)}"), "{b}");
    assert!(b.contains("M src/lib/pricing.ts [core] +3/-2 !calculatePrice(base)->(base, currency) | 8 dependents | tests: pricing.test.ts | #4 #5"), "{b}");
    // Risky hunks are verbatim (zero context); the rest is only summarized.
    assert!(b.contains("@@ src/lib/pricing.ts:1\n-export function calculatePrice(base: number): number {\n"), "{b}");
    assert!(b.contains("@@ src/routes/admin.ts:1\n"), "{b}");
    assert!(!b.contains("@@ src/services/discount.ts") && b.contains("A src/services/discount.ts [core] +5/-0 +discount | 2 dependents\n"), "{b}");
    // Each file's size is on its `FILES` line, so the files without hunks are counted, not named again.
    assert!(b.ends_with("\nNOT SHOWN (the hunks of 2 other files; read one with `git diff main...feature -- <path>`)\n"), "{b}");
    // Secrets stay masked inside the diff too.
    assert!(!b.contains("sk_9fQ2xL7pVz3Kw8RtYb1MnC4d") && !b.contains("AKIAZ4X7Q2LM9RT3VWPA"), "{b}");
}

#[test]
fn agent_brief_drops_whitespace_only_hunks_and_ui_files() {
    let r = Repo::new("brief-noise");
    let schema = "export function migrate(db: Db) {\n  db.run('a');\n}\n\nexport function seed(db: Db) {\n  db.run('b');\n}\n";
    r.write("src/db/schema.ts", schema);
    r.write("src/routes/Dashboard.tsx", "export function Dashboard() {\n  return null;\n}\n");
    r.commit("base");
    r.write("src/db/schema.ts", &schema.replace("  db.run('a');", "    db.run('a');").replace("db.run('b')", "db.run('c')"));
    r.write("src/routes/Dashboard.tsx", "export function Dashboard() {\n  return <div />;\n}\n");
    r.commit("change");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(b.contains("1 whitespace-only hunks dropped"), "{b}");
    assert!(b.contains("+  db.run('c');") && !b.contains("+    db.run('a');"), "{b}");
    // A page component under routes/ is UI, not an endpoint: summarized, not shown.
    assert!(b.contains("M src/routes/Dashboard.tsx [core] +1/-1 ~Dashboard"), "{b}");
    assert!(!b.contains("@@ src/routes/Dashboard.tsx"), "{b}");
}

/// A file's hunks stop at its line cap: a hunk that was cut leaves no bare `@@` header behind.
#[test]
fn agent_brief_stops_a_files_hunks_at_its_cap() {
    let r = Repo::new("brief-cap");
    let limits = |v: &str| (0..100).map(|i| format!("export const K{i} = {v};\nexport const F{i} = 0;\n")).collect::<String>();
    r.write("src/db/limits.ts", &limits("1"));
    r.commit("base");
    r.write("src/db/limits.ts", &limits("2"));
    r.commit("change");
    let b = last_commit_brief(&r);
    let lines: Vec<&str> = b.lines().collect();
    // 100 hunks of two lines; the file's cap is 60 lines.
    assert_eq!(lines.iter().filter(|l| l.starts_with("@@ ")).count(), 30, "{b}");
    for (i, l) in lines.iter().enumerate().filter(|(_, l)| l.starts_with("@@ ")) {
        assert!(lines[i + 1].starts_with('-'), "{l} has no lines under it: {b}");
    }
    assert!(b.contains("\n… 140 more lines in src/db/limits.ts\n"), "{b}");
}

#[test]
fn svg_tells_the_story_and_is_script_free() {
    let r = feature_repo("svg");
    let svg = r.ok(&["--base", "main", "--head", "feature", "--format", "svg"]);
    assert!(svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(svg.trim_end().ends_with("</svg>"));
    assert!(svg.contains("2 breaking changes · 2 leaked secrets"), "verdict headline");
    assert!(svg.contains("CHANGED IN THIS PR") && svg.contains("DEPEND ON THEM · NOT CHANGED"));
    assert!(svg.contains(">NOT UPDATED<") && svg.contains(r#">uses <tspan class="usym">format_name</tspan>"#));
    assert!(svg.contains(">now (base, currency)<"), "signature change in words");
    assert!(svg.contains("ISSUES · 9"));
    // Header numbers, severity breakdown, language badges, and the issues as a table.
    assert!(svg.contains(">FILES CHANGED<") && svg.contains(">DEPENDENTS<") && svg.contains(">none changed<"), "header stats");
    assert!(svg.contains(">BY SEVERITY<") && svg.contains(">2 critical<") && svg.contains(">6 high<") && svg.contains(">1 medium<"));
    assert!(svg.contains(">PY</text>") && svg.contains(">TS</text>") && svg.contains(">JSON</text>"), "language badges");
    assert!(svg.contains(">SEVERITY<") && svg.contains(">WHERE<") && svg.contains(">WHAT<"));
    assert!(!svg.contains("http://") || svg.matches("http://").count() == 1, "only the xmlns URL; no external resources");
    assert!(svg.contains("@keyframes flow") && svg.contains("stroke-dashoffset") && svg.contains("class=\"link broken\""));
    assert!(svg.contains("@keyframes ping") && svg.contains("class=\"ring\""));
    assert!(svg.contains("prefers-color-scheme:dark") && svg.contains("prefers-reduced-motion"));
    assert!(!svg.to_ascii_lowercase().contains("<script"));
    let handler = svg.match_indices(" on").any(|(i, _)| {
        let rest = &svg[i + 3..];
        let name_len = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(0);
        name_len > 0 && rest[name_len..].starts_with('=')
    });
    assert!(!handler, "event handler attribute in SVG");
    assert_eq!(svg.matches("<g ").count(), svg.matches("</g>").count(), "unbalanced groups");
    assert!(!svg.contains("sk_9fQ2xL7pVz3Kw8RtYb1MnC4d"));
}

#[test]
fn html_is_self_contained_and_interactive() {
    let r = feature_repo("html");
    let html = r.ok(&["--base", "main", "--head", "feature", "--format", "html"]);
    assert!(html.starts_with("<!DOCTYPE html>"));
    assert!(html.contains("<svg") && html.contains("@keyframes"));
    assert!(html.contains("addEventListener('wheel'") && html.contains("data-zoom=\"in\""));
    assert!(html.contains("class=\"finding sev-critical\""));
    assert!(!html.contains("<script src") && !html.contains("<link "), "external resource");
    assert!(!html.contains("sk_9fQ2xL7pVz3Kw8RtYb1MnC4d"), "secret leaked into evidence");
}

#[test]
fn working_tree_changes_are_projected() {
    let r = feature_repo("worktree");
    r.write("src/services/refund.ts", "import { calculatePrice } from '../lib/pricing';\n\nexport function refund(a: number) {\n  return -calculatePrice(a, 'USD');\n}\n");
    r.write("src/jobs/report.ts", "import { calculatePrice } from '../lib/pricing';\n\nexport function nightlyReport(values: number[]) {\n  return values.map((v) => calculatePrice(v, 'USD'));\n}\n");
    let b = r.ok(&["--base", "main", "--format", "agent"]);
    assert!(b.starts_with("REFRACT BRIEF main..working tree "), "{b}");
    assert!(b.contains("\nA src/services/refund.ts [core] +5/-0 +refund"), "{b}");
    assert!(b.contains("\nM src/jobs/report.ts [core] +1/-1 ~nightlyReport"), "{b}");
    assert!(b.contains("`git diff main -- <path>`"), "{b}");
}

#[test]
fn head_mode_reads_the_commit_not_the_checkout() {
    let r = feature_repo("head-tree");
    // A caller that exists only on another branch, which is what is checked out.
    r.git(&["checkout", "-q", "-b", "other", "main"]);
    r.write("src/jobs/legacy.ts", "import { calculatePrice } from '../lib/pricing';\n\nexport const legacy = () => calculatePrice(1);\n");
    r.commit("legacy caller");
    let b = r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);
    assert!(!b.contains("legacy.ts"), "counted a file that is not in `feature`: {b}");
    assert!(b.contains("7 unchanged dependents"), "{b}");
}

#[test]
fn head_fast_path_matches_the_commit() {
    let r = feature_repo("fast-path");
    let committed = r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);
    // Clean checkout of `feature`: an untracked caller is not part of the commit.
    r.write("src/jobs/scratch.ts", "import { calculatePrice } from '../lib/pricing';\nexport const s = calculatePrice(3, 'USD');\n");
    let with_untracked = r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);
    assert_eq!(with_untracked, committed);
    // A modified tracked file: the working tree no longer matches, so the tree must be used.
    r.write("src/services/invoice.ts", "export const nothing = 0;\n");
    let with_dirty = r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);
    assert_eq!(with_dirty, committed);
}

#[test]
fn working_tree_mode_respects_gitignore() {
    let r = feature_repo("gitignore");
    r.write(".gitignore", "generated/\n");
    r.write("generated/client.ts", "import { calculatePrice } from '../src/lib/pricing';\nexport const c = calculatePrice(2, 'USD');\n");
    let b = r.ok(&["--base", "main", "--format", "agent"]);
    assert!(!b.contains("generated/client.ts"), "{b}");
    assert!(b.contains("7 unchanged dependents"), "ignored file counted as a dependent: {b}");
}

#[test]
fn fail_on_fails_at_or_above_the_threshold() {
    let r = feature_repo("fail-on");
    let args = ["--base", "main", "--head", "feature", "--format", "agent"];
    let o = r.refract(&[&args[..], &["--fail-on", "critical"]].concat());
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("REFRACT BRIEF"), "output is still written");
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(err.contains("2 issues at or above critical (--fail-on critical), risk CRITICAL"), "{err}");
    assert_eq!(r.refract(&args).status.code(), Some(0), "no --fail-on, no gate");
}

#[test]
fn fail_on_passes_below_the_threshold() {
    let r = Repo::new("fail-on-pass");
    r.write("package.json", "{\n  \"dependencies\": {\n    \"express\": \"^4\"\n  }\n}\n");
    r.commit("base");
    r.write("package.json", "{\n  \"dependencies\": {\n    \"express\": \"^4\",\n    \"left-padx\": \"1.0.0\"\n  }\n}\n");
    r.commit("add a package");
    // Only a Medium finding (new dependency).
    let code = |sev: &str| r.refract(&["--base", "HEAD~1", "--head", "HEAD", "--out", NULL, "--fail-on", sev]).status.code();
    assert_eq!(code("critical"), Some(0));
    assert_eq!(code("HIGH"), Some(0));
    assert_eq!(code("medium"), Some(1));
}

#[test]
fn inline_comments_accept_the_named_findings() {
    let r = Repo::new("inline-ignore");
    r.write("src/keys.ts", "export const a = 1;\n");
    r.commit("base");
    r.write(
        "src/keys.ts",
        "// refract-ignore: secret -- test account, rotated\nexport const AWS_ACCESS_KEY_ID = 'AKIAZ4X7Q2LM9RT3VWPA';\nexport const stripeSecret = 'sk_9fQ2xL7pVz3Kw8RtYb1MnC4d'; // refract-ignore: dangerous-sink\n",
    );
    r.commit("keys");
    let args = ["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"];
    let b = r.ok(&args);
    assert!(!issue(&b, "secret", "src/keys.ts:2"), "accepted key still an issue: {b}");
    assert!(issue(&b, "secret", "src/keys.ts:3"), "a comment naming another category must not accept it: {b}");
    assert!(b.contains("\nACCEPTED ") && b.contains("- CRITICAL secret src/keys.ts:2 (refract-ignore comment)"), "{b}");
    assert!(b.starts_with("REFRACT BRIEF HEAD~1..HEAD risk=HIGH"), "accepted findings do not count: {b}");
    let gate = r.refract(&[&args[..], &["--out", NULL, "--fail-on", "critical"]].concat());
    assert_eq!(gate.status.code(), Some(0));
    let md = r.ok(&["--base", "HEAD~1", "--head", "HEAD"]);
    assert!(md.contains("1 accepted issue (not counted in the risk)") && md.contains("| refract-ignore comment |"), "{md}");
}

#[test]
fn refract_config_comes_from_the_base_branch() {
    let r = feature_repo("config");
    // The pull request tries to silence itself: no effect.
    r.write(".refract", "allow secret\nallow breaking-change\n");
    r.commit("try to silence");
    let b = r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);
    assert!(issue(&b, "secret", "src/config.ts:1") && !b.contains("\nACCEPTED "), "{b}");
    // Policy on the base branch applies.
    r.git(&["checkout", "-q", "main"]);
    r.write(".refract", "# accepted risks\nignore src/config.ts\nallow new-dependency\n");
    r.commit("policy");
    r.git(&["checkout", "-q", "feature"]);
    let b = r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);
    assert!(!b.contains("src/config.ts:"), "ignored path still reported: {b}");
    assert!(!issue(&b, "new-dependency", "left-padx") && b.contains("- MEDIUM new-dependency package.json:6 (.refract: allow new-dependency)"), "{b}");
    assert!(issue(&b, "breaking-change", "format_name"), "{b}");
    // A typo in the policy is an error, not a silent no-op.
    r.git(&["checkout", "-q", "main"]);
    r.write(".refract", "allow secrets\n");
    r.commit("typo");
    r.git(&["checkout", "-q", "feature"]);
    let o = r.refract(&["--base", "main", "--head", "feature"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&o.stderr).contains(".refract:1: unknown category `secrets`"));
}

#[test]
fn provider_tokens_jwts_and_database_urls_are_secrets() {
    let r = Repo::new("provider-secrets");
    r.write("deploy/env.ts", "export const region = 'eu-west-1';\n");
    r.commit("base");
    r.write(
        "deploy/env.ts",
        "export const region = 'eu-west-1';\nexport const gh = 'ghp_7Hq2Lm9Rt3Vw8Kc4Nb1Px5Zy6Ad0Fg2Hj4Kl';\nexport const db = 'postgres://app:Zq8vL2mWx9@db.internal:5432/app';\nexport const session = 'eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U';\nexport const local = 'postgres://postgres:postgres@localhost/test';\n",
    );
    r.commit("creds");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(b.contains("#1 CRITICAL secret deploy/env.ts:2 GitHub personal access token committed"), "{b}");
    assert!(issue(&b, "secret", "deploy/env.ts:3") && issue(&b, "secret", "deploy/env.ts:4"), "{b}");
    assert!(!issue(&b, "secret", "deploy/env.ts:5"), "default local credentials are not a secret: {b}");
    // Evidence is masked: the full values never appear.
    assert!(!b.contains("7Hq2Lm9Rt3Vw8Kc4") && !b.contains("Zq8vL2mWx9") && !b.contains("dozjgNry"), "{b}");
}

#[test]
fn vendored_and_generated_files_do_not_seed_the_graph() {
    let r = Repo::new("vendored");
    r.write("src/app.ts", "export const app = 1;\n");
    r.commit("base");
    // Vendoring a package with an internal cycle: not this repo's code, not this PR's cycle.
    r.write("node_modules/pkg/a.js", "import { b } from './b';\nexport const a = () => b();\n");
    r.write("node_modules/pkg/b.js", "import { a } from './a';\nexport const b = () => a();\n");
    r.write("dist/main.js", "import { a } from '../node_modules/pkg/a';\nexport const m = a;\n");
    r.write("src/app.ts", "export const app = 2;\n");
    r.commit("vendor");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(!b.contains("circular-import"), "{b}");
    assert!(b.contains("0 unchanged dependents"), "{b}");
    assert!(!b.lines().any(|l| l.contains("node_modules/pkg/a.js") && l.contains("dependent")), "{b}");
    // They are counted, never read or listed.
    assert!(b.contains("\n1 files +1/-1 | ") && b.contains("\nalso: 3 vendored or generated files not read (dist/ 1, node_modules/ 2)\n"), "{b}");
    assert!(!b.contains("pkg/a.js") && !b.contains("dist/main.js"), "{b}");
    let md = r.ok(&["--base", "HEAD~1", "--head", "HEAD"]);
    assert!(md.contains("1 file changed (+1 −1)") && md.contains("_Also in this change: 3 vendored or generated files not read (dist/ 1, node_modules/ 2)._"), "{md}");
    let svg = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "svg"]);
    assert!(svg.contains(" · 3 vendored files not read</text>"), "{svg}");
    // A file that only shares a name with such a directory is ordinary.
    r.write("scripts/build", "#!/bin/sh\necho build\n");
    r.write("src/vendor.ts", "export const vendor = 1;\n");
    r.commit("lookalikes");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(b.contains("\n2 files +3/-0 | ") && !b.contains("vendored"), "{b}");
}

#[test]
fn committed_secret_files_are_flagged_by_name() {
    let r = Repo::new("secret-files");
    r.write("README.md", "app\n");
    r.commit("base");
    r.write(".env", "NODE_ENV=production\nPORT=3000\n");
    r.write(".env.example", "PORT=3000\n");
    r.write("web/.env.production", "VITE_API_URL=https://api.example.com\n");
    r.write("web/.env.production.local", "VITE_FLAG=1\n");
    r.write("certs/release.p12", "0\u{0}\u{1}\u{2}binary");
    r.write("android/app/debug.keystore", "0\u{0}\u{1}binary");
    r.write("infra/terraform.tfstate", "{\"version\": 4}\n");
    r.write("deploy/id_ed25519", "-----BEGIN OPENSSH PRIVATE KEY-----\nb3BlbnNzaC1rZXktdjEAAAAA\n-----END OPENSSH PRIVATE KEY-----\n");
    r.commit("files");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(issue(&b, "secret", ".env Environment file committed"), "{b}");
    assert!(issue(&b, "secret", "certs/release.p12 Keystore committed"), "{b}");
    assert!(issue(&b, "secret", "infra/terraform.tfstate Terraform state committed"), "{b}");
    assert!(issue(&b, "secret", "deploy/id_ed25519:1 Private key committed"), "{b}");
    assert!(!b.contains("SSH private key file"), "a key found in the content is not reported twice: {b}");
    assert!(issue(&b, "secret", "web/.env.production.local Environment file"), "{b}");
    assert!(!b.contains("secret web/.env.production "), "mode files hold public build config: {b}");
    assert!(!b.contains("secret .env.example") && !issue(&b, "secret", "debug.keystore"), "templates and the public Android debug key are fine: {b}");
}

#[test]
fn sarif_is_valid_and_maps_findings_to_rules_and_lines() {
    let r = feature_repo("sarif");
    let s = r.ok(&["--base", "main", "--head", "feature", "--format", "sarif"]);
    assert!(is_json("{\"a\": [1, \"x\\\"y\", true]}") && !is_json("{\"a\": 1,}") && !is_json("[1 2]"), "validator self-check");
    assert!(is_json(&s), "not valid JSON:\n{s}");
    assert!(s.contains("\"version\": \"2.1.0\"") && s.contains("\"name\": \"refract\""));
    assert!(s.contains("{ \"id\": \"secret\", \"name\": \"secret\", \"shortDescription\": { \"text\": \"Hardcoded secret\" }, \"properties\": { \"tags\": [\"security\"], \"security-severity\": \"9.0\" } }"), "{s}");
    assert!(s.contains("\"ruleId\": \"secret\"") && s.contains("\"level\": \"error\""));
    assert!(s.contains("\"uri\": \"src/config.ts\" }, \"region\": { \"startLine\": 1 }"), "{s}");
    assert!(s.contains("\"ruleId\": \"new-dependency\"") && s.contains("\"level\": \"warning\""));
    assert!(!s.contains("\"ruleId\": \"no-tests\""), "file-less findings have no location: {s}");
    assert!(!s.contains("AKIAZ4X7Q2LM9RT3VWPA"), "secret values never appear");
    assert_eq!(s, r.ok(&["--base", "main", "--head", "feature", "--format", "sarif"]), "deterministic");
}

/// Minimal JSON syntax check, enough to catch broken escaping or commas.
fn is_json(s: &str) -> bool {
    fn ws(b: &[u8], i: &mut usize) {
        while *i < b.len() && b[*i].is_ascii_whitespace() {
            *i += 1;
        }
    }
    fn string(b: &[u8], i: &mut usize) -> bool {
        *i += 1;
        while *i < b.len() {
            match b[*i] {
                b'"' => {
                    *i += 1;
                    return true;
                }
                b'\\' => *i += 2,
                c if c < 0x20 => return false,
                _ => *i += 1,
            }
        }
        false
    }
    fn value(b: &[u8], i: &mut usize) -> bool {
        ws(b, i);
        let ok = match b.get(*i) {
            Some(b'"') => string(b, i),
            Some(&open @ (b'{' | b'[')) => {
                let close = if open == b'{' { b'}' } else { b']' };
                *i += 1;
                ws(b, i);
                if b.get(*i) == Some(&close) {
                    *i += 1;
                    return true;
                }
                loop {
                    if open == b'{' {
                        ws(b, i);
                        if b.get(*i) != Some(&b'"') || !string(b, i) {
                            return false;
                        }
                        ws(b, i);
                        if b.get(*i) != Some(&b':') {
                            return false;
                        }
                        *i += 1;
                    }
                    if !value(b, i) {
                        return false;
                    }
                    ws(b, i);
                    match b.get(*i) {
                        Some(b',') => *i += 1,
                        Some(&c) if c == close => {
                            *i += 1;
                            break true;
                        }
                        _ => return false,
                    }
                }
            }
            Some(c) if c.is_ascii_digit() || *c == b'-' => {
                while *i < b.len() && (b[*i].is_ascii_digit() || b".-eE+".contains(&b[*i])) {
                    *i += 1;
                }
                true
            }
            _ => ["true", "false", "null"].iter().any(|w| {
                let hit = b[*i..].starts_with(w.as_bytes());
                if hit {
                    *i += w.len();
                }
                hit
            }),
        };
        ws(b, i);
        ok
    }
    let mut i = 0;
    value(s.as_bytes(), &mut i) && i == s.len()
}

/// A Spring service: a signature change with callers in another package (imported) and the
/// same package (no import), a new unguarded endpoint next to a guarded one, and a Kotlin
/// top-level function imported by name.
#[test]
fn java_and_kotlin_projects_get_callers_routes_and_blast_radius() {
    let r = Repo::new("jvm");
    let j = "src/main/java/com/shop";
    r.write(&format!("{j}/pricing/PriceCalculator.java"), "package com.shop.pricing;\n\npublic class PriceCalculator {\n    public static long total(long cents) {\n        return cents * 12 / 10;\n    }\n}\n");
    r.write(&format!("{j}/pricing/Discounts.java"), "package com.shop.pricing;\n\nclass Discounts {\n    long apply(long c) {\n        return PriceCalculator.total(c) - 5;\n    }\n}\n");
    r.write(&format!("{j}/orders/OrderService.java"), "package com.shop.orders;\n\nimport com.shop.pricing.PriceCalculator;\n\npublic class OrderService {\n    public long charge(long c) {\n        return PriceCalculator.total(c);\n    }\n}\n");
    r.write(&format!("{j}/orders/Unrelated.java"), "package com.shop.orders;\n\npublic class Unrelated {\n    public int one() { return 1; }\n}\n");
    r.write("src/main/kotlin/com/shop/util/Strings.kt", "package com.shop.util\n\nfun slugify(s: String): String = s.lowercase()\n");
    r.write("src/main/kotlin/com/shop/web/Links.kt", "package com.shop.web\n\nimport com.shop.util.slugify\n\nfun link(name: String) = \"/p/\" + slugify(name)\n");
    r.write(
        &format!("{j}/api/AdminController.java"),
        "package com.shop.api;\n\n@RestController\n@RequestMapping(\"/admin\")\npublic class AdminController {\n    @PreAuthorize(\"hasRole('ADMIN')\")\n    @GetMapping(\"/stats\")\n    public String stats() { return \"ok\"; }\n}\n",
    );
    r.commit("base");
    r.git(&["checkout", "-q", "-b", "feature"]);
    r.write(&format!("{j}/pricing/PriceCalculator.java"), "package com.shop.pricing;\n\npublic class PriceCalculator {\n    public static long total(long cents, String currency) {\n        return cents * 12 / 10;\n    }\n}\n");
    r.write("src/main/kotlin/com/shop/util/Strings.kt", "package com.shop.util\n\nfun slugify(s: String, sep: String): String = s.lowercase().replace(\" \", sep)\n");
    r.write(
        &format!("{j}/api/AdminController.java"),
        "package com.shop.api;\n\n@RestController\n@RequestMapping(\"/admin\")\npublic class AdminController {\n    @PreAuthorize(\"hasRole('ADMIN')\")\n    @GetMapping(\"/stats\")\n    public String stats() { return \"ok\"; }\n\n    @PostMapping(\"/refund\")\n    public String refund(@RequestBody String id) { return id; }\n}\n",
    );
    r.commit("feature");
    let b = r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);
    let calc = format!("{j}/pricing/PriceCalculator.java");
    assert!(issue(&b, "breaking-change", "PriceCalculator.total signature changed (cents) → (cents, currency) but 2 callers"), "{b}");
    for caller in [format!("{j}/orders/OrderService.java:7"), format!("{j}/pricing/Discounts.java:5")] {
        assert!(b.contains(&caller), "caller {caller} missing: {b}");
    }
    assert!(!b.contains("Unrelated.java"), "{b}");
    assert!(issue(&b, "breaking-change", "slugify signature changed (s) → (s, sep)") && b.contains("src/main/kotlin/com/shop/web/Links.kt:5"), "{b}");
    assert!(issue(&b, "unauth-route", "POST /admin/refund") && !b.contains("GET /admin/stats"), "{b}");
    assert!(b.contains(&format!("M {calc} [core] +1/-1 !PriceCalculator.total(cents)->(cents, currency) | 2 dependents")), "{b}");
}

/// A monorepo: the app imports a shared lib through a tsconfig `paths` alias (declared in a
/// base config it extends) and a UI package by its package.json name.
#[test]
fn tsconfig_aliases_and_workspace_packages_resolve() {
    let r = Repo::new("monorepo");
    r.write("package.json", "{ \"name\": \"acme\", \"private\": true, \"workspaces\": [\"apps/*\", \"packages/*\", \"libs/*\"] }\n");
    r.write("tsconfig.base.json", "{\n  // shared settings\n  \"compilerOptions\": {\n    \"baseUrl\": \".\",\n    \"paths\": { \"#lib/*\": [\"libs/shared/src/*\"], },\n  },\n}\n");
    r.write("apps/web/tsconfig.json", "{ \"extends\": \"../../tsconfig.base.json\" }\n");
    r.write("libs/shared/src/pricing.ts", "export function calculatePrice(base: number): number {\n  return base * 2;\n}\n");
    r.write("packages/ui/package.json", "{ \"name\": \"@acme/ui\", \"main\": \"dist/index.js\" }\n");
    r.write("packages/ui/src/index.ts", "export function formatMoney(cents: number): string {\n  return `$${cents / 100}`;\n}\n");
    r.write("apps/web/src/cart.ts", "import { calculatePrice } from '#lib/pricing';\n\nexport const total = calculatePrice(10);\n");
    r.write("apps/web/src/checkout.ts", "import { formatMoney } from '@acme/ui';\n\nexport const label = formatMoney(500);\n");
    r.commit("base");
    r.write("libs/shared/src/pricing.ts", "export function calculatePrice(base: number, currency: string): number {\n  return base * 2;\n}\n");
    r.write("packages/ui/src/index.ts", "export function formatMoney(cents: number, locale: string): string {\n  return `$${cents / 100}`;\n}\n");
    r.commit("feature");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(issue(&b, "breaking-change", "calculatePrice signature changed (base) → (base, currency) but 1 caller not updated: apps/web/src/cart.ts:3"), "{b}");
    assert!(issue(&b, "breaking-change", "formatMoney signature changed (cents) → (cents, locale) but 1 caller not updated: apps/web/src/checkout.ts:3"), "{b}");
    assert!(b.contains("2 unchanged dependents"), "{b}");
}

#[test]
fn test_hints_find_same_package_and_in_file_tests() {
    let r = Repo::new("test-hints");
    r.write("go.mod", "module example.com/shop\n\ngo 1.22\n");
    r.write("pricing/pricing.go", "package pricing\n\nfunc Total(c int) int {\n\treturn c * 2\n}\n");
    r.write("pricing/pricing_test.go", "package pricing\n\nimport \"testing\"\n\nfunc TestTotal(t *testing.T) {\n\tif Total(1) != 2 {\n\t\tt.Fatal()\n\t}\n}\n");
    r.write("src/lib.rs", "pub fn add(a: i32) -> i32 {\n    a + 1\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n    #[test]\n    fn adds() {\n        assert_eq!(add(1), 2);\n    }\n}\n");
    r.write("src/main/java/com/shop/Calc.java", "package com.shop;\n\npublic class Calc {\n    public static int twice(int a) {\n        return a * 2;\n    }\n}\n");
    r.write("src/test/java/com/shop/CalcTest.java", "package com.shop;\n\nclass CalcTest {\n    void twice() {\n        assert Calc.twice(2) == 4;\n    }\n}\n");
    r.commit("base");
    r.write("pricing/pricing.go", "package pricing\n\nfunc Total(c int) int {\n\treturn c * 3\n}\n\nfunc Discount(c int) int {\n\treturn c - 1\n}\n");
    r.write("src/lib.rs", "pub fn add(a: i32) -> i32 {\n    a + 2\n}\n\npub const LIMIT: i32 = 3;\n\npub fn sub(a: i32) -> i32 {\n    a - 1\n}\n\n#[cfg(test)]\nmod tests {\n    use super::*;\n    #[test]\n    fn adds() {\n        assert_eq!(add(1), 3);\n    }\n}\n");
    r.write("src/main/java/com/shop/Calc.java", "package com.shop;\n\npublic class Calc {\n    public static int twice(int a) {\n        return a + a;\n    }\n}\n");
    r.write("src/test/java/com/shop/CalcTest.java", "package com.shop;\n\nclass CalcTest {\n    void twice() {\n        assert Calc.twice(3) == 6;\n    }\n}\n");
    r.commit("feature");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(b.contains("M pricing/pricing.go [core] +5/-1 +Discount ~Total | 1 dependent | tests: pricing_test.go | untested: Discount"), "{b}");
    // Untested lists functions and methods, not constants or types.
    assert!(b.contains("M src/lib.rs [core] +8/-2 +LIMIT ~add +sub | tests: in this file | untested: sub\n"), "{b}");
    assert!(b.contains("M src/main/java/com/shop/Calc.java [core] +1/-1 ~Calc.twice | 1 dependent | tests: CalcTest.java (updated)\n"), "{b}");
    let md = r.ok(&["--base", "HEAD~1", "--head", "HEAD"]);
    assert!(md.contains("· tested by pricing_test.go · no test uses Discount"), "{md}");
    // In a repo that barely tests, "untested" would be on every line: it is left out.
    for i in 0..40 {
        r.write(&format!("pricing/extra{i}.go"), "package pricing\n");
    }
    r.commit("many untested files");
    r.write("pricing/pricing.go", "package pricing\n\nfunc Total(c int) int {\n\treturn c * 4\n}\n\nfunc Discount(c int) int {\n\treturn c - 2\n}\n");
    r.commit("change again");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(b.contains("M pricing/pricing.go [core] +2/-2 ~Discount ~Total | 1 dependent | tests: pricing_test.go\n"), "{b}");
}

/// An ASP.NET solution: a signature change with callers through `using` and in the same
/// namespace, a test project, an `[AllowAnonymous]` action under a class-level `[Authorize]`,
/// and minimal-API routes with and without `RequireAuthorization()`.
#[test]
fn csharp_projects_get_callers_routes_and_test_hints() {
    let r = Repo::new("csharp");
    r.write("src/Shop/Pricing/PriceCalculator.cs", "namespace Shop.Pricing;\n\npublic static class PriceCalculator\n{\n    public static decimal Total(decimal cents)\n    {\n        return cents * 1.2m;\n    }\n}\n");
    r.write("src/Shop/Pricing/Discounts.cs", "namespace Shop.Pricing;\n\ninternal class Discounts\n{\n    public decimal Apply(decimal c)\n    {\n        return PriceCalculator.Total(c) - 1;\n    }\n}\n");
    r.write("src/Shop/Orders/OrderService.cs", "using Shop.Pricing;\n\nnamespace Shop.Orders\n{\n    public class OrderService\n    {\n        public decimal Charge(decimal c) => PriceCalculator.Total(c);\n    }\n}\n");
    r.write("src/Shop/Orders/Unrelated.cs", "using Shop.Pricing;\n\nnamespace Shop.Orders;\n\npublic class Unrelated\n{\n    public int One() => 1;\n}\n");
    r.write("tests/Shop.Tests/PriceCalculatorTests.cs", "using Shop.Pricing;\n\nnamespace Shop.Tests;\n\npublic class PriceCalculatorTests\n{\n    [Fact]\n    public void Totals() => Assert.Equal(12m, PriceCalculator.Total(10m));\n}\n");
    let controller = |extra: &str| {
        format!("namespace Shop.Api;\n\n[ApiController]\n[Route(\"api/[controller]\")]\n[Authorize]\npublic class AdminController : ControllerBase\n{{\n    [HttpGet(\"stats\")]\n    public string Stats() => \"ok\";\n{extra}}}\n")
    };
    r.write("src/Shop/Api/AdminController.cs", &controller(""));
    r.write("src/Shop/Program.cs", "var app = WebApplication.Create();\napp.Run();\n");
    r.commit("base");
    r.write("src/Shop/Pricing/PriceCalculator.cs", "namespace Shop.Pricing;\n\npublic static class PriceCalculator\n{\n    public static decimal Total(decimal cents, string currency)\n    {\n        return cents * 1.2m;\n    }\n}\n");
    r.write("src/Shop/Api/AdminController.cs", &controller("\n    [HttpPost(\"export\")]\n    public string Export() => \"csv\";\n\n    [AllowAnonymous]\n    [HttpPost(\"refund/{id}\")]\n    public string Refund(int id) => \"x\";\n"));
    r.write("src/Shop/Program.cs", "var app = WebApplication.Create();\napp.MapPost(\"/orders\", Create).RequireAuthorization();\napp.MapDelete(\"/cache\", Clear);\napp.Run();\n");
    r.commit("feature");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(issue(&b, "breaking-change", "PriceCalculator.Total signature changed (cents) → (cents, currency) but 3 callers not updated"), "{b}");
    for caller in ["src/Shop/Orders/OrderService.cs:7", "src/Shop/Pricing/Discounts.cs:7", "tests/Shop.Tests/PriceCalculatorTests.cs:8"] {
        assert!(b.contains(caller), "caller {caller} missing: {b}");
    }
    assert!(!b.contains("Unrelated.cs"), "a using without naming the type is not a dependency: {b}");
    assert!(b.contains("| 3 dependents | tests: PriceCalculatorTests.cs |"), "{b}");
    assert!(issue(&b, "unauth-route", "POST /api/Admin/refund/{id}"), "[AllowAnonymous] overrides the class guard: {b}");
    assert!(!b.contains("POST /api/Admin/export"), "class-level [Authorize] guards it: {b}");
    assert!(issue(&b, "unauth-route", "DELETE /cache") && !b.contains("POST /orders"), "{b}");
}

/// A route registered with handler arguments carries its own middleware: a guarded route on
/// the line above must not vouch for it. Router- and group-level guards still count.
#[test]
fn route_guards_do_not_leak_to_neighbouring_routes() {
    let r = Repo::new("neighbour-guards");
    r.write("src/routes/users.ts", "import { Router } from 'express';\nexport const router = Router();\n");
    r.write("api/routes.go", "package api\n\nfunc Register(r *gin.Engine) {\n}\n");
    r.write("src/routes/admin.ts", "import { Router } from 'express';\nimport { requireAuth } from '../auth';\nexport const admin = Router();\nadmin.use(requireAuth);\n");
    r.commit("base");
    r.write(
        "src/routes/users.ts",
        "import { Router } from 'express';\nexport const router = Router();\nrouter.get('/me', requireAuth, me);\nrouter.get('/export', exportAll);\nrouter.delete('/account', (req, res) => {\n  if (!req.session) return res.sendStatus(401);\n  res.sendStatus(204);\n});\n",
    );
    r.write("api/routes.go", "package api\n\nfunc Register(r *gin.Engine) {\n\tadmin := r.Group(\"/admin\", AuthRequired())\n\tadmin.POST(\"/purge\", purge)\n}\n");
    r.write("src/routes/admin.ts", "import { Router } from 'express';\nimport { requireAuth } from '../auth';\nexport const admin = Router();\nadmin.use(requireAuth);\nadmin.post('/reindex', reindex);\n");
    r.commit("routes");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(issue(&b, "unauth-route", "GET /export"), "the guard of the route above does not cover it: {b}");
    assert!(!b.contains("GET /me") && !b.contains("DELETE /account"), "own middleware or handler check: {b}");
    assert!(!b.contains("POST /purge") && !b.contains("POST /reindex"), "group- and router-level guards: {b}");
}

/// A Laravel app: PSR-4 autoloading from composer.json, a same-namespace caller with no `use`,
/// a PHPUnit test, and routes inside an `auth` middleware group, chained `->middleware`, or neither.
#[test]
fn php_projects_get_callers_routes_and_test_hints() {
    let r = Repo::new("laravel");
    r.write("composer.json", "{\n  \"autoload\": { \"psr-4\": { \"App\\\\\": \"app/\" } },\n  \"autoload-dev\": { \"psr-4\": { \"Tests\\\\\": \"tests/\" } }\n}\n");
    let calc = |params: &str| format!("<?php\n\nnamespace App\\Services;\n\nclass PriceCalculator\n{{\n    public static function total({params}): int\n    {{\n        return $cents * 2;\n    }}\n}}\n");
    r.write("app/Services/PriceCalculator.php", &calc("int $cents"));
    r.write("app/Services/Discounts.php", "<?php\n\nnamespace App\\Services;\n\nclass Discounts\n{\n    public function apply(int $c): int\n    {\n        return PriceCalculator::total($c) - 1;\n    }\n}\n");
    r.write("app/Http/Controllers/OrderController.php", "<?php\n\nnamespace App\\Http\\Controllers;\n\nuse App\\Services\\PriceCalculator;\n\nclass OrderController extends Controller\n{\n    public function charge(int $c): int\n    {\n        return PriceCalculator::total($c);\n    }\n}\n");
    r.write("tests/Unit/PriceCalculatorTest.php", "<?php\n\nnamespace Tests\\Unit;\n\nuse App\\Services\\PriceCalculator;\n\nclass PriceCalculatorTest extends TestCase\n{\n    public function test_total(): void\n    {\n        $this->assertSame(4, PriceCalculator::total(2));\n    }\n}\n");
    let routes = |inner: &str, outer: &str| {
        format!("<?php\n\nuse App\\Http\\Controllers\\OrderController;\n\nRoute::middleware('auth')->group(function () {{\n    Route::get('/orders', [OrderController::class, 'index']);\n{inner}}});\n{outer}")
    };
    r.write("routes/web.php", &routes("", ""));
    r.commit("base");
    r.write("app/Services/PriceCalculator.php", &calc("int $cents, string $currency"));
    r.write(
        "routes/web.php",
        &routes(
            "    Route::post('/orders/{id}/refund', [OrderController::class, 'refund']);\n",
            "Route::delete('/cache', [CacheController::class, 'clear']);\nRoute::post('/export', [ExportController::class, 'run'])\n    ->middleware('auth');\n",
        ),
    );
    r.commit("feature");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(issue(&b, "breaking-change", "PriceCalculator.total signature changed (cents) → (cents, currency) but 3 callers not updated"), "{b}");
    for caller in ["app/Services/Discounts.php:9", "app/Http/Controllers/OrderController.php:11", "tests/Unit/PriceCalculatorTest.php:11"] {
        assert!(b.contains(caller), "caller {caller} missing: {b}");
    }
    assert!(b.contains("| 4 dependents | tests: PriceCalculatorTest.php |") && b.contains("| 3 unchanged dependents |"), "{b}");
    assert!(issue(&b, "unauth-route", "DELETE /cache"), "{b}");
    assert!(!b.contains("POST /orders/{id}/refund") && !b.contains("POST /export"), "group and chained middleware guard them: {b}");
}

/// A Rails app: callers through Zeitwerk autoloading and `require_relative`, an RSpec spec,
/// and new routes guarded (or not) by their controllers' `before_action`.
#[test]
fn ruby_projects_get_callers_routes_and_controller_auth() {
    let r = Repo::new("rails");
    let calc = |params: &str| format!("class PriceCalculator\n  def self.total({params})\n    cents * 2\n  end\nend\n");
    r.write("app/services/price_calculator.rb", &calc("cents"));
    r.write("app/models/order.rb", "class Order < ApplicationRecord\n  def charge\n    PriceCalculator.total(amount)\n  end\nend\n");
    r.write("app/models/unrelated.rb", "class Unrelated < ApplicationRecord\n  def one\n    1\n  end\nend\n");
    r.write("scripts/report.rb", "require_relative '../app/services/price_calculator'\n\nputs PriceCalculator.total(3)\n");
    r.write("spec/services/price_calculator_spec.rb", "RSpec.describe PriceCalculator do\n  it { expect(PriceCalculator.total(1)).to eq(2) }\nend\n");
    r.write("app/controllers/application_controller.rb", "class ApplicationController < ActionController::Base\n  before_action :authenticate_user!\nend\n");
    r.write(
        "app/controllers/admin/orders_controller.rb",
        "module Admin\n  class OrdersController < ApplicationController\n    skip_before_action :authenticate_user!, only: [:export]\n\n    def refund; end\n\n    def export; end\n  end\nend\n",
    );
    r.write("app/controllers/health_controller.rb", "class HealthController < ActionController::API\n  def show; end\nend\n");
    r.write("config/routes.rb", "Rails.application.routes.draw do\nend\n");
    r.commit("base");
    r.write("app/services/price_calculator.rb", &calc("cents, currency"));
    r.write(
        "config/routes.rb",
        "Rails.application.routes.draw do\n  namespace :admin do\n    post 'orders/:id/refund', to: 'orders#refund'\n    get 'orders/export', to: 'orders#export'\n  end\n  get 'health', to: 'health#show'\nend\n",
    );
    r.commit("feature");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(issue(&b, "breaking-change", "PriceCalculator.total signature changed (cents) → (cents, currency) but 3 callers not updated"), "{b}");
    for caller in ["app/models/order.rb:3", "scripts/report.rb:3", "spec/services/price_calculator_spec.rb:2"] {
        assert!(b.contains(caller), "caller {caller} missing: {b}");
    }
    assert!(!b.contains("unrelated.rb") && b.contains("tests: price_calculator_spec.rb"), "{b}");
    assert!(!b.contains("POST /admin/orders/:id/refund"), "inherited before_action guards it: {b}");
    assert!(issue(&b, "unauth-route", "GET /admin/orders/export has no authentication before_action in its controller"), "skipped for export: {b}");
    assert!(issue(&b, "unauth-route", "GET /health"), "HealthController does not inherit the guard: {b}");
}

#[test]
fn budget_shrinks_the_brief_and_says_what_was_cut() {
    let r = feature_repo("budget");
    let args = ["--base", "main", "--head", "feature", "--format", "agent"];
    let full = r.ok(&args);
    let issues = |b: &str| b.lines().filter(|l| l.starts_with('#')).count();
    let budgeted = |n: &str| r.ok(&[&args[..], &["--budget", n]].concat());
    assert_eq!(budgeted("100000"), full, "a brief that fits is unchanged");
    // The size is an estimate, so the brief is kept 10% under the budget.
    let size = full.len() / 4;
    assert_eq!(budgeted(&(size * 12 / 10).to_string()), full, "well under the budget");
    let near = budgeted(&(size * 105 / 100).to_string());
    assert!(near.len() < full.len() && near.contains("; cut: diff"), "within 10% of the budget is cut: {near}");

    let fit = budgeted("600");
    assert!(fit.len() / 4 <= 600 && fit.len() < full.len(), "{} tokens: {fit}", fit.len() / 4);
    assert!(fit.contains("\nbudget: 600 tokens; cut: diff"), "{fit}");
    assert_eq!(issues(&fit), issues(&full), "issues are the last thing cut: {fit}");
    assert!(fit.contains("\nNOT SHOWN (every hunk; read a file's with `git diff main...feature -- <path>`)\n"), "says how to read the cut hunks: {fit}");

    let tiny = budgeted("50");
    assert!(tiny.contains("budget: 50 tokens (over: this is the shortest brief); cut: diff, evidence, files without issues, issues past #3"), "{tiny}");
    assert!(tiny.contains("\n#1 CRITICAL ") && issues(&tiny) == 3 && tiny.contains("more issues)"), "{tiny}");

    for bad in [&["--budget", "0"][..], &["--budget", "many"], &["--budget", "500", "--format", "svg"]] {
        let o = r.refract(&[&["--base", "main", "--head", "feature"][..], bad].concat());
        assert_eq!(o.status.code(), Some(2), "{bad:?}");
    }
}

#[test]
fn moved_symbols_are_moves_and_reexports_keep_them_importable() {
    let r = Repo::new("moves");
    r.write("src/lib/format.ts", "export function formatPrice(cents: number): string {\n  return `$${cents / 100}`;\n}\n\nexport function slug(s: string): string {\n  return s.toLowerCase();\n}\n");
    r.write("src/cart.ts", "import { formatPrice } from './lib/format';\n\nexport const label = formatPrice(500);\n");
    r.write("src/invoice.ts", "import { formatPrice } from './lib/format';\n\nexport const line = formatPrice(100);\n");
    r.write("app/utils.py", "def format_name(first, last):\n    return f\"{first} {last}\"\n");
    r.write("app/views.py", "from app.utils import format_name\n\n\ndef show(u):\n    return format_name(u.first, u.last)\n");
    r.commit("base");
    r.write("src/lib/format.ts", "export function slug(s: string): string {\n  return s.toLowerCase();\n}\n");
    r.write("src/lib/money.ts", "export function formatPrice(cents: number, currency: string): string {\n  return `${currency}${cents / 100}`;\n}\n");
    r.write("src/cart.ts", "import { formatPrice } from './lib/money';\n\nexport const label = formatPrice(500, '$');\n");
    r.write("app/utils.py", "from app.names import format_name\n");
    r.write("app/names.py", "def format_name(first, last):\n    return f\"{first} {last}\"\n");
    r.commit("move");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(
        issue(&b, "breaking-change", "src/lib/format.ts:1 formatPrice moved to src/lib/money.ts but 1 caller not updated: src/invoice.ts:3"),
        "the stale importer is the breakage: {b}"
    );
    assert!(b.contains("M src/lib/format.ts [core] +0/-4 -formatPrice(moved to src/lib/money.ts)"), "{b}");
    assert!(b.contains("A src/lib/money.ts [core] +3/-0 !formatPrice(cents)->(cents, currency)(moved from src/lib/format.ts)"), "{b}");
    assert!(issue(&b, "breaking-change", "src/lib/money.ts:1 formatPrice signature changed (cents) → (cents, currency); all 1 caller changed"), "{b}");
    assert!(!b.contains("format_name removed") && !b.contains("format_name moved"), "re-exported from app/utils.py: {b}");
    assert!(b.contains("-format_name(moved to app/names.py)"), "{b}");
    let md = r.ok(&["--base", "HEAD~1", "--head", "HEAD"]);
    assert!(md.contains("`formatPrice` moved to src/lib/money.ts") && md.contains("`formatPrice` now (cents, currency), moved from src/lib/format.ts"), "{md}");
}

#[test]
fn default_base_without_a_remote_is_the_local_main() {
    let r = feature_repo("default-base");
    let md = r.ok(&[]);
    assert!(md.contains("`main` → `working tree`"), "{md}");
    assert!(md.contains("```mermaid"));
}

#[test]
fn output_is_deterministic_and_out_writes_file() {
    let r = feature_repo("determinism");
    let args = ["--base", "main", "--head", "feature", "--format", "github-md"];
    let a = r.ok(&args);
    assert_eq!(a, r.ok(&args));
    let out = r.dir.join("projection.svg");
    r.ok(&["--base=main", "--head=feature", "--format=svg", "--out", out.to_str().unwrap()]);
    assert!(fs::read_to_string(out).unwrap().starts_with("<svg"));
}

#[test]
fn init_scaffolds_skill_symlink_and_workflow() {
    let r = Repo::new("init");
    let log = r.ok(&["init", "--ci"]);
    assert!(log.contains("wrote  .agents/skills/refract/SKILL.md"), "{log}");
    let skill = fs::read_to_string(r.dir.join(".agents/skills/refract/SKILL.md")).unwrap();
    assert!(skill.starts_with("---\nname: refract\ndescription: "));
    assert!(skill.contains("refract --format agent --budget 3000") && skill.contains("gh pr comment"));
    // The review it posts is branded and has one shape: a summary line with the mark, a label
    // line on each inline comment, and one review so the author gets one notification.
    let mark = "https://kirananto.github.io/refract/assets/brand/mark.svg";
    assert!(skill.contains(&format!("<img src=\"{mark}\" width=\"20\" height=\"20\" align=\"absmiddle\" alt=\"refract\"></a>&nbsp; **refract review** · ")), "{skill}");
    assert!(
        skill.contains(&format!("<img src=\"{mark}\" width=\"20\" height=\"20\" align=\"absmiddle\" alt=\"refract\">&nbsp; <img src=\"https://kirananto.github.io/refract/assets/brand/tag/p2-high.svg\" height=\"20\" align=\"absmiddle\" alt=\"P2 High\">&nbsp; `unauth-route`")),
        "{skill}"
    );
    for p in ["| P1 Critical | `p1.svg` | `p1-critical.svg` |", "| P2 High | `p2.svg` | `p2-high.svg` |", "| P3 Medium | `p3.svg` | `p3-medium.svg` |", "| P4 Note | `p4.svg` | `p4-note.svg` |"] {
        assert!(skill.contains(p), "{p}: {skill}");
    }
    // Every tag the skill and the report name is a file the site serves.
    for f in ["critical", "high", "medium", "low", "p1", "p2", "p3", "p4", "p1-critical", "p2-high", "p3-medium", "p4-note"] {
        assert!(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("docs/assets/brand/tag/{f}.svg")).exists(), "{f}");
    }
    assert!(skill.contains("refract --format svg --out /tmp/refract.svg") && skill.contains("\"${commit}:refs/refract/pr-<number>\""), "{skill}");
    assert!(skill.contains("gh api repos/{owner}/{repo}/pulls/<number>/reviews --input /tmp/review.json") && skill.contains("refract --format json"), "{skill}");
    assert!(!skill.lines().any(|l| l.contains("--format agent") && l.starts_with("refract ") && !l.contains("--budget")), "every brief command has a ceiling: {skill}");
    let link = r.dir.join(".claude/skills/refract");
    #[cfg(unix)]
    assert!(link.symlink_metadata().unwrap().file_type().is_symlink());
    assert_eq!(fs::read_to_string(link.join("SKILL.md")).unwrap(), skill);
    let wf = fs::read_to_string(r.dir.join(".github/workflows/refract.yml")).unwrap();
    assert!(wf.contains("pull_request") && wf.contains("--format github-md") && wf.contains("gh pr comment"));
    // The gate runs after the comment, so a failing PR still gets its projection.
    let (comment, gate) = (wf.find("gh pr comment").unwrap(), wf.find("--fail-on \"$FAIL_ON\"").unwrap());
    assert!(comment < gate && wf.contains("vars.REFRACT_FAIL_ON || 'critical'"), "{wf}");
    // It installs the prebuilt binary of this version; nothing is compiled and no variable is needed.
    let pinned = format!("REFRACT_VERSION: v{}", env!("CARGO_PKG_VERSION"));
    assert!(wf.contains(&pinned) && wf.contains("raw.githubusercontent.com/kirananto/refract/$REFRACT_VERSION/install.sh"), "{wf}");
    assert!(!wf.contains("cargo install") && !wf.contains("REFRACT_GIT_URL") && !wf.contains("{VERSION}") && !wf.contains("{REPO}"), "{wf}");
    // Code scanning is opt-in.
    assert!(!wf.contains("sarif") && !wf.contains("security-events") && !wf.contains("{SARIF"), "{wf}");

    let again = r.ok(&["init"]);
    assert!(again.contains("kept   .agents/skills/refract/SKILL.md"), "{again}");
}

#[test]
fn init_sarif_adds_the_code_scanning_upload() {
    let r = Repo::new("init-sarif");
    let o = r.refract(&["init", "--sarif"]);
    assert_eq!(o.status.code(), Some(2), "--sarif changes the workflow, so it needs --ci");
    assert!(!r.dir.join(".agents").exists(), "a usage error writes nothing");

    r.ok(&["init", "--ci", "--sarif"]);
    let wf = fs::read_to_string(r.dir.join(".github/workflows/refract.yml")).unwrap();
    assert!(wf.contains("permissions:\n  contents: read\n  pull-requests: write\n  security-events: write\n\njobs:"), "{wf}");
    assert!(wf.contains("--format sarif --out refract.sarif") && wf.contains("uses: github/codeql-action/upload-sarif@v4\n        with:\n          sarif_file: refract.sarif\n          category: refract\n"), "{wf}");
    // The upload runs before the gate, so a failing pull request still gets its annotations.
    assert!(wf.find("upload-sarif").unwrap() < wf.find("--fail-on").unwrap() && !wf.contains("{SARIF"), "{wf}");
    // Without the flag the two workflows differ only by those lines.
    let plain = Repo::new("init-plain");
    plain.ok(&["init", "--ci"]);
    let base = fs::read_to_string(plain.dir.join(".github/workflows/refract.yml")).unwrap();
    let extra: Vec<&str> = wf.lines().filter(|l| !base.lines().any(|b| b == *l)).collect();
    assert_eq!(extra.len(), 8, "{extra:?}");
}

/// GitHub rejects comments over 65,536 characters: a huge change still produces one that fits,
/// and it says how many files it left out.
#[test]
fn the_pr_comment_stays_within_githubs_size_limit() {
    let r = Repo::new("huge");
    r.write("README.md", "# huge\n");
    r.commit("base");
    for i in 0..1500 {
        r.write(&format!("src/generated_module_with_a_long_name_{i:04}.ts"), &format!("export function handlerNumber{i}(input: string): string {{\n  return input;\n}}\n"));
    }
    r.commit("many files");
    let md = r.ok(&["--base", "HEAD~1", "--head", "HEAD"]);
    assert!(md.chars().count() < 65_536, "{} characters", md.chars().count());
    let listed = md.lines().filter(|l| l.starts_with("- `src/generated_module")).count();
    assert!(listed > 100 && listed < 1500, "{listed}");
    assert!(md.contains(&format!("_…and {} more files not listed, to keep this comment within GitHub's size limit._", 1500 - listed)), "{}", &md[md.len() - 400..]);
    assert!(md.contains("<summary><b>All 1500 changed files by layer</b></summary>") && md.trim_end().ends_with("</sub>"));
}

#[test]
fn cli_flags_and_errors() {
    let r = Repo::new("cli");
    assert_eq!(r.ok(&["--version"]), format!("refract {}\n", env!("CARGO_PKG_VERSION")));
    assert!(r.ok(&["--help"]).contains("Usage:"));
    for bad in [&["--format", "pdf"][..], &["--bogus"], &["--base"], &["init", "--nope"], &["--fail-on", "severe"]] {
        let o = r.refract(bad);
        assert_eq!(o.status.code(), Some(2), "{bad:?} should be a usage error");
        assert!(String::from_utf8_lossy(&o.stderr).starts_with("refract: "));
    }
    let outside = Command::new(env!("CARGO_BIN_EXE_refract")).current_dir(std::env::temp_dir()).output().unwrap();
    if !outside.status.success() {
        assert!(String::from_utf8_lossy(&outside.stderr).contains("not inside a git repository"));
    }
}

/// Prints the fixture's GitHub Markdown: `cargo test -- --ignored --nocapture print_sample`.
/// With `REFRACT_SAMPLE_DIR` set, also writes every format there, and the workflows that
/// `refract init --ci` and `refract init --ci --sarif` generate: everything the site shows.
#[test]
#[ignore]
fn print_sample() {
    let r = feature_repo("sample");
    let run = |fmt: &str| r.ok(&["--base", "main", "--head", "feature", "--format", fmt]);
    print!("{}", run("github-md"));
    if let Ok(dir) = std::env::var("REFRACT_SAMPLE_DIR") {
        let dir = PathBuf::from(dir);
        for (fmt, file) in [("github-md", "sample.md"), ("svg", "sample.svg"), ("agent", "sample.brief.txt"), ("html", "sample.html"), ("sarif", "sample.sarif"), ("json", "sample.json")] {
            fs::write(dir.join(file), run(fmt)).unwrap();
        }
        for (args, file) in [(&["init", "--ci"][..], "workflow.yml"), (&["init", "--ci", "--sarif"], "workflow-sarif.yml")] {
            let w = Repo::new(file);
            w.ok(args);
            fs::copy(w.dir.join(".github/workflows/refract.yml"), dir.join(file)).unwrap();
        }
    }
}

/// Team policy in `.refract`: the repository's own guard names, paths guarded globally and
/// severity overrides. A pull request that edits the policy is told when it takes effect,
/// and a broken policy is caught before it merges.
#[test]
fn refract_policy_adds_guards_assumes_auth_and_overrides_severity() {
    let r = Repo::new("policy");
    r.write("src/api.ts", "import { Router } from 'express';\nexport const router = Router();\n");
    r.write("services/gateway/routes.ts", "import { Router } from 'express';\nexport const gw = Router();\n");
    r.write("package.json", "{\n  \"name\": \"shop\",\n  \"dependencies\": {\n    \"express\": \"^4\"\n  }\n}\n");
    r.commit("base");
    r.git(&["checkout", "-q", "-b", "feature"]);
    r.write(
        "src/api.ts",
        "import { Router } from 'express';\nexport const router = Router();\nrouter.post('/orders', withTenant(createOrder));\nrouter.get('/export', exportAll);\n",
    );
    r.write("services/gateway/routes.ts", "import { Router } from 'express';\nexport const gw = Router();\ngw.get('/status', status);\n");
    r.write("package.json", "{\n  \"name\": \"shop\",\n  \"dependencies\": {\n    \"express\": \"^4\",\n    \"left-padx\": \"1.0.0\"\n  }\n}\n");
    r.commit("routes");
    let brief = |r: &Repo| r.ok(&["--base", "main", "--head", "feature", "--format", "agent"]);

    // No policy: every new route is flagged and the new package is Medium.
    let b = brief(&r);
    assert!(issue(&b, "unauth-route", "POST /orders") && issue(&b, "unauth-route", "GET /status") && issue(&b, "unauth-route", "GET /export"), "{b}");
    assert!(b.lines().any(|l| l.contains(" MEDIUM new-dependency ")), "{b}");

    r.git(&["checkout", "-q", "main"]);
    r.write(".refract", "auth withTenant\nassume-auth services/gateway/**\nseverity new-dependency high\n");
    r.commit("policy");
    r.git(&["checkout", "-q", "feature"]);
    let b = brief(&r);
    assert!(!b.contains("POST /orders"), "`auth withTenant` makes the wrapper a guard: {b}");
    assert!(!b.contains("GET /status"), "`assume-auth` covers the gateway: {b}");
    assert!(issue(&b, "unauth-route", "GET /export"), "an unguarded route elsewhere is still reported: {b}");
    assert!(b.lines().any(|l| l.contains(" HIGH new-dependency ")) && b.contains("risk=HIGH"), "{b}");
    assert!(!b.contains("policy-change"), "{b}");

    // The pull request edits the policy: it is told, and the base policy still judges it.
    r.write(".refract", "auth withTenant\n");
    r.commit("loosen policy");
    let b = brief(&r);
    assert!(b.lines().any(|l| l.contains(" INFO policy-change .refract ") && l.contains("applies after merge")), "{b}");
    assert!(!b.contains("GET /status") && b.lines().any(|l| l.contains(" HIGH new-dependency ")), "base policy still applies: {b}");

    // A typo in the new policy would break every later run: reported now, as High.
    r.write(".refract", "auth withTenant\nseverity new-dependency severe\n");
    r.commit("typo");
    let b = brief(&r);
    assert!(b.lines().any(|l| l.contains(" HIGH policy-change .refract ") && l.contains("unknown severity severe")), "{b}");
}

/// Dangerous calls in each newer language's own API: flagged when the command or query is
/// built from a variable, left alone when it is a literal or a bound parameter.
#[test]
fn dangerous_calls_in_java_kotlin_csharp_php_and_ruby() {
    let r = Repo::new("lang-sinks");
    for f in ["src/main/java/app/Tools.java", "src/main/kotlin/app/Repo.kt", "Api/Tools.cs", "app/Tools.php", "app/models/tools.rb"] {
        r.write(f, "\n");
    }
    r.commit("base");
    r.write(
        "src/main/java/app/Tools.java",
        "package app;\n\npublic class Tools {\n    void a(String cmd) throws Exception {\n        Runtime.getRuntime().exec(\"sh -c \" + cmd);\n        Runtime.getRuntime().exec(\"uptime\");\n        new ProcessBuilder(\"bash\", \"-c\", cmd).start();\n    }\n}\n",
    );
    r.write(
        "src/main/kotlin/app/Repo.kt",
        "package app\n\nclass Repo(val db: Db) {\n    fun find(id: String) = db.query(\"select * from users where id = $id\")\n    fun safe(id: String) = db.query(\"select * from users where id = ?\", id)\n}\n",
    );
    r.write(
        "Api/Tools.cs",
        "namespace Api\n{\n    public class Tools\n    {\n        public void A(string path, string id)\n        {\n            Process.Start($\"convert {path}\");\n            Process.Start(\"notepad.exe\");\n            var cmd = new SqlCommand($\"select * from users where id = {id}\");\n        }\n    }\n}\n",
    );
    r.write(
        "app/Tools.php",
        "<?php\n\nfunction a($dir, $id, $db) {\n    $out = shell_exec(\"ls \" . $dir);\n    $up = shell_exec('uptime');\n    $rows = $db->query(\"select * from users where id = $id\");\n    $stmt = $db->prepare(\"select * from users where id = ?\");\n}\n",
    );
    r.write(
        "app/models/tools.rb",
        "class Tools\n  def a(path, name)\n    system(\"convert #{path} out.png\")\n    system(\"uptime\")\n    User.where(\"name = '#{name}'\")\n    User.where(\"name = ?\", name)\n  end\nend\n",
    );
    r.commit("sinks");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    for at in [
        "Tools.java:5", "Tools.java:7", "Repo.kt:4", "Tools.cs:7", "Tools.cs:9", "Tools.php:4", "Tools.php:6", "tools.rb:3", "tools.rb:5",
    ] {
        assert!(issue(&b, "dangerous-sink", at), "{at} should be flagged: {b}");
    }
    for at in ["Tools.java:6", "Repo.kt:5", "Tools.cs:8", "Tools.php:5", "Tools.php:7", "tools.rb:4", "tools.rb:6"] {
        assert!(!issue(&b, "dangerous-sink", at), "{at} is a literal or a bound parameter: {b}");
    }
}

/// The headline counts every file the change reaches; the map draws the direct importers.
/// Whatever is not drawn is stated, so the two always add up.
#[test]
fn impact_map_accounts_for_every_dependent_in_the_headline() {
    let r = Repo::new("indirect");
    r.write("src/price.ts", "export function price(n: number): number {\n  return n;\n}\n");
    r.write("src/cart.ts", "import { price } from './price';\nexport function cart(n: number): number {\n  return price(n);\n}\n");
    r.write("src/checkout.ts", "import { cart } from './cart';\nexport function checkout(n: number): number {\n  return cart(n);\n}\n");
    r.commit("base");
    r.write("src/price.ts", "export function price(n: number): number {\n  return n * 2;\n}\n");
    r.commit("change");
    let md = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "github-md"]);
    assert!(md.contains("2 other files depend on them"), "{md}");
    assert!(md.contains("<b>cart.ts</b>") && !md.contains("<b>checkout.ts</b>"), "only the direct importer is drawn: {md}");
    assert!(md.contains("dmore[\"+1 more file\"]"), "the indirect dependent is accounted for: {md}");
    let svg = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "svg"]);
    assert!(svg.contains("+1 more file"), "{svg}");
}

/// A symbol whose body is unchanged under a new name is one rename, not a removal plus an
/// addition, and the callers still using the old name are named.
#[test]
fn renamed_symbols_are_reported_as_renames() {
    let r = Repo::new("renames");
    r.write("src/names.ts", "export function formatName(first: string, last: string): string {\n  const full = `${first} ${last}`;\n  return full.trim();\n}\n\nexport const LIMIT = 20;\n");
    r.write("src/profile.ts", "import { formatName } from './names';\nexport const title = (u: any) => formatName(u.first, u.last);\n");
    r.commit("base");
    r.write("src/names.ts", "export function formatFullName(first: string, last: string): string {\n  const full = `${first} ${last}`;\n  return full.trim();\n}\n\nexport const LIMIT = 20;\n");
    r.commit("rename");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(b.contains("-formatName(renamed to formatFullName)") && !b.contains("+formatFullName"), "{b}");
    assert!(
        b.lines().any(|l| l.contains(" CRITICAL breaking-change src/names.ts:1 ") && l.contains("formatName renamed to formatFullName but 1 caller not updated: src/profile.ts:2")),
        "{b}"
    );
    let md = r.ok(&["--base", "HEAD~1", "--head", "HEAD"]);
    assert!(md.contains("formatName → formatFullName") && md.contains("`formatName` renamed to formatFullName"), "{md}");

    // A changed body under a new name is still a removal and an addition.
    r.write("src/names.ts", "export function fullName(first: string, last: string): string {\n  return [first, last].join(' ');\n}\n\nexport const LIMIT = 20;\n");
    r.commit("rewrite");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(b.contains("+fullName") && b.contains("-formatFullName") && !b.contains("renamed"), "{b}");
}

/// A class is marked changed only when its own lines change: editing one tracked member marks
/// that member, and a class renamed with its members intact is one rename.
#[test]
fn a_member_change_marks_the_member_not_its_class() {
    let r = Repo::new("class-members");
    let svc = |total: &str, field: &str, name: &str| {
        format!("package com.shop;\n\npublic class {name} {{\n    private int {field} = 0;\n\n    public int total(int a) {{\n        return {total};\n    }}\n\n    public int count() {{\n        return 1;\n    }}\n}}\n")
    };
    r.write("src/main/java/com/shop/OrderService.java", &svc("a", "seen", "OrderService"));
    r.commit("base");
    let files = |r: &Repo| {
        let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
        b.lines().find(|l| l.contains(".java [")).unwrap_or("").to_string()
    };

    r.write("src/main/java/com/shop/OrderService.java", &svc("a * 2", "seen", "OrderService"));
    r.commit("member");
    let l = files(&r);
    assert!(l.contains("~OrderService.total") && !l.contains("~OrderService ") && !l.contains("OrderService.count"), "{l}");

    r.write("src/main/java/com/shop/OrderService.java", &svc("a * 2", "calls", "OrderService"));
    r.commit("field");
    let l = files(&r);
    assert!(l.ends_with("~OrderService"), "a private field is the class's own line: {l}");

    r.git(&["mv", "src/main/java/com/shop/OrderService.java", "src/main/java/com/shop/Orders.java"]);
    r.write("src/main/java/com/shop/Orders.java", &svc("a * 2", "calls", "Orders"));
    r.commit("rename class");
    let l = files(&r);
    assert!(l.contains("-OrderService(renamed to Orders)") && !l.contains(".total") && !l.contains(".count"), "{l}");
}

/// A destructured parameter that gains or loses properties is described by those properties.
#[test]
fn destructured_parameters_name_the_changed_properties() {
    let r = Repo::new("props");
    r.write("src/Card.tsx", "export function Card({ title, subtitle, price }: Props) {\n  return <div>{title}{subtitle}{price}</div>;\n}\n");
    r.write("src/Page.tsx", "import { Card } from './Card';\nexport const Page = () => <Card title=\"a\" subtitle=\"b\" price={1} />;\n");
    r.write("src/math.ts", "export function add(a: number, b: number): number {\n  return a + b;\n}\n");
    r.write("src/sum.ts", "import { add } from './math';\nexport const two = add(1, 1);\n");
    r.commit("base");
    r.write("src/Card.tsx", "export function Card({ title, price, caption = '' }: Props) {\n  return <div>{title}{caption}{price}</div>;\n}\n");
    r.write("src/math.ts", "export function add(a: number, b: number, c: number): number {\n  return a + b + c;\n}\n");
    r.commit("change");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(b.contains("Card props changed (removed subtitle; added caption) but 1 caller not updated: src/Page.tsx:2"), "{b}");
    assert!(b.contains("add signature changed (a, b) → (a, b, c) but 1 caller not updated"), "ordinary parameters keep both lists: {b}");
}

/// Rails `resources`: the seven routes (or those `only:`/`except:` keep), `member do` and
/// `collection do` routes, nesting, and authentication looked up per action in the controller.
#[test]
fn rails_resources_expand_to_routes_and_check_the_controller() {
    let r = Repo::new("rails-resources");
    r.write("config/routes.rb", "Rails.application.routes.draw do\nend\n");
    r.write("app/controllers/application_controller.rb", "class ApplicationController < ActionController::Base\nend\n");
    r.write(
        "app/controllers/photos_controller.rb",
        "class PhotosController < ApplicationController\n  before_action :authenticate_user!, except: [:index, :show, :search]\n\n  def index; end\n  def show; end\n  def search; end\n  def publish; end\nend\n",
    );
    r.write(
        "app/controllers/comments_controller.rb",
        "class CommentsController < ApplicationController\n  before_action :authenticate_user!\nend\n",
    );
    r.write("app/controllers/admin/reports_controller.rb", "class Admin::ReportsController < ApplicationController\nend\n");
    r.write("app/controllers/profiles_controller.rb", "class ProfilesController < ApplicationController\n  before_action :require_login\nend\n");
    r.commit("base");
    r.write(
        "config/routes.rb",
        "Rails.application.routes.draw do\n  resources :photos do\n    member do\n      post :publish\n    end\n    collection do\n      get :search\n    end\n    resources :comments, only: [:create, :destroy]\n  end\n  namespace :admin do\n    resources :reports, only: :index\n  end\n  resource :profile, except: %i[new edit destroy]\nend\n",
    );
    r.commit("routes");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(
        issue(&b, "unauth-route", "config/routes.rb:2 2 new routes on this line (index, show) have no authentication before_action in their controller"),
        "only the excepted actions of the seven: {b}"
    );
    assert!(issue(&b, "unauth-route", "config/routes.rb:7 New route GET /photos/search has no authentication"), "collection route: {b}");
    assert!(!b.contains("/photos/:id/publish"), "the member route is behind before_action: {b}");
    assert!(!b.contains("config/routes.rb:9"), "nested comments are guarded: {b}");
    assert!(issue(&b, "unauth-route", "config/routes.rb:12 New route GET /admin/reports has no authentication"), "namespaced controller: {b}");
    assert!(!b.contains("config/routes.rb:14"), "the singular resource uses ProfilesController, which is guarded: {b}");
    assert_eq!(b.matches(" unauth-route ").count(), 3, "{b}");
}

/// Go files of one package use each other without importing: a changed function's callers in
/// sibling files are found, and two files using each other are not an import cycle.
#[test]
fn go_same_package_files_are_callers() {
    let r = Repo::new("go-package");
    r.write("go.mod", "module example.com/shop\n\ngo 1.22\n");
    r.write("pricing/pricing.go", "package pricing\n\nfunc Total(cents int) int {\n\treturn cents\n}\n");
    r.write("pricing/cart.go", "package pricing\n\nfunc Cart(items []int) int {\n\tsum := 0\n\tfor _, c := range items {\n\t\tsum += Total(c)\n\t}\n\treturn sum\n}\n");
    r.write("pricing/labels.go", "package pricing\n\nfunc Label() string {\n\treturn \"total\"\n}\n");
    r.write("orders/orders.go", "package orders\n\nimport \"example.com/shop/pricing\"\n\nfunc Place(n int) int {\n\treturn pricing.Cart([]int{n})\n}\n");
    r.commit("base");
    r.write("pricing/pricing.go", "package pricing\n\nfunc Total(cents int, currency string) int {\n\tif currency == \"\" {\n\t\treturn Cart(nil)\n\t}\n\treturn cents\n}\n");
    r.commit("change");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(issue(&b, "breaking-change", "Total signature changed (cents) → (cents, currency) but 1 caller not updated: pricing/cart.go:6"), "{b}");
    assert!(!b.contains("labels.go"), "a sibling that names nothing of the changed file is not a dependent: {b}");
    assert!(!b.contains("circular-import"), "pricing.go and cart.go use each other, which a package allows: {b}");
}

/// package.json `exports` maps (conditions, subpaths, patterns) and aliases declared in a
/// tsconfig that the nearest tsconfig.json only lists under `references`.
#[test]
fn exports_maps_and_tsconfig_references_resolve() {
    let r = Repo::new("exports");
    r.write("package.json", "{ \"name\": \"acme\", \"private\": true, \"workspaces\": [\"packages/*\", \"web\"] }\n");
    r.write(
        "packages/core/package.json",
        "{\n  \"name\": \"@acme/core\",\n  \"exports\": {\n    \".\": { \"types\": \"./dist/index.d.ts\", \"import\": \"./dist/index.mjs\" },\n    \"./money\": \"./dist/currency/money.js\",\n    \"./hooks/*\": { \"default\": \"./dist/react/hooks/*.js\" }\n  }\n}\n",
    );
    r.write("packages/core/src/index.ts", "export function version(): string {\n  return '1';\n}\n");
    r.write("packages/core/src/currency/money.ts", "export function format(cents: number): string {\n  return `$${cents / 100}`;\n}\n");
    r.write("packages/core/src/react/hooks/useCart.ts", "export function useCart(id: string): string[] {\n  return [id];\n}\n");
    // Vite's layout: tsconfig.json only references the files that hold the settings.
    r.write("web/tsconfig.json", "{ \"files\": [], \"references\": [{ \"path\": \"./tsconfig.app.json\" }, { \"path\": \"./tsconfig.node.json\" }] }\n");
    r.write("web/tsconfig.app.json", "{ \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"] } }, \"include\": [\"src\"] }\n");
    r.write("web/tsconfig.node.json", "{ \"compilerOptions\": { \"composite\": true } }\n");
    r.write("web/src/lib/total.ts", "export function total(items: number[]): number {\n  return items.length;\n}\n");
    r.write("web/src/pages/cart.ts", "import { total } from '@/lib/total';\nimport { format } from '@acme/core/money';\nimport { useCart } from '@acme/core/hooks/useCart';\n\nexport const label = format(total([1])) + useCart('a').length;\n");
    r.write("web/src/pages/about.ts", "import { version } from '@acme/core';\n\nexport const v = version();\n");
    r.commit("base");
    r.write("packages/core/src/index.ts", "export function version(short: boolean): string {\n  return short ? '1' : '1.0';\n}\n");
    r.write("packages/core/src/currency/money.ts", "export function format(cents: number, locale: string): string {\n  return `$${cents / 100}`;\n}\n");
    r.write("packages/core/src/react/hooks/useCart.ts", "export function useCart(id: string, live: boolean): string[] {\n  return [id];\n}\n");
    r.write("web/src/lib/total.ts", "export function total(items: number[], tax: number): number {\n  return items.length;\n}\n");
    r.commit("change");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    for (symbol, caller) in [("version", "web/src/pages/about.ts:3"), ("format", "web/src/pages/cart.ts:5"), ("useCart", "web/src/pages/cart.ts:5"), ("total", "web/src/pages/cart.ts:5")] {
        assert!(
            b.lines().any(|l| l.contains(" breaking-change ") && l.contains(&format!(" {symbol} signature changed")) && l.contains(&format!("1 caller not updated: {caller}"))),
            "{symbol} → {caller}: {b}"
        );
    }
}

/// A `//` comment inside a route registration is not code: an apostrophe in it does not hide
/// the call's closing parenthesis, and a guard word in it does not guard the route.
#[test]
fn comments_inside_route_calls_are_not_code() {
    let r = Repo::new("route-comments");
    r.write("src/api.ts", "import { Router } from 'express';\nimport { requireAuth } from './auth';\nexport const router = Router();\n\nrouter.get('/me', requireAuth, (req, res) => res.json({}));\n");
    r.commit("base");
    r.write(
        "src/api.ts",
        "import { Router } from 'express';\nimport { requireAuth } from './auth';\nexport const router = Router();\n\nrouter.get('/me', requireAuth, (req, res) => res.json({}));\nrouter.post('/export', // don't cache this one\n  (req, res) => {\n    res.json({ ok: true });\n  },\n);\nrouter.get('/open', // TODO: add auth\n  (req, res) => res.json({}),\n);\nrouter.get('/docs', requireAuth, // see https://example.com/it's-fine\n  (req, res) => res.json({}),\n);\n",
    );
    r.commit("routes");
    let b = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"]);
    assert!(issue(&b, "unauth-route", "src/api.ts:6 New route POST /export"), "the guarded route above must not vouch for it: {b}");
    assert!(issue(&b, "unauth-route", "src/api.ts:11 New route GET /open"), "a comment is not a guard: {b}");
    assert!(!b.contains("GET /docs"), "a real guard before a comment still counts: {b}");
}

/// What `--format agent` says about the last commit of `r`.
fn last_commit_brief(r: &Repo) -> String {
    r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "agent"])
}

/// Swift: files of a module name each other's types without importing; Vapor routes.
#[test]
fn swift_projects_get_callers_routes_and_test_hints() {
    let r = Repo::new("swift");
    let calc = |sig: &str| format!("import Foundation\n\npublic struct PriceCalculator {{\n    public func total({sig}) -> Int {{\n        return cents\n    }}\n\n    private func round(_ value: Int) -> Int {{\n        return value\n    }}\n}}\n\nfunc formatMoney(_ cents: Int) -> String {{\n    return \"total\"\n}}\n");
    let routes = |more: &str| format!("import Vapor\n\nfunc routes(_ app: Application) throws {{\n    let protected = app.grouped(UserAuthenticator())\n    protected.get(\"orders\", \":id\") {{ req in\n        return \"ok\"\n    }}\n{more}}}\n");
    r.write("Package.swift", "// swift-tools-version:5.9\nimport PackageDescription\n\nlet package = Package(name: \"App\")\n");
    r.write("Sources/App/PriceCalculator.swift", &calc("cents: Int"));
    r.write("Sources/App/Checkout.swift", "struct Checkout {\n    let calculator = PriceCalculator()\n\n    func pay(cents: Int) -> Int {\n        return calculator.total(cents: cents)\n    }\n}\n");
    r.write("Sources/App/Banner.swift", "struct Banner {\n    let title: String\n}\n");
    r.write("Sources/App/routes.swift", &routes(""));
    r.write("Tests/AppTests/PriceCalculatorTests.swift", "import XCTest\n@testable import App\n\nfinal class PriceCalculatorTests: XCTestCase {\n    func testTotal() {\n        XCTAssertEqual(PriceCalculator().total(cents: 100), 100)\n    }\n}\n");
    r.commit("base");
    r.write("Sources/App/PriceCalculator.swift", &calc("cents: Int, currency: String"));
    r.write(
        "Sources/App/routes.swift",
        &routes("    protected.delete(\"orders\", \":id\") { req in\n        return \"gone\"\n    }\n    app.post(\"admin\", \"refund\") { req in\n        let task = Process()\n        task.arguments = [\"-c\", \"refund \\(req.id)\"]\n        return \"done\"\n    }\n"),
    );
    r.commit("change");
    let b = last_commit_brief(&r);
    assert!(
        issue(&b, "breaking-change", "PriceCalculator.total signature changed (cents) → (cents, currency) but 2 callers not updated: Sources/App/Checkout.swift:5, Tests/AppTests/PriceCalculatorTests.swift:6"),
        "{b}"
    );
    assert!(b.contains("M Sources/App/PriceCalculator.swift [core] +1/-1 !PriceCalculator.total(cents)->(cents, currency) | 2 dependents"), "private members and untouched functions stay out: {b}");
    assert!(b.contains("tests: PriceCalculatorTests.swift") && !b.contains("Banner.swift"), "{b}");
    assert!(issue(&b, "unauth-route", "Sources/App/routes.swift:11 New route POST /admin/refund"), "{b}");
    assert!(!b.contains("DELETE /orders/:id"), "the route on the authenticated group is guarded: {b}");
    assert!(issue(&b, "dangerous-sink", "Sources/App/routes.swift:13 Shell command built dynamically"), "{b}");
}

/// Dart: `package:` and relative imports, methods and top-level functions, shelf_router routes.
#[test]
fn dart_projects_get_callers_routes_and_test_hints() {
    let r = Repo::new("dart");
    let price = |total: &str, money: &str| format!("class Price {{\n  final int cents;\n  const Price(this.cents);\n\n  int total({total}) {{\n    return cents * quantity;\n  }}\n\n  int _round(int v) => v;\n}}\n\nString formatMoney({money}) => 'total';\n");
    let server = |more: &str| format!("import 'package:shelf_router/shelf_router.dart';\nimport 'package:shop/cart.dart';\n\nRouter build() {{\n  final router = Router();\n  router.get('/health', authenticated(health));\n{more}  return router;\n}}\n");
    r.write("pubspec.yaml", "name: shop\nenvironment:\n  sdk: ^3.0.0\n");
    r.write("lib/src/price.dart", &price("int quantity", "int cents"));
    r.write("lib/cart.dart", "import 'package:shop/src/price.dart';\n\nint cartTotal(Price p) {\n  return p.total(2);\n}\n");
    r.write("lib/src/label.dart", "import 'price.dart';\n\nString label(int c) => formatMoney(c);\n");
    r.write("lib/src/other.dart", "int unrelated() => 1;\n");
    r.write("bin/server.dart", &server(""));
    r.write("test/price_test.dart", "import 'package:shop/src/price.dart';\nimport 'package:test/test.dart';\n\nvoid main() {\n  test('sums', () {\n    expect(const Price(100).total(2), 200);\n  });\n}\n");
    r.commit("base");
    r.write("lib/src/price.dart", &price("int quantity, {int discount = 0}", "int cents, String currency"));
    r.write(
        "bin/server.dart",
        &server("  router.get('/orders', authenticated(listOrders));\n  router.post('/admin/refund', (Request request) async {\n    await Process.run('sh', ['-c', 'refund $id']);\n    return Response.ok('done');\n  });\n"),
    );
    r.commit("change");
    let b = last_commit_brief(&r);
    assert!(
        issue(&b, "breaking-change", "Price.total signature changed (quantity) → (quantity, {discount}) but 2 callers not updated: lib/cart.dart:4, test/price_test.dart:6"),
        "through `package:shop/`: {b}"
    );
    assert!(issue(&b, "breaking-change", "formatMoney signature changed (cents) → (cents, currency) but 1 caller not updated: lib/src/label.dart:3"), "through a relative import: {b}");
    assert!(b.contains("M lib/src/price.dart [core] +2/-2 !Price.total(quantity)->(quantity, {discount}) !formatMoney(cents)->(cents, currency) | 4 dependents"), "{b}");
    assert!(b.contains("tests: price_test.dart") && !b.contains("other.dart") && !b.contains("_round"), "{b}");
    assert!(issue(&b, "unauth-route", "bin/server.dart:8 New route POST /admin/refund"), "{b}");
    assert!(!b.contains("GET /orders"), "wrapped in an auth handler: {b}");
    assert!(issue(&b, "dangerous-sink", "bin/server.dart:9 Shell command built dynamically"), "{b}");
}

/// Scala: imports with braces, same-package use without an import, http4s routes.
#[test]
fn scala_projects_get_callers_routes_and_test_hints() {
    let r = Repo::new("scala");
    let calc = |sig: &str| format!("package com.shop.pricing\n\nobject PriceCalculator {{\n  def total({sig}): Int = {{\n    cents\n  }}\n\n  private def round(v: Int): Int = v\n}}\n\ncase class Money(cents: Int)\n");
    let routes = |open: &str, secured: &str| {
        format!("package com.shop.api\n\nimport org.http4s._\nimport org.http4s.dsl.io._\n\nobject Routes {{\n  val open: HttpRoutes[IO] = HttpRoutes.of[IO] {{\n    case GET -> Root / \"health\" => Ok(\"ok\")\n{open}  }}\n\n  val secured: AuthedRoutes[User, IO] = AuthedRoutes.of[User, IO] {{\n    case GET -> Root / \"orders\" / IntVar(id) as user => Ok(\"one\")\n{secured}  }}\n}}\n")
    };
    r.write("build.sbt", "name := \"shop\"\n");
    r.write("src/main/scala/com/shop/pricing/PriceCalculator.scala", &calc("cents: Int"));
    r.write("src/main/scala/com/shop/orders/OrderService.scala", "package com.shop.orders\n\nimport com.shop.pricing.{Money, PriceCalculator}\n\nclass OrderService {\n  def pay(cents: Int): Int = PriceCalculator.total(cents)\n}\n");
    r.write("src/main/scala/com/shop/pricing/Discounts.scala", "package com.shop.pricing\n\nobject Discounts {\n  def apply(cents: Int): Int = PriceCalculator.total(cents) - 1\n}\n");
    r.write("src/main/scala/com/shop/web/Banner.scala", "package com.shop.web\n\ncase class Banner(title: String)\n");
    r.write("src/main/scala/com/shop/api/Routes.scala", &routes("", ""));
    r.write("src/test/scala/com/shop/pricing/PriceCalculatorSpec.scala", "package com.shop.pricing\n\nclass PriceCalculatorSpec extends munit.FunSuite {\n  test(\"sums\") {\n    assertEquals(PriceCalculator.total(100), 100)\n  }\n}\n");
    r.commit("base");
    r.write("src/main/scala/com/shop/pricing/PriceCalculator.scala", &calc("cents: Int, currency: String"));
    r.write(
        "src/main/scala/com/shop/api/Routes.scala",
        &routes("    case POST -> Root / \"admin\" / \"refund\" => Ok(s\"refund $id\".!!)\n", "    case DELETE -> Root / \"orders\" / IntVar(id) as user => Ok(\"gone\")\n"),
    );
    r.commit("change");
    let b = last_commit_brief(&r);
    let dir = "src/main/scala/com/shop";
    assert!(
        issue(&b, "breaking-change", &format!("PriceCalculator.total signature changed (cents) → (cents, currency) but 3 callers not updated: {dir}/orders/OrderService.scala:6, {dir}/pricing/Discounts.scala:4, src/test/scala/com/shop/pricing/PriceCalculatorSpec.scala:5")),
        "{b}"
    );
    assert!(b.contains(&format!("M {dir}/pricing/PriceCalculator.scala [core] +1/-1 !PriceCalculator.total(cents)->(cents, currency) | 3 dependents")), "{b}");
    assert!(b.contains("tests: PriceCalculatorSpec.scala") && !b.contains("Banner.scala"), "{b}");
    assert!(issue(&b, "unauth-route", &format!("{dir}/api/Routes.scala:9 New route POST /admin/refund")), "{b}");
    assert!(!b.contains("DELETE /orders/:id"), "routes of AuthedRoutes.of are guarded: {b}");
    assert!(issue(&b, "dangerous-sink", &format!("{dir}/api/Routes.scala:9 Shell command built dynamically")), "{b}");
}

/// Elixir: modules reached by alias or by full name, `defp` private, Phoenix routes guarded by
/// the `pipe_through` of their own scope.
#[test]
fn elixir_projects_get_callers_routes_and_test_hints() {
    let r = Repo::new("elixir");
    let pricing = |args: &str| format!("defmodule Shop.Pricing do\n  @moduledoc \"Prices.\"\n\n  def total({args}) do\n    cents\n  end\n\n  def free?(cents), do: cents == 0\n\n  defp round(v), do: v\nend\n");
    let router = |guarded: &str, open: &str| {
        format!("defmodule ShopWeb.Router do\n  use ShopWeb, :router\n\n  pipeline :browser do\n    plug :accepts, [\"html\"]\n  end\n\n  scope \"/\", ShopWeb do\n    pipe_through [:browser, :require_authenticated_user]\n\n    get \"/settings\", SettingsController, :edit\n{guarded}  end\n\n  scope \"/\", ShopWeb do\n    pipe_through :browser\n\n    get \"/\", PageController, :home\n{open}  end\nend\n")
    };
    r.write("mix.exs", "defmodule Shop.MixProject do\n  use Mix.Project\nend\n");
    r.write("lib/shop/pricing.ex", &pricing("cents"));
    r.write("lib/shop/checkout.ex", "defmodule Shop.Checkout do\n  alias Shop.Pricing\n\n  def pay(cents) do\n    Pricing.total(cents)\n  end\nend\n");
    r.write("lib/shop/report.ex", "defmodule Shop.Report do\n  def line(cents), do: Shop.Pricing.total(cents)\nend\n");
    r.write("lib/shop/banner.ex", "defmodule Shop.Banner do\n  def title, do: \"hello\"\nend\n");
    r.write("lib/shop_web/router.ex", &router("", ""));
    r.write("test/shop/pricing_test.exs", "defmodule Shop.PricingTest do\n  use ExUnit.Case\n  alias Shop.Pricing\n\n  test \"sums\" do\n    assert Pricing.total(100) == 100\n  end\nend\n");
    r.commit("base");
    r.write("lib/shop/pricing.ex", &pricing("cents, currency"));
    r.write(
        "lib/shop_web/router.ex",
        &router(
            "    resources \"/orders\", OrderController, only: [:index, :show]\n",
            "    post \"/admin/refund\", AdminController, :refund\n    resources \"/exports\", ExportController, only: [:index, :create]\n",
        ),
    );
    r.write("lib/shop/banner.ex", "defmodule Shop.Banner do\n  def title, do: \"hello\"\n\n  def render(path) do\n    System.cmd(\"sh\", [\"-c\", \"convert #{path} out.png\"])\n  end\nend\n");
    r.commit("change");
    let b = last_commit_brief(&r);
    assert!(
        issue(&b, "breaking-change", "Pricing.total signature changed (cents) → (cents, currency) but 3 callers not updated: lib/shop/checkout.ex:5, lib/shop/report.ex:2, test/shop/pricing_test.exs:6"),
        "{b}"
    );
    assert!(b.contains("M lib/shop/pricing.ex [core] +1/-1 !Pricing.total(cents)->(cents, currency) | 3 dependents"), "{b}");
    assert!(b.contains("tests: pricing_test.exs") && !b.contains("round"), "{b}");
    assert!(issue(&b, "unauth-route", "lib/shop_web/router.ex:19 New route POST /admin/refund"), "{b}");
    assert!(issue(&b, "unauth-route", "lib/shop_web/router.ex:20 2 new routes on this line (GET /exports and 1 more) have no auth/guard/middleware nearby"), "{b}");
    assert!(!issue(&b, "unauth-route", "router.ex:12"), "resources under pipe_through :require_authenticated_user are guarded: {b}");
    assert!(issue(&b, "dangerous-sink", "lib/shop/banner.ex:5 Shell command built dynamically"), "{b}");
}

/// SQL and shell calls in each newer language's own idiom; literals and bound parameters pass.
#[test]
fn dangerous_calls_in_swift_dart_scala_and_elixir() {
    let r = Repo::new("newer-sinks");
    for f in ["Sources/App/Tools.swift", "lib/tools.dart", "src/main/scala/app/Tools.scala", "lib/app/tools.ex"] {
        r.write(f, "\n");
    }
    r.commit("base");
    r.write(
        "Sources/App/Tools.swift",
        "struct Tools {\n    func a(db: Database, id: String) throws {\n        try db.execute(\"select * from users where id = \\(id)\")\n        try db.execute(\"select * from users where id = ?\", [id])\n        let task = Process()\n        task.arguments = [\"-c\", \"convert \" + id]\n        task.arguments = [\"--version\"]\n    }\n}\n",
    );
    r.write(
        "lib/tools.dart",
        "Future<void> a(Database db, String id, String dir) async {\n  await db.rawQuery('select * from users where id = $id');\n  await db.rawQuery('select * from users where id = ?', [id]);\n  await Process.run('sh', ['-c', 'ls $dir']);\n  await Process.run('ls', ['-la']);\n  await Process.run(command, [], runInShell: true);\n}\n",
    );
    r.write(
        "src/main/scala/app/Tools.scala",
        "package app\n\nimport scala.sys.process._\n\nobject Tools {\n  def a(db: Db, id: String, dir: String): Unit = {\n    db.query(s\"select * from users where id = $id\")\n    db.query(\"select * from users where id = ?\", id)\n    s\"ls $dir\".!!\n    \"uptime\".!!\n    Seq(\"sh\", \"-c\", dir).!\n    Runtime.getRuntime.exec(dir)\n  }\n}\n",
    );
    r.write(
        "lib/app/tools.ex",
        "defmodule App.Tools do\n  def a(id, dir) do\n    Repo.query(\"select * from users where id = #{id}\")\n    Repo.query(\"select * from users where id = $1\", [id])\n    System.shell(\"ls #{dir}\")\n    System.cmd(\"ls\", [\"-la\"])\n    System.cmd(\"sh\", [\"-c\", dir])\n    :os.cmd(dir)\n  end\nend\n",
    );
    r.commit("sinks");
    let b = last_commit_brief(&r);
    for at in [
        "Tools.swift:3", "Tools.swift:6", "tools.dart:2", "tools.dart:4", "tools.dart:6", "Tools.scala:7", "Tools.scala:9", "Tools.scala:11", "Tools.scala:12", "tools.ex:3",
        "tools.ex:5", "tools.ex:7", "tools.ex:8",
    ] {
        assert!(issue(&b, "dangerous-sink", at), "{at} should be flagged: {b}");
    }
    for at in ["Tools.swift:4", "Tools.swift:7", "tools.dart:3", "tools.dart:5", "Tools.scala:8", "Tools.scala:10", "tools.ex:4", "tools.ex:6"] {
        assert!(!issue(&b, "dangerous-sink", at), "{at} is a literal or a bound parameter: {b}");
    }
}

#[test]
fn init_writes_gitlab_and_bitbucket_pipelines() {
    let version = format!("v{}", env!("CARGO_PKG_VERSION"));
    let r = Repo::new("init-gitlab");
    let log = r.ok(&["init", "--ci=gitlab"]);
    assert!(log.contains("wrote  .gitlab/ci/refract.yml") && log.contains("wrote  .gitlab-ci.yml"), "{log}");
    assert_eq!(fs::read_to_string(r.dir.join(".gitlab-ci.yml")).unwrap(), "include:\n  - local: .gitlab/ci/refract.yml\n");
    let job = fs::read_to_string(r.dir.join(".gitlab/ci/refract.yml")).unwrap();
    assert!(job.contains(&format!("REFRACT_VERSION: {version}")) && job.contains("kirananto/refract/$REFRACT_VERSION/install.sh"), "{job}");
    assert!(job.contains("$CI_PIPELINE_SOURCE == \"merge_request_event\"") && job.contains("GIT_DEPTH: 0") && job.contains("expose_as: refract report"), "{job}");
    // The note is optional and comes before the gate, so a failing merge request still gets it.
    let (note, gate) = (job.find("if [ -n \"$REFRACT_GITLAB_TOKEN\" ]").unwrap(), job.find("--fail-on \"${REFRACT_FAIL_ON:-critical}\"").unwrap());
    assert!(note < gate && !job.contains("{VERSION}") && !job.contains("{REPO}") && !r.dir.join(".github").exists(), "{job}");

    // An existing pipeline is never rewritten.
    let own = Repo::new("init-gitlab-own");
    own.write(".gitlab-ci.yml", "stages: [test]\n");
    let log = own.ok(&["init", "--ci=gitlab"]);
    assert!(log.contains("kept   .gitlab-ci.yml: add `- local: .gitlab/ci/refract.yml` to its `include:` list"), "{log}");
    assert_eq!(fs::read_to_string(own.dir.join(".gitlab-ci.yml")).unwrap(), "stages: [test]\n");

    let b = Repo::new("init-bitbucket");
    let log = b.ok(&["init", "--ci=bitbucket"]);
    assert!(log.contains("wrote  bitbucket-pipelines.yml"), "{log}");
    let pipe = fs::read_to_string(b.dir.join("bitbucket-pipelines.yml")).unwrap();
    assert!(pipe.contains("pull-requests:") && pipe.contains("depth: full") && pipe.contains(&format!("kirananto/refract/{version}/install.sh")), "{pipe}");
    assert!(pipe.contains("--base \"$BASE\" --head HEAD --format agent --out /dev/null --fail-on") && pipe.contains("artifacts:\n            - refract.html"), "{pipe}");
    let log = b.ok(&["init", "--ci=bitbucket"]);
    assert!(log.contains("kept   bitbucket-pipelines.yml: copy the `pull-requests` step from bitbucket-pipelines.refract.yml"), "{log}");
    assert_eq!(fs::read_to_string(b.dir.join("bitbucket-pipelines.refract.yml")).unwrap(), pipe);

    for bad in [&["init", "--ci=jenkins"][..], &["init", "--ci=gitlab", "--sarif"]] {
        let o = Repo::new("init-bad-host").refract(bad);
        assert_eq!(o.status.code(), Some(2), "{bad:?}");
    }
}

/// The scripts inside the generated pipelines, run with a stand-in `curl` that records its
/// arguments: the requests they would send are the ones the hosts' APIs expect.
#[cfg(unix)]
#[test]
fn pipeline_comment_scripts_send_well_formed_requests() {
    // The `- |` block of a pipeline: the shell script that posts the comment.
    fn block(yaml: &str) -> String {
        let lines: Vec<&str> = yaml.lines().collect();
        let at = lines.iter().position(|l| l.trim() == "- |").expect("a block script");
        let depth = lines[at].len() - lines[at].trim_start().len();
        let body: Vec<&str> = lines[at + 1..].iter().take_while(|l| l.trim().is_empty() || l.len() - l.trim_start().len() > depth).copied().collect();
        body.join("\n")
    }
    let r = feature_repo("pipelines");
    r.ok(&["init", "--ci=gitlab"]);
    r.ok(&["--base", "main", "--head", "feature", "--format", "github-md", "--out", "refract.md"]);
    r.ok(&["--base", "main", "--head", "feature", "--format", "agent", "--budget", "3000", "--out", "refract.txt"]);
    // Stand-in curl: logs each argument on a line, and answers a GET with $NOTES.
    r.write("bin/curl", "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> curl.log; done\necho ---- >> curl.log\ncase \" $* \" in *' -X '*|*'--data'*) ;; *) cat \"$NOTES\" ;; esac\n");
    fs::set_permissions(r.dir.join("bin/curl"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let path = format!("{}:{}", r.dir.join("bin").display(), std::env::var("PATH").unwrap());
    let run = |script: &str, env: &[(&str, &str)]| {
        let _ = fs::remove_file(r.dir.join("curl.log"));
        r.write("step.sh", script);
        let o = r.cmd("sh").arg("-e").arg("step.sh").env("PATH", &path).envs(env.iter().copied()).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        fs::read_to_string(r.dir.join("curl.log")).unwrap_or_default()
    };

    let gitlab = block(&fs::read_to_string(r.dir.join(".gitlab/ci/refract.yml")).unwrap());
    let env = [("CI_API_V4_URL", "https://gitlab.example/api/v4"), ("CI_PROJECT_ID", "7"), ("CI_MERGE_REQUEST_IID", "3"), ("NOTES", "notes.json")];
    // Without the token nothing is sent.
    assert_eq!(run(&gitlab, &env), "");
    let with_token = [&env[..], &[("REFRACT_GITLAB_TOKEN", "t0ken")]].concat();
    // No earlier note: one is created.
    r.write("notes.json", "[{\"id\":41,\"type\":null,\"body\":\"looks good\",\"author\":{\"id\":1}}]");
    let log = run(&gitlab, &with_token);
    let api = "https://gitlab.example/api/v4/projects/7/merge_requests/3/notes";
    assert!(log.contains(&format!("{api}?sort=desc&per_page=100\n")) && log.ends_with(&format!("PRIVATE-TOKEN: t0ken\n--data-urlencode\nbody@note.md\n{api}\n----\n")), "{log}");
    assert!(!log.contains("PUT"), "{log}");
    let note = fs::read_to_string(r.dir.join("note.md")).unwrap();
    assert!(note.starts_with("[//]: # (refract)\n\n<a href=") && note.contains("\n### <img ") && note.contains("```mermaid"), "{note}");
    // An earlier refract note, in either shape the API has used: it is updated in place.
    for notes in [
        "[{\"id\":90,\"type\":null,\"body\":\"hi {x}\",\"author\":{\"id\":1}},{\"id\":77,\"type\":null,\"body\":\"[//]: # (refract)\\n\\n## old\",\"author\":{\"id\":2}}]",
        "[{\"id\":77,\"body\":\"[//]: # (refract)\\n\\n## old\",\"attachment\":null,\"author\":{\"id\":2}}]",
    ] {
        r.write("notes.json", notes);
        let log = run(&gitlab, &with_token);
        assert!(log.ends_with(&format!("-X\nPUT\n-H\nPRIVATE-TOKEN: t0ken\n--data-urlencode\nbody@note.md\n{api}/77\n----\n")), "{log}");
    }

    r.ok(&["init", "--ci=bitbucket"]);
    let bitbucket = block(&fs::read_to_string(r.dir.join("bitbucket-pipelines.yml")).unwrap());
    assert_eq!(run(&bitbucket, &[]), "");
    // A brief with every character JSON must escape.
    let brief = fs::read_to_string(r.dir.join("refract.txt")).unwrap() + "  > say \"hi\"\\n\tC:\\dir\r\n";
    r.write("refract.txt", &brief);
    let log = run(&bitbucket, &[("REFRACT_BITBUCKET_TOKEN", "t0ken"), ("BITBUCKET_REPO_FULL_NAME", "team/shop"), ("BITBUCKET_PR_ID", "12")]);
    assert!(
        log.ends_with("-X\nPOST\n-H\nAuthorization: Bearer t0ken\n-H\nContent-Type: application/json\n--data-binary\n@comment.json\nhttps://api.bitbucket.org/2.0/repositories/team/shop/pullrequests/12/comments\n----\n"),
        "{log}"
    );
    // The payload is one JSON string that reads back as the brief in a code block.
    let json = fs::read_to_string(r.dir.join("comment.json")).unwrap();
    let raw = json.strip_prefix("{\"content\":{\"raw\":\"").and_then(|j| j.strip_suffix("\"}}")).expect(&json);
    let (mut text, mut chars) = (String::new(), raw.chars());
    while let Some(c) = chars.next() {
        assert!(c != '"' && c >= ' ', "an unescaped {c:?} in {raw}");
        match c {
            '\\' => text.push(match chars.next() {
                Some('n') => '\n',
                Some(c @ ('\\' | '"')) => c,
                other => panic!("unknown escape {other:?}"),
            }),
            c => text.push(c),
        }
    }
    assert_eq!(text, format!("```\n{}```", brief.replace('\t', " ").replace('\r', "")));
}

/// `init --hook` writes a pre-push hook that runs the gate on what is being pushed.
#[cfg(unix)]
#[test]
fn pre_push_hook_stops_a_push_with_a_critical_issue() {
    use std::os::unix::fs::PermissionsExt;
    let r = feature_repo("hook");
    let remote = std::env::temp_dir().join(format!("refract-it-{}-hook-remote.git", std::process::id()));
    let _ = fs::remove_dir_all(&remote);
    r.git(&["init", "-q", "--bare", remote.to_str().unwrap()]);
    r.git(&["remote", "add", "origin", remote.to_str().unwrap()]);
    r.git(&["push", "-q", "origin", "main"]);

    let log = r.ok(&["init", "--hook"]);
    assert!(log.contains("wrote  .git/hooks/pre-push"), "{log}");
    let hook = r.dir.join(".git/hooks/pre-push");
    assert_eq!(fs::metadata(&hook).unwrap().permissions().mode() & 0o111, 0o111, "the hook is executable");
    assert!(r.ok(&["init", "--hook"]).contains("kept   .git/hooks/pre-push"));

    // The hook finds refract on PATH.
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_refract"));
    let path = format!("{}:{}", bin.parent().unwrap().display(), std::env::var("PATH").unwrap());
    let push = |args: &[&str], env: &[(&str, &str)]| r.cmd("git").arg("push").args(args).env("PATH", &path).envs(env.iter().copied()).output().unwrap();
    // `feature` commits secrets: Critical.
    let o = push(&["origin", "feature"], &[]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success() && err.contains("at or above critical") && err.contains("ISSUES") && err.contains("CRITICAL secret"), "{err}");
    assert!(r.git(&["ls-remote", "origin", "feature"]).is_empty(), "nothing was pushed");
    // Deleting a branch, or a push with nothing Critical, goes through; so does --no-verify.
    r.git(&["checkout", "-q", "-b", "docs", "main"]);
    r.write("NOTES.md", "notes\n");
    r.commit("notes");
    let o = push(&["origin", "docs"], &[]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(push(&["origin", ":docs"], &[]).status.success());
    // A stricter level stops what the default lets through.
    r.write("src/eval.ts", "export function run(code: string) {\n  return eval(code);\n}\n");
    r.commit("eval");
    assert!(!push(&["origin", "docs"], &[("REFRACT_FAIL_ON", "high")]).status.success());
    assert!(push(&["origin", "docs"], &[]).status.success());
    assert!(push(&["--no-verify", "origin", "feature"], &[]).status.success());
    let _ = fs::remove_dir_all(&remote);
}

/// A copy of `of` made with `git clone <args>`, at depth and branches of the caller's choosing.
fn clone(of: &Repo, name: &str, args: &[&str]) -> Repo {
    let dir = std::env::temp_dir().join(format!("refract-it-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    // `--depth` only applies to a `file://` URL: a plain path is copied whole.
    let url = format!("file://{}{}", if cfg!(windows) { "/" } else { "" }, of.dir.display().to_string().replace('\\', "/"));
    let o = of.cmd("git").args(["clone", "-q"]).args(args).arg(&url).arg(&dir).output().unwrap();
    assert!(o.status.success(), "git clone {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    Repo { dir }
}

/// A repository with `main` and a `work` branch two commits ahead of it.
fn branch_repo(name: &str) -> Repo {
    let r = Repo::new(name);
    r.write("src/a.ts", "export function a(x: number) {\n  return x;\n}\n");
    r.commit("base");
    r.git(&["checkout", "-q", "-b", "work"]);
    r.write("src/b.ts", "export const b = 1;\n");
    r.commit("first");
    r.write("src/c.ts", "export const c = 2;\n");
    r.commit("second");
    r
}

#[test]
fn default_base_is_the_branch_point_even_without_a_remote() {
    let r = branch_repo("base-local");
    let o = r.refract(&["--format", "agent"]);
    let (b, note) = (String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    // Both commits of the branch, not only the last one.
    assert!(b.starts_with("REFRACT BRIEF main..working tree ") && b.contains("A src/b.ts ") && b.contains("A src/c.ts "), "{b}");
    assert!(note.contains("using the local `main`"), "a fallback is named: {note}");

    // On `main` itself there is no branch point: the previous commit, and the note says so.
    r.git(&["checkout", "-q", "main"]);
    r.git(&["merge", "-q", "--ff-only", "work"]);
    let o = r.refract(&["--format", "agent"]);
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("REFRACT BRIEF HEAD~1..working tree "), "{}", String::from_utf8_lossy(&o.stdout));
    assert!(String::from_utf8_lossy(&o.stderr).contains("comparing against the previous commit"));
}

#[test]
fn default_base_follows_the_remotes_default_branch() {
    // The remote's default branch is `trunk`, and the remote is not called `origin`.
    let up = Repo::new("base-upstream");
    up.git(&["checkout", "-q", "-b", "trunk"]);
    up.write("src/a.ts", "export const a = 1;\n");
    up.commit("base");
    let r = clone(&up, "base-fork", &["--origin", "upstream"]);
    r.git(&["config", "user.email", "test@example.com"]);
    r.git(&["config", "user.name", "refract test"]);
    r.git(&["checkout", "-q", "-b", "work"]);
    r.write("src/b.ts", "export const b = 1;\n");
    r.commit("first");
    r.write("src/c.ts", "export const c = 2;\n");
    r.commit("second");
    let o = r.refract(&["--format", "agent"]);
    let b = String::from_utf8_lossy(&o.stdout);
    assert!(b.starts_with("REFRACT BRIEF upstream/trunk..working tree ") && b.contains("A src/b.ts ") && b.contains("A src/c.ts "), "{b}");
    assert!(o.stderr.is_empty(), "the expected base needs no note: {}", String::from_utf8_lossy(&o.stderr));
}

#[test]
fn shallow_clone_without_the_base_is_an_error_not_an_empty_report() {
    let origin = branch_repo("shallow-origin");
    // What a CI checkout does by default: one commit of one branch.
    let ci = clone(&origin, "shallow-ci", &["--depth", "1", "--branch", "work"]);
    let o = ci.refract(&["--format", "agent"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert!(o.stdout.is_empty() && err.contains("shallow clone without the base branch") && err.contains("fetch-depth: 0"), "{err}");

    let o = ci.refract(&["--base", "origin/main", "--format", "agent"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{err}");
    let fetch = "git fetch --unshallow origin +refs/heads/main:refs/remotes/origin/main";
    assert!(err.contains("`origin/main` is not a commit in this shallow clone") && err.contains(fetch), "{err}");
    // The command it names brings the base, and the report then covers the whole branch.
    ci.git(&fetch.split(' ').skip(1).collect::<Vec<_>>());
    let b = ci.ok(&["--base", "origin/main", "--format", "agent"]);
    assert!(b.contains("A src/b.ts ") && b.contains("A src/c.ts ") && !b.contains(" src/a.ts "), "{b}");

    // Both tips fetched but not the history that joins them: the base's own work would be
    // reported as the change's.
    let tips = clone(&origin, "shallow-tips", &["--depth", "1", "--no-single-branch", "--branch", "work"]);
    let o = tips.refract(&["--base", "origin/main", "--format", "agent"]);
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert!(o.stdout.is_empty() && err.contains("share no commit in this shallow clone"), "{err}");
}

/// Prose, images and fonts are documents, not "Core Logic": a directory of them is one line,
/// and a binary file has no line counts.
#[test]
fn documents_and_assets_are_labelled_folded_and_binary() {
    let r = Repo::new("docs-layer");
    r.write("src/app.ts", "export const app = 1;\n");
    r.commit("base");
    for name in ["go", "rust", "swift", "dart"] {
        r.write(&format!("site/logos/{name}.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n");
    }
    r.write("site/logos/deep/extra.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n");
    r.write("site/fonts/plex.woff2", "wOF2\u{0}\u{1}\u{0}\u{0}");
    r.write("LICENSE", "MIT License\n\nCopyright\n");
    r.write("docs/guide.md", "# Guide\n");
    r.write("CLAUDE.md", "Rules for the agent.\n");
    r.commit("docs and assets");
    let b = last_commit_brief(&r);
    assert!(b.contains("\nA LICENSE [docs] +3/-0\n") && b.contains("\nA docs/guide.md [docs] +1/-0\n"), "{b}");
    assert!(b.contains("\nA site/logos/ [docs] 4 files +4/-0\n") && !b.contains("site/logos/go.svg"), "four in one directory fold: {b}");
    assert!(b.contains("\nA site/logos/deep/extra.svg [docs] +1/-0\n"), "a subdirectory is its own group: {b}");
    assert!(b.contains("\nA site/fonts/plex.woff2 [docs] binary\n"), "{b}");
    assert!(b.contains("\nA CLAUDE.md [core] +1/-0\n"), "instructions to an agent are not prose: {b}");
    assert!(b.starts_with("REFRACT BRIEF HEAD~1..HEAD risk=LOW\n9 files +10/-0 "), "every file is still counted: {b}");

    let md = r.ok(&["--base", "HEAD~1", "--head", "HEAD"]);
    assert!(md.contains("#### Docs and assets\n") && md.contains("- `site/logos/` · 4 files · new · +4 −0 lines\n"), "{md}");
    assert!(md.contains("- `site/fonts/plex.woff2` · new · binary\n") && md.contains("All 9 changed files by layer"), "{md}");
    assert!(md.contains("#### Core Logic\n\n- `CLAUDE.md`"), "{md}");
}

/// A package's own module is imported from inside the package without naming it: those
/// importers are found although no search for the package's name can find them.
#[test]
fn importers_of_a_directory_module_are_found_from_inside_it() {
    let r = Repo::new("dir-module");
    r.write("shop/cases/__init__.py", "class ShopCase:\n    pass\n");
    r.write("shop/cases/test_orders.py", "from . import ShopCase\n\n\nclass OrderTest(ShopCase):\n    pass\n");
    r.write("shop/cases/deep/test_refunds.py", "from .. import ShopCase\n\n\nclass RefundTest(ShopCase):\n    pass\n");
    r.write("web/ui/index.ts", "export function mount(el: string) {\n  return el;\n}\n");
    r.write("web/ui/button.ts", "import { mount } from '.';\n\nexport const button = mount('b');\n");
    r.write("web/ui/forms/field.ts", "import { mount } from '..';\n\nexport const field = mount('f');\n");
    r.commit("base");
    r.write("shop/cases/__init__.py", "class ShopCase:\n    retries = 2\n");
    r.write("web/ui/index.ts", "export function mount(el: string, root: string) {\n  return el + root;\n}\n");
    r.commit("change");
    let b = last_commit_brief(&r);
    assert!(b.contains("M shop/cases/__init__.py [core] +1/-1 ~ShopCase | 2 dependents"), "{b}");
    assert!(issue(&b, "breaking-change", "mount signature changed (el) → (el, root) but 2 callers not updated: web/ui/button.ts:3, web/ui/forms/field.ts:3"), "{b}");
}

/// `refract backtest` scores what already landed and checks each level against the reverts.
#[test]
fn backtest_compares_risk_levels_with_later_reverts() {
    let r = Repo::new("backtest");
    r.write("src/app.ts", "export const app = 1;\n");
    r.commit("base");
    r.write("src/run.ts", "export function run(code: string) {\n  return eval(code);\n}\n");
    r.commit("Add a script runner");
    r.write("docs/guide.md", "# Guide\n");
    r.commit("Write the guide");
    r.git(&["revert", "--no-edit", "HEAD~1"]);
    r.write("src/app.ts", "export const app = 2;\n");
    r.commit("Bump app");

    let table = r.dir.join("backtest.tsv");
    let out = r.ok(&["backtest", "--out", table.to_str().unwrap()]);
    // The first commit has nothing to compare against and the revert is not a change.
    assert!(out.starts_with("BACKTEST HEAD: 3 changes landed "), "{out}");
    assert!(out.contains("; 1 were later reverted (33.3%)\nleft out: 2 reverts and first commits, 0 changes that could not be read\n"), "{out}");
    let row = |name: &str| out.lines().find(|l| l.trim_start().starts_with(name)).map(|l| l.split_whitespace().skip(1).collect::<Vec<_>>().join(" "));
    assert_eq!(row("HIGH").as_deref(), Some("1 1 100.0%"), "{out}");
    assert_eq!(row("LOW").as_deref(), Some("2 0 0.0%"), "{out}");
    assert!(out.contains("CRITICAL and HIGH changes were reverted, LOW ones never"), "{out}");
    // By size alone the largest change is the same one here.
    assert!(out.contains("\n  2                1         1  100.0%\n"), "{out}");
    assert!(out.contains("docs and assets only") && out.contains("finding: dangerous-sink"), "{out}");
    assert!(out.contains("\nbrief against diff: "), "{out}");

    let rows = fs::read_to_string(&table).unwrap();
    let lines: Vec<&str> = rows.lines().collect();
    assert_eq!(lines.len(), 4, "{rows}");
    assert!(lines[0].starts_with("sha\tdate\tlevel\treverted\tfiles\tlines\t"), "{rows}");
    assert!(lines[3].contains("\tHIGH\t1\t1\t3\t") && lines[3].contains("\tdangerous-sink:1,no-tests:1\t") && lines[3].split('\t').rev().nth(1).is_some_and(|sha| sha.len() == 40) && lines[3].ends_with("\t1"), "the reverted change: {rows}");
    assert!(lines[2].contains("\tLOW\t0\t1\t1\t") && lines[2].contains("\t1\t") && lines[2].contains("Docs and assets"), "{rows}");
    // Same history, same output.
    assert_eq!(r.ok(&["backtest"]), out);
    assert_eq!(r.ok(&["backtest", "--last", "2"]).lines().next().map(|l| &l[..25]), Some("BACKTEST HEAD: 1 changes "));
    assert_eq!(r.ok(&["backtest", "--since", "2000-01-01"]), out);
    assert_eq!(r.ok(&["backtest", "--since", "2000-01-01", "--last", "2"]), r.ok(&["backtest", "--last", "2"]));

    // Sampling keeps the reverted change and one in two of the others, which then counts twice.
    let sampled = r.ok(&["backtest", "--sample", "2"]);
    assert!(sampled.starts_with("BACKTEST HEAD: 3 changes landed "), "{sampled}");
    assert!(sampled.contains("\nscored: 2 changes, every reverted one and 1 in 2 of the others; each of those counts 2 times below\n"), "{sampled}");
    let row = |name: &str| sampled.lines().find(|l| l.trim_start().starts_with(name)).map(|l| l.split_whitespace().skip(1).collect::<Vec<_>>().join(" "));
    assert_eq!((row("HIGH").as_deref(), row("LOW").as_deref()), (Some("1 1 100.0%"), Some("2 0 0.0%")), "{sampled}");

    for bad in [&["backtest", "--last", "0"][..], &["backtest", "--head", "nope"], &["backtest", "--sample"], &["backtest", "--sample", "1"]] {
        assert_eq!(r.refract(bad).status.code(), Some(2), "{bad:?}");
    }
}

/// A translation file points at shared strings by key. A key that names a password is a
/// reference, not a password: 510 Home Assistant changes were raised to High by these.
#[test]
fn translation_key_references_are_not_secrets() {
    let r = Repo::new("i18n-keys");
    r.write("app/strings.json", "{}\n");
    r.commit("base");
    r.write(
        "app/strings.json",
        "{\n  \"config\": {\n    \"data\": {\n      \"password\": \"[%key:common::config_flow::data::password%]\",\n      \"api_key\": \"[%key:component::shop::config::step::user::data_description::api_key%]\"\n    }\n  }\n}\n",
    );
    r.commit("strings");
    let b = last_commit_brief(&r);
    assert!(!b.contains(" secret "), "{b}");
}

/// `--format json`: the same facts for a tool to read.
#[test]
fn json_holds_files_symbols_dependents_and_findings() {
    let r = feature_repo("json");
    let s = r.ok(&["--base", "main", "--head", "feature", "--format", "json"]);
    assert!(is_json(&s), "not valid JSON:\n{s}");
    assert!(s.starts_with("{\n  \"refract\": \"") && s.contains("\"level\": \"critical\""), "{s}");
    assert!(s.contains("\"path\": \"src/lib/pricing.ts\",\n      \"status\": \"modified\",\n      \"layer\": \"Core Logic\""), "{s}");
    assert!(s.contains("{ \"name\": \"calculatePrice\", \"kind\": \"fn\", \"change\": \"signature-changed\""), "{s}");
    assert!(s.contains("\"dependents\": [\"") && s.contains("\"reached\": [\""), "{s}");
    assert!(s.contains("{ \"n\": 1, \"severity\": \"critical\", \"rule\": \""), "{s}");
    assert!(s.contains("\"rule\": \"secret\", \"file\": \"src/config.ts\", \"line\": 1"), "{s}");
    assert!(!s.contains("AKIAZ4X7Q2LM9RT3VWPA"), "secret values never appear");
    assert_eq!(s, r.ok(&["--base", "main", "--head", "feature", "--format", "json"]), "deterministic");

    let quiet = Repo::new("json-empty");
    quiet.write("notes.md", "a\n");
    quiet.commit("base");
    quiet.write("notes.md", "a\nb\n");
    quiet.commit("more");
    let e = quiet.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "json"]);
    assert!(is_json(&e) && e.contains("\"findings\": [],") && e.contains("\"accepted\": []\n}"), "{e}");
    // With no issue there is no table for the map's legend to point at.
    let md = quiet.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "github-md"]);
    assert!(md.contains("alt=\"LOW\">&nbsp; No issues found") && !md.contains("Issue numbers refer"), "{md}");
    // Nothing links to anything here, so the one file is still drawn.
    assert!(md.contains("    c0[\"<b>notes.md</b> · edited\"]") && !md.contains("cmore"), "{md}");
}

#[test]
fn the_map_leaves_out_files_nothing_links_to() {
    let r = Repo::new("md-unlinked");
    r.write("src/a.ts", "export function total(x: number) {\n  return x;\n}\n");
    r.write("src/b.ts", "import { total } from './a';\nexport const t = total(1);\n");
    r.write("notes.md", "a\n");
    r.commit("base");
    r.write("src/a.ts", "export function total(x: number) {\n  return x + 1;\n}\n");
    r.write("notes.md", "a\nb\n");
    r.commit("change");
    let md = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "github-md"]);
    // `a.ts` has a dependent and is drawn; `notes.md` would be a box beside the picture.
    assert!(md.contains("[\"<b>a.ts</b> · edited") && md.contains("[\"<b>b.ts</b><br/>uses total\"]"), "{md}");
    assert!(!md.contains("[\"<b>notes.md</b>") && md.contains("    cmore[\"+1 more file\"]") && md.contains("- `notes.md` · "), "{md}");
    // The picture follows the same rule.
    let svg = r.ok(&["--base", "HEAD~1", "--head", "HEAD", "--format", "svg"]);
    assert!(svg.contains(">a.ts<") && !svg.contains(">notes.md<") && svg.contains("+1 more changed file<"), "{svg}");
    // One arrow into `b.ts`, which already says what it uses: the arrow carries no label.
    assert!(md.contains(" -.-> d0\n") && !md.contains("-.->|"), "{md}");
}

#[test]
fn imports_that_do_not_run_at_load_close_no_cycle() {
    let r = Repo::new("py-deferred");
    r.write("app/__init__.py", "");
    r.write("app/store.py", "class Store:\n    pass\n");
    r.write("app/models.py", "class Session:\n    @classmethod\n    def store(cls):\n        from app.store import Store\n\n        return Store\n");
    r.commit("base");

    // Both directions inside a function: Python runs neither when the modules load.
    r.write(
        "app/hashed.py",
        "from app.store import Store\n\n\nclass Hashed(Store):\n    def model(self):\n        try:\n            from app.models import Session\n        except ImportError:\n            raise\n        return Session\n",
    );
    r.write(
        "app/models.py",
        "class Session:\n    @classmethod\n    def store(cls):\n        from app.store import Store\n\n        return Store\n\n    @classmethod\n    def hashed(cls):\n        from app.hashed import Hashed\n\n        return Hashed\n",
    );
    r.commit("deferred both ways");
    let b = last_commit_brief(&r);
    assert!(!b.contains("circular-import"), "{b}");
    // The edges are still there for the blast radius.
    assert!(b.contains("app/hashed.py") && b.contains("dependent"), "{b}");

    // One direction at module level, the other only for the type checker: still no cycle.
    r.write(
        "app/models.py",
        "from typing import TYPE_CHECKING\n\nif TYPE_CHECKING:\n    from app.hashed import Hashed\n\n\nclass Session:\n    def hashed(self) -> \"Hashed\":\n        raise NotImplementedError\n",
    );
    r.write("app/hashed.py", "from app.models import Session\nfrom app.store import Store\n\n\nclass Hashed(Store):\n    model = Session\n");
    r.commit("type-only one way");
    let b = last_commit_brief(&r);
    assert!(!b.contains("circular-import"), "{b}");

    // Moved to module level, the same import closes a real cycle, though the edge is not new.
    r.write("app/models.py", "from app.hashed import Hashed\n\n\nclass Session:\n    def hashed(self) -> Hashed:\n        raise NotImplementedError\n");
    r.commit("module level both ways");
    let b = last_commit_brief(&r);
    assert!(issue(&b, "circular-import", "app/models.py → app/hashed.py → app/models.py"), "{b}");
}
