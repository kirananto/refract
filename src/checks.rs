//! Deterministic security, regression and supply-chain checks over a set of file changes.

use std::collections::{BTreeMap, BTreeSet};

use crate::git::Status;
use crate::graph::{Graph, Layer};
use crate::parser::{params_change, Change, Lang, Route};
use crate::report::{FileChange, HIGH_BLAST};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Critical,
    High,
    Medium,
    Info,
}

impl Severity {
    pub const ALL: [Severity; 4] = [Severity::Critical, Severity::High, Severity::Medium, Severity::Info];

    pub fn name(self) -> &'static str {
        match self {
            Severity::Critical => "Critical",
            Severity::High => "High",
            Severity::Medium => "Medium",
            Severity::Info => "Info",
        }
    }

    pub fn parse(s: &str) -> Result<Severity, String> {
        Severity::ALL
            .into_iter()
            .find(|v| v.key() == s.to_ascii_lowercase())
            .ok_or_else(|| format!("unknown severity `{s}`; use critical, high, medium or info"))
    }

    pub fn key(self) -> &'static str {
        match self {
            Severity::Critical => "critical",
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Info => "info",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Risk {
    Low,
    Medium,
    High,
    Critical,
}

impl Risk {
    pub fn name(self) -> &'static str {
        match self {
            Risk::Low => "LOW",
            Risk::Medium => "MEDIUM",
            Risk::High => "HIGH",
            Risk::Critical => "CRITICAL",
        }
    }

    pub fn color(self) -> &'static str {
        match self {
            Risk::Low => "#22c55e",
            Risk::Medium => "#f59e0b",
            Risk::High => "#f97316",
            Risk::Critical => "#ef4444",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub severity: Severity,
    pub category: &'static str,
    pub file: String,
    /// 1-based; 0 means the whole file.
    pub line: usize,
    pub message: String,
    pub evidence: String,
}

/// The highest finding severity decides the risk.
pub fn risk(findings: &[Finding]) -> Risk {
    match findings.iter().map(|f| f.severity).min() {
        Some(Severity::Critical) => Risk::Critical,
        Some(Severity::High) => Risk::High,
        Some(Severity::Medium) => Risk::Medium,
        _ => Risk::Low,
    }
}

const BLAST: &str = "untested-blast-radius";

/// `extra` holds texts of unchanged files some rules read: Rails controllers named by routes.
/// `guards` are the repository's own authentication names (`.refract` `auth <word>`), lowercased.
pub fn run(
    files: &[FileChange],
    graph: &Graph,
    cycles: &[Vec<String>],
    tests_touched: bool,
    extra: &BTreeMap<String, String>,
    guards: &[String],
) -> Vec<Finding> {
    let mut out = Vec::new();
    let changed: BTreeSet<&str> = files.iter().map(|f| f.path.as_str()).collect();
    for f in files {
        let mut add = |severity, category, line, message: String, evidence: String| {
            out.push(Finding { severity, category, file: f.path.clone(), line, message, evidence })
        };
        let test_like = f.layer == Layer::Tests || is_fixture(&f.path);
        if !test_like {
            unauth_routes(f, extra, guards, &mut add);
            secrets(f, &mut add);
            sinks(f, &mut add);
        }
        new_dependencies(f, &mut add);
        breaking_changes(f, graph, &changed, &mut add);
        destructive_sql(f, &mut add);
        if !tests_touched && f.layer != Layer::Tests && f.impacted.len() >= HIGH_BLAST {
            add(
                Severity::High,
                BLAST,
                0,
                format!("Change reaches {} downstream files but the PR changes no tests", f.impacted.len()),
                f.impacted.iter().take(5).cloned().collect::<Vec<_>>().join(", "),
            );
        }
    }
    for c in cycles {
        out.push(Finding {
            severity: Severity::High,
            category: "circular-import",
            file: c[0].clone(),
            line: 0,
            message: format!("New circular import: {}", c.join(" → ")),
            evidence: c.join(" → "),
        });
    }
    let code_changed = files.iter().any(|f| Lang::of(&f.path).is_some() && f.status != Status::Deleted);
    if !tests_touched && code_changed && !out.iter().any(|x| x.category == BLAST) {
        out.push(Finding {
            severity: Severity::Info,
            category: "no-tests",
            file: String::new(),
            line: 0,
            message: "Code changed but no test files did".to_string(),
            evidence: String::new(),
        });
    }
    out
}

type Add<'a> = dyn FnMut(Severity, &'static str, usize, String, String) + 'a;

fn is_fixture(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    ["fixture", "mock", "__snapshots__", "testdata", "example"].iter().any(|w| p.contains(w))
}

fn is_lockfile(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    matches!(
        file,
        "package-lock.json" | "yarn.lock" | "pnpm-lock.yaml" | "Cargo.lock" | "go.sum" | "poetry.lock" | "Pipfile.lock" | "composer.lock"
    )
}

fn clip(s: &str) -> String {
    let t = s.trim();
    if t.chars().count() > 120 {
        format!("{}…", t.chars().take(119).collect::<String>())
    } else {
        t.to_string()
    }
}

// ---------------------------------------------------------------- security

fn unauth_routes(f: &FileChange, extra: &BTreeMap<String, String>, guards: &[String], add: &mut Add) {
    let has_auth = |s: &str| has_auth(s, guards);
    let Some(head) = &f.head else { return };
    let lines: Vec<&str> = head.lines().collect();
    // Unguarded Rails routes: (line, the first route, the actions).
    let mut open: Vec<(usize, String, Vec<String>)> = Vec::new();
    // Other unguarded routes: (line, the first route, how many more on that line).
    let mut bare: Vec<(usize, String, usize)> = Vec::new();
    for r in &f.head_parsed.routes {
        if f.base_parsed.routes.iter().any(|b| b.method == r.method && b.path == r.path) {
            continue;
        }
        let i = r.line - 1;
        // A route registered as a call with handler arguments (`router.get('/x', auth, h)`,
        // `app.MapGet("/x", h).RequireAuthorization()`) carries its own guard: only that call
        // counts, so a guarded route on the line above does not vouch for it. Decorators and
        // annotations (`@app.route`, `@GetMapping`) keep the lines around them.
        let window = match route_call(&lines, i, &r.path) {
            Some(call) => call.to_ascii_lowercase(),
            None if f.path.ends_with(".swift") => vapor_group(&lines, i).to_ascii_lowercase(),
            None => lines[i.saturating_sub(3)..(i + 2).min(lines.len())].join("\n").to_ascii_lowercase(),
        };
        // A router- or group-level guard (`.use(auth)`, gin `.Group("/x", Auth())`), or a
        // class-level annotation (`@PreAuthorize`, `@UseGuards`, `[Authorize]`): one indented
        // less than the route, above it.
        let depth = |l: &str| l.len() - l.trim_start().len();
        let router_guard = lines[..i].iter().any(|l| {
            let (t, low) = (l.trim_start(), l.to_ascii_lowercase());
            // Laravel `Route::middleware('auth')->group(function () {`: routes inside are indented.
            let enclosing = depth(l) < depth(lines[i]);
            let laravel_group = (low.contains("->group(") || low.contains("::group(")) && enclosing;
            // Ruby blocks: Devise `authenticate :user do`, Sinatra `namespace '/admin' do`.
            let block = (t.trim_end().ends_with(" do") || t.contains(" do |")) && enclosing;
            // http4s: routes inside `AuthedRoutes.of[User, IO] {` receive an authenticated user.
            let http4s = low.contains("routes.of") && enclosing;
            (low.contains(".use(") || low.contains(".group(") || laravel_group || block || http4s || ((t.starts_with('@') || t.starts_with('[')) && enclosing))
                && has_auth(&low)
        }) || phoenix_pipeline(&lines, i, guards);
        // Rails: authentication lives in the controller the route names.
        let rails = rails_target(r).and_then(|(ctrl, action)| {
            let text = extra.get(&ctrl)?;
            let app = extra.get(RAILS_APP_CONTROLLER).filter(|_| text.contains("< ApplicationController"));
            Some((rails_guarded(text, app.map(String::as_str), &action, guards), action))
        });
        if let Some((guarded, action)) = rails {
            if !guarded && !router_guard {
                // `resources :photos` declares up to seven routes on one line: one finding.
                match open.last_mut().filter(|(line, _, _)| *line == r.line) {
                    Some((_, _, actions)) => actions.push(action),
                    None => open.push((r.line, format!("{} {}", r.method, r.path), vec![action])),
                }
            }
            continue;
        }
        // An explicit opt-out (`[AllowAnonymous]`, `@PermitAll`) overrides class-level guards.
        let anonymous = ["allowanonymous", "permitall"].iter().any(|w| window.contains(w));
        if anonymous || (!has_auth(&window) && !router_guard) {
            // Phoenix `resources "/orders", OrderController` declares its routes on one line.
            match bare.last_mut().filter(|(line, _, _)| *line == r.line) {
                Some((_, _, more)) => *more += 1,
                None => bare.push((r.line, format!("{} {}", r.method, r.path), 0)),
            }
        }
    }
    for (line, first, more) in bare {
        let message = match more {
            0 => format!("New route `{first}` has no auth/guard/middleware nearby"),
            n => format!("{} new routes on this line (`{first}` and {n} more) have no auth/guard/middleware nearby", n + 1),
        };
        add(Severity::High, "unauth-route", line, message, clip(lines[line - 1]));
    }
    for (line, first, actions) in open {
        let message = match actions.len() {
            1 => format!("New route `{first}` has no authentication before_action in its controller"),
            n => format!("{n} new routes on this line ({}) have no authentication before_action in their controller", actions.join(", ")),
        };
        add(Severity::High, "unauth-route", line, message, clip(lines[line - 1]));
    }
}

/// Vapor: a route answers for the builder it is registered on, so the text to judge is the
/// route's own line plus the line that made that builder
/// (`let protected = app.grouped(UserAuthenticator())`).
fn vapor_group(lines: &[&str], i: usize) -> String {
    let receiver = lines[i].trim_start().split('.').next().unwrap_or("").trim();
    let made = lines[..i].iter().rev().find(|l| {
        let t = l.trim_start();
        t.strip_prefix("let ").or_else(|| t.strip_prefix("var ")).is_some_and(|r| r.split(['=', ':', ' ']).next() == Some(receiver))
    });
    format!("{}\n{}", lines[i], made.copied().unwrap_or(""))
}

/// Phoenix: a route is guarded by a `pipe_through` naming an authentication plug, in its own
/// `scope` block or one around it (never one in a neighbouring scope).
fn phoenix_pipeline(lines: &[&str], i: usize, guards: &[String]) -> bool {
    let depth = |l: &str| l.len() - l.trim_start().len();
    let mut level = depth(lines[i]);
    for above in lines[..i].iter().rev() {
        let t = above.trim_start();
        let d = depth(above);
        if t.is_empty() || d > level {
            continue;
        }
        if t.starts_with("pipe_through") && has_auth(&t.to_ascii_lowercase(), guards) {
            return true;
        }
        // The line that opens the enclosing block: carry on among its siblings.
        level = d;
    }
    false
}

pub const RAILS_APP_CONTROLLER: &str = "app/controllers/application_controller.rb";

/// For a Rails route: the controller file and the action that serve it.
pub fn rails_target(r: &Route) -> Option<(String, String)> {
    let (ctrl, action) = r.handler.split_once('#')?;
    Some((format!("app/controllers/{ctrl}_controller.rb"), action.to_string()))
}

/// Whether `action` runs behind an authentication `before_action` of the controller (or of
/// `ApplicationController`, which `app` holds when the controller inherits from it) that no
/// `skip_before_action` in the controller turns off for it.
fn rails_guarded(controller: &str, app: Option<&str>, action: &str, guards: &[String]) -> bool {
    let applies = |l: &str| {
        let has = |key: &str| {
            l.find(key).is_some_and(|k| {
                let list = &l[k..];
                [format!(":{action}"), format!("'{action}'"), format!("\"{action}\"")].iter().any(|a| mentions_word(list, a))
            })
        };
        if l.contains("only:") {
            has("only:")
        } else if l.contains("except:") {
            !has("except:")
        } else {
            true
        }
    };
    let auth = |l: &str, kw: &str| {
        let t = l.trim_start();
        t.starts_with(kw) && has_auth(&t.to_ascii_lowercase(), guards) && applies(t)
    };
    let before = |text: &str| text.lines().any(|l| auth(l, "before_action"));
    let skipped = controller.lines().any(|l| auth(l, "skip_before_action"));
    (before(controller) || app.is_some_and(before)) && !skipped
}

/// `needle` in `s`, not followed by an identifier character (`:refund` but not `:refunds`).
fn mentions_word(s: &str, needle: &str) -> bool {
    s.match_indices(needle).any(|(i, _)| !s[i + needle.len()..].starts_with(|c: char| c.is_alphanumeric() || c == '_'))
}

/// The route registration call on line `i` when it passes more arguments after the path
/// (middleware, handler): from the line start to the call's closing parenthesis, plus any
/// chained calls (`.RequireAuthorization()`, `->middleware()`) on that line and on continuation lines.
fn route_call(lines: &[&str], i: usize, path: &str) -> Option<String> {
    let l = lines[i];
    let t = l.trim_start();
    if t.starts_with(['@', '#', '[']) {
        return None;
    }
    let want = path.trim_start_matches('/');
    let (q, quote) = l.char_indices().find(|&(k, c)| matches!(c, '\'' | '"' | '`') && l[k + 1..].trim_start_matches('/').starts_with(want))?;
    let close_quote = q + 1 + l[q + 1..].find(quote)?;
    if !l[close_quote + 1..].trim_start().starts_with(',') {
        return None;
    }
    let open = l[..q].trim_end().strip_suffix('(').map(str::len)?;
    // Find the call's closing parenthesis, skipping string literals and `//` comments, across
    // lines. Comments are left out of the result: `// TODO: add auth` is not a guard.
    let mut text = String::new();
    let mut depth = 0i32;
    let mut in_str: Option<char> = None;
    for (j, line) in lines.iter().enumerate().skip(i) {
        let start = if j == i { open } else { 0 };
        // Only template literals span lines.
        in_str = in_str.filter(|q| *q == '`');
        let (mut end, mut closed) = (line.len(), false);
        let mut chars = line[start..].char_indices().peekable();
        while let Some((k, c)) = chars.next() {
            match (in_str, c) {
                (Some(_), '\\') => {
                    chars.next();
                }
                (Some(qc), c) if c == qc => in_str = None,
                (Some(_), _) => {}
                (None, '/') if chars.peek().is_some_and(|(_, n)| *n == '/') => {
                    end = start + k;
                    break;
                }
                (None, '\'' | '"' | '`') => in_str = Some(c),
                (None, '(') if !closed => depth += 1,
                (None, ')') if !closed => {
                    depth -= 1;
                    closed = depth == 0;
                }
                _ => {}
            }
        }
        // The whole line: chained calls after the parenthesis count too.
        text.push_str(&line[..end]);
        if closed {
            // `.RequireAuthorization()`, PHP `->middleware('auth')`.
            let chained = lines[j + 1..].iter().take_while(|n| n.trim_start().starts_with(['.', '-']));
            for n in chained {
                text.push('\n');
                text.push_str(n);
            }
            return Some(text);
        }
        text.push('\n');
        if j > i + 200 {
            break;
        }
    }
    None
}

/// Whether lowercased code names an authentication guard: a common guard word, or one of the
/// repository's own (`guards`).
fn has_auth(s: &str, guards: &[String]) -> bool {
    ["auth", "guard", "protect", "middleware", "jwt", "session", "permission", "login", "current_user", "secured", "rolesallowed"]
        .iter()
        .any(|w| s.contains(w))
        || guards.iter().any(|w| s.contains(w.as_str()))
        // `requireAuth`, `login_required`, but not `require('express')`
        || s.match_indices("require").any(|(i, _)| !s[i + 7..].starts_with('('))
}

fn secrets(f: &FileChange, add: &mut Add) {
    if is_lockfile(&f.path) {
        return;
    }
    let mut found = false;
    for (n, line) in &f.added {
        if let Some((severity, message, evidence)) = line_secret(line) {
            add(severity, "secret", *n, message, evidence);
            found = true;
        }
    }
    // A file whose very presence leaks credentials. Binary keystores have no lines to scan,
    // and a `.env` of innocuous-looking values is still the wrong place for config.
    if !found && matches!(f.status, Status::Added | Status::Renamed) {
        if let Some((severity, message)) = secret_file(&f.path) {
            add(severity, "secret", 0, message.into(), String::new());
        }
    }
}

fn line_secret(line: &str) -> Option<(Severity, String, String)> {
    if let Some(k) = aws_key(line) {
        Some((Severity::Critical, "AWS access key ID committed".into(), mask(line, k)))
    } else if line.contains("-----BEGIN") && line.contains("PRIVATE KEY") {
        Some((Severity::Critical, "Private key committed".into(), "-----BEGIN … PRIVATE KEY-----".into()))
    } else if let Some((what, severity, t)) = provider_token(line) {
        Some((severity, format!("{what} committed"), mask(line, t)))
    } else if let Some(t) = jwt(line) {
        Some((Severity::High, "JSON Web Token committed".into(), mask(line, t)))
    } else if let Some(pw) = url_password(line) {
        Some((Severity::High, "Connection URL with an embedded password".into(), mask(line, pw)))
    } else if let Some(t) = bearer(line) {
        Some((Severity::High, "Hardcoded bearer token".into(), mask(line, t)))
    } else {
        secret_assignment(line).map(|v| (Severity::High, "High-entropy value assigned to a secret-like name".into(), mask(line, v)))
    }
}

/// Files that hold credentials by convention, judged by name alone.
fn secret_file(path: &str) -> Option<(Severity, &'static str)> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map_or("", |(_, e)| e);
    if ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"].contains(&name) {
        return Some((Severity::Critical, "SSH private key file committed"));
    }
    if ["p12", "pfx", "jks", "keystore"].contains(&ext) && name != "debug.keystore" {
        return Some((Severity::High, "Keystore committed (holds private keys)"));
    }
    // `.env.development`, `.env.production`: frameworks commit these with public values;
    // the content scan still catches a real secret in them.
    if name == ".env" || (name.starts_with(".env.") && name.ends_with(".local")) {
        return Some((Severity::High, "Environment file committed (keep it out of git; commit a .env.example)"));
    }
    if ext == "tfstate" || name.ends_with(".tfstate.backup") {
        return Some((Severity::High, "Terraform state committed (holds resource secrets in plain text)"));
    }
    if [".netrc", ".git-credentials", ".htpasswd", ".pgpass"].contains(&name) {
        return Some((Severity::High, "Credentials file committed"));
    }
    None
}

fn mask(line: &str, secret: &str) -> String {
    clip(&line.replacen(secret, &format!("{}…", secret.chars().take(4).collect::<String>()), 1))
}

fn aws_key(line: &str) -> Option<&str> {
    let b = line.as_bytes();
    ["AKIA", "ASIA"].iter().flat_map(|p| line.match_indices(p)).find_map(|(i, _)| {
        let cand = line.get(i..i + 20)?;
        let body_ok = cand[4..].bytes().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
        let bounded = (i == 0 || !b[i - 1].is_ascii_alphanumeric()) && !b.get(i + 20).is_some_and(|c| c.is_ascii_alphanumeric());
        (body_ok && bounded).then_some(cand)
    })
}

/// Tokens with a provider prefix: (prefix, body characters, minimum body length, name, severity).
const TOKENS: [(&str, fn(u8) -> bool, usize, &str, Severity); 17] = [
    ("github_pat_", word, 60, "GitHub fine-grained token", Severity::Critical),
    ("ghp_", alnum, 36, "GitHub personal access token", Severity::Critical),
    ("gho_", alnum, 36, "GitHub OAuth token", Severity::Critical),
    ("ghu_", alnum, 36, "GitHub user-to-server token", Severity::Critical),
    ("ghs_", alnum, 36, "GitHub server-to-server token", Severity::Critical),
    ("ghr_", alnum, 36, "GitHub refresh token", Severity::Critical),
    ("glpat-", dashed, 20, "GitLab personal access token", Severity::Critical),
    ("xoxb-", dashed, 20, "Slack bot token", Severity::Critical),
    ("xoxp-", dashed, 20, "Slack user token", Severity::Critical),
    ("xoxa-", dashed, 20, "Slack app token", Severity::Critical),
    ("sk_live_", alnum, 20, "Stripe live secret key", Severity::Critical),
    ("rk_live_", alnum, 20, "Stripe live restricted key", Severity::Critical),
    ("sk-ant-", dashed, 40, "Anthropic API key", Severity::Critical),
    ("sk-proj-", dashed, 40, "OpenAI API key", Severity::Critical),
    ("npm_", alnum, 36, "npm access token", Severity::Critical),
    ("AIza", dashed, 35, "Google API key", Severity::High),
    ("SG.", dashed, 60, "SendGrid API key", Severity::Critical),
];

fn alnum(c: u8) -> bool {
    c.is_ascii_alphanumeric()
}

fn word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn dashed(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b'.'
}

/// The first provider token on the line that is not a documented placeholder.
fn provider_token(line: &str) -> Option<(&'static str, Severity, &str)> {
    let b = line.as_bytes();
    TOKENS.iter().find_map(|&(prefix, body, min, name, severity)| {
        line.match_indices(prefix).find_map(|(i, _)| {
            if i > 0 && word(b[i - 1]) {
                return None;
            }
            let start = i + prefix.len();
            let len = b[start..].iter().take_while(|&&c| body(c)).count();
            let token = &line[i..start + len];
            (len >= min && !is_placeholder(token) && entropy(&token[prefix.len()..]) >= 3.0).then_some((name, severity, token))
        })
    })
}

/// `header.payload.signature`, each part base64url, header and payload starting `eyJ` (`{"`).
fn jwt(line: &str) -> Option<&str> {
    let b = line.as_bytes();
    line.match_indices("eyJ").find_map(|(i, _)| {
        if i > 0 && word(b[i - 1]) {
            return None;
        }
        let len = b[i..].iter().take_while(|&&c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')).count();
        let token = &line[i..i + len];
        let parts: Vec<&str> = token.split('.').collect();
        (parts.len() == 3 && parts[1].starts_with("eyJ") && parts.iter().all(|p| p.len() >= 10)).then_some(token)
    })
}

/// The password in `scheme://user:password@host` for database and queue URLs.
fn url_password(line: &str) -> Option<&str> {
    const SCHEMES: [&str; 10] =
        ["postgres://", "postgresql://", "mysql://", "mariadb://", "mongodb://", "mongodb+srv://", "redis://", "rediss://", "amqp://", "amqps://"];
    SCHEMES.iter().find_map(|scheme| {
        let at = line.find(scheme)? + scheme.len();
        let rest = &line[at..];
        let end = rest.find(|c: char| c.is_whitespace() || "'\"`".contains(c)).unwrap_or(rest.len());
        let auth = &rest[..end];
        let (creds, _) = auth.rsplit_once('@')?;
        let (_, pw) = creds.split_once(':')?;
        let fake = pw.is_empty() || pw.starts_with('$') || pw.starts_with('{') || pw.starts_with('<') || pw.starts_with('%');
        let plain = ["password", "pass", "secret", "postgres", "root", "admin", "changeme"].contains(&pw.to_ascii_lowercase().as_str());
        (!fake && !plain && !is_placeholder(pw)).then_some(pw)
    })
}

fn bearer(line: &str) -> Option<&str> {
    let i = line.to_ascii_lowercase().find("bearer ")? + 7;
    let rest = &line[i..];
    let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || "-._~+/=".contains(c))).unwrap_or(rest.len());
    let tok = &rest[..end];
    (tok.len() >= 20 && entropy(tok) >= 3.0).then_some(tok)
}

const SECRET_NAMES: [&str; 11] = [
    "secret", "token", "password", "passwd", "api_key", "apikey", "api-key", "private_key", "access_key", "credential", "auth_key",
];

/// `<secret-like name> = "<high-entropy literal>"`, skipping UUIDs, git SHAs and placeholders.
fn secret_assignment(line: &str) -> Option<&str> {
    let low = line.to_ascii_lowercase();
    let at = SECRET_NAMES.iter().filter_map(|n| low.find(n)).min()?;
    let rest = &line[at..];
    let op = rest.find(['=', ':'])?;
    let after = &rest[op..];
    let after = if let Some(a) = after.strip_prefix(":=") {
        a
    } else if after.starts_with("==") || after.starts_with("=>") {
        return None;
    } else {
        &after[1..]
    };
    let s = after.trim_start();
    let q = s.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let lit = &s[1..1 + s[1..].find(q)?];
    let plausible = lit.len() >= 12
        && !lit.contains(char::is_whitespace)
        && !is_uuid(lit)
        && !is_sha(lit)
        && !is_placeholder(lit)
        && !is_reference(lit)
        && entropy(lit) >= 3.5;
    plausible.then_some(lit)
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.char_indices().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

fn is_sha(s: &str) -> bool {
    matches!(s.len(), 40 | 64) && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// A key that points at a value kept elsewhere, not a value: a translation reference
/// (`[%key:common::config_flow::data::password%]`) or a dotted message key
/// (`auth.form.password_hint`). Three or more lowercase words joined by `.` or `:`.
fn is_reference(s: &str) -> bool {
    let inner = s.trim_start_matches("[%").trim_end_matches("%]");
    let parts: Vec<&str> = inner.split([':', '.']).filter(|p| !p.is_empty()).collect();
    parts.len() >= 3 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
}

fn is_placeholder(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    ["example", "changeme", "your_", "your-", "xxxx", "placeholder", "dummy", "redacted", "<", "${", "{{", "process.env", "os.environ"]
        .iter()
        .any(|p| l.contains(p))
}

/// Shannon entropy in bits per character.
fn entropy(s: &str) -> f64 {
    let mut counts = [0usize; 256];
    for b in s.bytes() {
        counts[b as usize] += 1;
    }
    let n = s.len() as f64;
    counts.iter().filter(|&&c| c > 0).map(|&c| c as f64 / n).map(|p| -p * p.log2()).sum()
}

fn sinks(f: &FileChange, add: &mut Add) {
    let Some(lang) = Lang::of(&f.path) else { return };
    for (n, line) in &f.added {
        let t = line.trim_start();
        if t.starts_with("//") || t.starts_with('#') || t.starts_with('*') {
            continue;
        }
        let low = line.to_ascii_lowercase();
        let msg = if call(&low, "eval(") {
            "`eval()` runs arbitrary code"
        } else if line.contains("dangerouslySetInnerHTML") {
            "`dangerouslySetInnerHTML` renders raw HTML (XSS risk)"
        } else if (is_sql(&low) && (interpolated(&low) || templated(lang, line))) || ruby_where(lang, &low) {
            "SQL built by string interpolation (injection risk)"
        } else if shell_exec(&low) || lang_shell_exec(lang, line, &low) {
            "Shell command built dynamically (command injection risk)"
        } else {
            continue;
        };
        add(Severity::High, "dangerous-sink", *n, msg.into(), clip(line));
    }
}

/// `name(` called as a free function, not as a method (`model.eval()` is fine).
fn call(low: &str, name: &str) -> bool {
    low.match_indices(name)
        .any(|(i, _)| !low[..i].chars().next_back().is_some_and(|c| c.is_alphanumeric() || "_.$".contains(c)))
}

fn is_sql(low: &str) -> bool {
    (low.contains("select ") && low.contains(" from "))
        || low.contains("insert into")
        || low.contains("delete from")
        || (low.contains("update ") && low.contains(" set "))
}

fn interpolated(low: &str) -> bool {
    ["${", "\" +", "' +", "+ \"", "+ '", "\" %", "' %", ".format(", "format!(", "sprintf(", "f\"", "f'", "#{"]
        .iter()
        .any(|p| low.contains(p))
}

fn shell_exec(low: &str) -> bool {
    let dynamic = low.contains("${") || low.contains(" + ") || low.contains("f\"") || low.contains("format");
    low.contains("os.system(")
        || low.contains("os.popen(")
        || (low.contains("subprocess.") && low.contains("shell=true"))
        || ((call(low, "exec(") || low.contains("execsync(") || low.contains("child_process.exec(")) && dynamic)
        || low.contains("command::new(\"sh\")")
        || low.contains("command::new(\"bash\")")
        || ((low.contains("exec.command(\"sh\"") || low.contains("exec.command(\"bash\"")) && low.contains("\"-c\""))
}

/// String templates the generic patterns miss: `$name` inside a double-quoted Kotlin or PHP
/// string, PHP `"…" . $x` concatenation, C# `$"…{x}"`.
fn templated(lang: Lang, line: &str) -> bool {
    match lang {
        Lang::Kt | Lang::Scala => dollar_in_string(line),
        // Dart interpolates in single-quoted strings too.
        Lang::Dart => dollar_in_string(line) || dollar_in_string(&line.replace('\'', "\"")),
        Lang::Swift => line.contains("\\("),
        Lang::Php => dollar_in_string(line) || ["\" . $", "' . $", "\".$", "'.$", " . \"", " . '"].iter().any(|p| line.contains(p)),
        Lang::Cs => line.contains("$\"") || line.contains("$@\""),
        _ => false,
    }
}

/// A `$name` or `${` inside a double-quoted string literal.
fn dollar_in_string(line: &str) -> bool {
    let b = line.as_bytes();
    let mut inside = false;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            b'"' => inside = !inside,
            b'$' if inside && b.get(i + 1).is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'_' | b'{')) => return true,
            _ => {}
        }
        i += 1;
    }
    false
}

/// ActiveRecord conditions built by interpolation: `where("name = '#{name}'")`.
fn ruby_where(lang: Lang, low: &str) -> bool {
    lang == Lang::Rb && low.contains("#{") && [".where(\"", ".find_by_sql(", ".order(\"", ".having(\"", ".joins(\""].iter().any(|p| low.contains(p))
}

/// Shell execution in each language's own API, when the command is not a plain literal.
fn lang_shell_exec(lang: Lang, line: &str, low: &str) -> bool {
    // The text after `name(`, for each place `name(` is called.
    let args = |name: &str| -> Vec<&str> { low.match_indices(name).map(|(i, _)| &low[i + name.len()..]).collect() };
    // Not a single string literal: a variable, a concatenation or a template.
    let dynamic = |arg: &str| {
        let a = arg.trim_start();
        !(a.starts_with('"') || a.starts_with('\'')) || a.contains(" + ") || a.contains("#{") || templated(lang, line)
    };
    let shell = |arg: &str| ["\"sh\"", "\"bash\"", "\"/bin/sh\"", "\"/bin/bash\"", "\"cmd\"", "\"cmd.exe\""].iter().any(|s| arg.contains(s));
    match lang {
        Lang::Java | Lang::Kt => {
            args("getruntime().exec(").into_iter().any(dynamic) || args("processbuilder(").into_iter().any(|a| shell(a) && (a.contains("\"-c\"") || a.contains("\"/c\"")))
        }
        Lang::Cs => args("process.start(").into_iter().any(|a| dynamic(a) || shell(a)),
        Lang::Php => {
            let called = ["shell_exec(", "system(", "passthru(", "popen(", "proc_open(", "exec("];
            called.iter().any(|n| call(low, n) && args(n).into_iter().any(|a| a.contains('$'))) || backticks(line, "$")
        }
        Lang::Rb => {
            let called = ["system(", "exec(", "spawn(", "io.popen(", "open3.capture2(", "open3.capture3(", "open3.popen3(", "%x("];
            called.iter().any(|n| args(n).into_iter().any(|a| a.contains("#{"))) || backticks(line, "#{")
        }
        // `System.cmd("sh", ["-c", cmd])`, `System.shell("ls #{dir}")`, `:os.cmd(…)`.
        Lang::Ex => {
            args("system.cmd(").into_iter().any(|a| shell(a) && a.contains("\"-c\""))
                || ["system.shell(", ":os.cmd("].iter().any(|n| args(n).into_iter().any(|a| a.contains("#{") || !a.trim_start().starts_with(['"', '\''])))
        }
        // `Process.run('sh', ['-c', cmd])`, or `runInShell: true` with a built command.
        Lang::Dart => {
            let sh = |a: &str| ["'sh'", "\"sh\"", "'bash'", "\"bash\"", "'/bin/sh'", "\"/bin/sh\""].iter().any(|s| a.contains(s));
            ["process.run(", "process.start(", "process.runsync("].iter().any(|n| {
                args(n).into_iter().any(|a| (sh(a) && (a.contains("'-c'") || a.contains("\"-c\""))) || (a.contains("runinshell: true") && dynamic(a)))
            })
        }
        // `s"ls $dir".!`, `Seq("sh", "-c", cmd).!`, `Process(s"…")`, `Runtime.getRuntime.exec(cmd)`.
        Lang::Scala => {
            let run = [".!", ".!!", ".lazylines", ".run()"].iter().any(|r| low.contains(r));
            (run && (dollar_in_string(line) || (shell(low) && low.contains("\"-c\""))))
                || args("getruntime.exec(").into_iter().chain(args("getruntime().exec(")).any(dynamic)
        }
        // `task.arguments = ["-c", command]` for a shell launched through `Process`.
        Lang::Swift => low.contains("\"-c\"") && (low.contains("arguments") || low.contains("/bin/sh") || low.contains("/bin/bash") || low.contains("/bin/zsh")),
        _ => false,
    }
}

/// A backtick command (PHP, Ruby) that interpolates `marker`.
fn backticks(line: &str, marker: &str) -> bool {
    let mut parts = line.split('`');
    parts.next();
    // Odd-numbered pieces are inside backticks.
    parts.step_by(2).any(|inside| inside.contains(marker))
}

// ---------------------------------------------------------------- supply chain

type DepParser = fn(&str) -> BTreeMap<String, String>;

fn new_dependencies(f: &FileChange, add: &mut Add) {
    let file = f.path.rsplit('/').next().unwrap_or(&f.path);
    let (eco, parse): (&str, DepParser) = match file {
        "package.json" => ("npm", npm_deps),
        "Cargo.toml" => ("crates.io", cargo_deps),
        "go.mod" => ("Go", go_deps),
        _ if file.starts_with("requirements") && file.ends_with(".txt") => ("PyPI", pip_deps),
        _ => return,
    };
    let Some(head) = &f.head else { return };
    let before = f.base.as_deref().map(parse).unwrap_or_default();
    for (name, version) in parse(head) {
        if before.contains_key(&name) {
            continue;
        }
        let needle = name.to_ascii_lowercase();
        let line = head.lines().position(|l| l.to_ascii_lowercase().contains(&needle)).map_or(0, |i| i + 1);
        add(
            Severity::Medium,
            "new-dependency",
            line,
            format!("New {eco} package `{name}`: confirm it exists, is the intended package (slopsquatting) and is maintained"),
            format!("{name} {version}").trim().to_string(),
        );
    }
}

fn npm_deps(s: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for sec in ["\"dependencies\"", "\"devDependencies\"", "\"peerDependencies\"", "\"optionalDependencies\""] {
        for (i, _) in s.match_indices(sec) {
            let rest = &s[i + sec.len()..];
            let Some(open) = rest.find('{') else { continue };
            if rest[..open].trim() != ":" {
                continue;
            }
            let Some(close) = rest[open..].find('}') else { continue };
            let strs = json_strings(&rest[open + 1..open + close]);
            for pair in strs.chunks(2) {
                if let [k, v] = pair {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
    }
    out
}

fn json_strings(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '"' {
            continue;
        }
        let mut v = String::new();
        while let Some(c) = chars.next() {
            match c {
                '\\' => v.extend(chars.next()),
                '"' => break,
                c => v.push(c),
            }
        }
        out.push(v);
    }
    out
}

fn cargo_deps(s: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut in_deps = false;
    for l in s.lines() {
        let t = l.trim();
        if let Some(h) = t.strip_prefix('[') {
            let h = h.trim_end_matches(']').trim();
            in_deps = h.ends_with("dependencies");
            // `[dependencies.serde]`
            if let Some((sec, name)) = h.rsplit_once('.') {
                if sec.ends_with("dependencies") {
                    out.insert(name.trim_matches('"').to_string(), String::new());
                }
            }
        } else if in_deps {
            if let Some((k, v)) = t.split_once('=') {
                let k = k.trim().trim_matches('"');
                if !k.is_empty() && !k.starts_with('#') {
                    out.insert(k.to_string(), v.trim().to_string());
                }
            }
        }
    }
    out
}

fn pip_deps(s: &str) -> BTreeMap<String, String> {
    s.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with('-'))
        .filter_map(|l| {
            let end = l.find(|c: char| "=<>!~[;@ ".contains(c)).unwrap_or(l.len());
            let name = l[..end].trim();
            (!name.is_empty()).then(|| (name.to_ascii_lowercase(), l[end..].trim().to_string()))
        })
        .collect()
}

fn go_deps(s: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut block = false;
    for l in s.lines() {
        let t = l.trim();
        let entry = if block {
            block = !t.starts_with(')');
            block.then_some(t)
        } else if let Some(r) = t.strip_prefix("require") {
            let r = r.trim();
            block = r.starts_with('(');
            (!block).then_some(r)
        } else {
            None
        };
        let mut it = entry.unwrap_or("").split_whitespace();
        if let (Some(n), Some(v)) = (it.next(), it.next()) {
            if !n.starts_with("//") {
                out.insert(n.to_string(), v.to_string());
            }
        }
    }
    out
}

// ---------------------------------------------------------------- regression

fn breaking_changes(f: &FileChange, graph: &Graph, changed: &BTreeSet<&str>, add: &mut Add) {
    for d in &f.deltas {
        if !matches!(d.change, Change::Deleted | Change::SignatureChanged) {
            continue;
        }
        let deleted = d.change == Change::Deleted;
        // Still importable from here: nothing breaks.
        if deleted && reexported(f, &d.name) {
            continue;
        }
        let callers = graph.callers(&f.path, &d.name);
        if callers.is_empty() {
            continue;
        }
        let stale: Vec<&String> = callers.iter().filter(|c| !changed.contains(c.as_str())).collect();
        let what = if let (true, Some(to)) = (deleted, &d.renamed) {
            format!("renamed to `{to}`")
        } else if let (true, Some(to)) = (deleted, &d.moved) {
            format!("moved to `{to}`")
        } else if deleted {
            "removed".to_string()
        } else {
            params_change(&d.old_sig, &d.new_sig)
        };
        let plural = |n: usize| if n == 1 { "caller" } else { "callers" };
        if stale.is_empty() {
            let msg = format!("`{}` {what}; all {} {} changed in this PR, verify the call sites", d.name, callers.len(), plural(callers.len()));
            add(Severity::Medium, "breaking-change", d.line, msg, String::new());
            continue;
        }
        // Point at the exact call sites so nobody has to open the callers to check.
        let sites: Vec<(String, String)> = stale
            .iter()
            .map(|c| match graph.site(c, &d.name) {
                Some((n, line)) => (format!("{c}:{n}"), line),
                None => (c.to_string(), String::new()),
            })
            .collect();
        let mut at: Vec<String> = sites.iter().take(3).map(|(s, _)| format!("`{s}`")).collect();
        if sites.len() > 3 {
            at.push(format!("+{} more", sites.len() - 3));
        }
        let msg = format!("`{}` {what} but {} {} not updated: {}", d.name, stale.len(), plural(stale.len()), at.join(", "));
        let severity = if deleted { Severity::Critical } else { Severity::High };
        add(severity, "breaking-change", d.line, msg, clip(&sites[0].1));
    }
}

/// Whether the file's head version re-exports `name` from elsewhere: TS `export { x } from`,
/// Python `from .b import x` (module attributes stay importable), Rust `pub use b::x`.
fn reexported(f: &FileChange, name: &str) -> bool {
    let Some(head) = &f.head else { return false };
    let lang = Lang::of(&f.path);
    head.lines().map(str::trim_start).any(|l| {
        let shaped = match lang {
            Some(Lang::Ts) => l.starts_with("export ") && l.contains(" from "),
            Some(Lang::Py) => l.starts_with("from ") || l.starts_with("import "),
            Some(Lang::Rs) => l.starts_with("pub use ") || l.starts_with("pub(crate) use "),
            _ => false,
        };
        shaped && crate::graph::mentions(l, name)
    })
}

fn destructive_sql(f: &FileChange, add: &mut Add) {
    let low = f.path.to_ascii_lowercase();
    if !(low.ends_with(".sql") || low.contains("migrat") || Lang::of(&f.path).is_some()) {
        return;
    }
    for (n, line) in &f.added {
        let up = line.to_ascii_uppercase();
        let (severity, msg) = if up.contains("DROP TABLE") {
            (Severity::Critical, "`DROP TABLE` permanently deletes data")
        } else if up.contains("DROP COLUMN") {
            (Severity::High, "`DROP COLUMN` permanently deletes data")
        } else if up.contains("NOT NULL") && !up.contains("DEFAULT") && (up.contains("ADD ") || up.contains("ALTER ")) {
            (Severity::High, "`NOT NULL` column without `DEFAULT` fails on tables that have rows")
        } else if up.contains("ALTER COLUMN") {
            (Severity::Medium, "`ALTER COLUMN` can rewrite or lock the table")
        } else {
            continue;
        };
        add(severity, "destructive-migration", *n, msg.into(), clip(line));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_detection_skips_ids_and_placeholders() {
        assert_eq!(aws_key("key = 'AKIAZ4X7Q2LM9RT3VWPA'"), Some("AKIAZ4X7Q2LM9RT3VWPA"));
        assert!(secret_assignment("const stripeSecret = 'sk_9fQ2xL7pVz3Kw8RtYb1MnC4d';").is_some());
        assert!(secret_assignment("token := \"9fQ2xL7pVz3Kw8RtYb1MnC4d\"").is_some());
        assert!(secret_assignment("REQUEST_TOKEN = '550e8400-e29b-41d4-a716-446655440000'").is_none());
        assert!(secret_assignment("deploy_token = 'e83c5163316f89bfbde7d9ab23ca2e25604af290'").is_none());
        assert!(secret_assignment("password = 'your-password-here'").is_none());
        assert!(secret_assignment("\"password\": \"[%key:common::config_flow::data::password%]\",").is_none());
        assert!(secret_assignment("password_hint: 'auth.form.password_hint'").is_none());
        assert!(secret_assignment("api_key = 'kqzmxw.plvbnrtyqhsdw'").is_some(), "two parts are not a key path");
        assert!(secret_assignment("if (token === 'Zx8Qp2Lm9Rt3Vw7Kc4Nb')").is_none());
    }

    #[test]
    fn provider_tokens() {
        let cases = [
            ("token = 'ghp_7Hq2Lm9Rt3Vw8Kc4Nb1Px5Zy6Ad0Fg2Hj4Kl'", "GitHub personal access token"),
            (concat!("SLACK=xox", "b-2841727301-9917260345-Q7mWr2xPz8KdLs4Vn6Ty"), "Slack bot token"),
            (concat!("stripe.key = \"sk_", "live_51Hq2Lm9Rt3Vw8Kc4Nb1Px5Zy\""), "Stripe live secret key"),
            ("const k = 'sk-ant-api03-Hq2Lm9Rt3Vw8Kc4Nb1Px5Zy6Ad0Fg2Hj4Kl7Qw'", "Anthropic API key"),
            ("OPENAI=sk-proj-Hq2Lm9Rt3Vw8Kc4Nb1Px5Zy6Ad0Fg2Hj4Kl7QwEr", "OpenAI API key"),
            ("maps: 'AIzaSyD7Hq2Lm9Rt3Vw8Kc4Nb1Px5Zy6Ad0Fg2H'", "Google API key"),
            (concat!("glp", "at-Hq2Lm9Rt3Vw8Kc4Nb1Px"), "GitLab personal access token"),
        ];
        for (line, name) in cases {
            assert_eq!(provider_token(line).map(|t| t.0), Some(name), "{line}");
        }
        // Test keys, placeholders, short or embedded prefixes are not secrets.
        for line in ["sk_test_51Hq2Lm9Rt3Vw8Kc4Nb1Px5Zy", "ghp_xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx", "ghp_short", "the_ghp_7Hq2Lm9Rt3Vw8Kc4Nb1Px5Zy6Ad0Fg2Hj4Kl"] {
            assert_eq!(provider_token(line), None, "{line}");
        }
    }

    #[test]
    fn jwts_and_urls() {
        let jwt_line = "Authorization: eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        assert!(jwt(jwt_line).is_some_and(|t| t.ends_with("R8U")));
        assert_eq!(jwt("const header = 'eyJhbGciOi';"), None);
        assert_eq!(url_password("DATABASE_URL=postgres://app:Zq8vL2mWx9@db.internal:5432/app"), Some("Zq8vL2mWx9"));
        assert_eq!(url_password("url: 'mongodb+srv://svc:K7pR2nV9qT@cluster0.mongodb.net/db'"), Some("K7pR2nV9qT"));
        for line in ["postgres://app:${DB_PASSWORD}@db/app", "postgres://postgres:postgres@localhost/test", "postgres://app@db/app", "https://user:pw@example.com"] {
            assert_eq!(url_password(line), None, "{line}");
        }
    }

    #[test]
    fn manifests() {
        let pkg = "{\n  \"name\": \"x\",\n  \"dependencies\": {\n    \"express\": \"^4\",\n    \"left-padx\": \"1.0.0\"\n  }\n}";
        assert_eq!(npm_deps(pkg).keys().collect::<Vec<_>>(), vec!["express", "left-padx"]);
        let cargo = "[package]\nname = \"x\"\n\n[dependencies]\nserde = \"1\"\n\n[dependencies.tokio]\nversion = \"1\"\n";
        assert_eq!(cargo_deps(cargo).keys().collect::<Vec<_>>(), vec!["serde", "tokio"]);
        assert_eq!(pip_deps("# c\nrequests==2.31\nFlask>=3\n-r base.txt\n").keys().collect::<Vec<_>>(), vec!["flask", "requests"]);
        let gomod = "module x\n\nrequire github.com/a/b v1.0.0\nrequire (\n\tgithub.com/c/d v0.1.0 // indirect\n)\n";
        assert_eq!(go_deps(gomod).keys().collect::<Vec<_>>(), vec!["github.com/a/b", "github.com/c/d"]);
    }

    #[test]
    fn sinks_and_auth() {
        assert!(call("const x = eval(input)", "eval("));
        assert!(!call("model.eval()", "eval("));
        assert!(is_sql("db.query(`delete from users where id = ${id}`)") && interpolated("`delete from users where id = ${id}`"));
        assert!(shell_exec("subprocess.run(cmd, shell=true)"));
        let sh = |lang, line: &str| lang_shell_exec(lang, line, &line.to_ascii_lowercase());
        assert!(sh(Lang::Java, "Runtime.getRuntime().exec(\"sh -c \" + cmd);") && sh(Lang::Java, "Runtime.getRuntime().exec(cmd);"));
        assert!(!sh(Lang::Java, "Runtime.getRuntime().exec(\"ls -la\");"));
        assert!(sh(Lang::Kt, "ProcessBuilder(\"sh\", \"-c\", cmd).start()") && !sh(Lang::Kt, "ProcessBuilder(\"git\", \"status\").start()"));
        assert!(sh(Lang::Cs, "Process.Start($\"convert {path}\");") && !sh(Lang::Cs, "Process.Start(\"notepad.exe\");"));
        assert!(sh(Lang::Php, "$out = shell_exec(\"ls \" . $dir);") && sh(Lang::Php, "$out = `ls $dir`;") && !sh(Lang::Php, "$out = shell_exec('uptime');"));
        assert!(sh(Lang::Rb, "system(\"convert #{path} out.png\")") && sh(Lang::Rb, "out = `ls #{dir}`") && !sh(Lang::Rb, "system(\"uptime\")"));
        assert!(templated(Lang::Kt, "db.query(\"select * from t where id = $id\")") && !templated(Lang::Kt, "db.query(\"select * from t where id = ?\", id)"));
        assert!(templated(Lang::Php, "$db->query(\"select * from t where id = $id\");") && !templated(Lang::Php, "$stmt = $pdo->prepare(\"select * from t where id = ?\");"));
        assert!(ruby_where(Lang::Rb, "user.where(\"name = '#{name}'\")") && !ruby_where(Lang::Rb, "user.where(\"name = ?\", name)"));
        assert!(has_auth("router.get('/x', requireauth, h)", &[]));
        assert!(!has_auth("const express = require('express')", &[]));
        assert!(!has_auth("router.get('/x', withtenant(h))", &[]) && has_auth("router.get('/x', withtenant(h))", &["withtenant".to_string()]));
    }
}
