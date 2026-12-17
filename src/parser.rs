//! Line-based lexical parser for TypeScript/JavaScript, Python, Rust, Go, Java, Kotlin, C#, PHP,
//! Ruby, Swift, Dart, Scala and Elixir.
//!
//! Reads imports, exported/public symbols (with signature and a body hash) and
//! HTTP route registrations. It is deliberately not a full AST: it reads
//! declarations at the start of a line and tracks brackets to find their extent.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ts,
    Py,
    Rs,
    Go,
    Java,
    Kt,
    Cs,
    Php,
    Rb,
    Swift,
    Dart,
    Scala,
    Ex,
}

impl Lang {
    pub fn of(path: &str) -> Option<Lang> {
        let file = path.rsplit('/').next().unwrap_or(path);
        match file.rsplit_once('.')?.1 {
            "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" => Some(Lang::Ts),
            "py" => Some(Lang::Py),
            "rs" => Some(Lang::Rs),
            "go" => Some(Lang::Go),
            "java" => Some(Lang::Java),
            "kt" => Some(Lang::Kt),
            "cs" => Some(Lang::Cs),
            "php" => Some(Lang::Php),
            "rb" => Some(Lang::Rb),
            "swift" => Some(Lang::Swift),
            "dart" => Some(Lang::Dart),
            "scala" | "sc" => Some(Lang::Scala),
            "ex" | "exs" => Some(Lang::Ex),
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
    /// Hash of the symbol's own lines. For a container (a class, an `impl`) the lines of the
    /// members that are symbols themselves are left out, so a member change marks the member.
    body: u64,
    /// The same hash with the symbol's own name masked: equal for a symbol that was only
    /// renamed. `None` for one-line symbols, which are too alike to pair up.
    shape: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    pub method: String,
    pub path: String,
    pub line: usize,
    /// Rails: the `controller#action` that serves it (`admin/orders#refund`), else empty.
    pub handler: String,
}

#[derive(Clone, Debug, Default)]
pub struct Parsed {
    pub imports: Vec<String>,
    /// The imports that do not run when the module loads (Python: inside a function, or under
    /// `if TYPE_CHECKING:`). They are edges like any other, but they cannot close an import cycle.
    pub deferred: Vec<String>,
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
    /// `fn`, `method`, `class`, `const`, ... (from the head version, or the base if deleted).
    pub kind: &'static str,
    pub change: Change,
    pub line: usize,
    pub old_sig: String,
    pub new_sig: String,
    /// For a symbol deleted here and added in another changed file (or the reverse): that file.
    pub moved: Option<String>,
    /// For a symbol that only changed its name (reported once, as `Deleted`): the new name.
    pub renamed: Option<String>,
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
    let mut deferred = Vec::new();
    let mut imports = match lang {
        Lang::Ts => ts_imports(src),
        Lang::Py => py_imports(&lines, &mut deferred),
        Lang::Rs => rs_imports(&lines),
        Lang::Go => go_imports(&lines),
        Lang::Java | Lang::Kt | Lang::Scala => jvm_imports(&lines),
        Lang::Cs => cs_imports(&lines),
        Lang::Php => php_imports(&lines),
        Lang::Rb => rb_imports(&lines),
        Lang::Dart => dart_imports(&lines),
        // Swift files of a module and Elixir modules see each other without naming a file:
        // `mod::` stands for the declarations of other files that this one names.
        Lang::Swift | Lang::Ex => vec!["mod::".to_string()],
    };
    // Go files of one package (its directory) use each other without importing.
    if lang == Lang::Go {
        imports.push("pkg::".to_string());
    }
    let jvm = matches!(lang, Lang::Java | Lang::Kt | Lang::Cs | Lang::Php | Lang::Swift | Lang::Dart | Lang::Scala);
    // Brace depth at the start of each line: class members are declared at depth 1. A C# block
    // `namespace X { ... }` does not count as a level.
    let depths: Vec<i32> = if jvm {
        let mut lex = Lex::default();
        let (mut d, mut ns) = (0, 0);
        lines
            .iter()
            .map(|l| {
                let at = d - ns;
                let t = l.trim();
                if lang == Lang::Cs && t.starts_with("namespace ") && !t.ends_with(';') {
                    ns = d + 1;
                }
                d += lex.code(lang, l).chars().map(|c| (c == '{') as i32 - (c == '}') as i32).sum::<i32>();
                at.max(0)
            })
            .collect()
    } else {
        Vec::new()
    };
    let mut symbols: Vec<Symbol> = Vec::new();
    // The last line of each symbol, parallel to `symbols`.
    let mut ends = Vec::new();
    let mut impl_ty = None;
    let mut rb_scope: Vec<RbScope> = Vec::new();
    for i in 0..lines.len() {
        let decl = match lang {
            Lang::Ts => ts_decl(lines[i]),
            Lang::Py => py_decl(lines[i]),
            Lang::Rs => rs_decl(lines[i], &mut impl_ty),
            Lang::Go => go_decl(lines[i]),
            Lang::Java | Lang::Kt | Lang::Cs => jvm_decl(lang, lines[i], depths[i], &mut impl_ty),
            Lang::Php => php_decl(lines[i], depths[i], &mut impl_ty),
            Lang::Rb => rb_decl(lines[i], &mut rb_scope),
            Lang::Swift => swift_decl(lines[i], depths[i], &mut impl_ty),
            Lang::Dart => dart_decl(lines[i], depths[i], &mut impl_ty),
            Lang::Scala => scala_decl(lines[i], depths[i], &mut impl_ty),
            Lang::Ex => ex_decl(lines[i], &mut rb_scope),
        };
        let Some((mut kind, name)) = decl else { continue };
        let (mut sig, end) = extent(lang, &lines, i);
        if kind == "const" && (sig.contains("=>") || sig.contains("function")) {
            kind = "fn";
        }
        if matches!(lang, Lang::Kt | Lang::Cs | Lang::Rb | Lang::Dart | Lang::Scala) && matches!(kind, "fn" | "method") {
            // An expression body (`fun f(a: Int) = a + 1`, `int F(int a) => a;`) is not part of
            // the signature.
            sig = without_expr_body(&sig).to_string();
        }
        symbols.push(Symbol { name, kind, sig, line: i + 1, body: 0, shape: None });
        ends.push(end);
    }
    // Hash each symbol's own lines: everything in its extent except the symbols nested in it.
    for k in 0..symbols.len() {
        let (start, end) = (symbols[k].line - 1, ends[k]);
        let mut own = Vec::new();
        let mut at = start;
        for n in k + 1..symbols.len() {
            let (ns, ne) = (symbols[n].line - 1, ends[n]);
            if ns > end {
                break;
            }
            if ns >= at {
                // Annotations, attributes and comments directly above a member belong to it.
                let mut lead = ns;
                while lead > at && lines[lead - 1].trim_start().starts_with(['@', '#', '[', '/', '*']) {
                    lead -= 1;
                }
                own.extend_from_slice(&lines[at..lead]);
                at = ne + 1;
            }
        }
        if at <= end {
            own.extend_from_slice(&lines[at..=end]);
        }
        // Blank lines carry no meaning: adding one between members changes nothing.
        own.retain(|l| !l.trim().is_empty());
        let name = symbols[k].name.rsplit(['.', ':']).next().unwrap_or("").to_string();
        let masked: Vec<String> = own.iter().map(|l| mask(l, &name)).collect();
        symbols[k].body = fnv(&own);
        if own.len() >= 2 {
            symbols[k].shape = Some(fnv(&masked.iter().map(String::as_str).collect::<Vec<_>>()));
        }
    }
    let mut routes = match lang {
        Lang::Rb => rb_routes(&lines),
        Lang::Ex => ex_routes(&lines),
        _ => find_routes(&lines),
    };
    let extra = match lang {
        Lang::Cs => cs_routes(&lines),
        Lang::Php => php_routes(&lines),
        Lang::Java | Lang::Kt => jvm_routes(&lines),
        Lang::Scala => scala_routes(&lines),
        Lang::Swift => swift_routes(&lines),
        _ => Vec::new(),
    };
    for r in extra {
        if !routes.contains(&r) {
            routes.push(r);
        }
    }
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
                routes.push(Route { method: s.name.clone(), path: url.clone(), line: s.line, handler: String::new() });
            }
        }
    }
    Parsed { imports, deferred, symbols, routes }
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
    // Renames: a symbol that disappeared and one that appeared, of the same kind, whose lines
    // are identical once each one's own name is masked. Only unambiguous pairs count.
    let gone: Vec<&Symbol> = b.iter().filter(|(n, _)| !h.contains_key(*n)).map(|(_, s)| *s).collect();
    let new: Vec<&Symbol> = h.iter().filter(|(n, _)| !b.contains_key(*n)).map(|(_, s)| *s).collect();
    let alike = |x: &Symbol, y: &Symbol| x.kind == y.kind && x.shape.is_some() && x.shape == y.shape;
    let mut renames: BTreeMap<&str, &Symbol> = BTreeMap::new();
    for g in &gone {
        let to: Vec<&&Symbol> = new.iter().filter(|n| alike(g, n)).collect();
        if let [n] = to[..] {
            if gone.iter().filter(|o| alike(o, n)).count() == 1 {
                renames.insert(g.name.as_str(), n);
            }
        }
    }
    let renamed_to: BTreeSet<&str> = renames.values().map(|s| s.name.as_str()).collect();
    // `Old.member` → `New.member` when `Old` → `New` is itself a rename: the member did not change.
    let owner = |name: &str| name.rsplit_once(['.', ':']).map(|(o, _)| o.trim_end_matches(':').to_string());
    let follows_owner = |old: &str, new: &str| match (owner(old), owner(new)) {
        (Some(o), Some(n)) => renames.get(o.as_str()).is_some_and(|s| s.name == n),
        _ => false,
    };
    let mut out = Vec::new();
    for (name, hs) in &h {
        if renamed_to.contains(name) {
            continue;
        }
        let change = match b.get(name) {
            None => Change::Added,
            Some(bs) if compact(&bs.sig) != compact(&hs.sig) && matches!(hs.kind, "fn" | "method") => {
                Change::SignatureChanged
            }
            Some(bs) if compact(&bs.sig) != compact(&hs.sig) || bs.body != hs.body => Change::Modified,
            Some(_) => continue,
        };
        let old_sig = b.get(name).map(|s| s.sig.clone()).unwrap_or_default();
        out.push(SymbolDelta { name: name.to_string(), kind: hs.kind, change, line: hs.line, old_sig, new_sig: hs.sig.clone(), moved: None, renamed: None });
    }
    for (name, bs) in &b {
        if h.contains_key(name) {
            continue;
        }
        let to = renames.get(name);
        if to.is_some_and(|n| follows_owner(name, &n.name)) {
            continue;
        }
        out.push(SymbolDelta {
            name: name.to_string(),
            kind: bs.kind,
            change: Change::Deleted,
            // A renamed symbol is reported where it now lives.
            line: to.map_or(bs.line, |n| n.line),
            old_sig: bs.sig.clone(),
            new_sig: to.map(|n| n.sig.clone()).unwrap_or_default(),
            moved: None,
            renamed: to.map(|n| n.name.clone()),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// `line` with every whole-word occurrence of `name` replaced by a placeholder.
fn mask(line: &str, name: &str) -> String {
    let t = line.trim();
    if name.is_empty() {
        return t.to_string();
    }
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find(name) {
        let before = rest[..i].chars().next_back().is_some_and(word);
        let after = rest[i + name.len()..].chars().next().is_some_and(word);
        out.push_str(&rest[..i]);
        out.push_str(if before || after { name } else { "\u{0}" });
        rest = &rest[i + name.len()..];
    }
    out.push_str(rest);
    out
}

/// How a function's parameters changed, in words. When a destructured parameter
/// (`({ title, price }: Props)`) gained or lost properties it names them; otherwise it shows
/// both parameter lists.
pub fn params_change(old_sig: &str, new_sig: &str) -> String {
    let (old, new) = (params(old_sig), params(new_sig));
    let props = |p: &str| -> Option<BTreeSet<String>> {
        let inner = &p.strip_prefix('{')?[..p[1..].rfind('}')?];
        Some(
            split_top(inner)
                .iter()
                .map(|x| x.trim().trim_start_matches("...").split([':', '=', ' ']).next().unwrap_or("").to_string())
                .filter(|x| !x.is_empty())
                .collect(),
        )
    };
    if old.len() == new.len() {
        let (mut removed, mut added) = (BTreeSet::new(), BTreeSet::new());
        let mut only_props = true;
        for (o, n) in old.iter().zip(&new) {
            match (props(o), props(n)) {
                (Some(a), Some(b)) => {
                    removed.extend(a.difference(&b).cloned());
                    added.extend(b.difference(&a).cloned());
                }
                _ => only_props &= param_name(old_sig, o) == param_name(new_sig, n),
            }
        }
        if only_props && !(removed.is_empty() && added.is_empty()) {
            let list = |s: &BTreeSet<String>| s.iter().map(|x| format!("`{x}`")).collect::<Vec<_>>().join(", ");
            let mut parts = Vec::new();
            if !removed.is_empty() {
                parts.push(format!("removed {}", list(&removed)));
            }
            if !added.is_empty() {
                parts.push(format!("added {}", list(&added)));
            }
            return format!("props changed ({})", parts.join("; "));
        }
    }
    format!("signature changed {} → {}", short_params(old_sig), short_params(new_sig))
}

/// Splits on commas that are not inside brackets.
fn split_top(inner: &str) -> Vec<&str> {
    let arrow = |s: &str, i: usize| i > 0 && matches!(s.as_bytes()[i - 1], b'=' | b'-');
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
    parts
}

/// The raw text of each parameter of a signature.
fn params(sig: &str) -> Vec<&str> {
    // Go methods: skip the receiver `func (s *S) Name(...)`.
    let from = if sig.starts_with("func (") { sig.find(')').map_or(0, |i| i + 1) } else { 0 };
    let Some(open) = sig[from..].find('(').map(|i| i + from) else { return Vec::new() };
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
    split_top(&sig[open + 1..close.max(open + 1)]).into_iter().map(str::trim).filter(|p| !p.is_empty()).collect()
}

/// The name of one raw parameter: `a: number` → `a`, `int a` → `a`, Go `a int` → `a`.
fn param_name<'a>(sig: &str, raw: &'a str) -> &'a str {
    // An Elixir pattern (`%Order{status: s}`, `{:ok, value}`, `[head | tail]`) is shown whole.
    if sig.starts_with("def") && raw.starts_with(['%', '{', '[', ':', '"']) {
        return raw;
    }
    let p = raw.split('=').next().unwrap_or("").trim();
    match p.find(':') {
        // Swift `amount cents: Int` is called as `amount:`; `_ id: Int` has no label.
        Some(i) if sig.contains("func ") && p[..i].contains(' ') => {
            let mut words = p[..i].split_whitespace();
            words.next().filter(|w| *w != "_").or_else(|| words.next()).unwrap_or("")
        }
        Some(i) if !p.starts_with('{') => p[..i].trim(),
        _ if p.starts_with('{') => p.split(':').next().unwrap_or(p).trim(),
        // Go writes `name Type`, as do `def` headers (`currency \\ "USD"` in Elixir); Java and
        // C-likes write `Type name`.
        _ if sig.starts_with("func") || sig.starts_with("def") => p.split_whitespace().next().unwrap_or(p),
        _ => {
            let w = p.split_whitespace().last().unwrap_or(p);
            // PHP: `int &$a`, `...$rest`.
            if w.contains('$') { w.trim_start_matches(['&', '.', '$']) } else { w }
        }
    }
}

/// Parameter names only: `function f(a: number, b = 2)` → `(a, b)`; `func F(a int)` → `(a)`;
/// `void f(int a)` → `(a)`.
pub fn short_params(sig: &str) -> String {
    let from = if sig.starts_with("func (") { sig.find(')').map_or(0, |i| i + 1) } else { 0 };
    if !sig[from..].contains('(') {
        return String::new();
    }
    let names: Vec<String> = params(sig)
        .into_iter()
        .map(|p| {
            // Dart named and optional parameters, `{int discount = 0, required String code}`:
            // a group of `Type name` entries, shown as `{discount, code}`.
            let group = p.strip_prefix(['{', '[']).and_then(|r| r.strip_suffix(['}', ']'])).filter(|_| !p.contains(':'));
            let typed = |part: &&str| part.split('=').next().unwrap_or("").split_whitespace().count() > 1;
            match group.map(split_top).filter(|parts| parts.iter().any(typed)) {
                Some(parts) => {
                    let inner: Vec<&str> = parts.iter().map(|x| param_name(sig, x.trim())).filter(|x| !x.is_empty()).collect();
                    format!("{}{}{}", &p[..1], inner.join(", "), &p[p.len() - 1..])
                }
                None => param_name(sig, p).to_string(),
            }
        })
        .filter(|p| !p.is_empty())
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

/// Java and Kotlin: top-level types (and Kotlin top-level functions and properties) at depth 0,
/// public members of the current type at depth 1 as `Type.member`. `cls` tracks that type.
fn jvm_decl(lang: Lang, line: &str, depth: i32, cls: &mut Option<String>) -> Option<(&'static str, String)> {
    if depth > 1 {
        return None;
    }
    let mut t = line.trim();
    // C# attributes: `[HttpGet("x")]`.
    while t.starts_with('[') {
        let close = t.find(']')?;
        t = t[close + 1..].trim_start();
    }
    // Leading annotations: `@Override`, `@GetMapping("/x")`.
    while let Some(r) = t.strip_prefix('@') {
        let name = ident(r);
        let mut rest = &r[name.len()..];
        while let Some(x) = rest.strip_prefix('.') {
            rest = &x[ident(x).len()..];
        }
        if rest.starts_with('(') {
            let close = rest.find(')')?;
            rest = &rest[close + 1..];
        }
        t = rest.trim_start();
    }
    const MODS: [&str; 36] = [
        "public", "protected", "private", "internal", "abstract", "final", "static", "sealed", "non-sealed",
        "strictfp", "synchronized", "default", "native", "open", "data", "inline", "value", "suspend", "tailrec",
        "operator", "infix", "external", "override", "const", "lateinit", "inner", "partial", "readonly",
        "unsafe", "virtual", "async", "extern", "new", "required", "file", "volatile",
    ];
    let mut mods = Vec::new();
    loop {
        let w = t.split_whitespace().next().unwrap_or("");
        if !MODS.contains(&w) {
            break;
        }
        mods.push(w);
        t = t[w.len()..].trim_start();
    }
    // Kotlin `enum class`, `annotation class`, `fun interface`.
    for q in ["enum class ", "annotation class ", "fun interface ", "record struct ", "record class "] {
        if let Some(r) = t.strip_prefix(q) {
            t = r;
            mods.push(match q {
                "fun interface " => "interface",
                "record struct " | "record class " => "record",
                _ => "class",
            });
        }
    }
    let has = |m: &str| mods.contains(&m);
    const TYPES: [(&str, &str); 7] = [
        ("class ", "class"),
        ("interface ", "interface"),
        ("enum ", "enum"),
        ("record ", "record"),
        ("struct ", "struct"),
        ("object ", "object"),
        ("@interface ", "interface"),
    ];
    let ty = TYPES.iter().find_map(|(p, k)| t.strip_prefix(p).map(|r| (*k, r))).or_else(|| {
        mods.iter().find_map(|m| ["class", "interface", "record"].into_iter().find(|k| k == m)).map(|k| (k, t))
    });
    // Java and C# members default to package/private visibility.
    let private = has("private") || (matches!(lang, Lang::Java | Lang::Cs) && depth == 1 && !has("public") && !has("protected"));
    if depth == 0 {
        if let Some((kind, rest)) = ty {
            let name = ident(rest.trim_start());
            if name.is_empty() {
                return None;
            }
            *cls = Some(name.to_string());
            return (!has("private")).then(|| (kind, name.to_string()));
        }
        if lang != Lang::Kt || has("private") {
            return None;
        }
        let (kind, rest) = if let Some(r) = t.strip_prefix("fun ") {
            ("fn", r)
        } else if let Some(r) = t.strip_prefix("val ").or_else(|| t.strip_prefix("var ")) {
            ("const", r)
        } else if let Some(r) = t.strip_prefix("typealias ") {
            ("type", r)
        } else {
            return None;
        };
        return kotlin_name(rest).map(|n| (kind, n.to_string()));
    }
    // depth 1: members of the current top-level type.
    let owner = cls.as_deref()?;
    if ty.is_some() || private || has("protected") {
        return None;
    }
    let name = match lang {
        Lang::Kt => kotlin_name(t.strip_prefix("fun ")?)?,
        _ => {
            let open = t.find('(')?;
            if t[..open].contains('=') {
                return None;
            }
            let name = ident(t[..open].split_whitespace().last()?);
            if name.is_empty() || ["if", "for", "while", "switch", "catch", "return", "new", "synchronized"].contains(&name) {
                return None;
            }
            name
        }
    };
    Some(("method", format!("{owner}.{name}")))
}

/// The name in a Kotlin `fun`/`val` header: skips type parameters and an extension receiver.
fn kotlin_name(rest: &str) -> Option<&str> {
    let mut r = rest.trim_start();
    if r.starts_with('<') {
        let mut depth = 0;
        let end = r.char_indices().find(|&(_, c)| {
            depth += (c == '<') as i32 - (c == '>') as i32;
            depth == 0
        })?;
        r = r[end.0 + 1..].trim_start();
    }
    let head = &r[..r.find(['(', ':', '=']).unwrap_or(r.len())];
    let name = ident(head.rsplit('.').next()?.trim());
    (!name.is_empty()).then_some(name)
}

/// A Kotlin or C# function header without its expression body (`= ...`, `=> ...`).
fn without_expr_body(sig: &str) -> &str {
    let Some(open) = sig.find('(') else { return sig };
    let mut depth = 0;
    for (i, c) in sig[open..].char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '=' if depth == 0 => return sig[..open + i].trim_end(),
            _ => {}
        }
    }
    sig
}

/// PHP: classes, interfaces, traits and enums, top-level functions, and members of the current
/// type (`Type.method`) unless private or protected (PHP methods are public by default).
fn php_decl(line: &str, depth: i32, cls: &mut Option<String>) -> Option<(&'static str, String)> {
    if depth > 1 {
        return None;
    }
    let mut t = line.trim();
    while t.starts_with("#[") {
        t = t[t.find(']')? + 1..].trim_start();
    }
    let mut mods = Vec::new();
    while let Some(w) = t.split_whitespace().next().filter(|w| ["public", "protected", "private", "static", "final", "abstract", "readonly"].contains(w)) {
        mods.push(w);
        t = t[w.len()..].trim_start();
    }
    const TYPES: [(&str, &str); 4] = [("class ", "class"), ("interface ", "interface"), ("trait ", "trait"), ("enum ", "enum")];
    if depth == 0 {
        if let Some((kind, rest)) = TYPES.iter().find_map(|(p, k)| t.strip_prefix(p).map(|r| (*k, r))) {
            let name = ident(rest.trim_start());
            *cls = Some(name.to_string());
            return (!name.is_empty()).then(|| (kind, name.to_string()));
        }
    }
    let name = ident(t.strip_prefix("function ")?.trim_start().trim_start_matches('&'));
    if name.is_empty() {
        return None;
    }
    if depth == 0 {
        return Some(("fn", name.to_string()));
    }
    let owner = cls.as_deref()?;
    (!mods.contains(&"private") && !mods.contains(&"protected") && !name.starts_with("__")).then(|| ("method", format!("{owner}.{name}")))
}

/// Strips leading `@Attribute` / `@attribute(args)` annotations (Swift, Dart, Scala).
fn without_annotations(mut t: &str) -> Option<&str> {
    while let Some(r) = t.strip_prefix('@') {
        let name = ident(r);
        let mut rest = &r[name.len()..];
        while let Some(x) = rest.strip_prefix('.') {
            rest = &x[ident(x).len()..];
        }
        if rest.starts_with('(') {
            rest = &rest[rest.find(')')? + 1..];
        }
        t = rest.trim_start();
    }
    Some(t)
}

/// Swift: types (and the type an `extension` extends), top-level functions and constants, and
/// the functions of the current type as `Type.name`. Everything not `private`/`fileprivate` is
/// visible to the rest of its module.
fn swift_decl(line: &str, depth: i32, cls: &mut Option<String>) -> Option<(&'static str, String)> {
    if depth > 1 {
        return None;
    }
    let mut t = without_annotations(line.trim())?;
    const MODS: [&str; 19] = [
        "public", "open", "internal", "fileprivate", "private", "final", "static", "override", "mutating",
        "nonmutating", "nonisolated", "indirect", "convenience", "required", "lazy", "weak", "dynamic", "distributed",
        "package",
    ];
    let mut private = false;
    loop {
        let w = t.split_whitespace().next().unwrap_or("");
        // `class func` and `class var` are type members; `class Name` is a type.
        let class_member = w == "class" && (t.starts_with("class func ") || t.starts_with("class var "));
        if !MODS.contains(&w) && !class_member {
            break;
        }
        private |= matches!(w, "private" | "fileprivate");
        t = t[w.len()..].trim_start();
    }
    const TYPES: [(&str, &str); 6] =
        [("class ", "class"), ("struct ", "struct"), ("enum ", "enum"), ("protocol ", "protocol"), ("actor ", "actor"), ("extension ", "extension")];
    if let Some((kind, rest)) = TYPES.iter().find_map(|(p, k)| t.strip_prefix(p).map(|r| (*k, r))) {
        if depth > 0 {
            return None;
        }
        // `extension Shop.Price: Codable where ...` extends `Price`.
        let full = rest.trim_start().split(|c: char| c.is_whitespace() || matches!(c, ':' | '{' | '<')).next()?;
        let name = full.rsplit('.').next()?;
        if name.is_empty() {
            return None;
        }
        *cls = Some(name.to_string());
        return (kind != "extension" && !private).then(|| (kind, name.to_string()));
    }
    if private {
        return None;
    }
    if let Some(r) = t.strip_prefix("func ") {
        let name = ident(r.trim_start());
        if name.is_empty() {
            return None;
        }
        return match (depth, cls.as_deref()) {
            (0, _) => Some(("fn", name.to_string())),
            (_, Some(owner)) => Some(("method", format!("{owner}.{name}"))),
            _ => None,
        };
    }
    if depth > 0 {
        return None;
    }
    let (kind, rest) = if let Some(r) = t.strip_prefix("let ").or_else(|| t.strip_prefix("var ")) {
        ("const", r)
    } else {
        ("type", t.strip_prefix("typealias ")?)
    };
    let name = ident(rest.trim_start());
    (!name.is_empty()).then(|| (kind, name.to_string()))
}

/// Dart: classes, mixins, enums, named extensions and typedefs; top-level functions and
/// variables; and the methods of the current type as `Type.name`. A leading underscore makes
/// a name private to its library.
fn dart_decl(line: &str, depth: i32, cls: &mut Option<String>) -> Option<(&'static str, String)> {
    if depth > 1 {
        return None;
    }
    let mut t = without_annotations(line.trim())?;
    if t.starts_with([':', ')', '.', '?', '}', ']']) {
        return None;
    }
    let public = |name: &str| !name.is_empty() && !name.starts_with('_');
    if depth == 0 {
        // `abstract interface class`, `base mixin class`, `final class`, `sealed class`.
        let mut head = t;
        while let Some(w) = head.split_whitespace().next().filter(|w| ["abstract", "base", "interface", "final", "sealed"].contains(w)) {
            head = head[w.len()..].trim_start();
        }
        const TYPES: [(&str, &str); 6] =
            [("mixin class ", "class"), ("class ", "class"), ("mixin ", "mixin"), ("enum ", "enum"), ("extension type ", "extension"), ("extension ", "extension")];
        if let Some((kind, rest)) = TYPES.iter().find_map(|(p, k)| head.strip_prefix(p).map(|r| (*k, r))) {
            let name = ident(rest.trim_start());
            // `extension on String` has no name of its own.
            if name == "on" && kind == "extension" {
                *cls = None;
                return None;
            }
            *cls = Some(name.to_string());
            return public(name).then(|| (kind, name.to_string()));
        }
        if let Some(r) = t.strip_prefix("typedef ") {
            // `typedef Json = Map<..>` and the older `typedef void Callback(int x)`.
            let head = &r[..r.find(['=', '(']).unwrap_or(r.len())];
            let name = ident(head.split_whitespace().last()?);
            return public(name).then(|| ("type", name.to_string()));
        }
    }
    while let Some(w) = t.split_whitespace().next().filter(|w| ["static", "external", "late", "covariant", "abstract"].contains(w)) {
        t = t[w.len()..].trim_start();
    }
    let code = t.split("//").next().unwrap_or(t).trim_end();
    let before_eq = &code[..code.find('=').unwrap_or(code.len())];
    let open = before_eq.find('(');
    if depth == 0 && open.is_none() {
        // `final price = Price(1);`, `const kLimit = 20;`, `var count;`
        if !["final ", "const ", "var "].iter().any(|k| code.starts_with(k)) {
            return None;
        }
        let name = ident(before_eq.trim_end().trim_end_matches(';').split_whitespace().last()?);
        return public(name).then(|| ("const", name.to_string()));
    }
    // `ReturnType name(params) {`, `name(params) => expr;`: the word before the parenthesis.
    let head = &code[..open?];
    let last = head.split_whitespace().last()?;
    let name = ident(last);
    const NOT_NAMES: [&str; 13] = ["if", "for", "while", "switch", "return", "assert", "catch", "super", "this", "Function", "factory", "operator", "await"];
    if name.len() != last.len() || NOT_NAMES.contains(&name) || head.split_whitespace().any(|w| w == "factory" || w == "operator") {
        return None;
    }
    // Enum values with arguments (`active(1),`) are not methods.
    if code.ends_with(',') || !public(name) {
        return None;
    }
    match (depth, cls.as_deref()) {
        (0, _) => Some(("fn", name.to_string())),
        // A constructor is not a method.
        (_, Some(owner)) if owner != name => Some(("method", format!("{owner}.{name}"))),
        _ => None,
    }
}

/// Scala (brace syntax): classes, case classes, objects, traits, enums and type aliases;
/// top-level `def`/`val`; and the `def`s of the current type as `Type.name`.
fn scala_decl(line: &str, depth: i32, cls: &mut Option<String>) -> Option<(&'static str, String)> {
    if depth > 1 {
        return None;
    }
    let mut t = without_annotations(line.trim())?;
    const MODS: [&str; 13] =
        ["private", "protected", "final", "sealed", "abstract", "implicit", "lazy", "override", "inline", "opaque", "transparent", "open", "infix"];
    let mut private = false;
    loop {
        let w = t.split_whitespace().next().unwrap_or("");
        // `private[shop]` is visible to the package: not private here.
        let scoped = w.starts_with("private[") || w.starts_with("protected[");
        if !MODS.contains(&w) && !scoped {
            break;
        }
        private |= matches!(w, "private" | "protected");
        t = t[w.len()..].trim_start();
    }
    const TYPES: [(&str, &str); 7] = [
        ("case class ", "class"),
        ("case object ", "object"),
        ("class ", "class"),
        ("object ", "object"),
        ("trait ", "trait"),
        ("enum ", "enum"),
        ("type ", "type"),
    ];
    if let Some((kind, rest)) = TYPES.iter().find_map(|(p, k)| t.strip_prefix(p).map(|r| (*k, r))) {
        let name = ident(rest.trim_start());
        if depth > 0 || name.is_empty() {
            return None;
        }
        if kind != "type" {
            *cls = Some(name.to_string());
        }
        return (!private).then(|| (kind, name.to_string()));
    }
    if private {
        return None;
    }
    if let Some(r) = t.strip_prefix("def ") {
        let name = ident(r.trim_start());
        if name.is_empty() {
            return None;
        }
        return match (depth, cls.as_deref()) {
            (0, _) => Some(("fn", name.to_string())),
            (_, Some(owner)) => Some(("method", format!("{owner}.{name}"))),
            _ => None,
        };
    }
    if depth > 0 {
        return None;
    }
    let name = ident(t.strip_prefix("val ").or_else(|| t.strip_prefix("var "))?.trim_start());
    (!name.is_empty()).then(|| ("const", name.to_string()))
}

/// Elixir: modules (by their last name: `Shop.Pricing` → `Pricing`), and their public
/// functions, macros, delegates and guards as `Module.name`. `defp` and friends are private.
/// Scopes close at the `end` aligned with them, as `mix format` writes it.
fn ex_decl(line: &str, scope: &mut Vec<RbScope>) -> Option<(&'static str, String)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    let ind = indent(line);
    while scope.last().is_some_and(|s| s.indent > ind) {
        scope.pop();
    }
    if t == "end" {
        if scope.last().is_some_and(|s| s.indent == ind) {
            scope.pop();
        }
        return None;
    }
    if let Some(r) = t.strip_prefix("defmodule ") {
        let full = r.split(|c: char| c.is_whitespace() || c == ',').next()?;
        let name = full.rsplit('.').next()?.to_string();
        if !t.contains(", do:") {
            scope.push(RbScope { indent: ind, name: name.clone(), private: false });
        }
        return (!name.is_empty()).then_some(("module", name));
    }
    let r = ["def ", "defmacro ", "defdelegate ", "defguard "].iter().find_map(|k| t.strip_prefix(k))?.trim_start();
    let base = ident(r);
    if base.is_empty() || base == "unquote" {
        return None;
    }
    // `valid?`, `save!`.
    let name = match r[base.len()..].chars().next() {
        Some(c @ ('?' | '!')) => format!("{base}{c}"),
        _ => base.to_string(),
    };
    match scope.last() {
        Some(s) => Some(("fn", format!("{}.{name}", s.name))),
        None => Some(("fn", name)),
    }
}

/// An open Ruby `class`/`module`: its indentation, name, and whether a bare `private` or
/// `protected` has been seen in it.
struct RbScope {
    indent: usize,
    name: String,
    private: bool,
}

/// Ruby: classes and modules, and methods as `Class.method` (`def self.x` too) unless after a
/// bare `private`/`protected` or written `private def`. Scopes close at the `end` aligned
/// with them, as Ruby style has it.
fn rb_decl(line: &str, scope: &mut Vec<RbScope>) -> Option<(&'static str, String)> {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return None;
    }
    let ind = indent(line);
    while scope.last().is_some_and(|s| s.indent > ind) {
        scope.pop();
    }
    if t == "end" || t.starts_with("end ") || t.starts_with("end.") {
        if scope.last().is_some_and(|s| s.indent == ind) {
            scope.pop();
        }
        return None;
    }
    for (kw, kind) in [("class ", "class"), ("module ", "module")] {
        if let Some(r) = t.strip_prefix(kw) {
            if r.trim_start().starts_with("<<") {
                return None;
            }
            let full = r.split(|c: char| c.is_whitespace() || c == '<' || c == ';').next()?;
            let name = full.rsplit("::").next()?.to_string();
            if !t.ends_with(" end") && !t.ends_with(";end") {
                scope.push(RbScope { indent: ind, name: name.clone(), private: false });
            }
            return (!name.is_empty()).then_some((kind, name));
        }
    }
    match t {
        "private" | "protected" => {
            if let Some(s) = scope.last_mut() {
                s.private = true;
            }
            return None;
        }
        "public" => {
            if let Some(s) = scope.last_mut() {
                s.private = false;
            }
            return None;
        }
        _ => {}
    }
    let (inline_private, t) = match t.strip_prefix("private ").or_else(|| t.strip_prefix("protected ")) {
        Some(r) => (true, r.trim_start()),
        None => (false, t),
    };
    let r = t.strip_prefix("def ")?.trim_start();
    let (singleton, r) = match r.strip_prefix("self.") {
        Some(x) => (true, x),
        None => (false, r),
    };
    let base = ident(r);
    // `valid?`, `save!`, setters `name=(v)`.
    let name = match r[base.len()..].chars().next() {
        Some(c @ ('?' | '!')) => format!("{base}{c}"),
        Some('=') if r[base.len() + 1..].starts_with('(') => format!("{base}="),
        _ => base.to_string(),
    };
    if base.is_empty() || base == "initialize" {
        return None;
    }
    match scope.last() {
        Some(s) if (s.private && !singleton) || inline_private => None,
        Some(s) => Some(("method", format!("{}.{name}", s.name))),
        None => Some(("fn", name)),
    }
}

// ---------------------------------------------------------------- extents

/// Strips string contents and comments so brackets can be counted.
#[derive(Default)]
struct Lex {
    block: bool,
    tmpl: bool,
}

impl Lex {
    /// Works on bytes: every character it tests is ASCII, and an ASCII byte never occurs inside
    /// a multi-byte UTF-8 character, so other bytes are copied or skipped as they are.
    fn code(&mut self, lang: Lang, line: &str) -> String {
        let cs = line.as_bytes();
        let mut out: Vec<u8> = Vec::with_capacity(cs.len());
        let mut i = 0;
        while i < cs.len() {
            let c = cs[i];
            let next = cs.get(i + 1).copied();
            if self.block {
                if c == b'*' && next == Some(b'/') {
                    self.block = false;
                    i += 1;
                }
                i += 1;
                continue;
            }
            if self.tmpl {
                if c == b'\\' {
                    i += 1;
                } else if c == b'`' {
                    self.tmpl = false;
                    out.extend_from_slice(b"``");
                }
                i += 1;
                continue;
            }
            match c {
                b'/' if lang != Lang::Py && next == Some(b'/') => break,
                b'/' if lang != Lang::Py && next == Some(b'*') => {
                    self.block = true;
                    i += 1;
                }
                b'#' if matches!(lang, Lang::Py | Lang::Rb | Lang::Ex) => break,
                // PHP: `#` comments, but `#[Attribute]` is code.
                b'#' if lang == Lang::Php && next != Some(b'[') => break,
                b'`' if matches!(lang, Lang::Ts | Lang::Go) => self.tmpl = true,
                // Rust: a quote is a lifetime unless it closes a one-char literal.
                b'\'' if lang == Lang::Rs => {
                    let width = match next {
                        Some(b) if b >= 0xF0 => 4,
                        Some(b) if b >= 0xE0 => 3,
                        Some(b) if b >= 0xC0 => 2,
                        _ => 1,
                    };
                    if cs.get(i + 1 + width) == Some(&b'\'') {
                        i += 1 + width;
                    } else {
                        out.push(c);
                    }
                }
                b'"' | b'\'' => {
                    i += 1;
                    while i < cs.len() && cs[i] != c {
                        if cs[i] == b'\\' {
                            i += 1;
                        }
                        i += 1;
                    }
                    out.extend_from_slice(b"\"\"");
                }
                _ => out.push(c),
            }
            i += 1;
        }
        // Only whole ASCII-delimited runs were dropped, so this is still UTF-8.
        String::from_utf8(out).unwrap_or_default()
    }
}

/// The declaration header (signature) starting at line `i` and the last line of its body.
fn extent(lang: Lang, lines: &[&str], i: usize) -> (String, usize) {
    let norm = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut lex = Lex::default();
    let mut sig = String::new();
    let mut par = 0i32;
    let last = lines.len().min(i + 5000) - 1;

    if matches!(lang, Lang::Rb | Lang::Ex) {
        // The header runs to the end of its parameter list; the body to the aligned `end`.
        let mut head_end = i;
        for (j, line) in lines.iter().enumerate().take(last + 1).skip(i) {
            head_end = j;
            for c in lex.code(lang, line).chars() {
                par += (c == '(') as i32 - (c == ')') as i32;
                sig.push(c);
            }
            if par <= 0 {
                break;
            }
            sig.push(' ');
        }
        let ind = indent(lines[i]);
        if lang == Lang::Ex {
            // `def f(x), do: x` (the `do:` may sit on the next lines), or `def f(x) do … end`.
            let keyword = sig.contains(", do:") || sig.trim_end().ends_with(',');
            let head = sig.split(", do:").next().unwrap_or(&sig).trim_end().trim_end_matches(',');
            let head = head.strip_suffix(" do").unwrap_or(head).to_string();
            let block = lines[head_end].trim_end().ends_with(" do") || lines[head_end].trim() == "do";
            let end = if block {
                (head_end + 1..=last).find(|&j| indent(lines[j]) == ind && lines[j].trim() == "end").unwrap_or(last)
            } else if keyword {
                (head_end + 1..=last).take_while(|&j| indent(lines[j]) > ind && !lines[j].trim().is_empty()).last().unwrap_or(head_end)
            } else {
                head_end
            };
            return (norm(&head), end);
        }
        let sig = sig.trim_end().trim_end_matches("; end").trim_end_matches(";end").to_string();
        let one_line = lines[i].trim_end().ends_with(" end") || without_expr_body(&sig).len() < sig.len();
        let end = if one_line {
            head_end
        } else {
            (head_end + 1..=last)
                .find(|&j| indent(lines[j]) == ind && lines[j].trim_start().starts_with("end") && !lines[j].trim().is_empty())
                .unwrap_or(last)
        };
        return (norm(&sig), end);
    }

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

/// `from a.b import c` yields `a.b` and `a.b.c` (c may be a submodule). `deferred` gets the ones
/// that no line imports when the module loads.
fn py_imports(lines: &[&str], deferred: &mut Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    let mut at_load = BTreeSet::new();
    for (i, l) in lines.iter().enumerate() {
        let before = out.len();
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
        if out.len() > before && !py_deferred(lines, i) {
            at_load.extend(out[before..].iter().cloned());
        }
    }
    out.sort();
    out.dedup();
    *deferred = out.iter().filter(|s| !at_load.contains(*s)).cloned().collect();
    out
}

/// Whether line `i` is in a function body or under `if TYPE_CHECKING:`, where an import does not
/// run when the module loads. It climbs the less-indented lines above, so a signature that ends
/// on a line of its own (`):`) hides its `def` and the import counts as running: the safe side.
fn py_deferred(lines: &[&str], i: usize) -> bool {
    let indent = |l: &str| l.len() - l.trim_start().len();
    let mut level = indent(lines[i]);
    for l in lines[..i].iter().rev() {
        if level == 0 {
            break;
        }
        let t = l.trim_start();
        if t.is_empty() || t.starts_with('#') || indent(l) >= level {
            continue;
        }
        level = indent(l);
        if ["def ", "async def ", "if TYPE_CHECKING", "if typing.TYPE_CHECKING"].iter().any(|p| t.starts_with(p)) {
            return true;
        }
    }
    false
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

/// `import a.b.C`, `import static a.b.C.m;`, `import a.b.*`, `import a.b.C as D`, plus
/// `pkg::<package>` for the classes of the same package, which need no import.
fn jvm_imports(lines: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for l in lines {
        let t = l.trim();
        if let Some(r) = t.strip_prefix("package ") {
            out.push(format!("pkg::{}", r.trim_end_matches(';').trim()));
        } else if let Some(r) = t.strip_prefix("import ") {
            let r = r.strip_prefix("static ").unwrap_or(r);
            let spec = r.split(" as ").next().unwrap_or(r).trim().trim_end_matches(';').trim();
            // Scala: `a.b.{C, D => E}` names several members, `a.b._` the whole package.
            if let Some((pkg, list)) = spec.split_once(".{") {
                for item in list.trim_end_matches('}').split(',') {
                    let name = item.split("=>").next().unwrap_or(item).trim();
                    if !name.is_empty() {
                        out.push(format!("{pkg}.{}", if name == "_" { "*" } else { name }));
                    }
                }
            } else if let Some(pkg) = spec.strip_suffix("._") {
                out.push(format!("{pkg}.*"));
            } else if !spec.is_empty() {
                out.push(spec.to_string());
            }
        }
    }
    if !out.iter().any(|i| i.starts_with("pkg::")) {
        out.push("pkg::".to_string());
    }
    out.sort();
    out.dedup();
    out
}

/// Dart `import`, `export` and `part` URIs, except the SDK's `dart:` libraries.
fn dart_imports(lines: &[&str]) -> Vec<String> {
    let mut out: Vec<String> = lines
        .iter()
        .filter_map(|l| {
            let t = l.trim_start();
            let r = ["import ", "export ", "part "].iter().find_map(|k| t.strip_prefix(k))?.trim_start();
            let q = r.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
            let spec = &r[1..1 + r[1..].find(q)?];
            (!spec.starts_with("dart:")).then(|| spec.to_string())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}

/// `use A\B\C;`, `use A\B\{C, D as E};`, `use function A\f;`, plus `ns::<namespace>` for the
/// file's own namespace, whose classes need no `use`. Closure `use ($x)` is not an import.
fn php_imports(lines: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for l in lines {
        let t = l.trim();
        if let Some(r) = t.strip_prefix("namespace ") {
            out.push(format!("ns::{}", r.trim_end_matches(['{', ';', ' ']).trim()));
        } else if let Some(r) = t.strip_prefix("use ") {
            if !t.ends_with(';') || r.starts_with('(') {
                continue;
            }
            let r = r.strip_prefix("function ").or_else(|| r.strip_prefix("const ")).unwrap_or(r).trim_end_matches(';');
            let mut push = |spec: &str| {
                let spec = spec.split(" as ").next().unwrap_or(spec).trim().trim_start_matches('\\');
                if !spec.is_empty() {
                    out.push(spec.to_string());
                }
            };
            match (r.find('{'), r.rfind('}')) {
                (Some(open), Some(close)) if open < close => {
                    let prefix = &r[..open];
                    for part in r[open + 1..close].split(',') {
                        push(&format!("{prefix}{}", part.trim()));
                    }
                }
                _ => r.split(',').for_each(&mut push),
            }
        }
    }
    if !out.iter().any(|i| i.starts_with("ns::")) {
        out.push("ns::".to_string());
    }
    out.sort();
    out.dedup();
    out
}

/// `require_relative 'x'` (relative to the file), `require 'x'` (a load path such as `lib/`),
/// and `autoload::`: Rails/Zeitwerk load constants by name, so any file may use any class.
fn rb_imports(lines: &[&str]) -> Vec<String> {
    let mut out = vec!["autoload::".to_string()];
    for l in lines {
        let t = l.trim();
        let (kind, rest) = if let Some(r) = t.strip_prefix("require_relative") {
            ("rel::", r)
        } else if let Some(r) = t.strip_prefix("require") {
            ("", r)
        } else {
            continue;
        };
        let rest = rest.trim_start().trim_start_matches('(').trim_start();
        let Some(q) = rest.chars().next().filter(|c| matches!(c, '\'' | '"')) else { continue };
        if let Some(end) = rest[1..].find(q) {
            out.push(format!("{kind}{}", &rest[1..1 + end]));
        }
    }
    out.sort();
    out.dedup();
    out
}

/// `using A.B;`, `global using`, `using static A.B.C;`, `using X = A.B.C;`, plus `ns::<namespace>`
/// for the file's own namespace, whose types need no `using`.
fn cs_imports(lines: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for l in lines {
        let t = l.trim();
        let t = t.strip_prefix("global ").unwrap_or(t);
        if let Some(r) = t.strip_prefix("namespace ") {
            out.push(format!("ns::{}", ident_path(r)));
        } else if let Some(r) = t.strip_prefix("using ") {
            // Not `using (var x = ...)` or `using var x = ...` statements.
            if !t.ends_with(';') || r.contains('(') || r.starts_with("var ") {
                continue;
            }
            let r = r.strip_prefix("static ").unwrap_or(r);
            let r = r.split_once('=').map_or(r, |(_, target)| target);
            let spec = ident_path(r.trim());
            if !spec.is_empty() {
                out.push(spec.to_string());
            }
        }
    }
    if !out.iter().any(|i| i.starts_with("ns::")) {
        out.push("ns::".to_string());
    }
    out.sort();
    out.dedup();
    out
}

/// The dotted name at the start of `s`: `A.B.C` in `A.B.C;` or `A.B {`.
fn ident_path(s: &str) -> &str {
    let end = s.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).unwrap_or(s.len());
    &s[..end]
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
            out.push(Route { method, path: line[start..start + end].to_string(), line: i + 1, handler: String::new() });
        }
    }
    out
}

/// Spring (`@GetMapping`, `@RequestMapping`), JAX-RS (`@GET` + `@Path`) and Ktor (`get("/x") {`).
/// A class-level `@RequestMapping`/`@Path` (written at column 0) prefixes the member paths.
fn jvm_routes(lines: &[&str]) -> Vec<Route> {
    let quoted = |s: &str| {
        let a = s.find('"')?;
        let b = s[a + 1..].find('"')?;
        Some(s[a + 1..a + 1 + b].to_string())
    };
    let join = |prefix: &str, p: &str| {
        let p = format!("{}/{}", prefix.trim_end_matches('/'), p.trim_start_matches('/'));
        if p.len() > 1 { p.trim_end_matches('/').to_string() } else { p }
    };
    let mut prefix = String::new();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        let top = t.len() == line.len();
        if top && (t.starts_with("@RequestMapping") || t.starts_with("@Path(")) {
            prefix = quoted(t).unwrap_or_default();
            continue;
        }
        let spring = ["Get", "Post", "Put", "Patch", "Delete", "Request"].iter().find_map(|v| {
            let r = t.strip_prefix('@')?.strip_prefix(v)?.strip_prefix("Mapping")?;
            (!r.starts_with(|c: char| c.is_alphanumeric())).then_some((*v, r))
        });
        let route = if let Some((verb, args)) = spring {
            let method = match verb {
                "Request" => VERBS
                    .iter()
                    .map(|v| v.to_ascii_uppercase())
                    .find(|v| args.contains(&format!("RequestMethod.{v}")))
                    .unwrap_or_else(|| "ANY".to_string()),
                v => v.to_ascii_uppercase(),
            };
            Some((method, quoted(args).unwrap_or_default()))
        } else if let Some(v) = VERBS.iter().map(|v| v.to_ascii_uppercase()).find(|v| t.strip_prefix('@').and_then(|r| r.strip_prefix(v.as_str())).is_some_and(|r| !r.starts_with(|c: char| c.is_alphanumeric() || c == '('))) {
            // JAX-RS: the path is a nearby `@Path("...")`, or only the class prefix.
            let near = lines[i.saturating_sub(3)..(i + 4).min(lines.len())].iter().filter(|l| l.starts_with(char::is_whitespace));
            Some((v, near.filter_map(|l| l.trim().strip_prefix("@Path(").and_then(quoted)).next().unwrap_or_default()))
        } else {
            // Ktor routing DSL.
            VERBS.iter().find_map(|v| t.strip_prefix(v)?.strip_prefix("(\"/").map(|_| (v.to_ascii_uppercase(), quoted(t).unwrap_or_default())))
        };
        if let Some((method, path)) = route {
            out.push(Route { method, path: join(&prefix, &path), line: i + 1, handler: String::new() });
        }
    }
    out
}

/// ASP.NET: `[HttpGet("x")]` on controller actions, under a class `[Route("api/[controller]")]`,
/// and minimal APIs `app.MapGet("/x", ...)`.
fn cs_routes(lines: &[&str]) -> Vec<Route> {
    let quoted = |s: &str| {
        let a = s.find('"')?;
        let b = s[a + 1..].find('"')?;
        Some(s[a + 1..a + 1 + b].to_string())
    };
    let mut prefix = String::new();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if t.starts_with("[Route(") {
            // A class-level route sits above a class declaration, before any member.
            let next_decl = lines[i + 1..].iter().map(|l| l.trim()).find(|l| !l.is_empty() && !l.starts_with('['));
            if let Some(at) = next_decl.and_then(|d| d.find("class ").map(|at| &d[at + 6..])) {
                let class = ident(at.trim_start());
                prefix = quoted(t).unwrap_or_default().replace("[controller]", class.strip_suffix("Controller").unwrap_or(class));
            }
            continue;
        }
        let verb = ["Get", "Post", "Put", "Patch", "Delete"].iter().find_map(|v| {
            if let Some(r) = t.strip_prefix("[Http").and_then(|r| r.strip_prefix(v)) {
                return (!r.starts_with(|c: char| c.is_alphanumeric())).then(|| (v.to_ascii_uppercase(), quoted(r.split(']').next().unwrap_or("")).unwrap_or_default(), true));
            }
            let at = t.find(&format!(".Map{v}("))?;
            let args = &t[at + 5 + v.len()..];
            args.trim_start().starts_with('"').then(|| (v.to_ascii_uppercase(), quoted(args).unwrap_or_default(), false))
        });
        if let Some((method, path, attr)) = verb {
            let path = if attr && !path.starts_with('/') && !path.starts_with("~/") {
                format!("{}/{}", prefix.trim_end_matches('/'), path)
            } else {
                path.trim_start_matches('~').to_string()
            };
            let path = format!("/{}", path.trim_start_matches('/').trim_end_matches('/'));
            out.push(Route { method, path, line: i + 1, handler: String::new() });
        }
    }
    out
}

/// Laravel `Route::post('/x', ...)` (and `Route::match`/`any`). Symfony `#[Route]` attributes
/// are found by the generic scan.
fn php_routes(lines: &[&str]) -> Vec<Route> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        for (at, _) in line.match_indices("Route::") {
            let rest = &line[at + 7..];
            let word = ident(rest);
            let method = match word {
                "any" | "match" => "ANY".to_string(),
                w if VERBS.contains(&w) => w.to_ascii_uppercase(),
                _ => continue,
            };
            let args = rest[word.len()..].trim_start().strip_prefix('(').unwrap_or("");
            // `Route::match(['get', 'post'], '/x', ...)`: the path is the first string after the list.
            let args = if word == "match" { args.split_once(']').map_or("", |(_, r)| r.trim_start_matches([',', ' '])) } else { args };
            let Some(q) = args.chars().next().filter(|c| matches!(c, '\'' | '"')) else { continue };
            let Some(end) = args[1..].find(q) else { continue };
            out.push(Route { method, path: format!("/{}", args[1..1 + end].trim_start_matches('/')), line: i + 1, handler: String::new() });
        }
    }
    out
}

/// Rails `config/routes.rb` (`get 'x', to: 'c#a'`, inside `namespace :admin do`/`scope 'v1' do`)
/// and Sinatra (`post '/x' do`). `resources` expands to many routes and is not listed.
/// A `do` block of a Rails routes file.
enum RbBlock {
    /// `namespace :admin do` adds a URL segment and a controller module; `scope '/v1' do` only
    /// the segment; `scope module: :api do` only the module.
    Scope { path: String, module: String },
    /// `resources :photos do`: the URL of the collection (`photos`), of one member
    /// (`photos/:id`) and the prefix of what is nested in one (`photos/:photo_id`).
    Resource { controller: String, collection: String, member: String, nested: String },
    Member,
    Collection,
}

/// Rails `config/routes.rb` (and Sinatra-style `get '/x' do`): verb routes, `resources` and
/// `resource` with `only:`/`except:`, `member do`/`collection do`, nesting, `namespace`, `scope`.
fn rb_routes(lines: &[&str]) -> Vec<Route> {
    let mut stack: Vec<(usize, RbBlock)> = Vec::new();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let ind = indent(line);
        while stack.last().is_some_and(|(p, _)| *p >= ind) {
            stack.pop();
        }
        let opens = t.ends_with(" do") || t.contains(" do |");
        let word = ident(t);
        let rest = t[word.len()..].trim_start().trim_start_matches('(').trim_start();
        let first_string = |s: &str| {
            let q = s.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
            s[1..].find(q).map(|e| s[1..1 + e].to_string())
        };
        // `key: 'value'` or `key: :value`.
        let option = |key: &str| {
            let v = rest.split(key).nth(1)?.trim_start();
            first_string(v).or_else(|| v.strip_prefix(':').map(|r| ident(r).to_string()))
        };
        // `on: :member` on the line itself stands for an enclosing `member do`.
        let on = option("on: ").map(|o| o == "member");
        // URL segments, controller modules and the enclosing resource's controller.
        let (mut segs, mut modules, mut controller) = (Vec::new(), Vec::new(), None);
        for (k, (_, b)) in stack.iter().enumerate() {
            match b {
                RbBlock::Scope { path, module } => {
                    segs.push(path.clone());
                    modules.push(module.clone());
                }
                RbBlock::Resource { controller: c, collection, member, nested } => {
                    let inner = match stack.get(k + 1) {
                        Some((_, RbBlock::Member)) => Some(true),
                        Some((_, RbBlock::Collection)) => Some(false),
                        Some(_) => None,
                        None => on,
                    };
                    segs.push(match inner {
                        Some(true) => member.clone(),
                        Some(false) => collection.clone(),
                        None => nested.clone(),
                    });
                    controller = Some(c.clone());
                }
                RbBlock::Member | RbBlock::Collection => {}
            }
        }
        let url = |tail: &str| {
            let parts: Vec<&str> = segs.iter().map(|p| p.trim_matches('/')).chain([tail.trim_matches('/')]).filter(|p| !p.is_empty()).collect();
            format!("/{}", parts.join("/")).replace("//", "/")
        };
        let handler = |controller: &str, action: &str| {
            let parts: Vec<&str> = modules.iter().map(String::as_str).chain([controller]).filter(|p| !p.is_empty()).collect();
            format!("{}#{action}", parts.join("/"))
        };
        match word {
            "namespace" | "scope" if opens => {
                let seg = rest.strip_prefix(':').map(|r| ident(r).to_string()).or_else(|| first_string(rest)).unwrap_or_default();
                let module = if word == "namespace" { seg.clone() } else { option("module: ").unwrap_or_default() };
                stack.push((ind, RbBlock::Scope { path: seg, module }));
            }
            "member" if opens => stack.push((ind, RbBlock::Member)),
            "collection" if opens => stack.push((ind, RbBlock::Collection)),
            "resources" | "resource" => {
                let plural = word == "resources";
                let list = |key: &str| -> Option<Vec<&str>> {
                    let v = rest.split(key).nth(1)?.trim_start();
                    let v = v.strip_prefix("%i").or_else(|| v.strip_prefix("%w")).unwrap_or(v);
                    let end = if v.starts_with('[') { v.find(']') } else { v.find(',') }.unwrap_or(v.len());
                    Some(v[..end].split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty() && *w != "do").collect())
                };
                let (only, except) = (list("only: "), list("except: "));
                let names: Vec<&str> = rest.split(',').map(str::trim).map_while(|p| p.strip_prefix(':')).map(ident).collect();
                for name in &names {
                    // `resource :profile` is served by ProfilesController.
                    let ctrl = option("controller: ").unwrap_or_else(|| if plural { name.to_string() } else { rb_plural(name) });
                    let actions: [(&str, &str, &str); 7] = if plural {
                        [("index", "GET", ""), ("create", "POST", ""), ("new", "GET", "new"), ("edit", "GET", ":id/edit"), ("show", "GET", ":id"), ("update", "PATCH", ":id"), ("destroy", "DELETE", ":id")]
                    } else {
                        [("show", "GET", ""), ("create", "POST", ""), ("new", "GET", "new"), ("edit", "GET", "edit"), ("update", "PATCH", ""), ("destroy", "DELETE", ""), ("", "", "")]
                    };
                    for (action, method, tail) in actions {
                        let kept = only.as_ref().is_none_or(|o| o.contains(&action)) && !except.as_ref().is_some_and(|e| e.contains(&action));
                        if !action.is_empty() && kept {
                            out.push(Route { method: method.to_string(), path: url(&format!("{name}/{tail}")), line: i + 1, handler: handler(&ctrl, action) });
                        }
                    }
                    if opens && names.len() == 1 {
                        let one = name.strip_suffix("ies").map(|s| format!("{s}y")).unwrap_or_else(|| name.strip_suffix('s').unwrap_or(name).to_string());
                        let (member, nested) = if plural { (format!("{name}/:id"), format!("{name}/:{one}_id")) } else { (name.to_string(), name.to_string()) };
                        stack.push((ind, RbBlock::Resource { controller: ctrl, collection: name.to_string(), member, nested }));
                    }
                }
            }
            _ => {
                let method = match word {
                    "match" => "ANY".to_string(),
                    w if VERBS.contains(&w) => w.to_ascii_uppercase(),
                    _ => continue,
                };
                // `get 'photos/:id'`, or inside a resource `get :preview`.
                let Some(path) = first_string(rest).or_else(|| rest.strip_prefix(':').filter(|_| controller.is_some()).map(|r| ident(r).to_string())) else { continue };
                let target = ["to: ", "=> "].iter().find_map(|k| first_string(rest.split(k).nth(1)?.trim_start())).filter(|t| t.contains('#'));
                let handler = match (target, &controller) {
                    (Some(t), _) => t.split_once('#').map(|(c, a)| handler(c, a)).unwrap_or_default(),
                    (None, Some(c)) => handler(c, ident(path.rsplit('/').next().unwrap_or(""))),
                    (None, None) => String::new(),
                };
                out.push(Route { method, path: url(&path), line: i + 1, handler });
            }
        }
    }
    out
}

/// `profile` → `profiles`, `category` → `categories`.
fn rb_plural(name: &str) -> String {
    match name.strip_suffix('y') {
        Some(stem) if !stem.ends_with(['a', 'e', 'i', 'o', 'u']) => format!("{stem}ies"),
        _ if name.ends_with('s') => name.to_string(),
        _ => format!("{name}s"),
    }
}

/// Phoenix and Plug routers: `get "/orders", OrderController, :index`, `live`, `forward`,
/// `resources "/orders", OrderController` (with `only:`/`except:`), inside `scope "/api" do`.
fn ex_routes(lines: &[&str]) -> Vec<Route> {
    let mut scopes: Vec<(usize, String)> = Vec::new();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let ind = indent(line);
        while scopes.last().is_some_and(|(p, _)| *p >= ind) {
            scopes.pop();
        }
        let word = ident(t);
        let rest = t[word.len()..].trim_start().trim_start_matches('(').trim_start();
        let string = |s: &str| s.strip_prefix('"').and_then(|r| r.find('"').map(|e| r[..e].to_string()));
        let opens = t.ends_with(" do");
        if word == "scope" && opens {
            let seg = string(rest).or_else(|| string(rest.split("path: ").nth(1)?)).unwrap_or_default();
            scopes.push((ind, seg));
            continue;
        }
        let Some(path) = string(rest).filter(|p| p.starts_with('/')) else { continue };
        let url = |tail: &str| {
            let parts: Vec<&str> = scopes.iter().map(|(_, p)| p.trim_matches('/')).chain([tail.trim_matches('/')]).filter(|p| !p.is_empty()).collect();
            format!("/{}", parts.join("/"))
        };
        let mut add = |method: &str, tail: &str| out.push(Route { method: method.to_string(), path: url(tail), line: i + 1, handler: String::new() });
        match word {
            "resources" => {
                let list = |key: &str| -> Option<Vec<&str>> {
                    let v = rest.split(key).nth(1)?.trim_start();
                    let end = if v.starts_with('[') { v.find(']') } else { v.find(',') }.unwrap_or(v.len());
                    Some(v[..end].split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty() && *w != "do").collect())
                };
                let (only, except) = (list("only: "), list("except: "));
                let actions = [("index", "GET", ""), ("create", "POST", ""), ("new", "GET", "new"), ("edit", "GET", ":id/edit"), ("show", "GET", ":id"), ("update", "PATCH", ":id"), ("delete", "DELETE", ":id")];
                for (action, method, tail) in actions {
                    if only.as_ref().is_none_or(|o| o.contains(&action)) && !except.as_ref().is_some_and(|e| e.contains(&action)) {
                        add(method, &format!("{path}/{tail}"));
                    }
                }
                if opens {
                    scopes.push((ind, format!("{path}/:id")));
                }
            }
            "live" => add("GET", &path),
            "forward" | "match" => add("ANY", &path),
            w if VERBS.contains(&w) => add(&w.to_ascii_uppercase(), &path),
            _ => {}
        }
    }
    out
}

/// http4s: `case GET -> Root / "orders" / IntVar(id) =>`.
fn scala_routes(lines: &[&str]) -> Vec<Route> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let Some(r) = line.trim_start().strip_prefix("case ") else { continue };
        let verb = ident(r);
        if verb.is_empty() || verb != verb.to_ascii_uppercase() || !VERBS.contains(&verb.to_ascii_lowercase().as_str()) {
            continue;
        }
        let Some(rest) = r[verb.len()..].trim_start().strip_prefix("->") else { continue };
        // Up to the arrow, an `as user` binding or a `:? Query(q)` matcher.
        let pattern = ["=>", " as ", ":?", " if "].iter().fold(rest, |p, cut| p.split(cut).next().unwrap_or(p));
        let segs: Vec<String> = pattern
            .split('/')
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "Root")
            .map(|s| match s.strip_prefix('"').and_then(|x| x.strip_suffix('"')) {
                Some(text) => text.to_string(),
                // `IntVar(id)`, `UUIDVar(id)` or a bare `id`.
                None => format!(":{}", ident(s.rsplit('(').next().unwrap_or(s))),
            })
            .collect();
        out.push(Route { method: verb.to_string(), path: format!("/{}", segs.join("/")), line: i + 1, handler: String::new() });
    }
    out
}

/// Vapor: `app.get("orders", ":id") { req in`, `routes.post("orders", use: create)`,
/// `app.on(.POST, "orders")`. Path components are separate string arguments.
fn swift_routes(lines: &[&str]) -> Vec<Route> {
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let t = line.trim_end();
        // A route takes a closure or a `use:` handler.
        if !(t.contains('{') || t.contains("use:")) {
            continue;
        }
        for (k, _) in t.match_indices('.') {
            let word = ident(&t[k + 1..]);
            let Some(mut args) = t[k + 1 + word.len()..].strip_prefix('(') else { continue };
            let method = if VERBS.contains(&word) {
                word.to_ascii_uppercase()
            } else if word == "on" {
                // `.on(.POST, "orders")`
                let Some(v) = args.trim_start().strip_prefix('.') else { continue };
                let verb = ident(v);
                args = v[verb.len()..].trim_start().trim_start_matches(',');
                verb.to_string()
            } else {
                continue;
            };
            if !VERBS.contains(&method.to_ascii_lowercase().as_str()) || CLIENTS.contains(&receiver(&t[..k]).to_ascii_lowercase().as_str()) {
                continue;
            }
            let mut segs = Vec::new();
            while let Some(r) = args.trim_start().strip_prefix('"') {
                let Some(end) = r.find('"') else { break };
                segs.push(r[..end].trim_matches('/'));
                args = r[end + 1..].trim_start().trim_start_matches(',');
            }
            // A URL is a client call, not a route.
            if segs.iter().any(|s| s.contains("://")) {
                continue;
            }
            out.push(Route { method, path: format!("/{}", segs.join("/")), line: i + 1, handler: String::new() });
            break;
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
        assert_eq!(p.routes, vec![Route { method: "POST".into(), path: "/users/:id".into(), line: 11, handler: String::new() }]);
    }

    #[test]
    fn python_imports_that_do_not_run_at_load_are_deferred() {
        let src = "import os\nfrom typing import TYPE_CHECKING\n\nif TYPE_CHECKING:\n    from app.types import Row\nelse:\n    from app.compat import Row\n\ntry:\n    import fast\nexcept ImportError:\n    fast = None\n\n\nclass Store:\n    import app.registry\n\n    def model(self):\n        # Avoids a cycle.\n        try:\n            from app.models import Session\n        except ImportError:\n            raise\n        import os\n\n        return Session\n\n\nasync def load(\n    key,\n):\n    from app.late import late\n";
        let p = parse(Lang::Py, "app/store.py", src);
        // In a function or for the type checker only. `os` is also imported at module level,
        // a class body and `try:` run at load, and a signature closed on its own line hides
        // its `def`, so `app.late` stays on the safe side.
        assert_eq!(p.deferred, vec!["app.models", "app.models.Session", "app.types", "app.types.Row"]);
        for runs in ["os", "fast", "app.registry", "app.compat", "app.late"] {
            assert!(p.imports.iter().any(|i| i == runs) && !p.deferred.iter().any(|i| i == runs), "{runs}");
        }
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
        assert_eq!(p.imports, vec!["example.com/shop/internal/db", "fmt", "pkg::"]);
        assert_eq!(names(&p), vec!["Server", "Server.Routes"]);
        assert_eq!(p.routes, vec![Route { method: "ANY".into(), path: "/orders".into(), line: 13, handler: String::new() }]);
    }

    #[test]
    fn java() {
        let src = "package com.shop.api;\n\nimport com.shop.pricing.PriceCalculator;\nimport static com.shop.util.Strings.slug;\nimport com.shop.model.*;\n\n\
            @RestController\n@RequestMapping(\"/api/orders\")\npublic class OrderController {\n    private final Repo repo;\n\n\
            public OrderController(Repo repo) {\n        this.repo = repo;\n    }\n\n    @PostMapping(\"/{id}/refund\")\n\
            public ResponseEntity<Order> refund(@PathVariable long id,\n                                        @RequestBody Req req) {\n\
            if (id > 0) { return ok(); }\n        return null;\n    }\n\n    @GetMapping\n    public List<Order> list() { return repo.all(); }\n\n\
            private void helper() {}\n    static int count = 0;\n}\n";
        let p = parse(Lang::Java, "src/main/java/com/shop/api/OrderController.java", src);
        assert_eq!(p.imports, vec!["com.shop.model.*", "com.shop.pricing.PriceCalculator", "com.shop.util.Strings.slug", "pkg::com.shop.api"]);
        assert_eq!(names(&p), vec!["OrderController", "OrderController.OrderController", "OrderController.refund", "OrderController.list"]);
        assert_eq!(p.symbols[2].sig, "public ResponseEntity<Order> refund(@PathVariable long id, @RequestBody Req req)");
        assert_eq!(short_params(&p.symbols[2].sig), "(id, req)");
        let routes: Vec<(String, String)> = p.routes.iter().map(|r| (r.method.clone(), r.path.clone())).collect();
        assert_eq!(routes, vec![("POST".into(), "/api/orders/{id}/refund".into()), ("GET".into(), "/api/orders".into())]);
    }

    #[test]
    fn kotlin() {
        let src = "package com.shop.util\n\nimport com.shop.model.Order as O\n\nfun slugify(s: String, sep: Char = '-'): String = s.lowercase()\n\
            fun <T> List<T>.second(): T = this[1]\nprivate fun hidden() = 1\nconst val MAX = 3\n\ndata class Money(val cents: Long) {\n\
            fun plus(o: Money) = Money(cents + o.cents)\n    private fun check() {}\n    companion object {\n        fun zero() = Money(0)\n    }\n}\n\n\
            fun Route.orders() {\n    get(\"/orders\") { call.respond(list()) }\n}\n";
        let p = parse(Lang::Kt, "src/main/kotlin/com/shop/util/Strings.kt", src);
        assert_eq!(p.imports, vec!["com.shop.model.Order", "pkg::com.shop.util"]);
        assert_eq!(names(&p), vec!["slugify", "second", "MAX", "Money", "Money.plus", "orders"]);
        assert_eq!(p.symbols[0].sig, "fun slugify(s: String, sep: Char = \"\"): String");
        assert_eq!(short_params(&p.symbols[0].sig), "(s, sep)");
        assert_eq!(p.routes, vec![Route { method: "GET".into(), path: "/orders".into(), line: 19, handler: String::new() }]);
    }

    #[test]
    fn csharp() {
        let src = "using System;\nusing Shop.Pricing;\nusing static Shop.Util.Strings;\nusing Money = Shop.Model.Money;\n\n\
            namespace Shop.Api\n{\n    [ApiController]\n    [Route(\"api/[controller]\")]\n    public class OrdersController : ControllerBase\n    {\n\
            private readonly IRepo _repo;\n        public int Count { get; set; }\n\n        [HttpPost(\"{id}/refund\")]\n\
            public async Task<IActionResult> Refund(int id,\n            [FromBody] RefundRequest req)\n        {\n\
            using (var tx = _repo.Begin()) { }\n            return Ok();\n        }\n\n        [HttpGet]\n        public int Total(int a = 1) => a * 2;\n\n\
            void Helper() { }\n    }\n\n    internal record struct Point(int X, int Y);\n}\n";
        let p = parse(Lang::Cs, "src/Api/OrdersController.cs", src);
        assert_eq!(p.imports, vec!["Shop.Model.Money", "Shop.Pricing", "Shop.Util.Strings", "System", "ns::Shop.Api"]);
        assert_eq!(names(&p), vec!["OrdersController", "OrdersController.Refund", "OrdersController.Total", "Point"]);
        assert_eq!(p.symbols[1].sig, "public async Task<IActionResult> Refund(int id, [FromBody] RefundRequest req)");
        assert_eq!(short_params(&p.symbols[1].sig), "(id, req)");
        assert_eq!(p.symbols[2].sig, "public int Total(int a = 1)");
        assert_eq!(p.symbols[3].kind, "record");
        let routes: Vec<(&str, &str)> = p.routes.iter().map(|r| (r.method.as_str(), r.path.as_str())).collect();
        assert_eq!(routes, vec![("POST", "/api/Orders/{id}/refund"), ("GET", "/api/Orders")]);
        let minimal = parse(Lang::Cs, "Program.cs", "var app = builder.Build();\napp.MapPost(\"/orders\", Create).RequireAuthorization();\n");
        assert_eq!(minimal.routes, vec![Route { method: "POST".into(), path: "/orders".into(), line: 2, handler: String::new() }]);
    }

    #[test]
    fn php() {
        let src = "<?php\n\nnamespace App\\Http\\Controllers;\n\nuse App\\Models\\{User, Order as O};\nuse function App\\Support\\money;\nuse Illuminate\\Http\\Request;\n\n\
            #[Attribute]\nfinal class OrderController extends Controller\n{\n    public function refund(Request $request, int &$id = 0): JsonResponse\n    {\n\
            $f = function () use ($id) { return $id; };\n        return response()->json([]); # done\n    }\n\n    function index() {}\n\
            private function helper() {}\n    public function __construct() {}\n}\n\nfunction format_money(float $amount): string { return ''; }\n";
        let p = parse(Lang::Php, "app/Http/Controllers/OrderController.php", src);
        assert_eq!(p.imports, vec!["App\\Models\\Order", "App\\Models\\User", "App\\Support\\money", "Illuminate\\Http\\Request", "ns::App\\Http\\Controllers"]);
        assert_eq!(names(&p), vec!["OrderController", "OrderController.refund", "OrderController.index", "format_money"]);
        assert_eq!(p.symbols[1].sig, "public function refund(Request $request, int &$id = 0): JsonResponse");
        assert_eq!(short_params(&p.symbols[1].sig), "(request, id)");
        let routes = parse(Lang::Php, "routes/web.php", "<?php\nRoute::get('/orders', [OrderController::class, 'index']);\nRoute::match(['get', 'post'], 'refund/{id}', $h);\nRoute::resource('photos', P::class);\n").routes;
        assert_eq!(routes, vec![Route { method: "GET".into(), path: "/orders".into(), line: 2, handler: String::new() }, Route { method: "ANY".into(), path: "/refund/{id}".into(), line: 3, handler: String::new() }]);
    }

    #[test]
    fn ruby() {
        let src = [
            "require 'json'",
            "require_relative '../support/money'",
            "",
            "module Shop",
            "  class PriceCalculator < Base",
            "    def self.total(cents, currency: 'USD')",
            "      cents * 2 # double",
            "    end",
            "",
            "    def valid?",
            "      true",
            "    end",
            "",
            "    def round(x) = x.round",
            "",
            "    private",
            "",
            "    def helper",
            "      if true",
            "        1",
            "      end",
            "    end",
            "  end",
            "",
            "  class Empty < StandardError; end",
            "end",
            "",
            "def top_level(a)",
            "  a",
            "end",
        ]
        .join("\n");
        let p = parse(Lang::Rb, "app/services/shop/price_calculator.rb", &src);
        assert_eq!(p.imports, vec!["autoload::", "json", "rel::../support/money"]);
        assert_eq!(names(&p), vec!["Shop", "PriceCalculator", "PriceCalculator.total", "PriceCalculator.valid?", "PriceCalculator.round", "Empty", "top_level"]);
        assert_eq!(p.symbols[2].sig, "def self.total(cents, currency: \"\")");
        assert_eq!(short_params(&p.symbols[2].sig), "(cents, currency)");
        assert_eq!(p.symbols[4].sig, "def round(x)");
        let routes = parse(Lang::Rb, "config/routes.rb", "Rails.application.routes.draw do\n  get 'health', to: 'health#show'\n  namespace :admin do\n    post 'orders/:id/refund', to: 'orders#refund'\n  end\n  scope '/v1' do\n    delete '/cache' => 'cache#clear'\n  end\n  resources :photos\nend\n").routes;
        let got: Vec<(&str, &str, usize)> = routes.iter().map(|r| (r.method.as_str(), r.path.as_str(), r.line)).collect();
        assert_eq!(got[..3], [("GET", "/health", 2), ("POST", "/admin/orders/:id/refund", 4), ("DELETE", "/v1/cache", 7)]);
        assert_eq!(routes[1].handler, "admin/orders#refund");
        let photos: Vec<String> = routes[3..].iter().map(|r| format!("{} {} {}", r.method, r.path, r.handler)).collect();
        assert_eq!(
            photos,
            ["GET /photos photos#index", "POST /photos photos#create", "GET /photos/new photos#new", "GET /photos/:id/edit photos#edit", "GET /photos/:id photos#show", "PATCH /photos/:id photos#update", "DELETE /photos/:id photos#destroy"]
        );
        let nested = parse(Lang::Rb, "config/routes.rb", "resources :posts, only: [:show] do\n  resources :comments, only: :create\n  member do\n    post :publish\n  end\n  get :stats, on: :collection\nend\nresource :profile, only: %i[show update]\n").routes;
        let got: Vec<String> = nested.iter().map(|r| format!("{} {} {}", r.method, r.path, r.handler)).collect();
        assert_eq!(
            got,
            ["GET /posts/:id posts#show", "POST /posts/:post_id/comments comments#create", "POST /posts/:id/publish posts#publish", "GET /posts/stats posts#stats", "GET /profile profiles#show", "PATCH /profile profiles#update"]
        );
    }

    #[test]
    fn swift() {
        let src = "import Vapor\n@testable import App\n\n@MainActor\npublic final class OrderService: Service {\n    private let repo: Repo\n\n\
            public init(repo: Repo) {\n        self.repo = repo\n    }\n\n    @discardableResult\n    public func refund(_ id: Int, amount cents: Int = 0,\n\
            reason: String) async throws -> Bool {\n        let x = { (a: Int) in a }\n        return true\n    }\n\n    static func make() -> OrderService { fatalError() }\n\
            class func shared() -> OrderService { fatalError() }\n    private func hidden() {}\n    fileprivate func alsoHidden() {}\n}\n\n\
            extension OrderService {\n    func cancel(id: Int) {}\n}\n\nprotocol Service {}\nenum Status { case open, closed }\nprivate struct Secret {}\n\
            func formatMoney(_ cents: Int) -> String { \"\" }\nlet limit = 20\ntypealias ID = Int\n\n\
            func routes(_ app: Application) throws {\n    app.get(\"orders\", \":id\") { req in\n        \"ok\"\n    }\n    app.post(\"orders\", use: create)\n\
            app.on(.DELETE, \"orders\", \":id\") { req in \"gone\" }\n    let res = try await client.get(\"https://example.com\") { req in }\n}\n";
        let p = parse(Lang::Swift, "Sources/App/OrderService.swift", src);
        assert_eq!(p.imports, vec!["mod::"]);
        assert_eq!(
            names(&p),
            vec!["OrderService", "OrderService.refund", "OrderService.make", "OrderService.shared", "OrderService.cancel", "Service", "Status", "formatMoney", "limit", "ID", "routes"]
        );
        assert_eq!(p.symbols[1].sig, "public func refund(_ id: Int, amount cents: Int = 0, reason: String) async throws -> Bool");
        assert_eq!(short_params(&p.symbols[1].sig), "(id, amount, reason)");
        let routes: Vec<(&str, &str, usize)> = p.routes.iter().map(|r| (r.method.as_str(), r.path.as_str(), r.line)).collect();
        assert_eq!(routes, vec![("GET", "/orders/:id", 37), ("POST", "/orders", 40), ("DELETE", "/orders/:id", 41)]);
    }

    #[test]
    fn dart() {
        let src = "import 'dart:async';\nimport 'package:shop/src/price.dart' show Price;\nimport \"../util/money.dart\" as money;\nexport 'src/cart.dart';\npart 'order.g.dart';\n\n\
            @immutable\nabstract class OrderService extends Base<Order> implements Service {\n  final Repo _repo;\n  static const int limit = 20;\n\n\
            OrderService(this._repo);\n  OrderService.empty() : _repo = Repo();\n  factory OrderService.of(Repo r) => OrderService(r);\n\n\
            @override\n  Future<List<Order>> list(int page, {int size = 20, required String sort}) async {\n    if (page < 0) {\n      return [];\n    }\n    return _repo.list(page);\n  }\n\n\
            int get count => 1;\n  static OrderService create() => OrderService(Repo());\n  bool operator ==(Object other) => true;\n  void _hidden() {}\n  Map<String, int> totals(\n    int a,\n    int b,\n  ) =>\n      {};\n}\n\n\
            mixin Logging on Base {}\nenum Status { open, closed }\nextension MoneyText on int {\n  String asMoney() => '';\n}\nextension on String {\n  int size() => 0;\n}\n\
            typedef Json = Map<String, dynamic>;\ntypedef void Callback(int x);\nfinal defaultPrice = Price(1);\nconst kLimit = 20;\nint _private() => 1;\n\
            Future<void> main(List<String> args) async {\n  final app = Router();\n  app.get('/orders/<id>', handler);\n}\nString formatMoney(int cents, [String currency = 'USD']) => '';\n";
        let p = parse(Lang::Dart, "lib/order_service.dart", src);
        assert_eq!(p.imports, vec!["../util/money.dart", "order.g.dart", "package:shop/src/price.dart", "src/cart.dart"]);
        assert_eq!(
            names(&p),
            vec![
                "OrderService", "OrderService.list", "OrderService.create", "OrderService.totals", "Logging", "Status", "MoneyText", "MoneyText.asMoney", "Json", "Callback",
                "defaultPrice", "kLimit", "main", "formatMoney"
            ]
        );
        assert_eq!(p.symbols[1].sig, "Future<List<Order>> list(int page, {int size = 20, required String sort}) async");
        assert_eq!(short_params(&p.symbols[1].sig), "(page, {size, sort})");
        assert_eq!(short_params(&p.symbols[3].sig), "(a, b)");
        assert_eq!(short_params(&p.symbols[13].sig), "(cents, [currency])");
        assert_eq!(p.routes, vec![Route { method: "GET".into(), path: "/orders/<id>".into(), line: 50, handler: String::new() }]);
    }

    #[test]
    fn scala() {
        let src = "package com.shop.orders\n\nimport com.shop.pricing.{Money, PriceCalculator => Calc}\nimport com.shop.util._\nimport scala.concurrent.Future\n\n\
            @Singleton\nfinal case class Order(id: Int, total: Money)\n\nsealed trait Status\ncase object Open extends Status\n\n\
            class OrderService @Inject() (repo: Repo)(implicit ec: ExecutionContext) extends Service {\n  private val cache = Map.empty[Int, Order]\n\n\
            def refund(id: Int, cents: Int = 0)(implicit user: User): Future[Boolean] = {\n    val f = (a: Int) => a\n    Future.successful(true)\n  }\n\n\
            override def find(id: Int): Option[Order] = cache.get(id)\n  private def hidden(): Unit = ()\n  private[orders] def packageWide(): Unit = ()\n  protected def forSubclasses(): Unit = ()\n}\n\n\
            object OrderService {\n  type Id = Int\n  def apply(repo: Repo): OrderService = new OrderService(repo)\n}\n\n\
            object Routes {\n  val routes = HttpRoutes.of[IO] {\n    case GET -> Root / \"orders\" / IntVar(id) => Ok()\n    case req @ POST -> Root / \"orders\" => Ok()\n    case DELETE -> Root / \"orders\" / id :? Force(f) => Ok()\n  }\n}\n";
        let p = parse(Lang::Scala, "src/main/scala/com/shop/orders/OrderService.scala", src);
        assert_eq!(p.imports, vec!["com.shop.pricing.Money", "com.shop.pricing.PriceCalculator", "com.shop.util.*", "pkg::com.shop.orders", "scala.concurrent.Future"]);
        assert_eq!(
            names(&p),
            vec![
                "Order", "Status", "Open", "OrderService", "OrderService.refund", "OrderService.find", "OrderService.packageWide", "OrderService", "OrderService.apply", "Routes"
            ]
        );
        assert_eq!(p.symbols[4].sig, "def refund(id: Int, cents: Int = 0)(implicit user: User): Future[Boolean]");
        assert_eq!(short_params(&p.symbols[4].sig), "(id, cents)");
        assert_eq!(p.symbols[5].sig, "override def find(id: Int): Option[Order]");
        let routes: Vec<(&str, &str, usize)> = p.routes.iter().map(|r| (r.method.as_str(), r.path.as_str(), r.line)).collect();
        assert_eq!(routes, vec![("GET", "/orders/:id", 34), ("DELETE", "/orders/:id", 36)]);
    }

    #[test]
    fn elixir() {
        // Indentation closes Elixir scopes, so the source is written line by line.
        let src = [
            "defmodule Shop.Orders do",
            "  @moduledoc \"\"\"",
            "  Orders.",
            "  \"\"\"",
            "  alias Shop.{Pricing, Repo}",
            "  import Ecto.Query, only: [from: 2]",
            "",
            "  @spec refund(integer, keyword) :: :ok",
            "  def refund(id, opts \\\\ []) do",
            "    case id do",
            "      0 -> :error",
            "      _ -> :ok",
            "    end",
            "  end",
            "",
            "  def paid?(%Order{status: status}), do: status == :paid",
            "",
            "  def total(order),",
            "    do: Pricing.total(order.cents)",
            "",
            "  def save!(order) when is_map(order) do",
            "    order",
            "  end",
            "",
            "  defp hidden(x), do: x",
            "  defmacro traced(do: block), do: block",
            "  defdelegate get(id), to: Repo",
            "  defguard is_id(x) when is_integer(x)",
            "",
            "  defmodule Line do",
            "    defstruct [:sku]",
            "    def sku(line), do: line.sku",
            "  end",
            "",
            "  def after_nested(x), do: x # not Line's",
            "end",
            "",
            "defmodule ShopWeb.Router do",
            "  scope \"/api\", ShopWeb do",
            "    pipe_through :api",
            "",
            "    get \"/orders/:id\", OrderController, :show",
            "    resources \"/carts\", CartController, except: [:new, :edit, :delete] do",
            "      post \"/items\", ItemController, :create",
            "    end",
            "    live \"/dashboard\", DashboardLive",
            "  end",
            "",
            "  forward \"/health\", HealthPlug",
            "end",
        ]
        .join("\n");
        let p = parse(Lang::Ex, "lib/shop/orders.ex", &src);
        assert_eq!(p.imports, vec!["mod::"]);
        assert_eq!(
            names(&p),
            vec![
                "Orders", "Orders.refund", "Orders.paid?", "Orders.total", "Orders.save!", "Orders.traced", "Orders.get", "Orders.is_id", "Line", "Line.sku", "Orders.after_nested",
                "Router"
            ]
        );
        assert_eq!(p.symbols[1].sig, "def refund(id, opts \\\\ [])");
        assert_eq!(short_params(&p.symbols[1].sig), "(id, opts)");
        assert_eq!(short_params(&p.symbols[2].sig), "(%Order{status: status})");
        assert_eq!(p.symbols[3].sig, "def total(order)");
        assert_eq!(p.symbols[4].sig, "def save!(order) when is_map(order)");
        let routes: Vec<(&str, &str, usize)> = p.routes.iter().map(|r| (r.method.as_str(), r.path.as_str(), r.line)).collect();
        assert_eq!(
            routes,
            vec![
                ("GET", "/api/orders/:id", 42),
                ("GET", "/api/carts", 43),
                ("POST", "/api/carts", 43),
                ("GET", "/api/carts/:id", 43),
                ("PATCH", "/api/carts/:id", 43),
                ("POST", "/api/carts/:id/items", 44),
                ("GET", "/api/dashboard", 46),
                ("ANY", "/health", 49),
            ]
        );
        let plug = parse(Lang::Ex, "lib/api.ex", "defmodule Api do\n  use Plug.Router\n\n  get \"/hello\" do\n    send_resp(conn, 200, \"hi\")\n  end\nend\n");
        assert_eq!(plug.routes, vec![Route { method: "GET".into(), path: "/hello".into(), line: 4, handler: String::new() }]);
    }

    #[test]
    fn lexer_strips_strings_and_comments_around_non_ascii_text() {
        let code = |lang, lines: &[&str]| {
            let mut lex = Lex::default();
            lines.iter().map(|l| lex.code(lang, l)).collect::<Vec<_>>()
        };
        assert_eq!(code(Lang::Ts, &["let s = 'é{'; f(\"ünï}\"); // çomment {", "`tmpl ${é} {", "still` + '漢' /* ü { */ x"]), ["let s = \"\"; f(\"\"); ", "", "`` + \"\"  x"]);
        assert_eq!(code(Lang::Rs, &["let c = '√'; let l: &'a str = \"\\\"q{\"; let e = '😀';"]), ["let c = ; let l: &'a str = \"\"; let e = ;"]);
        assert_eq!(code(Lang::Py, &["x = 'né' # çomment 'x"]), ["x = \"\" "]);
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
