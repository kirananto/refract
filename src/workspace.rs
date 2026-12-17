//! TypeScript module resolution beyond relative paths: `compilerOptions.paths` aliases from
//! the nearest tsconfig.json (following `extends` and project `references`), and the packages
//! of a monorepo by their package.json `name`, entry fields and `exports` map.

use std::collections::BTreeMap;

use crate::json::{self, Json};

struct Config {
    dir: String,
    base_url: Option<String>,
    paths: Vec<(String, Vec<String>)>,
    /// Repo path of the config this one extends.
    extends: Option<String>,
    /// Repo paths of the configs it lists under `references`.
    references: Vec<String>,
}

struct Package {
    dir: String,
    /// `source`, `types`, `module`, `main` (as written).
    entries: Vec<String>,
    /// `exports`: subpath (`.`, `./button`, `./utils/*`) → targets under every condition.
    exports: Vec<(String, Vec<String>)>,
}

#[derive(Default)]
pub struct Workspace {
    configs: BTreeMap<String, Config>,
    packages: BTreeMap<String, Package>,
}

impl Workspace {
    /// The config and manifest files among `paths` to read.
    pub fn files(paths: &[String]) -> Vec<String> {
        paths
            .iter()
            .filter(|p| {
                let f = p.rsplit('/').next().unwrap_or(p);
                (f.starts_with("tsconfig") && f.ends_with(".json")) || (f == "package.json" && p.contains('/'))
            })
            .cloned()
            .collect()
    }

    /// Builds from `(path, text)` of the files `files` listed.
    pub fn load(files: Vec<(String, String)>) -> Workspace {
        let mut w = Workspace::default();
        for (path, text) in files {
            let Some(v) = json::parse(&text) else { continue };
            let dir = parent(&path).to_string();
            if path.ends_with("package.json") {
                if let Some(name) = v.get("name").and_then(Json::as_str) {
                    let entries = ["source", "types", "typings", "module", "main"]
                        .iter()
                        .filter_map(|k| v.get(k).and_then(Json::as_str).map(String::from))
                        .collect();
                    let exports = match v.get("exports") {
                        // Keys are subpaths (`"."`, `"./button"`) or, with none, conditions of `.`.
                        Some(Json::Obj(kv)) if kv.iter().any(|(k, _)| k.starts_with('.')) => {
                            kv.iter().map(|(k, t)| (k.clone(), targets(t))).collect()
                        }
                        Some(e) => vec![(".".to_string(), targets(e))],
                        None => Vec::new(),
                    };
                    w.packages.insert(name.to_string(), Package { dir, entries, exports });
                }
                continue;
            }
            let co = v.get("compilerOptions");
            let paths = match co.and_then(|c| c.get("paths")) {
                Some(Json::Obj(kv)) => kv
                    .iter()
                    .map(|(k, t)| {
                        let targets = match t {
                            Json::Arr(a) => a.iter().filter_map(Json::as_str).map(String::from).collect(),
                            _ => Vec::new(),
                        };
                        (k.clone(), targets)
                    })
                    .collect(),
                _ => Vec::new(),
            };
            let extends = v.get("extends").and_then(Json::as_str).filter(|e| e.starts_with('.')).map(|e| {
                let p = join(&dir, e);
                if p.ends_with(".json") { p } else { format!("{p}.json") }
            });
            let base_url = co.and_then(|c| c.get("baseUrl")).and_then(Json::as_str).map(|b| join(&dir, b));
            // `{ "path": "./tsconfig.app.json" }`, or a directory holding a tsconfig.json.
            let references = match v.get("references") {
                Some(Json::Arr(a)) => a
                    .iter()
                    .filter_map(|r| r.get("path").and_then(Json::as_str))
                    .map(|r| if r.ends_with(".json") { join(&dir, r) } else { join(&join(&dir, r), "tsconfig.json") })
                    .collect(),
                _ => Vec::new(),
            };
            w.configs.insert(path, Config { dir, base_url, paths, extends, references });
        }
        w
    }

    /// Repo paths (without extension) that `spec`, imported from `from`, may point at.
    pub fn resolve(&self, from: &str, spec: &str) -> Vec<String> {
        let aliased = self.alias(from, spec);
        if !aliased.is_empty() {
            return aliased;
        }
        // The longest package name that `spec` starts with.
        let pkg = self
            .packages
            .iter()
            .filter(|(name, _)| spec == name.as_str() || spec.strip_prefix(name.as_str()).is_some_and(|r| r.starts_with('/')))
            .max_by_key(|(name, _)| name.len());
        let Some((name, p)) = pkg else { return Vec::new() };
        let rest = spec[name.len()..].trim_start_matches('/');
        // An `exports` map decides what a subpath means; the longest pattern prefix wins.
        let subpath = if rest.is_empty() { ".".to_string() } else { format!("./{rest}") };
        let exported = p
            .exports
            .iter()
            .filter_map(|(pat, targets)| {
                let captured = match pat.split_once('*') {
                    Some((pre, suf)) => subpath.strip_prefix(pre)?.strip_suffix(suf)?,
                    None if *pat == subpath => "",
                    None => return None,
                };
                Some((pat.split('*').next().unwrap_or("").len(), captured, targets))
            })
            .max_by_key(|(len, ..)| *len);
        let mut out = Vec::new();
        let mut entry = |e: &str| {
            let e = e.trim_start_matches("./");
            let stem = [".d.ts", ".d.mts", ".js", ".mjs", ".cjs", ".ts", ".tsx"].iter().find_map(|x| e.strip_suffix(x)).unwrap_or(e);
            // Built output usually mirrors `src/`.
            for built in ["dist/", "lib/", "build/", "out/"] {
                if let Some(r) = stem.strip_prefix(built) {
                    out.push(join(&p.dir, &format!("src/{r}")));
                }
            }
            out.push(join(&p.dir, stem));
        };
        if let Some((_, captured, targets)) = exported {
            targets.iter().for_each(|t| entry(&t.replace('*', captured)));
        }
        if !rest.is_empty() {
            out.extend([join(&p.dir, rest), join(&p.dir, &format!("src/{rest}"))]);
            return out;
        }
        p.entries.iter().for_each(|e| entry(e));
        out.push(join(&p.dir, "src/index"));
        out.push(join(&p.dir, "index"));
        out
    }

    /// A `compilerOptions.paths` match from the tsconfig nearest to `from`, or from a project it
    /// references (a solution-style tsconfig.json keeps `paths` in `tsconfig.app.json`).
    fn alias(&self, from: &str, spec: &str) -> Vec<String> {
        let mut dir = parent(from);
        let nearest = loop {
            if let Some(c) = self.configs.get(&join(dir, "tsconfig.json")) {
                break c;
            }
            if dir.is_empty() {
                return Vec::new();
            }
            dir = parent(dir);
        };
        std::iter::once(nearest)
            .chain(nearest.references.iter().filter_map(|r| self.configs.get(r)))
            .map(|c| self.alias_in(c, spec))
            .find(|hit| !hit.is_empty())
            .unwrap_or_default()
    }

    fn alias_in(&self, nearest: &Config, spec: &str) -> Vec<String> {
        // Follow `extends` to the config that declares `paths`; `baseUrl` may come from any level.
        let (mut cfg, mut base_url) = (nearest, nearest.base_url.clone());
        for _ in 0..8 {
            if !cfg.paths.is_empty() {
                break;
            }
            match cfg.extends.as_ref().and_then(|e| self.configs.get(e)) {
                Some(next) => {
                    cfg = next;
                    base_url = base_url.or_else(|| next.base_url.clone());
                }
                None => return Vec::new(),
            }
        }
        let base = cfg.base_url.clone().or(base_url).unwrap_or_else(|| cfg.dir.clone());
        // TypeScript picks the pattern with the longest prefix before `*`.
        let best = cfg
            .paths
            .iter()
            .filter_map(|(pat, targets)| {
                let captured = match pat.split_once('*') {
                    Some((pre, suf)) => spec.strip_prefix(pre)?.strip_suffix(suf)?,
                    None if pat == spec => "",
                    None => return None,
                };
                Some((pat.split('*').next().unwrap_or("").len(), captured, targets))
            })
            .max_by_key(|(len, ..)| *len);
        best.map(|(_, captured, targets)| targets.iter().map(|t| join(&base, &t.replace('*', captured))).collect())
            .unwrap_or_default()
    }

    /// The package names to search for when looking for importers of `path`.
    pub fn package_of(&self, path: &str) -> Option<&str> {
        self.packages
            .iter()
            .filter(|(_, p)| !p.dir.is_empty() && path.starts_with(&format!("{}/", p.dir)))
            .max_by_key(|(_, p)| p.dir.len())
            .map(|(name, _)| name.as_str())
    }
}

/// Every file an `exports` value names, under any condition (`import`, `types`, `default`, …).
fn targets(v: &Json) -> Vec<String> {
    match v {
        Json::Str(s) => vec![s.clone()],
        Json::Obj(kv) => kv.iter().flat_map(|(_, t)| targets(t)).collect(),
        Json::Arr(a) => a.iter().flat_map(targets).collect(),
        _ => Vec::new(),
    }
}

fn parent(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn ws() -> Workspace {
        Workspace::load(vec![
            ("tsconfig.base.json".into(), "{ \"compilerOptions\": { \"baseUrl\": \".\", \"paths\": { \"#lib/*\": [\"libs/shared/src/*\"], \"#lib/money/*\": [\"libs/money/*\"], \"#cfg\": [\"config/index.ts\"] } } }".into()),
            ("apps/web/tsconfig.json".into(), "{ // app\n \"extends\": \"../../tsconfig.base\", \"compilerOptions\": { \"strict\": true, }, }".into()),
            ("apps/api/tsconfig.json".into(), "{ \"compilerOptions\": { \"paths\": { \"@/*\": [\"./src/*\"] } } }".into()),
            ("packages/ui/package.json".into(), "{ \"name\": \"@acme/ui\", \"main\": \"./dist/index.js\", \"types\": \"dist/index.d.ts\" }".into()),
            ("packages/ui-kit/package.json".into(), "{ \"name\": \"@acme/ui-kit\" }".into()),
            ("packages/core/package.json".into(), "{ \"name\": \"@acme/core\", \"exports\": { \".\": { \"types\": \"./dist/index.d.ts\", \"import\": \"./dist/index.mjs\" }, \"./money\": \"./dist/currency/money.js\", \"./hooks/*\": { \"default\": \"./dist/react/hooks/*.js\" } } }".into()),
            ("packages/one/package.json".into(), "{ \"name\": \"@acme/one\", \"exports\": { \"import\": \"./lib/entry.mjs\", \"require\": \"./lib/entry.cjs\" } }".into()),
            ("site/tsconfig.json".into(), "{ \"files\": [], \"references\": [{ \"path\": \"./tsconfig.node.json\" }, { \"path\": \"./tsconfig.app.json\" }, { \"path\": \"../tools\" }] }".into()),
            ("site/tsconfig.node.json".into(), "{ \"compilerOptions\": { \"composite\": true } }".into()),
            ("site/tsconfig.app.json".into(), "{ \"compilerOptions\": { \"paths\": { \"~app/*\": [\"./src/*\"] } } }".into()),
            ("tools/tsconfig.json".into(), "{ \"compilerOptions\": { \"paths\": { \"~tools/*\": [\"./lib/*\"] } } }".into()),
        ])
    }

    #[test]
    fn tsconfig_paths() {
        let w = ws();
        assert_eq!(w.resolve("apps/web/src/cart.ts", "#lib/pricing"), vec!["libs/shared/src/pricing"]);
        assert_eq!(w.resolve("apps/web/src/cart.ts", "#lib/money/fx"), vec!["libs/money/fx"], "longest prefix wins");
        assert_eq!(w.resolve("apps/web/src/cart.ts", "#cfg"), vec!["config/index.ts"]);
        assert_eq!(w.resolve("apps/api/src/routes/a.ts", "@/db/client"), vec!["apps/api/src/db/client"], "no baseUrl: relative to the config");
        assert!(w.resolve("apps/api/src/a.ts", "#lib/pricing").is_empty(), "apps/api does not extend the base");
        assert!(w.resolve("scripts/x.ts", "#lib/pricing").is_empty(), "no tsconfig above");
    }

    #[test]
    fn workspace_packages() {
        let w = ws();
        let root = w.resolve("apps/web/src/a.ts", "@acme/ui");
        assert!(root.contains(&"packages/ui/src/index".to_string()) && root.contains(&"packages/ui/dist/index".to_string()), "{root:?}");
        assert_eq!(w.resolve("apps/web/src/a.ts", "@acme/ui-kit/button"), vec!["packages/ui-kit/button", "packages/ui-kit/src/button"]);
        assert!(w.resolve("apps/web/src/a.ts", "@acme/uix").is_empty());
        assert_eq!(w.package_of("packages/ui-kit/src/button.tsx"), Some("@acme/ui-kit"));
        assert_eq!(w.package_of("apps/web/src/a.ts"), None);
    }

    #[test]
    fn exports_maps() {
        let w = ws();
        let has = |spec: &str, want: &str| {
            let got = w.resolve("apps/web/src/a.ts", spec);
            assert!(got.contains(&want.to_string()), "{spec}: {got:?}");
        };
        has("@acme/core", "packages/core/src/index");
        has("@acme/core/money", "packages/core/src/currency/money");
        has("@acme/core/hooks/useCart", "packages/core/src/react/hooks/useCart");
        has("@acme/core/unlisted", "packages/core/src/unlisted");
        has("@acme/one", "packages/one/src/entry");
    }

    #[test]
    fn tsconfig_references() {
        let w = ws();
        assert_eq!(w.resolve("site/src/pages/home.tsx", "~app/cart/total"), vec!["site/src/cart/total"], "paths of a referenced file");
        assert_eq!(w.resolve("site/src/pages/home.tsx", "~tools/build"), vec!["tools/lib/build"], "a referenced directory's tsconfig.json");
        assert!(w.resolve("site/src/pages/home.tsx", "~other/x").is_empty());
    }
}
