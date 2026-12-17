//! Animated, GitHub-safe SVG: CSS `@keyframes` only, no scripts, light/dark adaptive.
//!
//! Reads top to bottom: a header with the verdict, the PR's numbers and its issues by
//! severity; then left to right the files this PR changes (each symbol change in words,
//! numbered issue markers) and the unchanged files that depend on them (red when a caller
//! will break); then the numbered issues as a table.

use std::fmt::Write;

use super::{basename, change_words, depend, dirname, headline, plain, plural, sev_color, status_word, truncate, view, xml, Card, Dependent};
use crate::checks::Severity;
use crate::git::Status;
use crate::parser::Change;
use crate::report::{Report, HIGH_BLAST};

const W: usize = 980;
const PAD: usize = 28;
const HEAD_H: usize = 188;
/// Left column x: the margin leaves room for arcs between changed files.
const LX: usize = 56;
const LW: usize = 408;
const RX: usize = 604;
const RW: usize = W - PAD - RX;
const TOP: usize = HEAD_H + 62;
const CARD_HEAD: usize = 40;
const DEP_H: usize = 52;
const MAX_CARDS: usize = 12;
const MAX_DEPS: usize = 10;
const MAX_LINES: usize = 3;
const MAX_ISSUES: usize = 10;
const ROW_H: usize = 30;

const STYLE: &str = r#"
svg{font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","Noto Sans",Helvetica,Arial,sans-serif}
.mono,.sym,.uses,.loc,.lang-t,.ref{font-family:ui-monospace,SFMono-Regular,"SF Mono",Menlo,Consolas,monospace}
.bg{fill:#f6f7f9;stroke:#d9dde3}
.hd{fill:#0d0e18}
.brand{font-size:13px;font-weight:650;fill:#ffffff;letter-spacing:-.01em}
.ref{font-size:12px;fill:#a3a6bd}
.pill-t{font-size:12px;font-weight:700;letter-spacing:.08em;fill:#ffffff}
.headline{font-size:19px;font-weight:650;fill:#ffffff;letter-spacing:-.015em}
.stat{font-size:20px;font-weight:650;fill:#ffffff;letter-spacing:-.02em}
.stat-l{font-size:10px;font-weight:600;letter-spacing:.1em;fill:#8d90a8}
.plus{fill:#4ade80}.minus{fill:#f87171}.amber{fill:#fbbf24}
.vsep{stroke:#ffffff;stroke-opacity:.12}
.track{fill:#ffffff;fill-opacity:.1}
.legend{font-size:11.5px;fill:#c4c6d6}
.shine{fill:#ffffff;opacity:.55;animation:shine 4.5s ease-in-out infinite}
.col{font-size:11px;font-weight:650;letter-spacing:.09em;fill:#59636e}
.count{fill:#e6e9ee}.count-t{font-size:10.5px;font-weight:700;fill:#59636e}
.box{fill:#ffffff;stroke:#dfe3e8}
.card.crit .box{stroke:#ef4444;stroke-width:1.5}
.card.high .box{stroke:#f97316;stroke-width:1.5}
.card-head{fill:#fbfbfc}
.card.crit .card-head{fill:#fff4f4}.card.high .card-head{fill:#fff7f0}
.hair{stroke:#eceef1}
.accent{fill:#f59e0b}.card.new .accent{fill:#22c55e}.card.gone .accent{fill:#8c959f}
.card.crit .accent{fill:#ef4444}.card.high .accent{fill:#f97316}
.chip{fill:none;stroke:#cfd5dc}.chip-t{font-size:9px;font-weight:700;letter-spacing:.08em;fill:#59636e}
.card.new .chip{stroke:#86efac}.card.new .chip-t{fill:#15803d}
.card.gone .chip-t{fill:#8c959f}
.lang-t{font-size:9px;font-weight:700;fill:#ffffff}
.name{font-size:14px;font-weight:650;fill:#1f2328;letter-spacing:-.01em}
.dir{font-size:11.5px;fill:#818b98}
.sym{font-size:12.5px;font-weight:600;fill:#1f2328}
.g-add .gbox{fill:#dcfce7}.g-mod .gbox{fill:#fef3c7}.g-sig .gbox{fill:#ffedd5}.g-del .gbox{fill:#fee2e2}
.gt{font-size:12px;font-weight:800;font-family:ui-monospace,SFMono-Regular,Menlo,monospace}
.g-add .gt{fill:#15803d}.g-mod .gt{fill:#b45309}.g-sig .gt{fill:#c2410c}.g-del .gt{fill:#b91c1c}
.what{font-size:11.5px;fill:#59636e}
.foot{font-size:11.5px;fill:#59636e}.warn{fill:#c2410c;font-weight:600}
.dep .box{fill:#ffffff;stroke:#dfe3e8;stroke-dasharray:4 3}
.dep.broken .box{fill:#fff8f8;stroke:#ef4444;stroke-dasharray:none;stroke-width:1.5}
.dname{font-size:13px;font-weight:650;fill:#1f2328}
.uses{font-size:11.5px;fill:#59636e}
.bad{fill:#ef4444}.bad-t{font-size:9px;font-weight:700;letter-spacing:.08em;fill:#ffffff}
.port{fill:#ffffff;stroke:#8c959f;stroke-width:1.5}.port.hot{stroke:#ef4444}
.link{fill:none;stroke:#8c959f;stroke-width:1.25;opacity:.6}
.link.broken{stroke:#ef4444;stroke-width:2;opacity:1;stroke-dasharray:7 5;animation:flow 1s linear infinite}
.inner{fill:none;stroke:#8c959f;stroke-width:1.25}
.ah{fill:#8c959f}.ah-bad{fill:#ef4444}
.num{font-size:11px;font-weight:700;fill:#ffffff}
.ring{fill:none;stroke-width:2;transform-box:fill-box;transform-origin:center;animation:ping 1.8s cubic-bezier(0,0,.2,1) infinite}
.table{fill:#ffffff;stroke:#dfe3e8}
.th{fill:#f3f4f6}.th-t{font-size:10px;font-weight:700;letter-spacing:.09em;fill:#59636e}
.zebra{fill:#fafbfc}
.sevp-t{font-size:10px;font-weight:700;letter-spacing:.06em}
.loc{font-size:12px;fill:#59636e}
.msg{font-size:12.5px;fill:#1f2328}
.fine{font-size:11px;fill:#818b98}
.fine-b{font-size:11px;font-weight:650;fill:#59636e}
@keyframes flow{to{stroke-dashoffset:-24}}
@keyframes ping{0%{transform:scale(1);opacity:.9}80%,100%{transform:scale(1.9);opacity:0}}
@keyframes shine{0%{transform:translateX(-160px)}60%,100%{transform:translateX(1140px)}}
@media (prefers-color-scheme:dark){
.bg{fill:#0d1117;stroke:#30363d}.hd{fill:#10121c}
.name,.sym,.dname,.msg{fill:#e6edf3}
.col,.what,.foot,.uses,.loc,.chip-t,.th-t,.count-t,.fine-b{fill:#9198a1}.dir,.fine{fill:#6e7681}
.box,.table{fill:#161b22;stroke:#30363d}.card-head{fill:#1a1f27}.hair{stroke:#262c34}
.card.crit .card-head{fill:#2a1517}.card.high .card-head{fill:#2a1c12}
.chip{stroke:#3d444d}.card.new .chip{stroke:#1f6f3f}.card.new .chip-t{fill:#4ade80}
.g-add .gbox{fill:#0f2e1a}.g-mod .gbox{fill:#3a2a06}.g-sig .gbox{fill:#3a1f0b}.g-del .gbox{fill:#3b1215}
.g-add .gt{fill:#4ade80}.g-mod .gt{fill:#fbbf24}.g-sig .gt{fill:#fb923c}.g-del .gt{fill:#f87171}
.dep .box{fill:#0d1117;stroke:#3d444d}.dep.broken .box{fill:#21110f}
.count{fill:#21262d}.th{fill:#1c2128}.zebra{fill:#11161d}
.port{fill:#0d1117}.warn{fill:#fb923c}.link,.inner{stroke:#6e7681}.ah{fill:#6e7681}
}
@media (prefers-reduced-motion:reduce){.link.broken,.ring,.shine{animation:none}.shine{opacity:0}}
"#;

/// Rough text widths for layout (no font metrics in a zero-dependency binary).
fn width(s: &str, px_per_char: f64) -> usize {
    (s.chars().count() as f64 * px_per_char).ceil() as usize
}

fn lines(c: &Card) -> usize {
    let n = c.file.deltas.len();
    (n.min(MAX_LINES) + usize::from(n > MAX_LINES)).max(1)
}

fn card_h(c: &Card) -> usize {
    CARD_HEAD + 20 * (lines(c) + usize::from(!c.file.impacted.is_empty())) + 12
}

/// Badge text and color for a file: its extension, colored by language.
fn lang_badge(path: &str) -> (String, &'static str) {
    let file = basename(path);
    let ext = file.rsplit_once('.').map_or("", |(_, e)| e).to_ascii_lowercase();
    let color = match ext.as_str() {
        "ts" | "tsx" | "mts" | "cts" => "#3178c6",
        "js" | "jsx" | "mjs" | "cjs" => "#c9a400",
        "py" => "#3572a5",
        "rs" => "#b7410e",
        "go" => "#00add8",
        "java" => "#b07219",
        "kt" | "kts" => "#7f52ff",
        "cs" => "#178600",
        "php" => "#4f5d95",
        "rb" => "#cc342d",
        "sql" => "#e38c00",
        _ => "#6e7781",
    };
    let label = if ext.is_empty() { "FILE".to_string() } else { ext.chars().take(4).collect::<String>().to_ascii_uppercase() };
    (label, color)
}

pub fn render(r: &Report) -> String {
    let v = view(r, MAX_CARDS, MAX_DEPS);

    // Layout: stack each column from TOP.
    let mut card_y = Vec::new();
    let mut y = TOP;
    for c in &v.cards {
        card_y.push(y);
        y += card_h(c) + 14;
    }
    let left_end = y + if v.hidden_cards > 0 { 22 } else { 0 };
    let mut dep_y = Vec::new();
    let mut y = TOP;
    for _ in &v.dependents {
        dep_y.push(y);
        y += DEP_H + 10;
    }
    let right_end = y + if v.hidden_dependents > 0 { 22 } else { 0 };
    let graph_end = left_end.max(right_end).max(TOP + DEP_H + 10);
    let issues_top = graph_end + 34;
    let shown = r.findings.len().min(MAX_ISSUES);
    let rows = shown.max(1) + usize::from(r.findings.len() > MAX_ISSUES);
    let table_end = issues_top + 16 + 28 + rows * ROW_H;
    let height = table_end + 52;

    let mut o = String::with_capacity(24 * 1024);
    let _ = write!(
        o,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{height}" viewBox="0 0 {W} {height}" role="img" aria-label="refract PR projection: risk {}">"#,
        r.risk.name()
    );
    let _ = write!(o, "\n<title>refract · {} → {} · risk {}</title>\n<style>{STYLE}</style>\n", xml(&r.base), xml(&r.head), r.risk.name());
    let head = format!("M0.5 14.5A14 14 0 0 1 14.5 0.5H{}A14 14 0 0 1 {} 14.5V{HEAD_H}H0.5Z", W - 15, W as f64 - 0.5);
    let _ = write!(
        o,
        concat!(
            r#"<defs><marker id="rf-ah" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path class="ah" d="M0,0L10,5L0,10z"/></marker>"#,
            r#"<marker id="rf-ah-bad" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path class="ah-bad" d="M0,0L10,5L0,10z"/></marker>"#,
            r#"<clipPath id="rf-hc"><path d="{head}"/></clipPath>"#,
            r##"<linearGradient id="rf-spec" x1="0" x2="1"><stop offset="0" stop-color="#6d5bff"/><stop offset=".55" stop-color="#ee4c9a"/><stop offset="1" stop-color="#ff8a3d"/></linearGradient>"##,
            r##"<linearGradient id="rf-shine" x1="0" x2="1"><stop offset="0" stop-color="#fff" stop-opacity="0"/><stop offset=".5" stop-color="#fff"/><stop offset="1" stop-color="#fff" stop-opacity="0"/></linearGradient>"##,
            r##"<radialGradient id="rf-glow1" cx=".5" cy=".5" r=".5"><stop offset="0" stop-color="#6d5bff" stop-opacity=".55"/><stop offset="1" stop-color="#6d5bff" stop-opacity="0"/></radialGradient>"##,
            r##"<radialGradient id="rf-glow2" cx=".5" cy=".5" r=".5"><stop offset="0" stop-color="#ee4c9a" stop-opacity=".4"/><stop offset="1" stop-color="#ee4c9a" stop-opacity="0"/></radialGradient>"##,
            r#"<filter id="rf-grain" x="0" y="0" width="100%" height="100%"><feTurbulence type="fractalNoise" baseFrequency=".85" numOctaves="2" stitchTiles="stitch"/><feColorMatrix values="0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 .26 0 0 0 -.07"/><feComposite operator="in" in2="SourceGraphic"/></filter>"#,
            r##"<filter id="rf-sh" x="-5%" y="-10%" width="110%" height="130%"><feDropShadow dx="0" dy="1" stdDeviation="1.6" flood-color="#0d0e18" flood-opacity=".08"/></filter>"##,
            "</defs>"
        ),
        head = head
    );
    let _ = writeln!(o, "\n<rect class=\"bg\" x=\"0.5\" y=\"0.5\" width=\"{}\" height=\"{}\" rx=\"14\"/>", W - 1, height - 1);

    header(&mut o, r, &head);

    let right_title = if v.dependents.is_empty() { "NO OTHER FILE IMPORTS THESE" } else { "DEPEND ON THEM · NOT CHANGED" };
    column_title(&mut o, LX, "CHANGED IN THIS PR", r.files.len());
    column_title(&mut o, RX, right_title, r.blast.len());

    // Arcs between changed files, on the left margin.
    for (k, &(a, b)) in v.inner.iter().enumerate() {
        let (ya, yb) = (card_y[a] + CARD_HEAD / 2, card_y[b] + CARD_HEAD / 2);
        let cx = LX - 16 - 6 * (k % 4);
        let _ = writeln!(o, r#"<path class="inner" d="M{LX} {ya} C{cx} {ya} {cx} {yb} {} {yb}" marker-end="url(#rf-ah)"/>"#, LX - 1);
    }
    // Changed file → dependent, port to port.
    for l in &v.links {
        let (ax, ay) = (LX + LW + 4, card_y[l.from] + CARD_HEAD / 2);
        let (bx, by) = (RX - 6, dep_y[l.to] + DEP_H / 2);
        let (class, marker) = if l.broken { ("link broken", "rf-ah-bad") } else { ("link", "rf-ah") };
        let _ = writeln!(o, r#"<path class="{class}" d="M{ax} {ay} C{} {ay} {} {by} {bx} {by}" marker-end="url(#{marker})"/>"#, ax + 64, bx - 64);
    }

    for (k, (c, &y)) in v.cards.iter().zip(&card_y).enumerate() {
        card(&mut o, r, c, y, v.links.iter().any(|l| l.from == k));
    }
    if v.hidden_cards > 0 {
        let _ = writeln!(o, r#"<text class="foot" x="{LX}" y="{}">+{} more changed</text>"#, left_end - 10, plural(v.hidden_cards, "file", "files"));
    }
    for (d, &y) in v.dependents.iter().zip(&dep_y) {
        dependent(&mut o, d, y);
    }
    if v.dependents.is_empty() {
        let _ = writeln!(o, r#"<text class="foot" x="{RX}" y="{}">Nothing outside this PR is affected through imports.</text>"#, TOP + 18);
    }
    if v.hidden_dependents > 0 {
        let _ = writeln!(o, r#"<text class="foot" x="{RX}" y="{}">+{} more</text>"#, right_end - 10, plural(v.hidden_dependents, "file", "files"));
    }

    issues(&mut o, r, issues_top);
    footer(&mut o, height);
    o.push_str("</svg>\n");
    o
}

fn header(o: &mut String, r: &Report, head: &str) {
    let _ = writeln!(o, r#"<g clip-path="url(#rf-hc)"><path class="hd" d="{head}"/>"#);
    let _ = writeln!(o, r#"<ellipse cx="{}" cy="10" rx="300" ry="170" fill="url(#rf-glow1)"/><ellipse cx="{}" cy="{HEAD_H}" rx="260" ry="120" fill="url(#rf-glow2)"/>"#, W - 150, W - 40);
    let _ = writeln!(o, r##"<path d="{head}" fill="#000" filter="url(#rf-grain)"/>"##);
    let _ = writeln!(o, r#"<rect x="0" y="{}" width="{W}" height="3" fill="url(#rf-spec)"/><rect class="shine" x="0" y="{}" width="160" height="3" fill="url(#rf-shine)"/></g>"#, HEAD_H - 3, HEAD_H - 3);

    // Brand row: the mark, the name, the refs.
    let _ = writeln!(
        o,
        r##"<rect x="{PAD}" y="20" width="20" height="20" rx="5.5" fill="url(#rf-spec)"/><path d="M{} 35V29.5L{} 25.5H{}" fill="none" stroke="#fff" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/><text class="brand" x="{}" y="35">refract</text>"##,
        PAD as f64 + 6.5,
        PAD as f64 + 10.5,
        PAD as f64 + 14.5,
        PAD + 28
    );
    let _ = writeln!(o, r#"<text class="ref" x="{}" y="35" text-anchor="end">{} → {}</text>"#, W - PAD, xml(&r.base), xml(&r.head));

    // Verdict: risk pill and headline.
    let risk = r.risk.name();
    let pill_w = 26 + width(risk, 8.4);
    if risk == "CRITICAL" {
        let _ = write!(o, r#"<rect class="ring" x="{PAD}" y="58" width="{pill_w}" height="30" rx="8" stroke="{}"/>"#, r.risk.color());
    }
    let _ = writeln!(
        o,
        r#"<rect x="{PAD}" y="58" width="{pill_w}" height="30" rx="8" fill="{}"/><text class="pill-t" x="{}" y="77.5" text-anchor="middle">{risk}</text>"#,
        r.risk.color(),
        PAD + pill_w / 2
    );
    let hx = PAD + pill_w + 16;
    let room = (W - PAD - hx) / 10;
    let _ = writeln!(o, r#"<text class="headline" x="{hx}" y="80">{}</text>"#, xml(&truncate(&headline(r), room)));

    // The numbers, left to right.
    let (adds, dels) = r.files.iter().fold((0, 0), |(a, d), f| (a + f.added.len(), d + f.removed));
    let mut x = PAD;
    let stats: [(&str, String, &str); 4] = [
        ("FILES CHANGED", r.files.len().to_string(), ""),
        ("DEPENDENTS", r.blast.len().to_string(), ""),
        ("ISSUES", r.findings.len().to_string(), ""),
        ("TESTS", if r.tests_touched { "changed".to_string() } else { "none changed".to_string() }, if r.tests_touched { "plus" } else { "amber" }),
    ];
    let block = |o: &mut String, x: &mut usize, label: &str, value: &str, w: usize| {
        let _ = writeln!(o, r#"<text class="stat-l" x="{x}" y="128">{label}</text>{value}"#);
        *x += w.max(width(label, 7.2)) + 22;
        let _ = writeln!(o, r#"<line class="vsep" x1="{}" y1="118" x2="{}" y2="162"/>"#, *x - 11, *x - 11);
    };
    for (label, value, class) in &stats[..1] {
        let t = format!(r#"<text class="stat {class}" x="{x}" y="156">{value}</text>"#);
        block(o, &mut x, label, &t, width(value, 12.0));
    }
    let lines_value = format!(r#"<text class="stat" x="{x}" y="156"><tspan class="plus">+{adds}</tspan> <tspan class="minus">−{dels}</tspan></text>"#);
    block(o, &mut x, "LINES", &lines_value, width(&format!("+{adds} −{dels}"), 12.0));
    for (label, value, class) in &stats[1..] {
        let t = format!(r#"<text class="stat {class}" x="{x}" y="156">{value}</text>"#);
        block(o, &mut x, label, &t, width(value, 12.0));
    }

    // Issues by severity: a stacked bar and its legend.
    let bar_w = 250;
    let bx = W - PAD - bar_w;
    let _ = writeln!(o, r#"<text class="stat-l" x="{bx}" y="128">BY SEVERITY</text><rect class="track" x="{bx}" y="138" width="{bar_w}" height="8" rx="4"/>"#);
    let counts: Vec<(Severity, usize)> = [Severity::Critical, Severity::High, Severity::Medium, Severity::Info]
        .into_iter()
        .map(|s| (s, r.findings.iter().filter(|f| f.severity == s).count()))
        .filter(|(_, n)| *n > 0)
        .collect();
    let total: usize = counts.iter().map(|(_, n)| n).sum();
    if total == 0 {
        let _ = writeln!(o, r##"<rect x="{bx}" y="138" width="{bar_w}" height="8" rx="4" fill="#22c55e"/><text class="legend" x="{bx}" y="166">no issues found</text>"##);
        return;
    }
    let mut sx = bx as f64;
    for (k, (s, n)) in counts.iter().enumerate() {
        let w = bar_w as f64 * *n as f64 / total as f64;
        let gap = if k + 1 < counts.len() { 2.0 } else { 0.0 };
        let _ = write!(o, r#"<rect x="{sx:.1}" y="138" width="{:.1}" height="8" rx="2" fill="{}"/>"#, (w - gap).max(2.0), sev_color(*s));
        sx += w;
    }
    o.push('\n');
    let mut lx = bx;
    for (s, n) in &counts {
        let word = format!("{n} {}", s.name().to_lowercase());
        let _ = write!(o, r#"<circle cx="{}" cy="162" r="3.5" fill="{}"/><text class="legend" x="{}" y="166">{word}</text>"#, lx + 4, sev_color(*s), lx + 12);
        lx += 12 + width(&word, 6.2) + 16;
    }
    o.push('\n');
}

fn column_title(o: &mut String, x: usize, title: &str, n: usize) {
    let _ = write!(o, r#"<text class="col" x="{x}" y="{}">{title}</text>"#, TOP - 18);
    if n > 0 {
        let cx = x + width(title, 8.3) + 8;
        let label = n.to_string();
        let w = 12 + width(&label, 6.4);
        let _ = write!(
            o,
            r#"<rect class="count" x="{cx}" y="{}" width="{w}" height="16" rx="8"/><text class="count-t" x="{}" y="{}" text-anchor="middle">{label}</text>"#,
            TOP - 30,
            cx + w / 2,
            TOP - 18
        );
    }
    o.push('\n');
}

/// `linked`: an arrow leaves this card for a dependent on the right.
fn card(o: &mut String, r: &Report, c: &Card, y: usize, linked: bool) {
    let f = c.file;
    let class = match (c.alarm, f.status) {
        (Some(Severity::Critical), _) => "crit",
        (Some(_), _) => "high",
        (None, Status::Added) => "new",
        (None, Status::Deleted) => "gone",
        _ => "edited",
    };
    let h = card_h(c);
    let x = LX;
    let _ = writeln!(o, r#"<g class="node card {class}" data-file="{}"><title>{}</title>"#, xml(&f.path), xml(&f.path));
    let _ = writeln!(o, r#"<rect class="box" x="{x}" y="{y}" width="{LW}" height="{h}" rx="10" filter="url(#rf-sh)"/>"#);
    let _ = writeln!(
        o,
        r#"<path class="card-head" d="M{} {}H{}V{}H{}Z"/><line class="hair" x1="{}" y1="{}" x2="{}" y2="{}"/>"#,
        x + 6,
        y + 1,
        x + LW - 6,
        y + CARD_HEAD,
        x + 6,
        x + 1,
        y + CARD_HEAD,
        x + LW - 1,
        y + CARD_HEAD
    );
    let _ = writeln!(o, r#"<rect class="accent" x="{}" y="{}" width="4" height="{}" rx="2"/>"#, x + 6, y + 8, h - 16);

    // Language badge, file name, directory.
    let (lang, lang_color) = lang_badge(&f.path);
    let lang_w = 10 + width(&lang, 6.0);
    let _ = writeln!(
        o,
        r#"<rect x="{}" y="{}" width="{lang_w}" height="16" rx="4" fill="{lang_color}"/><text class="lang-t" x="{}" y="{}" text-anchor="middle">{lang}</text>"#,
        x + 18,
        y + 12,
        x + 18 + lang_w / 2,
        y + 23
    );
    let name_x = x + 18 + lang_w + 9;
    let name = truncate(basename(&f.path), 30);
    let _ = writeln!(o, r#"<text class="name" x="{name_x}" y="{}">{}</text>"#, y + 25, xml(&name));

    // Right side: status chip, then issue markers in finding order.
    let markers: Vec<&(usize, Severity)> = c.issues.iter().take(4).collect();
    let markers_w = markers.len() * 24 + if c.issues.len() > 4 { 26 } else { 0 };
    let word = status_word(f.status);
    let chip_w = 12 + width(word, 6.2);
    let chip_x = x + LW - 14 - markers_w - chip_w - if markers.is_empty() { 0 } else { 4 };
    let _ = writeln!(
        o,
        r#"<rect class="chip" x="{chip_x}" y="{}" width="{chip_w}" height="17" rx="4"/><text class="chip-t" x="{}" y="{}" text-anchor="middle">{word}</text>"#,
        y as f64 + 11.5,
        chip_x + chip_w / 2,
        y + 23
    );
    let dir_x = name_x + width(&name, 8.2) + 8;
    let dir_room = chip_x.saturating_sub(dir_x + 10) / 7;
    if dir_room > 3 && !dirname(&f.path).is_empty() {
        let _ = writeln!(o, r#"<text class="dir" x="{dir_x}" y="{}">{}</text>"#, y + 25, xml(&truncate(dirname(&f.path), dir_room)));
    }
    for (k, (num, sev)) in markers.iter().enumerate() {
        let cx = x + LW - 22 - (markers.len() - 1 - k) * 24;
        let cy = y + 20;
        if *sev == Severity::Critical {
            let _ = write!(o, r#"<circle class="ring" cx="{cx}" cy="{cy}" r="10" stroke="{}"/>"#, sev_color(*sev));
        }
        let _ = writeln!(
            o,
            r#"<circle cx="{cx}" cy="{cy}" r="10" fill="{}"/><text class="num" x="{cx}" y="{}" text-anchor="middle">{num}</text>"#,
            sev_color(*sev),
            cy + 4
        );
    }
    if c.issues.len() > 4 {
        let _ = writeln!(o, r#"<text class="foot" x="{}" y="{}" text-anchor="end">+{}</text>"#, x + LW - 16 - markers.len() * 24, y + 24, c.issues.len() - 4);
    }

    // One line per changed symbol, in words.
    let first = y + CARD_HEAD + 20;
    let mut row = 0;
    for d in f.deltas.iter().take(MAX_LINES) {
        let ly = first + 20 * row;
        let (glyph, gc) = match d.change {
            Change::Added => ("+", "g-add"),
            Change::Modified => ("~", "g-mod"),
            Change::SignatureChanged => ("!", "g-sig"),
            Change::Deleted => ("−", "g-del"),
        };
        let sym = truncate(&d.name, 30);
        let what_x = x + 44 + width(&sym, 7.6) + 10;
        let room = (x + LW).saturating_sub(what_x + 12) / 6;
        let _ = writeln!(
            o,
            r#"<g class="{gc}"><rect class="gbox" x="{}" y="{}" width="16" height="16" rx="4"/><text class="gt" x="{}" y="{}" text-anchor="middle">{glyph}</text></g><text class="sym" x="{}" y="{ly}">{}</text><text class="what" x="{what_x}" y="{ly}">{}</text>"#,
            x + 20,
            ly - 12,
            x + 28,
            ly,
            x + 44,
            xml(&sym),
            xml(&truncate(&change_words(d), room.max(4)))
        );
        row += 1;
    }
    if f.deltas.len() > MAX_LINES {
        let _ = writeln!(o, r#"<text class="what" x="{}" y="{}">+{} more</text>"#, x + 44, first + 20 * row, plural(f.deltas.len() - MAX_LINES, "symbol", "symbols"));
        row += 1;
    }
    if f.deltas.is_empty() {
        let what = match f.status {
            Status::Deleted => "file deleted".to_string(),
            _ => format!("+{} −{} lines, no exported symbol changed", f.added.len(), f.removed),
        };
        let _ = writeln!(o, r#"<text class="what" x="{}" y="{}">{}</text>"#, x + 20, first + 20 * row, xml(&what));
        row += 1;
    }
    if !f.impacted.is_empty() {
        let wide = f.impacted.len() >= HIGH_BLAST && !r.tests_touched;
        let text = format!(
            "↳ {}{}",
            depend(f.impacted.len(), "file", "this"),
            if wide { " · no tests changed" } else { "" }
        );
        let _ = writeln!(o, r#"<text class="foot{}" x="{}" y="{}">{}</text>"#, if wide { " warn" } else { "" }, x + 20, first + 20 * row, xml(&text));
    }
    if linked {
        let hot = c.issues.iter().any(|(_, s)| *s <= Severity::High);
        let _ = writeln!(o, r#"<circle class="port{}" cx="{}" cy="{}" r="4"/>"#, if hot { " hot" } else { "" }, x + LW, y + CARD_HEAD / 2);
    }
    o.push_str("</g>\n");
}

fn dependent(o: &mut String, d: &Dependent, y: usize) {
    let x = RX;
    let class = if d.broken { "dep broken" } else { "dep" };
    let _ = writeln!(o, r#"<g class="node {class}" data-file="{}"><title>{}</title>"#, xml(&d.path), xml(&d.path));
    let _ = writeln!(o, r#"<rect class="box" x="{x}" y="{y}" width="{RW}" height="{DEP_H}" rx="10" filter="url(#rf-sh)"/>"#);
    let _ = writeln!(o, r#"<circle class="port{}" cx="{x}" cy="{}" r="4"/>"#, if d.broken { " hot" } else { "" }, y + DEP_H / 2);
    let badge_w = if d.broken { 90 } else { 0 };
    let (lang, lang_color) = lang_badge(&d.path);
    let lang_w = 10 + width(&lang, 6.0);
    let _ = writeln!(
        o,
        r#"<rect x="{}" y="{}" width="{lang_w}" height="15" rx="4" fill="{lang_color}" opacity=".9"/><text class="lang-t" x="{}" y="{}" text-anchor="middle">{lang}</text>"#,
        x + 16,
        y + 9,
        x + 16 + lang_w / 2,
        y as f64 + 19.5
    );
    let name_x = x + 16 + lang_w + 8;
    let name = truncate(basename(&d.path), 28);
    let _ = writeln!(o, r#"<text class="dname" x="{name_x}" y="{}">{}</text>"#, y + 21, xml(&name));
    let dir_x = name_x + width(&name, 7.6) + 8;
    let dir_room = (x + RW).saturating_sub(dir_x + badge_w + 14) / 7;
    if dir_room > 3 && !dirname(&d.path).is_empty() {
        let _ = writeln!(o, r#"<text class="dir" x="{dir_x}" y="{}">{}</text>"#, y + 21, xml(&truncate(dirname(&d.path), dir_room)));
    }
    let uses = if d.uses.is_empty() { "imports a changed file".to_string() } else { format!("uses {}", d.uses.join(", ")) };
    let _ = writeln!(o, r#"<text class="uses" x="{}" y="{}">{}</text>"#, x + 16, y + 40, xml(&truncate(&uses, (RW - 32) / 7)));
    if d.broken {
        let bx = x + RW - 12 - badge_w;
        let _ = writeln!(
            o,
            r#"<rect class="bad" x="{bx}" y="{}" width="{badge_w}" height="18" rx="5"/><text class="bad-t" x="{}" y="{}" text-anchor="middle">NOT UPDATED</text>"#,
            y + 8,
            bx + badge_w / 2,
            y as f64 + 20.5
        );
    }
    o.push_str("</g>\n");
}

fn issues(o: &mut String, r: &Report, top: usize) {
    let mut title = if r.findings.is_empty() { "ISSUES".to_string() } else { format!("ISSUES · {}", r.findings.len()) };
    if !r.accepted.is_empty() {
        title.push_str(&format!(" · {} ACCEPTED", r.accepted.len()));
    }
    let _ = writeln!(o, r#"<text class="col" x="{PAD}" y="{top}">{title}</text>"#);
    let t = top + 16;
    let shown = r.findings.len().min(MAX_ISSUES);
    let rows = shown.max(1) + usize::from(r.findings.len() > MAX_ISSUES);
    let tw = W - 2 * PAD;
    let th = 28 + rows * ROW_H;
    let _ = writeln!(o, r#"<rect class="table" x="{PAD}" y="{t}" width="{tw}" height="{th}" rx="10"/>"#);
    let _ = writeln!(o, r#"<path class="th" d="M{} {}H{}V{}H{}Z"/>"#, PAD + 8, t + 1, PAD + tw - 8, t + 28, PAD + 8);
    let _ = writeln!(o, r#"<line class="hair" x1="{}" y1="{}" x2="{}" y2="{}"/>"#, PAD + 1, t + 28, PAD + tw - 1, t + 28);
    if r.findings.is_empty() {
        let _ = writeln!(o, r#"<text class="msg" x="{}" y="{}">No issues found by refract's checks.</text>"#, PAD + 18, t + 28 + 20);
        return;
    }
    // Columns: number, severity, location, message. The location column fits the longest shown.
    let loc_of = |f: &crate::checks::Finding| match (f.file.as_str(), f.line) {
        ("", _) => String::new(),
        (file, 0) => file.to_string(),
        (file, line) => format!("{file}:{line}"),
    };
    let loc_chars = r.findings.iter().take(MAX_ISSUES).map(|f| loc_of(f).chars().count()).max().unwrap_or(0).min(34);
    let (sev_x, loc_x) = (PAD + 46, PAD + 136);
    let msg_x = loc_x + width(&"x".repeat(loc_chars), 7.3) + 20;
    let _ = writeln!(
        o,
        r#"<text class="th-t" x="{}" y="{}">#</text><text class="th-t" x="{sev_x}" y="{}">SEVERITY</text><text class="th-t" x="{loc_x}" y="{}">WHERE</text><text class="th-t" x="{msg_x}" y="{}">WHAT</text>"#,
        PAD + 18,
        t + 18,
        t + 18,
        t + 18,
        t + 18
    );
    for (k, f) in r.findings.iter().take(MAX_ISSUES).enumerate() {
        let ry = t + 28 + k * ROW_H;
        if k % 2 == 1 {
            let _ = write!(o, r#"<rect class="zebra" x="{}" y="{ry}" width="{}" height="{ROW_H}"/>"#, PAD + 1, tw - 2);
        }
        let base = ry + 19;
        let color = sev_color(f.severity);
        let word = f.severity.name().to_uppercase();
        let pill_w = 12 + width(&word, 6.6);
        let budget = (W - PAD - msg_x - 12) / 7;
        let _ = writeln!(
            o,
            r#"<circle cx="{}" cy="{}" r="9" fill="{color}"/><text class="num" x="{}" y="{}" text-anchor="middle">{}</text><rect x="{sev_x}" y="{}" width="{pill_w}" height="18" rx="5" fill="{color}" fill-opacity=".14"/><text class="sevp-t" x="{}" y="{}" text-anchor="middle" fill="{color}">{word}</text><text class="loc" x="{loc_x}" y="{base}">{}</text><text class="msg" x="{msg_x}" y="{base}">{}</text>"#,
            PAD + 21,
            base - 4,
            PAD + 21,
            base,
            k + 1,
            ry + 6,
            sev_x + pill_w / 2,
            base as f64 - 0.5,
            xml(&truncate(&loc_of(f), 34)),
            xml(&truncate(&plain(&f.message), budget))
        );
    }
    if r.findings.len() > MAX_ISSUES {
        let ry = t + 28 + MAX_ISSUES * ROW_H;
        let _ = writeln!(o, r#"<text class="foot" x="{}" y="{}">+{} more in the full report</text>"#, PAD + 46, ry + 19, plural(r.findings.len() - MAX_ISSUES, "issue", "issues"));
    }
}

fn footer(o: &mut String, height: usize) {
    let y = height - 24;
    let _ = writeln!(
        o,
        r##"<rect x="{PAD}" y="{}" width="14" height="14" rx="4" fill="url(#rf-spec)"/><path d="M{} {}V{}L{} {}H{}" fill="none" stroke="#fff" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/><text class="fine-b" x="{}" y="{y}">refract</text><text class="fine" x="{}" y="{y}" text-anchor="end">deterministic analysis of the diff · no AI · arrows run from a changed file to the files that import it</text>"##,
        y - 11,
        PAD as f64 + 4.5,
        y as f64 - 0.5,
        y as f64 - 4.5,
        PAD as f64 + 7.5,
        y as f64 - 7.5,
        PAD as f64 + 10.5,
        PAD + 20,
        W - PAD
    );
}
