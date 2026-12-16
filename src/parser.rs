//! Line-based lexical parser for TypeScript/JavaScript, Python, Rust and Go.
//!
//! Reads imports, exported/public symbols (with signature and a body hash) and
//! HTTP route registrations. It is deliberately not a full AST: it reads
//! declarations at the start of a line and tracks brackets to find their extent.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ts,
    Py,
    Rs,
    Go,
}

impl Lang {
    pub fn of(path: &str) -> Option<Lang> {
        let file = path.rsplit('/').next().unwrap_or(path);
        match file.rsplit_once('.')?.1 {
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => Some(Lang::Ts),
            "py" => Some(Lang::Py),
            "rs" => Some(Lang::Rs),
            "go" => Some(Lang::Go),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub name: String,
    pub kind: &'static str,
    pub sig: String,
    pub line: usize,
    body: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub method: String,
    pub path: String,
    pub line: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Parsed {
    pub imports: Vec<String>,
    pub symbols: Vec<Symbol>,
    pub routes: Vec<Route>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Change {
    Added,
    Modified,
    SignatureChanged,
    Deleted,
}

#[derive(Clone, Debug)]
pub struct SymbolDelta {
    pub name: String,
    pub change: Change,
    pub line: usize,
    pub old_sig: String,
    pub new_sig: String,
}

impl SymbolDelta {
    /// `+added`, `~modified`, `!signature-changed`, `-deleted`.
    pub fn label(&self) -> String {
        let mark = match self.change {
            Change::Added => '+',
            Change::Modified => '~',
            Change::SignatureChanged => '!',
            Change::Deleted => '-',
        };
        format!("{mark}{}", self.name)
    }
}

pub fn parse(lang: Lang, path: &str, src: &str) -> Parsed {
    let lines: Vec<&str> = src.lines().collect();
    let imports = match lang {
        Lang::Ts => ts_imports(src),
        Lang::Py => py_imports(&lines),
        Lang::Rs => rs_imports(&lines),
        Lang::Go => go_imports(&lines),
    };
    let mut symbols = Vec::new();
    let mut impl_ty = None;
    for i in 0..lines.len() {
        let decl = match lang {
            Lang::Ts => ts_decl(lines[i]),
            Lang::Py => py_decl(lines[i]),
            Lang::Rs => rs_decl(lines[i], &mut impl_ty),
            Lang::Go => go_decl(lines[i]),
        };
        let Some((mut kind, name)) = decl else { continue };
        let (sig, end) = extent(lang, &lines, i);
        if kind == "const" && (sig.contains("=>") || sig.contains("function")) {
            kind = "fn";
        }
        symbols.push(Symbol { name, kind, sig, line: i + 1, body: fnv(&lines[i..=end]) });
    }
    let mut routes = find_routes(&lines);
    // Next.js app router: `app/**/route.ts` exporting GET/POST/... handlers.
    let file = path.rsplit('/').next().unwrap_or(path);
    if lang == Lang::Ts && file.starts_with("route.") {
        let segs: Vec<&str> = path.split('/').collect();
        let url = match segs.iter().position(|s| *s == "app") {
            Some(i) => format!("/{}", segs[i + 1..segs.len() - 1].join("/")),
            None => "/".to_string(),
        };
        for s in &symbols {
            if VERBS.iter().any(|v| v.to_ascii_uppercase() == s.name) {
                routes.push(Route { method: s.name.clone(), path: url.clone(), line: s.line });
            }
        }
    }
    Parsed { imports, symbols, routes }
}

/// Symbol-level changes between two versions of a file.
pub fn diff_symbols(base: &Parsed, head: &Parsed) -> Vec<SymbolDelta> {
    fn index(p: &Parsed) -> BTreeMap<&str, &Symbol> {
        let mut m = BTreeMap::new();
        for s in &p.symbols {
            m.entry(s.name.as_str()).or_insert(s);
        }
        m
    }
    let compact = |s: &str| s.split_whitespace().collect::<String>();
    let (b, h) = (index(base), index(head));
    let mut out = Vec::new();
    for (name, hs) in &h {
        let change = match b.get(name) {
            None => Change::Added,
            Some(bs) if compact(&bs.sig) != compact(&hs.sig) && matches!(hs.kind, "fn" | "method") => {
                Change::SignatureChanged
            }
            Some(bs) if compact(&bs.sig) != compact(&hs.sig) || bs.body != hs.body => Change::Modified,
            Some(_) => continue,
        };
        let old_sig = b.get(name).map(|s| s.sig.clone()).unwrap_or_default();
        out.push(SymbolDelta { name: name.to_string(), change, line: hs.line, old_sig, new_sig: hs.sig.clone() });
    }
    for (name, bs) in &b {
        if !h.contains_key(name) {
            out.push(SymbolDelta {
                name: name.to_string(),
                change: Change::Deleted,
                line: bs.line,
                old_sig: bs.sig.clone(),
                new_sig: String::new(),
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Parameter names only: `function f(a: number, b = 2)` → `(a, b)`; `func F(a int)` → `(a)`.
pub fn short_params(sig: &str) -> String {
    // Go methods: skip the receiver `func (s *S) Name(...)`.
    let from = if sig.starts_with("func (") { sig.find(')').map_or(0, |i| i + 1) } else { 0 };
    let Some(open) = sig[from..].find('(').map(|i| i + from) else { return String::new() };
    let mut depth = 0;
    let mut close = sig.len();
    let arrow = |s: &str, i: usize| i > 0 && matches!(s.as_bytes()[i - 1], b'=' | b'-');
    for (i, c) in sig[open..].char_indices() {
        match c {
            '>' if arrow(&sig[open..], i) => {}
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => {
                depth -= 1;
                if depth == 0 {
                    close = open + i;
                    break;
                }
            }
            _ => {}
        }
    }
    let inner = &sig[open + 1..close.max(open + 1)];
    let (mut parts, mut depth, mut last) = (Vec::new(), 0, 0);
    for (i, c) in inner.char_indices() {
        match c {
            '>' if arrow(inner, i) => {}
            '(' | '[' | '{' | '<' => depth += 1,
            ')' | ']' | '}' | '>' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(&inner[last..i]);
                last = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&inner[last..]);
    let names: Vec<&str> = parts
        .iter()
        .map(|p| p.split('=').next().unwrap_or("").trim())
        .filter(|p| !p.is_empty())
        .map(|p| match p.find(':') {
            Some(i) if !p.starts_with('{') => p[..i].trim(),
            _ if p.starts_with('{') => p.split(':').next().unwrap_or(p).trim(),
            _ => p.split_whitespace().next().unwrap_or(p),
        })
        .collect();
    format!("({})", names.join(", "))
}

pub fn ident(s: &str) -> &str {
    let end = s.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$')).unwrap_or(s.len());
    &s[..end]
}

fn indent(l: &str) -> usize {
    l.len() - l.trim_start().len()
}

fn fnv(lines: &[&str]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for l in lines {
        for b in l.trim().bytes().chain([b'\n']) {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

// ---------------------------------------------------------------- declarations

fn ts_decl(line: &str) -> Option<(&'static str, String)> {
    if line.starts_with(char::is_whitespace) {
        return None;
    }
    if let Some(r) = line.strip_prefix("module.exports.").or_else(|| line.strip_prefix("exports.")) {
        let name = ident(r);
        let rest = r[name.len()..].trim_start();
        return (!name.is_empty() && rest.starts_with('=') && !rest.starts_with("==")).then(|| ("const", name.to_string()));
    }
    let mut t = line.strip_prefix("export ")?.trim_start();
    loop {
        let before = t.len();
        for q in ["default ", "declare ", "async ", "abstract "] {
            if let Some(r) = t.strip_prefix(q) {
                t = r.trim_start();
            }
        }
        if t.len() == before {
            break;
        }
    }
    let (kind, rest) = if let Some(r) = t.strip_prefix("function") {
        ("fn", r.trim_start_matches('*'))
    } else if let Some(r) = t.strip_prefix("class ") {
        ("class", r)
    } else if let Some(r) = t.strip_prefix("interface ") {
        ("interface", r)
    } else if let Some(r) = t.strip_prefix("type ") {
        ("type", r)
    } else if let Some(r) = t.strip_prefix("const enum ").or_else(|| t.strip_prefix("enum ")) {
        ("enum", r)
    } else if let Some(r) = t.strip_prefix("const ").or_else(|| t.strip_prefix("let ")).or_else(|| t.strip_prefix("var ")) {
        ("const", r)
    } else {
        return None;
    };
    let name = ident(rest.trim_start());
    if name.is_empty() {
        // `export default function () {}`
        return (kind == "fn").then(|| ("fn", "default".to_string()));
    }
    Some((kind, name.to_string()))
}

fn py_decl(line: &str) -> Option<(&'static str, String)> {
    let t = line.strip_prefix("async ").unwrap_or(line);
    let (kind, rest) = if let Some(r) = t.strip_prefix("def ") {
        ("fn", r)
    } else if let Some(r) = t.strip_prefix("class ") {
        ("class", r)
    } else {
        return None;
    };
    let name = ident(rest.trim_start());
    (!name.is_empty() && !name.starts_with('_')).then(|| (kind, name.to_string()))
}

fn rs_decl(line: &str, impl_ty: &mut Option<String>) -> Option<(&'static str, String)> {
    let t = line.trim_start();
    let top = t.len() == line.len();
    if top && !t.is_empty() && !t.starts_with(['}', '#', '/']) {
        *impl_ty = None;
        if let Some(r) = t.strip_prefix("unsafe ").unwrap_or(t).strip_prefix("impl") {
            if r.starts_with([' ', '<']) {
                *impl_ty = impl_target(r);
                return None;
            }
        }
    }
    let mut r = t.strip_prefix("pub")?;
    if r.starts_with('(') {
        r = &r[r.find(')')? + 1..];
    }
    if !r.starts_with(' ') {
        return None;
    }
    r = r.trim_start();
    loop {
        let before = r.len();
        for q in ["async ", "unsafe ", "extern \"C\" ", "default "] {
            if let Some(x) = r.strip_prefix(q) {
                r = x.trim_start();
            }
        }
        if let Some(x) = r.strip_prefix("const ") {
            if ["fn ", "unsafe ", "async ", "extern "].iter().any(|p| x.starts_with(p)) {
                r = x;
            }
        }
        if r.len() == before {
            break;
        }
    }
    const KINDS: [(&str, &str); 9] = [
        ("fn ", "fn"),
        ("struct ", "struct"),
        ("enum ", "enum"),
        ("trait ", "trait"),
        ("type ", "type"),
        ("const ", "const"),
        ("static ", "static"),
        ("union ", "union"),
        ("mod ", "mod"),
    ];
    let (kind, rest) = KINDS.iter().find_map(|(p, k)| r.strip_prefix(p).map(|x| (*k, x.trim_start())))?;
    let name = ident(rest.strip_prefix("mut ").unwrap_or(rest));
    if name.is_empty() {
        return None;
    }
    match impl_ty.as_deref() {
        Some(ty) if !top && kind == "fn" => Some(("method", format!("{ty}::{name}"))),
        _ => Some((kind, name.to_string())),
    }
}

/// The type an `impl` block is for: `impl<T> Foo<T>` → `Foo`, `impl fmt::Display for Bar` → `Bar`.
fn impl_target(r: &str) -> Option<String> {
    let mut s = r.trim_start();
    if s.starts_with('<') {
        let mut depth = 0;
        for (i, c) in s.char_indices() {
            match c {
                '<' => depth += 1,
                '>' => {
                    depth -= 1;
                    if depth == 0 {
                        s = &s[i + 1..];
                        break;
                    }
                }
                _ => {}
            }
        }
    }
    let s = match s.find(" for ") {
        Some(i) => &s[i + 5..],
        None => s,
    };
    let tok = s.trim_start().split(|c: char| c.is_whitespace() || c == '<' || c == '{').next()?;
    let last = tok.rsplit("::").next()?.trim_start_matches('&');
    (!last.is_empty()).then(|| last.to_string())
}

fn go_decl(line: &str) -> Option<(&'static str, String)> {
    let exported = |n: &str| n.starts_with(|c: char| c.is_ascii_uppercase());
    if let Some(r) = line.strip_prefix("func ") {
        let r = r.trim_start();
        if let Some(rest) = r.strip_prefix('(') {
            let close = rest.find(')')?;
            let ty = ident(rest[..close].split_whitespace().last()?.trim_start_matches('*'));
            let name = ident(rest[close + 1..].trim_start());
            return exported(name).then(|| ("method", format!("{ty}.{name}")));
        }
        let name = ident(r);
        return exported(name).then(|| ("fn", name.to_string()));
    }
    let r = line.strip_prefix("type ")?;
    let name = ident(r);
    let kind = if r.contains(" struct") {
        "struct"
    } else if r.contains(" interface") {
        "interface"
    } else {
        "type"
    };
    exported(name).then(|| (kind, name.to_string()))
}

// ---------------------------------------------------------------- extents

/// Strips string contents and comments so brackets can be counted.
#[derive(Default)]
struct Lex {
    block: bool,
    tmpl: bool,
}

impl Lex {
    fn code(&mut self, lang: Lang, line: &str) -> String {
        let cs: Vec<char> = line.chars().collect();
        let mut out = String::with_capacity(line.len());
        let mut i = 0;
        while i < cs.len() {
            let c = cs[i];
            let next = cs.get(i + 1).copied();
            if self.block {
                if c == '*' && next == Some('/') {
                    self.block = false;
                    i += 1;
                }
                i += 1;
                continue;
            }
            if self.tmpl {
                if c == '\\' {
                    i += 1;
                } else if c == '`' {
                    self.tmpl = false;
                    out.push_str("``");
                }
                i += 1;
                continue;
            }
            match c {
                '/' if lang != Lang::Py && next == Some('/') => break,
                '/' if lang != Lang::Py && next == Some('*') => {
                    self.block = true;
                    i += 1;
                }
                '#' if lang == Lang::Py => break,
                '`' if matches!(lang, Lang::Ts | Lang::Go) => self.tmpl = true,
                // Rust: a quote is a lifetime unless it closes a one-char literal.
                '\'' if lang == Lang::Rs => {
                    if cs.get(i + 2) == Some(&'\'') {
                        i += 2;
                    } else {
                        out.push(c);
                    }
                }
                '"' | '\'' => {
                    i += 1;
                    while i < cs.len() && cs[i] != c {
                        if cs[i] == '\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                    out.push_str("\"\"");
                }
                _ => out.push(c),
            }
            i += 1;
        }
        out
    }
}

/// The declaration header (signature) starting at line `i` and the last line of its body.
fn extent(lang: Lang, lines: &[&str], i: usize) -> (String, usize) {
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut lex = Lex::default();
    let mut sig = String::new();
    let mut par = 0i32;
    let last = lines.len().min(i + 5000) - 1;

    if lang == Lang::Py {
        let mut head_end = i;
        'outer: for (j, line) in lines.iter().enumerate().take(last + 1).skip(i) {
            head_end = j;
            for c in lex.code(lang, line).chars() {
                match c {
                    '(' | '[' | '{' => par += 1,
                    ')' | ']' | '}' => par -= 1,
                    ':' if par <= 0 => break 'outer,
                    _ => {}
                }
                sig.push(c);
            }
            sig.push(' ');
        }
        let ind = indent(lines[i]);
        let mut end = head_end;
        for (j, line) in lines.iter().enumerate().take(last + 1).skip(head_end + 1) {
            if line.trim().is_empty() {
                continue;
            }
            if indent(line) <= ind {
                break;
            }
            end = j;
        }
        return (norm(&sig), end);
    }

    let (mut depth, mut opened, mut sig_done) = (0i32, false, false);
    for j in i..=last {
        let code = lex.code(lang, lines[j]);
        for c in code.chars() {
            match c {
                '(' | '[' => par += 1,
                ')' | ']' => par -= 1,
                '{' => {
                    if par <= 0 && depth == 0 {
                        opened = true;
                        sig_done = true;
                    }
                    depth += 1;
                }
                '}' => {
                    depth -= 1;
                    if opened && depth <= 0 {
                        return (norm(&sig), j);
                    }
                }
                ';' if depth <= 0 && par <= 0 && !opened => return (norm(&sig), j),
                _ => {}
            }
            if !sig_done {
                sig.push(c);
            }
        }
        if !sig_done {
            sig.push(' ');
        }
        if !opened && depth <= 0 && par <= 0 && !continues(&code, lines.get(j + 1).copied()) {
            return (norm(&sig), j);
        }
    }
    (norm(&sig), last)
}

/// Whether a declaration without a body or `;` carries on past this line.
fn continues(code: &str, next: Option<&str>) -> bool {
    let t = code.trim_end();
    if t.is_empty() {
        return false;
    }
    if t.ends_with(['=', ',', '(', '|', '&', ':', '+', '<', '?', '.']) || t.ends_with("=>") || t.ends_with("->") {
        return true;
    }
    let n = next.map(str::trim_start).unwrap_or("");
    ["{", "where", "|", "&", "extends", "implements", "->", "=>", ".", "?", ":", "=", ")"]
        .iter()
        .any(|p| n.starts_with(p))
}

// ---------------------------------------------------------------- imports

fn ts_imports(src: &str) -> Vec<String> {
    let mut out = Vec::new();
    for kw in ["from", "require", "import"] {
        for (at, _) in src.match_indices(kw) {
            if src[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || "_$.".contains(c)) {
                continue;
            }
            let rest = src[at + kw.len()..].trim_start();
            let rest = rest.strip_prefix('(').map(str::trim_start).unwrap_or(rest);
            if let Some(q) = rest.chars().next().filter(|c| matches!(c, '\'' | '"' | '`')) {
                if let Some(end) = rest[1..].find(q) {
                    out.push(rest[1..1 + end].to_string());
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// `from a.b import c` yields `a.b` and `a.b.c` (c may be a submodule).
fn py_imports(lines: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for l in lines {
        let t = l.trim();
        if let Some(r) = t.strip_prefix("import ") {
            out.extend(r.split(',').filter_map(|p| p.split_whitespace().next()).map(String::from));
        } else if let Some(r) = t.strip_prefix("from ") {
            let Some((m, names)) = r.split_once(" import ") else { continue };
            let m = m.trim();
            out.push(m.to_string());
            let sep = if m.ends_with('.') { "" } else { "." };
            for n in names.trim_matches(|c| c == '(' || c == ')' || c == '\\').split(',') {
                if let Some(n) = n.split_whitespace().next().filter(|n| *n != "*" && *n != "(") {
                    out.push(format!("{m}{sep}{n}"));
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

/// `use` paths, brace groups expanded; `mod x;` becomes `mod::x`.
fn rs_imports(lines: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let t = strip_vis(lines[i].trim());
        if let Some(r) = t.strip_prefix("use ") {
            let mut stmt = r.to_string();
            while !stmt.contains(';') && i + 1 < lines.len() {
                i += 1;
                stmt.push(' ');
                stmt.push_str(lines[i].trim());
            }
            expand_use(stmt.split(';').next().unwrap_or(""), &mut out);
        } else if let Some(name) = t.strip_prefix("mod ").and_then(|r| r.strip_suffix(';')) {
            out.push(format!("mod::{}", name.trim()));
        }
        i += 1;
    }
    out.sort();
    out.dedup();
    out
}

fn strip_vis(t: &str) -> &str {
    let Some(r) = t.strip_prefix("pub") else { return t };
    let r = if r.starts_with('(') { r.find(')').map_or(r, |i| &r[i + 1..]) } else { r };
    if r.starts_with(' ') {
        r.trim_start()
    } else {
        t
    }
}

fn expand_use(s: &str, out: &mut Vec<String>) {
    let s = s.trim();
    let Some(open) = s.find('{') else {
        let p = s.split(" as ").next().unwrap_or(s).trim();
        let p = p.strip_suffix("::self").unwrap_or(p);
        if !p.is_empty() {
            out.push(p.to_string());
        }
        return;
    };
    let close = s.rfind('}').filter(|c| *c > open).unwrap_or(s.len());
    let prefix = s[..open].trim();
    let inner = &s[open + 1..close];
    let (mut depth, mut last) = (0, 0);
    let mut emit = |part: &str| {
        if !part.trim().is_empty() {
            expand_use(&format!("{prefix}{}", part.trim()), out);
        }
    };
    for (i, c) in inner.char_indices() {
        match c {
            '{' => depth += 1,
            '}' => depth -= 1,
            ',' if depth == 0 => {
                emit(&inner[last..i]);
                last = i + 1;
            }
            _ => {}
        }
    }
    emit(&inner[last..]);
}

fn go_imports(lines: &[&str]) -> Vec<String> {
    let quoted = |s: &str| {
        let a = s.find('"')?;
        let b = s[a + 1..].find('"')?;
        Some(s[a + 1..a + 1 + b].to_string())
    };
    let mut out = Vec::new();
    let mut block = false;
    for l in lines {
        let t = l.trim();
        if block {
            if t.starts_with(')') {
                block = false;
            } else {
                out.extend(quoted(t));
            }
        } else if let Some(r) = t.strip_prefix("import") {
            if r.starts_with([' ', '\t', '(', '"']) {
                let r = r.trim_start();
                if r.starts_with('(') {
                    block = true;
                } else {
                    out.extend(quoted(r));
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

// ---------------------------------------------------------------- routes

const VERBS: [&str; 7] = ["get", "post", "put", "patch", "delete", "options", "head"];
const ROUTE_FNS: [&str; 6] = ["all", "any", "route", "api_route", "handle", "handlefunc"];
/// Receivers whose `.get("/x")` is an HTTP client call or a lookup, not a route.
const CLIENTS: [&str; 19] = [
    "axios", "client", "request", "requests", "http", "https", "fetch", "superagent", "got", "ky", "cache",
    "map", "params", "headers", "searchparams", "url", "redis", "store", "this",
];

/// Express/Fastify/Flask/FastAPI/actix/axum/gin/chi/net-http style registrations:
/// `.get("/path"`, `@app.post("/path"`, `#[get("/path")]`, `.HandleFunc("/path"`, NestJS `@Get("/path")`.
fn find_routes(lines: &[&str]) -> Vec<Route> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let low = line.to_ascii_lowercase();
        for (k, ch) in low.bytes().enumerate() {
            if !matches!(ch, b'.' | b'@' | b'[') {
                continue;
            }
            let word = ident(&low[k + 1..]);
            let is_verb = VERBS.contains(&word);
            if !is_verb && (ch == b'@' || !ROUTE_FNS.contains(&word)) {
                continue;
            }
            let Some(args) = low[k + 1 + word.len()..].trim_start().strip_prefix('(') else { continue };
            let args = args.trim_start();
            let Some(q) = args.chars().next().filter(|c| matches!(c, '\'' | '"' | '`')) else { continue };
            if !args[1..].starts_with('/') {
                continue;
            }
            let Some(end) = args[1..].find(q) else { continue };
            if ch == b'.' && is_verb && CLIENTS.contains(&receiver(&low[..k])) {
                continue;
            }
            let start = line.len() - args.len() + 1;
            let method = if is_verb {
                word.to_ascii_uppercase()
            } else {
                verb_in(&args[end + 2..]).unwrap_or_else(|| "ANY".to_string())
            };
            out.push(Route { method, path: line[start..start + end].to_string(), line: i + 1 });
        }
    }
    out
}

fn receiver(before: &str) -> &str {
    let start = before
        .char_indices()
        .rev()
        .find(|(_, c)| !(c.is_alphanumeric() || *c == '_' || *c == '$'))
        .map_or(0, |(i, c)| i + c.len_utf8());
    &before[start..]
}

/// The first HTTP verb named after a generic `route(...)`: `methods=["POST"]`, axum `get(handler)`.
fn verb_in(rest: &str) -> Option<String> {
    VERBS
        .iter()
        .filter_map(|v| {
            [format!("{v}("), format!("\"{v}\""), format!("'{v}'")]
                .iter()
                .filter_map(|p| rest.find(p.as_str()))
                .min()
                .map(|pos| (pos, v))
        })
        .min()
        .map(|(_, v)| v.to_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(p: &Parsed) -> Vec<&str> {
        p.symbols.iter().map(|s| s.name.as_str()).collect()
    }

    #[test]
    fn typescript() {
        let src = "import { a } from './a';\nconst b = require(\"../b\");\n\
            export async function load(id: string,\n  opts: Opts): Promise<X> {\n  return x;\n}\n\
            function hidden() {}\nexport const handler = (req) => req;\nexport interface Props { a: number }\n\
            export default class Widget extends Base {}\nrouter.post('/users/:id', auth, save);\naxios.get('/api/users');\n";
        let p = parse(Lang::Ts, "src/x.ts", src);
        assert_eq!(p.imports, vec!["../b", "./a"]);
        assert_eq!(names(&p), vec!["load", "handler", "Props", "Widget"]);
        assert_eq!(p.symbols[0].sig, "export async function load(id: string, opts: Opts): Promise<X>");
        assert_eq!(p.symbols[1].kind, "fn");
        assert_eq!(p.routes, vec![Route { method: "POST".into(), path: "/users/:id".into(), line: 11 }]);
    }

    #[test]
    fn python() {
        let src = "from .models import User, Order\nimport os, app.db as db\n\n@app.route(\"/login\", methods=[\"POST\"])\n\
            def login(user: str,\n          pw: str) -> dict:\n    return {}\n\ndef _private():\n    pass\n\nclass Service:\n    def run(self):\n        pass\n";
        let p = parse(Lang::Py, "app/views.py", src);
        assert_eq!(p.imports, vec![".models", ".models.Order", ".models.User", "app.db", "os"]);
        assert_eq!(names(&p), vec!["login", "Service"]);
        assert_eq!(p.symbols[0].sig, "def login(user: str, pw: str) -> dict");
        assert_eq!(p.routes[0].method, "POST");
    }

    #[test]
    fn rust() {
        let src = "use crate::{git::{self, Status}, graph::Graph};\nmod render;\n\npub struct Report;\n\n\
            impl Report {\n    pub fn new() -> Self {\n        Report\n    }\n}\n\n#[get(\"/health\")]\npub(crate) async fn health() -> &'static str { \"ok\" }\n";
        let p = parse(Lang::Rs, "src/report.rs", src);
        assert_eq!(p.imports, vec!["crate::git", "crate::git::Status", "crate::graph::Graph", "mod::render"]);
        assert_eq!(names(&p), vec!["Report", "Report::new", "health"]);
        assert_eq!(p.routes[0].path, "/health");
    }

    #[test]
    fn go() {
        let src = "package api\n\nimport (\n\t\"fmt\"\n\tdb \"example.com/shop/internal/db\"\n)\n\n\
            type Server struct {\n\tdb *db.DB\n}\n\nfunc (s *Server) Routes() {\n\thttp.HandleFunc(\"/orders\", s.orders)\n}\n\nfunc helper() {}\n";
        let p = parse(Lang::Go, "api/server.go", src);
        assert_eq!(p.imports, vec!["example.com/shop/internal/db", "fmt"]);
        assert_eq!(names(&p), vec!["Server", "Server.Routes"]);
        assert_eq!(p.routes, vec![Route { method: "ANY".into(), path: "/orders".into(), line: 13 }]);
    }

    #[test]
    fn symbol_changes() {
        let base = parse(Lang::Ts, "a.ts", "export function f(a: number) {\n  return a;\n}\nexport function g() {\n  return 1;\n}\nexport function gone() {}\n");
        let head = parse(Lang::Ts, "a.ts", "export function f(a: number, b: number) {\n  return a;\n}\nexport function g() {\n  return 2;\n}\nexport function added() {}\n");
        let labels: Vec<String> = diff_symbols(&base, &head).iter().map(SymbolDelta::label).collect();
        assert_eq!(labels, vec!["+added", "!f", "~g", "-gone"]);
    }

    #[test]
    fn parameter_names() {
        assert_eq!(short_params("export function f(a: number, cb: (x: T) => void = noop): R"), "(a, cb)");
        assert_eq!(short_params("def login(user: str, pw: str = \"\") -> dict"), "(user, pw)");
        assert_eq!(short_params("pub fn new(&self, map: HashMap<K, V>) -> Self"), "(&self, map)");
        assert_eq!(short_params("func (s *S) Get(id int, opts Options) error"), "(id, opts)");
        assert_eq!(short_params("export const f = ({ a, b }: Props) =>"), "({ a, b })");
    }
}
