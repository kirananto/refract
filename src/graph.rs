//! Repo-wide import graph: blast radius, callers, new cycles and layer classification.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs;
use std::path::Path;

use crate::git;
use crate::json::{self, Json};
use crate::parser::{self, Lang, Parsed};
use crate::workspace::Workspace;

const SKIP_DIRS: [&str; 8] = [".git", "node_modules", "target", "dist", "build", ".next", "vendor", "__pycache__"];
const MAX_FILE_BYTES: u64 = 1 << 20;

pub fn skipped(path: &str) -> bool {
    path.split('/').any(|s| SKIP_DIRS.contains(&s))
}

/// For a file inside a vendored or generated directory: the path of that directory
/// (`web/node_modules`). Such files are counted, never read.
pub fn vendored_dir(path: &str) -> Option<&str> {
    let (dirs, _) = path.rsplit_once('/')?;
    let mut end = 0;
    for seg in dirs.split('/') {
        end += seg.len();
        if SKIP_DIRS.contains(&seg) {
            return Some(&path[..end]);
        }
        end += 1;
    }
    None
}

/// Pathspecs that keep those directories out of a `git diff` or `git grep`.
pub fn vendored_excludes() -> Vec<String> {
    SKIP_DIRS.iter().map(|d| format!(":(exclude,glob)**/{d}/**")).collect()
}

/// A UTF-8 text file under 1 MiB, or `None`.
pub fn read_text(path: &Path) -> Option<String> {
    if fs::metadata(path).ok()?.len() > MAX_FILE_BYTES {
        return None;
    }
    let bytes = fs::read(path).ok()?;
    (!bytes.contains(&0)).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

/// A search that finds at least a tenth of a language family's files is the last one: the rest
/// of the family is read in one pass.
const WHOLE_SHARE: usize = 10;
/// A search for this many names at once is not run either: `git grep` tries every name on
/// every line, so its cost grows with the names while reading the family costs the same.
const MANY_NAMES: usize = 32;

/// C#, Swift and Elixir resolve a file by looking for its names in every parsed file, which
/// costs the square of the files parsed: their families are only ever searched.
fn reads_whole(specs: &[&str]) -> bool {
    !matches!(specs.first(), Some(&"*.cs" | &"*.swift" | &"*.ex"))
}

pub struct Node {
    pub parsed: Parsed,
    pub content: String,
}

#[derive(Default)]
pub struct Graph {
    /// Every source file in the tree, parsed or not (import resolution only needs paths).
    paths: BTreeSet<String>,
    /// The changed files and every file that (transitively) imports one of them.
    pub nodes: BTreeMap<String, Node>,
    /// file → files it imports
    pub deps: BTreeMap<String, BTreeSet<String>>,
    /// file → files that import it
    pub rdeps: BTreeMap<String, BTreeSet<String>>,
    /// file → the files it imports only where the import does not run when the module loads.
    /// These are in `deps` too; they are left out when looking for import cycles.
    lazy: BTreeMap<String, BTreeSet<String>>,
    go_module: Option<String>,
    /// Java/Kotlin files by file stem and by directory name, for package lookups.
    jvm_by_stem: BTreeMap<String, Vec<String>>,
    jvm_by_dir: BTreeMap<String, Vec<String>>,
    /// PHP files by file stem (class name), and composer.json PSR-4 roots (namespace prefix
    /// with its trailing `\`, directory).
    php_by_stem: BTreeMap<String, Vec<String>>,
    /// Ruby files by the constant Zeitwerk expects them to define.
    rb_by_constant: BTreeMap<String, Vec<String>>,
    php_psr4: Vec<(String, String)>,
    /// Dart packages: the `name` of each pubspec.yaml and its directory.
    dart_packages: Vec<(String, String)>,
    /// tsconfig `paths` aliases and monorepo package names.
    ws: Workspace,
}

/// Pathspecs of the files that can import a file of `lang`: the same language family.
fn importer_specs(lang: Lang) -> &'static [&'static str] {
    match lang {
        Lang::Ts => &["*.ts", "*.tsx", "*.js", "*.jsx", "*.mjs", "*.cjs"],
        Lang::Py => &["*.py"],
        Lang::Rs => &["*.rs"],
        Lang::Go => &["*.go"],
        Lang::Java | Lang::Kt | Lang::Scala => &["*.java", "*.kt", "*.scala", "*.sc"],
        Lang::Swift => &["*.swift"],
        Lang::Dart => &["*.dart"],
        Lang::Ex => &["*.ex", "*.exs"],
        Lang::Cs => &["*.cs"],
        Lang::Php => &["*.php"],
        Lang::Rb => &["*.rb"],
    }
}

impl Graph {
    /// Builds the part of the import graph that matters for `changed`: the changed files and
    /// everything that transitively imports them. Files come from `source` (a commit's tree, or
    /// the working tree honoring .gitignore), and `paths` lists all of them; `changed` maps changed paths to their content (head
    /// version, or base version for deleted files).
    ///
    /// Rather than parsing the whole repo, each round asks `git grep` for files that mention a
    /// module name of the current frontier (an importer must spell it out), parses only those,
    /// and keeps the ones whose imports really resolve into the reached set.
    pub fn build(root: &Path, source: git::Source, paths: Vec<String>, changed: &BTreeMap<String, String>) -> Graph {
        let mut g = Graph::default();
        let ws_files: Vec<String> = Workspace::files(&paths).into_iter().filter(|p| !skipped(p)).collect();
        let ws_texts = read_many(root, source, &ws_files);
        g.ws = Workspace::load(ws_files.into_iter().zip(ws_texts).filter_map(|(p, t)| Some((p, t?))).collect());
        let composer: Vec<String> = paths.iter().filter(|p| (*p == "composer.json" || p.ends_with("/composer.json")) && !skipped(p)).cloned().collect();
        for (p, text) in composer.iter().zip(read_many(root, source, &composer)) {
            let Some(v) = text.as_deref().and_then(json::parse) else { continue };
            for section in ["autoload", "autoload-dev"] {
                let Some(Json::Obj(map)) = v.get(section).and_then(|a| a.get("psr-4")) else { continue };
                for (prefix, dirs) in map {
                    let dirs: Vec<&str> = match dirs {
                        Json::Str(d) => vec![d.as_str()],
                        Json::Arr(a) => a.iter().filter_map(Json::as_str).collect(),
                        _ => Vec::new(),
                    };
                    for d in dirs {
                        g.php_psr4.push((prefix.clone(), join(parent(p), d)));
                    }
                }
            }
        }
        let pubspecs: Vec<String> = paths.iter().filter(|p| (*p == "pubspec.yaml" || p.ends_with("/pubspec.yaml")) && !skipped(p)).cloned().collect();
        for (p, text) in pubspecs.iter().zip(read_many(root, source, &pubspecs)) {
            let name = text.as_deref().and_then(|t| t.lines().find_map(|l| l.strip_prefix("name:").map(|n| n.trim().trim_matches(['\'', '"']).to_string())));
            g.dart_packages.extend(name.map(|n| (n, parent(p).to_string())));
        }
        g.paths = paths.into_iter().filter(|p| Lang::of(p).is_some() && !skipped(p)).collect();
        // Vendored and generated files (node_modules, dist, …) never join the graph, even when the
        // PR changes them: they are not this repo's modules, and a vendored package can bring
        // thousands of files named `0.js`, `1.js` whose names match every file in a search.
        let changed: BTreeMap<&String, &String> = changed.iter().filter(|(p, _)| !skipped(p)).collect();
        g.paths.extend(changed.keys().filter(|p| Lang::of(p).is_some()).map(|p| (*p).clone()));
        for p in &g.paths {
            if Lang::of(p) == Some(Lang::Php) {
                let stem = p.rsplit('/').next().and_then(|f| f.split('.').next()).unwrap_or("");
                g.php_by_stem.entry(stem.to_string()).or_default().push(p.clone());
            }
            if let Some(constant) = rb_constant(p) {
                g.rb_by_constant.entry(constant).or_default().push(p.clone());
            }
            if matches!(Lang::of(p), Some(Lang::Java | Lang::Kt | Lang::Scala)) {
                let stem = p.rsplit('/').next().and_then(|f| f.split('.').next()).unwrap_or("");
                g.jvm_by_stem.entry(stem.to_string()).or_default().push(p.clone());
                let dir = parent(p).rsplit('/').next().unwrap_or("");
                g.jvm_by_dir.entry(dir.to_string()).or_default().push(p.clone());
            }
        }
        g.go_module = read_many(root, source, &["go.mod".to_string()])
            .pop()
            .flatten()
            .and_then(|s| s.lines().find_map(|l| l.trim().strip_prefix("module ").map(|m| m.trim().to_string())));

        let mut frontier: Vec<String> = Vec::new();
        for (p, text) in changed {
            if let Some(lang) = Lang::of(p) {
                g.nodes.insert(p.to_string(), Node { parsed: parser::parse(lang, p, text), content: text.to_string() });
                frontier.push(p.to_string());
            }
        }
        let mut reached: BTreeSet<String> = frontier.iter().cloned().collect();
        let mut pending: BTreeSet<String> = BTreeSet::new();
        // Names already searched for: every file mentioning one is parsed or was ruled out.
        let mut searched: BTreeSet<(&[&str], String)> = BTreeSet::new();
        // Language families whose files are all parsed: there is nothing left to search for.
        let mut loaded: BTreeSet<&[&str]> = BTreeSet::new();
        // What each waiting file imports, kept while no new file is parsed: what a file's names
        // resolve to can depend on which files are parsed.
        let mut imports: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
        while !frontier.is_empty() {
            // One search per language family, so a TS module name does not pull in Kotlin files.
            let mut by_specs: BTreeMap<&[&str], BTreeSet<String>> = BTreeMap::new();
            for p in &frontier {
                let Some(lang) = Lang::of(p) else { continue };
                let specs = importer_specs(lang);
                let mut tokens: Vec<String> = module_token(p).into_iter().collect();
                // Rails code names the constant (`PriceCalculator`), not the file.
                tokens.extend(rb_constant(p));
                // Swift and Elixir code names the type or module.
                if matches!(lang, Lang::Swift | Lang::Ex) {
                    tokens.extend(g.nodes.get(p).into_iter().flat_map(|n| declared_names(lang, &n.parsed)).map(String::from));
                }
                // Other workspace packages import it by package name (`@acme/ui`).
                if lang == Lang::Ts {
                    tokens.extend(g.ws.package_of(p).map(String::from));
                }
                // A package's files share one name (`pricing`), as do the files of a directory
                // module: search for it once.
                by_specs.entry(specs).or_default().extend(tokens.into_iter().filter(|t| searched.insert((specs, t.clone()))));
            }
            by_specs.retain(|specs, _| !loaded.contains(specs));
            let whole: Vec<&[&str]> = by_specs.iter().filter(|(specs, tokens)| reads_whole(specs) && tokens.len() >= MANY_NAMES).map(|(specs, _)| *specs).collect();
            by_specs.retain(|specs, _| !whole.contains(specs));
            let needles: Vec<&str> = by_specs.values().flatten().map(String::as_str).collect();
            // Go files of the same package need no import (and no search): every file in the
            // directory of a reached Go file is a candidate.
            let go_dirs: BTreeSet<&str> = frontier.iter().filter(|p| p.ends_with(".go")).map(|p| parent(p)).collect();
            let siblings = go_dirs.iter().flat_map(|d| {
                let prefix = if d.is_empty() { String::new() } else { format!("{d}/") };
                g.paths.range(prefix.clone()..).take_while(move |p| p.starts_with(&prefix)).filter(|p| p.ends_with(".go") && parent(p) == *d).cloned()
            });
            // A directory's own module (`__init__.py`, `index.ts`, `mod.rs`) is imported from inside
            // the directory without naming it (`from . import x`, `from '..'`, `super::x`), so no
            // search finds those importers: the files up to two levels below it are candidates.
            let mut inside: BTreeSet<String> = BTreeSet::new();
            for p in frontier.iter().filter(|p| is_dir_module(p)) {
                let Some(specs) = Lang::of(p).map(importer_specs) else { continue };
                let prefix = match parent(p) {
                    "" => String::new(),
                    d => format!("{d}/"),
                };
                let below = g.paths.range(prefix.clone()..).take_while(|q| q.starts_with(&prefix));
                inside.extend(below.filter(|q| q[prefix.len()..].matches('/').count() <= 1 && Lang::of(q).map(importer_specs) == Some(specs)).cloned());
            }
            // The families are searched side by side: a round costs one search, not one each.
            let found: Vec<(&[&str], Vec<String>)> = std::thread::scope(|s| {
                let searches: Vec<_> = by_specs
                    .iter()
                    .map(|(specs, tokens)| (*specs, s.spawn(move || git::grep_files(root, source, &tokens.iter().map(String::as_str).collect::<Vec<_>>(), specs))))
                    .collect();
                searches.into_iter().map(|(specs, h)| (specs, h.join().expect("git thread"))).collect()
            });
            // Each search reads every file of a family. When one finds a large share of the
            // family (a module everything imports), the next rounds would find most of the rest:
            // reading the rest once is cheaper than searching again. The reached set is the same,
            // since a file still joins only when one of its imports resolves into it.
            let family = |p: &str, specs: &[&str]| Lang::of(p).is_some_and(|l| importer_specs(l) == specs);
            let mut hits: BTreeSet<String> = siblings.chain(inside.iter().cloned()).collect();
            let mut whole = whole;
            for (specs, files) in found {
                if reads_whole(specs) && files.len() * WHOLE_SHARE >= g.paths.iter().filter(|p| family(p, specs)).count() {
                    whole.push(specs);
                } else {
                    hits.extend(files);
                }
            }
            for specs in whole {
                loaded.insert(specs);
                hits.extend(g.paths.iter().filter(|p| family(p, specs)).cloned());
            }
            let hits: Vec<String> = hits.into_iter().filter(|p| g.paths.contains(p) && !g.nodes.contains_key(p)).collect();
            let texts = read_many(root, source, &hits);
            let candidates: Vec<(String, Lang, String)> = hits
                .into_iter()
                .zip(texts)
                .filter_map(|(p, text)| {
                    let (lang, text) = (Lang::of(&p)?, text?);
                    let sibling = lang == Lang::Go && go_dirs.contains(parent(&p));
                    (sibling || inside.contains(&p) || loaded.contains(importer_specs(lang)) || may_import(lang, &text, &needles)).then_some((p, lang, text))
                })
                .collect();
            if !candidates.is_empty() {
                imports.clear();
            }
            for (p, parsed, content) in parse_all(candidates) {
                pending.insert(p.clone());
                g.nodes.insert(p, Node { parsed, content });
            }
            for p in &pending {
                if !imports.contains_key(p) {
                    imports.insert(p.clone(), g.resolve_all(p, &g.nodes[p].parsed));
                }
            }
            // A parsed file joins once one of its imports lands in the reached set; repeat,
            // since a file may import something that only joined this round.
            let mut next = Vec::new();
            loop {
                let joined: Vec<String> = pending.iter().filter(|p| imports[*p].iter().any(|d| reached.contains(d))).cloned().collect();
                if joined.is_empty() {
                    break;
                }
                for p in joined {
                    pending.remove(&p);
                    imports.remove(&p);
                    reached.insert(p.clone());
                    next.push(p);
                }
            }
            frontier = next;
        }
        for p in pending {
            g.nodes.remove(&p);
        }

        let edges: Vec<_> = g.nodes.iter().map(|(p, n)| (p.clone(), g.resolve_all(p, &n.parsed))).collect();
        for (from, tos) in edges {
            for t in &tos {
                g.rdeps.entry(t.clone()).or_default().insert(from.clone());
            }
            let parsed = &g.nodes[&from].parsed;
            if !parsed.deferred.is_empty() {
                let at_load = g.resolve_at_load(&from, parsed);
                g.lazy.insert(from.clone(), tos.difference(&at_load).cloned().collect());
            }
            g.deps.insert(from, tos);
        }
        g
    }

    /// As `resolve_all`, without the imports that do not run when the module loads.
    pub fn resolve_at_load(&self, from: &str, parsed: &Parsed) -> BTreeSet<String> {
        let Some(lang) = Lang::of(from) else { return BTreeSet::new() };
        let runs = |s: &&String| !parsed.deferred.contains(s);
        parsed.imports.iter().filter(runs).flat_map(|s| self.resolve(from, lang, s)).filter(|t| t != from).collect()
    }

    fn is_lazy(&self, from: &str, to: &str) -> bool {
        self.lazy.get(from).is_some_and(|tos| tos.contains(to))
    }

    /// The repo files `parsed.imports` (as written in `from`) point at.
    pub fn resolve_all(&self, from: &str, parsed: &Parsed) -> BTreeSet<String> {
        let Some(lang) = Lang::of(from) else { return BTreeSet::new() };
        parsed.imports.iter().flat_map(|s| self.resolve(from, lang, s)).filter(|t| t != from).collect()
    }

    fn resolve(&self, from: &str, lang: Lang, spec: &str) -> Vec<String> {
        let dir = parent(from);
        let first = |cands: Vec<String>| -> Vec<String> {
            cands.into_iter().find(|c| self.paths.contains(c)).into_iter().collect()
        };
        match lang {
            Lang::Ts => {
                let bases = if matches!(spec, "." | "..") || spec.starts_with("./") || spec.starts_with("../") {
                    vec![join(dir, spec)]
                } else {
                    let ws = self.ws.resolve(from, spec);
                    if !ws.is_empty() {
                        ws
                    } else if let Some(r) = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/")) {
                        vec![join("src", r), join("", r)]
                    } else {
                        return vec![];
                    }
                };
                let mut c = Vec::new();
                for base in bases {
                    // ESM TypeScript imports `./x.js` for `./x.ts`.
                    let stem = [".js", ".jsx", ".mjs", ".cjs"].iter().find_map(|e| base.strip_suffix(e)).unwrap_or(&base);
                    c.push(base.clone());
                    c.extend(["ts", "tsx", "js", "jsx", "mjs", "cjs"].iter().map(|e| format!("{stem}.{e}")));
                    c.extend(["ts", "tsx", "js", "jsx"].iter().map(|e| format!("{base}/index.{e}")));
                }
                first(c)
            }
            Lang::Py => {
                let dots = spec.chars().take_while(|c| *c == '.').count();
                let rel = spec[dots..].replace('.', "/");
                let bases = if dots > 0 {
                    let mut d = dir.to_string();
                    for _ in 1..dots {
                        d = parent(&d).to_string();
                    }
                    vec![d]
                } else {
                    vec![String::new(), "src".to_string()]
                };
                let mut c = Vec::new();
                for b in bases {
                    let p = join(&b, &rel);
                    if !rel.is_empty() {
                        c.push(format!("{p}.py"));
                    }
                    c.push(join(&p, "__init__.py"));
                }
                first(c)
            }
            Lang::Rs => {
                if let Some(m) = spec.strip_prefix("mod::") {
                    let md = mod_dir(from);
                    return first(vec![join(&md, &format!("{m}.rs")), join(&md, &format!("{m}/mod.rs"))]);
                }
                let segs: Vec<&str> = spec.split("::").filter(|s| !s.is_empty()).collect();
                let (mut d, mut k) = match segs.first() {
                    Some(&"crate") => (crate_src(from), 1),
                    Some(&"self") => (mod_dir(from), 1),
                    Some(&"super") => (mod_dir(from), 0),
                    _ => return vec![],
                };
                while segs.get(k) == Some(&"super") {
                    d = parent(&d).to_string();
                    k += 1;
                }
                let rest = &segs[k..];
                for n in (1..=rest.len()).rev() {
                    let p = join(&d, &rest[..n].join("/"));
                    let hit: Vec<String> = first(vec![format!("{p}.rs"), join(&p, "mod.rs")]);
                    if !hit.is_empty() {
                        return hit;
                    }
                }
                vec![]
            }
            Lang::Java | Lang::Kt | Lang::Scala => self.resolve_jvm(from, spec),
            // The other files of the language whose declarations this one names.
            Lang::Swift | Lang::Ex => {
                let Some(content) = self.nodes.get(from).map(|n| Words::of(&n.content)) else { return vec![] };
                self.nodes
                    .iter()
                    .filter(|(p, n)| p.as_str() != from && Lang::of(p) == Some(lang) && declared_names(lang, &n.parsed).any(|name| content.has(name)))
                    .map(|(p, _)| p.clone())
                    .collect()
            }
            // `package:shop/src/price.dart` is `lib/src/price.dart` of the package named `shop`.
            Lang::Dart => {
                let target = match spec.strip_prefix("package:").map(|r| r.split_once('/').unwrap_or((r, ""))) {
                    Some((pkg, path)) => self.dart_packages.iter().find(|(n, _)| n == pkg).map(|(_, d)| join(&join(d, "lib"), path)),
                    None => Some(join(dir, spec)),
                };
                first(target.into_iter().collect())
            }
            Lang::Cs => self.resolve_cs(from, spec),
            Lang::Php => self.resolve_php(from, spec),
            Lang::Rb => self.resolve_rb(from, spec),
            Lang::Go if spec == "pkg::" => {
                // The package's other files whose declarations this one names.
                let Some(content) = self.nodes.get(from).map(|n| Words::of(&n.content)) else { return vec![] };
                let prefix = dir_prefix(dir);
                self.nodes
                    .range(prefix.clone()..)
                    .take_while(|(p, _)| p.starts_with(&prefix))
                    .filter(|(p, n)| {
                        parent(p) == dir
                            && !p.ends_with("_test.go")
                            && p.ends_with(".go")
                            && n.parsed.symbols.iter().any(|s| content.has(s.name.rsplit('.').next().unwrap_or(&s.name)))
                    })
                    .map(|(p, _)| p.clone())
                    .collect()
            }
            Lang::Go => {
                let Some(rel) = self.go_module.as_deref().and_then(|m| spec.strip_prefix(m)) else { return vec![] };
                if !rel.is_empty() && !rel.starts_with('/') {
                    return vec![];
                }
                let rel = rel.trim_start_matches('/');
                let prefix = dir_prefix(rel);
                self.paths
                    .range(prefix.clone()..)
                    .take_while(|p| p.starts_with(&prefix))
                    .filter(|p| parent(p) == rel && p.ends_with(".go") && !p.ends_with("_test.go"))
                    .cloned()
                    .collect()
            }
        }
    }

    /// Java/Kotlin: an import names a class (file `a/b/C.java` under any source root), a static
    /// member or nested class of one, a whole package (`a.b.*`), or a Kotlin top-level
    /// declaration in a package. `pkg::` stands for same-package classes, which need no import:
    /// those the file mentions by class name, or by a top-level declaration name.
    fn resolve_jvm(&self, from: &str, spec: &str) -> Vec<String> {
        let in_dir = |p: &str, pkg: &str| {
            let d = parent(p);
            pkg.is_empty() || d == pkg || d.ends_with(&format!("/{pkg}"))
        };
        let package = |segs: &[&str]| -> Vec<String> {
            let pkg = segs.join("/");
            self.jvm_by_dir.get(*segs.last().unwrap_or(&"")).into_iter().flatten().filter(|p| in_dir(p, &pkg)).cloned().collect()
        };
        let class = |segs: &[&str]| -> Vec<String> {
            let Some((last, pkg)) = segs.split_last() else { return vec![] };
            let pkg = pkg.join("/");
            self.jvm_by_stem.get(*last).into_iter().flatten().filter(|p| in_dir(p, &pkg)).cloned().collect()
        };
        let declares = |p: &String, name: &str| self.nodes.get(p).is_some_and(|n| n.parsed.symbols.iter().any(|s| s.name == name));

        if let Some(pkg) = spec.strip_prefix("pkg::") {
            let Some(content) = self.nodes.get(from).map(|n| Words::of(&n.content)) else { return vec![] };
            // Tests under src/test/... share the package of src/main/...
            let norm = |d: &str| d.replacen("src/test/", "src/main/", 1);
            let dir = norm(parent(from));
            let same = |p: &&String| norm(parent(p)) == dir;
            let siblings = match pkg.rsplit('.').next().filter(|d| !d.is_empty()) {
                Some(last) => self.jvm_by_dir.get(last).into_iter().flatten().filter(same).cloned().collect::<Vec<_>>(),
                None => self.jvm_by_dir.values().flatten().filter(same).cloned().collect(),
            };
            return siblings
                .into_iter()
                .filter(|p| {
                    let stem = p.rsplit('/').next().and_then(|f| f.split('.').next()).unwrap_or("");
                    content.has(stem) || self.nodes.get(p).is_some_and(|n| n.parsed.symbols.iter().any(|s| !s.name.contains('.') && content.has(&s.name)))
                })
                .collect();
        }
        let segs: Vec<&str> = spec.split('.').collect();
        let Some((last, pkg)) = segs.split_last() else { return vec![] };
        if *last == "*" || *last == "_" {
            let hit = package(pkg);
            return if hit.is_empty() { class(pkg) } else { hit };
        }
        let hit = class(&segs);
        if !hit.is_empty() {
            return hit;
        }
        let hit = class(pkg);
        if !hit.is_empty() {
            return hit;
        }
        package(pkg).into_iter().filter(|p| declares(p, last)).collect()
    }

    /// C#: `using A.B` (or the file's own namespace, `ns::A.B`) reaches the files declaring
    /// namespace `A.B` whose types `from` names; `using static A.B.C` reaches type `C` of
    /// `A.B`. Namespaces are not paths, so only parsed files (changed or reached) can match.
    fn resolve_cs(&self, from: &str, spec: &str) -> Vec<String> {
        let Some(content) = self.nodes.get(from).map(|n| Words::of(&n.content)) else { return vec![] };
        let ns = spec.strip_prefix("ns::").unwrap_or(spec);
        let ns_of = |n: &Node| n.parsed.imports.iter().find_map(|i| i.strip_prefix("ns::").map(String::from)).unwrap_or_default();
        let types = |n: &Node| {
            n.parsed
                .symbols
                .iter()
                .filter(|s| !s.name.contains('.') && matches!(s.kind, "class" | "interface" | "struct" | "enum" | "record"))
                .map(|s| s.name.clone())
                .collect::<Vec<_>>()
        };
        let cs_nodes = || self.nodes.iter().filter(|(p, _)| p.as_str() != from && p.ends_with(".cs"));
        let hits: Vec<String> = cs_nodes()
            .filter(|(_, n)| ns_of(n) == ns && types(n).iter().any(|t| content.has(t)))
            .map(|(p, _)| p.clone())
            .collect();
        if !hits.is_empty() || spec.starts_with("ns::") {
            return hits;
        }
        let Some((outer, ty)) = ns.rsplit_once('.') else { return vec![] };
        cs_nodes().filter(|(_, n)| ns_of(n) == outer && types(n).iter().any(|t| t == ty)).map(|(p, _)| p.clone()).collect()
    }

    /// PHP: `use A\B\C` is the class file composer's PSR-4 map gives, or else a file `C.php`
    /// whose directories end with the namespace's trailing segments (`App\Models\User` →
    /// `app/Models/User.php`). `ns::` stands for classes of the file's own namespace (its
    /// directory), which need no `use`: those it names.
    fn resolve_php(&self, from: &str, spec: &str) -> Vec<String> {
        if spec.starts_with("ns::") {
            let Some(content) = self.nodes.get(from).map(|n| Words::of(&n.content)) else { return vec![] };
            let dir = parent(from);
            return self
                .php_by_stem
                .iter()
                .filter(|(stem, _)| content.has(stem))
                .flat_map(|(_, ps)| ps.iter().filter(|p| parent(p) == dir && p.as_str() != from).cloned())
                .collect();
        }
        for (prefix, dir) in &self.php_psr4 {
            if let Some(rest) = spec.strip_prefix(prefix.as_str()) {
                let p = join(dir, &format!("{}.php", rest.replace('\\', "/")));
                if self.paths.contains(&p) {
                    return vec![p];
                }
            }
        }
        let segs: Vec<&str> = spec.split('\\').filter(|s| !s.is_empty()).collect();
        let Some((class, ns)) = segs.split_last() else { return vec![] };
        let files = self.php_by_stem.get(*class).into_iter().flatten();
        // Longest namespace tail first; at least the innermost namespace must match a directory.
        for k in 0..ns.len() {
            let tail = format!("{}/{class}.php", ns[k..].join("/"));
            let hits: Vec<String> = files.clone().filter(|p| *p == &tail || p.ends_with(&format!("/{tail}"))).cloned().collect();
            if !hits.is_empty() {
                return hits;
            }
        }
        vec![]
    }

    /// Ruby: `rel::x` is `require_relative` (from the file's directory); a bare name is a
    /// `require` from a load path (`lib/`); `autoload::` stands for Rails/Zeitwerk constant
    /// loading: the parsed Ruby files whose constant (`price_calculator.rb` → `PriceCalculator`)
    /// `from` names.
    fn resolve_rb(&self, from: &str, spec: &str) -> Vec<String> {
        if spec == "autoload::" {
            let Some(content) = self.nodes.get(from).map(|n| Words::of(&n.content)) else { return vec![] };
            return content
                .sorted
                .iter()
                .filter_map(|word| self.rb_by_constant.get(*word))
                .flatten()
                .filter(|p| p.as_str() != from && self.nodes.contains_key(*p))
                .cloned()
                .collect();
        }
        let file = |p: String| if p.ends_with(".rb") { p } else { format!("{p}.rb") };
        if let Some(rel) = spec.strip_prefix("rel::") {
            let p = file(join(parent(from), rel));
            return if self.paths.contains(&p) { vec![p] } else { vec![] };
        }
        let want = file(spec.to_string());
        let (top, nested) = (format!("lib/{want}"), format!("/lib/{want}"));
        self.paths.iter().filter(|p| **p == top || p.ends_with(&nested)).take(1).cloned().collect()
    }

    /// The share of source files that are tests, by path.
    pub fn test_share(&self) -> f64 {
        let tests = self.paths.iter().filter(|p| classify(p, &Parsed::default()) == Layer::Tests).count();
        tests as f64 / self.paths.len().max(1) as f64
    }

    /// Every file that transitively imports `file`.
    pub fn impacted(&self, file: &str) -> Vec<String> {
        let mut seen = BTreeSet::new();
        let mut q = VecDeque::from([file.to_string()]);
        while let Some(f) = q.pop_front() {
            for r in self.rdeps.get(&f).into_iter().flatten() {
                if r != file && seen.insert(r.clone()) {
                    q.push_back(r.clone());
                }
            }
        }
        seen.into_iter().collect()
    }

    /// Files that import `file` and mention `symbol` by name.
    pub fn callers(&self, file: &str, symbol: &str) -> Vec<String> {
        let short = symbol.rsplit([':', '.']).next().unwrap_or(symbol);
        self.rdeps
            .get(file)
            .into_iter()
            .flatten()
            .filter(|r| self.nodes.get(*r).is_some_and(|n| mentions(&n.content, short)))
            .cloned()
            .collect()
    }

    /// The first line in `file` that uses `symbol` (an import line only if nothing else does).
    pub fn site(&self, file: &str, symbol: &str) -> Option<(usize, String)> {
        let short = symbol.rsplit([':', '.']).next().unwrap_or(symbol);
        let content = &self.nodes.get(file)?.content;
        let is_import = |l: &str| {
            let t = l.trim_start();
            ["import ", "from ", "use ", "export {", "export *"].iter().any(|p| t.starts_with(p)) || t.contains("require(")
        };
        let hits: Vec<(usize, &str)> = content.lines().enumerate().filter(|(_, l)| mentions(l, short)).collect();
        hits.iter()
            .find(|(_, l)| !is_import(l))
            .or(hits.first())
            .map(|(i, l)| (i + 1, l.trim().to_string()))
    }

    /// Cycles closed by an import edge that `changed` files did not have at the base
    /// (`changed` pairs each file with its base-version dependencies). Only TypeScript/JavaScript,
    /// Python and Go are checked: elsewhere modules and classes may reference each other freely.
    /// Only imports that run when the module loads count, in `changed` and along the cycle.
    pub fn new_cycles(&self, changed: &[(String, BTreeSet<String>)]) -> Vec<Vec<String>> {
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (f, base_deps) in changed {
            if !matches!(Lang::of(f), Some(Lang::Ts | Lang::Py | Lang::Go)) {
                continue;
            }
            // Files of one Go package may use each other in both directions.
            let same_package = |t: &str| f.ends_with(".go") && parent(t) == parent(f);
            let new = |t: &&String| !base_deps.contains(*t) && !same_package(t) && !self.is_lazy(f, t);
            for t in self.deps.get(f).into_iter().flatten().filter(new) {
                if let Some(mut path) = self.path(t, f) {
                    path.insert(0, f.clone());
                    if seen.insert(path.iter().cloned().collect::<BTreeSet<_>>()) {
                        out.push(path);
                    }
                }
            }
        }
        out
    }

    fn path(&self, from: &str, to: &str) -> Option<Vec<String>> {
        let mut prev: BTreeMap<String, String> = BTreeMap::new();
        let mut seen = BTreeSet::from([from.to_string()]);
        let mut q = VecDeque::from([from.to_string()]);
        while let Some(n) = q.pop_front() {
            if n == to {
                let mut p = vec![n.clone()];
                let mut cur = n;
                while let Some(x) = prev.get(&cur) {
                    p.push(x.clone());
                    cur = x.clone();
                }
                p.reverse();
                return Some(p);
            }
            for d in self.deps.get(&n).into_iter().flatten().filter(|d| !self.is_lazy(&n, d)) {
                if seen.insert(d.clone()) {
                    prev.insert(d.clone(), n.clone());
                    q.push_back(d.clone());
                }
            }
        }
        None
    }
}

fn is_id(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// The identifiers of a text, read once: asking it for thousands of names (every class of a
/// package, every constant of an application) costs a lookup each instead of a scan each.
struct Words<'a> {
    text: &'a str,
    /// Sorted, each once.
    sorted: Vec<&'a str>,
}

impl<'a> Words<'a> {
    fn of(text: &'a str) -> Words<'a> {
        let mut sorted: Vec<&str> = text.split(|c| !is_id(c)).filter(|w| !w.is_empty()).collect();
        sorted.sort_unstable();
        sorted.dedup();
        Words { text, sorted }
    }

    /// The same answer as `mentions(text, word)`.
    fn has(&self, word: &str) -> bool {
        if !word.is_empty() && word.chars().all(is_id) { self.sorted.binary_search(&word).is_ok() } else { mentions(self.text, word) }
    }
}

/// `word` appears in `text` as a whole identifier.
pub fn mentions(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        !text[..i].chars().next_back().is_some_and(is_id) && !text[i + word.len()..].chars().next().is_some_and(is_id)
    })
}

/// What an importer of `path` must spell out: the module's file stem, or its directory name for
/// index/`__init__`/`mod`/`lib`/`main` files and for Go (which imports packages by directory).
/// A file that is its directory's module: importers name the directory, or nothing at all.
fn is_dir_module(path: &str) -> bool {
    let file = path.rsplit('/').next().unwrap_or(path);
    matches!(file.split('.').next().unwrap_or(file), "index" | "__init__" | "mod" | "lib" | "main")
}

fn module_token(path: &str) -> Option<String> {
    let file = path.rsplit('/').next().unwrap_or(path);
    let stem = file.split('.').next().unwrap_or(file);
    let dir_name = parent(path).rsplit('/').next().filter(|d| !d.is_empty());
    // Kotlin importers name the package (`import a.util.slugify`), not the file.
    let by_dir = [".go", ".kt", ".scala", ".sc"].iter().any(|e| file.ends_with(e)) || is_dir_module(path);
    let token = match (by_dir, dir_name) {
        (true, Some(d)) => Some(d.to_string()),
        // Root-level Rust crate files are reached through `crate::`.
        (true, None) if file.ends_with(".rs") => Some("crate".to_string()),
        _ => (!stem.is_empty()).then(|| stem.to_string()),
    };
    // A name like `0` (chunked or generated output: `0.js`, `1.js`) is in nearly every file:
    // searching for it would pull in the whole repository.
    token.filter(|t| !t.bytes().all(|b| b.is_ascii_digit()))
}

/// The names other files use to reach a file without importing it: a Swift file's top-level
/// declarations, an Elixir file's modules.
fn declared_names(lang: Lang, parsed: &Parsed) -> impl Iterator<Item = &str> {
    parsed
        .symbols
        .iter()
        .filter(move |s| if lang == Lang::Ex { s.kind == "module" } else { !s.name.contains('.') })
        .map(|s| s.name.as_str())
}

/// The constant Zeitwerk expects a Ruby file to define: `price_calculator.rb` → `PriceCalculator`.
pub fn rb_constant(path: &str) -> Option<String> {
    let stem = path.strip_suffix(".rb")?.rsplit('/').next()?;
    let mut out = String::new();
    for part in stem.split('_').filter(|p| !p.is_empty()) {
        let mut cs = part.chars();
        out.extend(cs.next().map(|c| c.to_ascii_uppercase()));
        out.push_str(cs.as_str());
    }
    (!out.is_empty()).then_some(out)
}

/// File texts from a commit's tree, or from disk for the working tree.
fn read_many(root: &Path, source: git::Source, paths: &[String]) -> Vec<Option<String>> {
    match source {
        git::Source::Tree(r) => git::cat_files(root, &paths.iter().map(|p| format!("{r}:{p}")).collect::<Vec<_>>()),
        git::Source::WorkTree { .. } => paths.iter().map(|p| read_text(&root.join(p))).collect(),
    }
}

/// Whether a module name appears where the parser looks for imports: a quoted specifier
/// (TS/JS, Go), or an `import`/`from` statement (Python); Rust, Java, Kotlin, C#, PHP and Ruby files always
/// pass. A cheap test that skips parsing most `git grep` hits.
fn may_import(lang: Lang, text: &str, names: &[&str]) -> bool {
    // Rust `use` lists span lines; Java/Kotlin/C# use same-package classes without importing them.
    if !matches!(lang, Lang::Ts | Lang::Py | Lang::Go | Lang::Dart) {
        return true;
    }
    text.lines().any(|l| {
        let t = l.trim_start();
        let shaped = match lang {
            Lang::Py => t.starts_with("import ") || t.starts_with("from "),
            _ => t.contains(['\'', '"', '`']),
        };
        shaped && names.iter().any(|n| t.contains(n))
    })
}

/// Parses files on all cores, keeping input order.
fn parse_all(files: Vec<(String, Lang, String)>) -> Vec<(String, Parsed, String)> {
    let parse = |(p, lang, text): (String, Lang, String)| {
        let parsed = parser::parse(lang, &p, &text);
        (p, parsed, text)
    };
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8);
    if files.len() < 64 || threads < 2 {
        return files.into_iter().map(parse).collect();
    }
    let size = files.len().div_ceil(threads);
    let mut chunks: Vec<Vec<(String, Lang, String)>> = Vec::new();
    let mut it = files.into_iter().peekable();
    while it.peek().is_some() {
        chunks.push(it.by_ref().take(size).collect());
    }
    std::thread::scope(|s| {
        let handles: Vec<_> = chunks.into_iter().map(|c| s.spawn(move || c.into_iter().map(parse).collect::<Vec<_>>())).collect();
        handles.into_iter().flat_map(|h| h.join().expect("parser thread panicked")).collect()
    })
}

fn parent(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}

/// What every path below `dir` starts with: a sorted set is searched from there, not from its start.
fn dir_prefix(dir: &str) -> String {
    if dir.is_empty() { String::new() } else { format!("{dir}/") }
}

fn join(dir: &str, rel: &str) -> String {
    let mut parts: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    parts.join("/")
}

/// The `src` directory of the crate `from` belongs to.
fn crate_src(from: &str) -> String {
    let parts: Vec<&str> = from.split('/').collect();
    match parts[..parts.len() - 1].iter().rposition(|p| *p == "src") {
        Some(i) => parts[..=i].join("/"),
        None => parent(from).to_string(),
    }
}

/// The directory holding the child modules of the Rust module in `from`.
fn mod_dir(from: &str) -> String {
    let file = from.rsplit('/').next().unwrap_or(from);
    if matches!(file, "mod.rs" | "lib.rs" | "main.rs") {
        parent(from).to_string()
    } else {
        from.strip_suffix(".rs").unwrap_or(from).to_string()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Layer {
    Api,
    Auth,
    Data,
    Core,
    Infra,
    Tests,
    /// Prose, images and fonts: nothing that runs.
    Docs,
}

impl Layer {
    pub const ALL: [Layer; 7] = [Layer::Api, Layer::Auth, Layer::Data, Layer::Core, Layer::Infra, Layer::Tests, Layer::Docs];

    pub fn name(self) -> &'static str {
        match self {
            Layer::Api => "API/Routes",
            Layer::Auth => "Auth/Security",
            Layer::Data => "Data/Schema",
            Layer::Core => "Core Logic",
            Layer::Infra => "Infra/Config",
            Layer::Tests => "Tests",
            Layer::Docs => "Docs and assets",
        }
    }
}

/// Classifies a path by its directories and file name; a file with routes counts as API.
pub fn classify(path: &str, parsed: &Parsed) -> Layer {
    let low = path.to_ascii_lowercase();
    let segs: Vec<&str> = low.split('/').collect();
    let file = segs[segs.len() - 1];
    let dirs = &segs[..segs.len() - 1];
    let stem = file.split('.').next().unwrap_or(file);
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e);
    let dir_is = |names: &[&str]| dirs.iter().any(|d| names.contains(d));
    let seg_has = |subs: &[&str]| segs.iter().any(|s| subs.iter().any(|x| s.contains(x)));

    if dir_is(&["test", "tests", "__tests__", "spec", "specs", "testdata", "e2e", "fixtures"])
        || file.contains(".test.")
        || file.contains(".spec.")
        || file.starts_with("test_")
        || stem.ends_with("_test")
        || stem.ends_with("_spec")
        || (matches!(ext, "java" | "kt" | "cs" | "php" | "swift" | "scala") && (stem.ends_with("test") || stem.ends_with("tests")))
        || (ext == "scala" && (stem.ends_with("spec") || stem.ends_with("suite")))
        || dirs.iter().any(|d| d.ends_with(".tests") || d.ends_with(".test"))
    {
        Layer::Tests
    } else if is_doc(&low, dirs, file, stem, ext) {
        Layer::Docs
    } else if low.starts_with(".github/")
        || dir_is(&["infra", "deploy", "deployment", "k8s", "helm", "terraform", ".circleci", "ci", "config", "configs"])
        || [
            "package.json", "package-lock.json", "yarn.lock", "pnpm-lock.yaml", "cargo.toml", "cargo.lock", "go.mod",
            "go.sum", "requirements.txt", "pyproject.toml", "dockerfile", "makefile", "tsconfig.json",
        ]
        .contains(&file)
        || matches!(ext, "yml" | "yaml" | "toml" | "tf" | "ini" | "cfg" | "lock")
        || file.starts_with(".env")
        || file.contains(".config.")
        || matches!(stem, "config" | "settings")
    {
        Layer::Infra
    } else if matches!(ext, "sql" | "prisma")
        || dir_is(&["migrations", "migration", "migrate", "db", "database", "models", "model", "schema", "schemas", "entities", "entity"])
        || seg_has(&["schema", "migration"])
        || matches!(stem, "models" | "model" | "db" | "database")
    {
        Layer::Data
    } else if seg_has(&["auth", "security", "session", "jwt", "oauth", "permission", "guard", "login", "crypto", "rbac"]) {
        Layer::Auth
    } else if !parsed.routes.is_empty()
        // Folder names alone do not make a UI component (`routes/Page.tsx`) an endpoint.
        || (!matches!(ext, "tsx" | "jsx" | "vue" | "svelte")
            && (dir_is(&["api", "routes", "route", "routers", "router", "controllers", "controller", "handlers", "handler", "endpoints", "views"])
                || matches!(stem, "routes" | "router" | "urls" | "views" | "handlers" | "controller" | "controllers" | "api")))
    {
        Layer::Api
    } else {
        Layer::Core
    }
}

/// Prose, licences, images, fonts and media. Markdown that instructs an agent or a tool
/// (`CLAUDE.md`, a skill, a prompt, anything under `.github/`) changes behaviour: it is not a document.
fn is_doc(low: &str, dirs: &[&str], file: &str, stem: &str, ext: &str) -> bool {
    const INSTRUCTIONS: [&str; 5] = ["claude.md", "agents.md", "gemini.md", "skill.md", "copilot-instructions.md"];
    if low.starts_with(".github/")
        || INSTRUCTIONS.contains(&file)
        || dirs.iter().any(|d| matches!(*d, ".claude" | ".agents" | ".cursor" | "prompts" | "skills"))
    {
        return false;
    }
    let prose = matches!(ext, "md" | "mdx" | "markdown" | "rst" | "adoc")
        || (ext == "txt" && !["requirements", "constraints", "cmakelists"].iter().any(|s| stem.starts_with(s)))
        || (matches!(ext, "" | "txt")
            && ["license", "licence", "notice", "authors", "contributors", "copying", "changelog", "readme"].iter().any(|s| stem.starts_with(s)));
    let asset = matches!(
        ext,
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "ico" | "bmp" | "svg" | "woff" | "woff2" | "ttf" | "otf" | "eot" | "pdf" | "mp3" | "mp4" | "webm" | "mov"
    );
    prose || asset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_and_assets_are_their_own_layer() {
        let layer = |p: &str| classify(p, &Parsed::default());
        for doc in ["README.md", "LICENSE", "docs/guide/install.rst", "docs/assets/fonts/plex.woff2", "src/icons/logo.svg", "config/NOTES.md", "CHANGELOG"] {
            assert_eq!(layer(doc), Layer::Docs, "{doc}");
        }
        // Dependencies, build files and tests keep their layers.
        assert_eq!(layer("requirements.txt"), Layer::Infra);
        assert_eq!(layer("tests/fixtures/sample.md"), Layer::Tests);
        assert_eq!(layer("CMakeLists.txt"), Layer::Core);
        assert_eq!(layer("src/license.ts"), Layer::Core);
        // Instructions to an agent or a tool are behaviour, not prose.
        for not in ["CLAUDE.md", "AGENTS.md", ".agents/skills/refract/SKILL.md", "prompts/system.md", ".github/pull_request_template.md"] {
            assert_ne!(layer(not), Layer::Docs, "{not}");
        }
    }

    #[test]
    fn words_answer_like_mentions() {
        let text = "class OrderMailer < ApplicationMailer\n  def send_now(order_id, $scope) = Order::Line.find(order_id)\nend\n";
        let words = Words::of(text);
        for word in ["OrderMailer", "Order", "Line", "order_id", "order", "Mailer", "$scope", "scope", "Order::Line", "Order::", "find", "fin", ""] {
            assert_eq!(words.has(word), mentions(text, word), "{word:?}");
        }
    }

    #[test]
    fn module_tokens() {
        assert_eq!(module_token("src/pricing.ts").as_deref(), Some("pricing"));
        assert_eq!(module_token("src/cart/index.ts").as_deref(), Some("cart"));
        assert_eq!(module_token("pricing/total.go").as_deref(), Some("pricing"));
        assert_eq!(module_token("src/v2.ts").as_deref(), Some("v2"));
        assert_eq!(module_token("third_party/chunks/0.js"), None, "numeric names match everything");
        assert_eq!(module_token("third_party/1234/index.js"), None);
    }

    #[test]
    fn vendored_directories() {
        assert_eq!(vendored_dir("node_modules/pkg/a.js"), Some("node_modules"));
        assert_eq!(vendored_dir("web/node_modules/pkg/a.js"), Some("web/node_modules"));
        assert_eq!(vendored_dir("a/b/dist/main.js"), Some("a/b/dist"));
        assert_eq!(vendored_dir("scripts/build"), None, "a file, not a directory");
        assert_eq!(vendored_dir("src/vendor.ts"), None);
        assert_eq!(vendored_dir("src/distribution/a.ts"), None);
    }
}
