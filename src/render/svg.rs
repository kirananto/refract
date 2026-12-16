//! Animated, GitHub-safe SVG: CSS `@keyframes` only, no scripts, light/dark adaptive.
//!
//! Reads left to right: the verdict, the files this PR changes (each symbol change in
//! words, numbered issue markers), the unchanged files that depend on them (red when a
//! caller will break), and the numbered issues.

use std::fmt::Write;

use super::{basename, change_words, depend, dirname, headline, plain, plural, sev_color, status_word, truncate, view, xml, Card, Dependent};
use crate::checks::Severity;
use crate::git::Status;
use crate::parser::Change;
use crate::report::{Report, HIGH_BLAST};

const W: usize = 980;
const PAD: usize = 24;
/// Left column x: the margin leaves room for arcs between changed files.
const LX: usize = 56;
const LW: usize = 384;
const RX: usize = 600;
const RW: usize = W - PAD - RX;
const TOP: usize = 122;
const DEP_H: usize = 46;
const MAX_CARDS: usize = 12;
const MAX_DEPS: usize = 10;
const MAX_LINES: usize = 3;
const MAX_ISSUES: usize = 10;

const STYLE: &str = r#"
svg{font-family:-apple-system,BlinkMacSystemFont,"Segoe UI","Noto Sans",Helvetica,Arial,sans-serif}
.mono,.sym,.glyph,.uses,.loc{font-family:ui-monospace,SFMono-Regular,"SF Mono",Menlo,Consolas,monospace}
.bg{fill:#ffffff;stroke:#d0d7de}
.t{fill:#1f2328}.muted{fill:#59636e}.faint{fill:#818b98}
.pill-t{font-size:12px;font-weight:700;letter-spacing:.06em;fill:#ffffff}
.headline{font-size:17px;font-weight:600;fill:#1f2328}
.sub{font-size:12.5px;fill:#59636e}
.col{font-size:11px;font-weight:600;letter-spacing:.08em;fill:#59636e}
.rule{stroke:#d8dee4}
.box{fill:#ffffff;stroke:#d0d7de}
.card.crit .box{fill:#fff5f5;stroke:#ef4444;stroke-width:1.5}
.card.high .box{fill:#fff8f1;stroke:#f97316;stroke-width:1.5}
.accent{fill:#f59e0b}.card.new .accent{fill:#22c55e}.card.gone .accent{fill:#8c959f}
.card.crit .accent{fill:#ef4444}.card.high .accent{fill:#f97316}
.chip{fill:#eef1f4}.chip-t{font-size:9.5px;font-weight:700;letter-spacing:.06em;fill:#59636e}
.card.new .chip{fill:#dcfce7}.card.new .chip-t{fill:#15803d}
.name{font-size:14px;font-weight:600;fill:#1f2328}
.dir{font-size:11.5px;fill:#818b98}
.sym{font-size:12.5px;font-weight:600;fill:#1f2328}
.glyph{font-size:13px;font-weight:700}
.g-add{fill:#16a34a}.g-mod{fill:#d97706}.g-sig{fill:#ea580c}.g-del{fill:#dc2626}
.what{font-size:11.5px;fill:#59636e}
.foot{font-size:11.5px;fill:#59636e}.warn{fill:#c2410c;font-weight:600}
.dep .box{fill:#f6f8fa;stroke:#afb8c1;stroke-dasharray:4 3}
.dep.broken .box{fill:#fff5f5;stroke:#ef4444;stroke-dasharray:none;stroke-width:1.5}
.dname{font-size:13px;font-weight:600;fill:#1f2328}
.uses{font-size:11.5px;fill:#59636e}
.bad{fill:#ef4444}.bad-t{font-size:9.5px;font-weight:700;letter-spacing:.06em;fill:#ffffff}
.link{fill:none;stroke:#8c959f;stroke-width:1.25;opacity:.55}
.link.broken{stroke:#ef4444;stroke-width:2;opacity:1;stroke-dasharray:7 5;animation:flow 1s linear infinite}
.inner{fill:none;stroke:#8c959f;stroke-width:1.25}
.ah{fill:#8c959f}.ah-bad{fill:#ef4444}
.num{font-size:11px;font-weight:700;fill:#ffffff}
.ring{fill:none;stroke-width:2;transform-box:fill-box;transform-origin:center;animation:ping 1.8s cubic-bezier(0,0,.2,1) infinite}
.sevw{font-size:11px;font-weight:700;letter-spacing:.05em}
.loc{font-size:12px;fill:#59636e}
.msg{font-size:12.5px;fill:#1f2328}
@keyframes flow{to{stroke-dashoffset:-24}}
@keyframes ping{0%{transform:scale(1);opacity:.9}80%,100%{transform:scale(1.9);opacity:0}}
@media (prefers-color-scheme:dark){
.bg{fill:#0d1117;stroke:#30363d}.t,.headline,.name,.sym,.dname,.msg{fill:#e6edf3}
.muted,.sub,.col,.what,.foot,.uses,.loc,.chip-t{fill:#9198a1}.faint,.dir{fill:#6e7681}.rule{stroke:#30363d}
.box{fill:#161b22;stroke:#30363d}.chip{fill:#21262d}
.card.crit .box{fill:#2a1215}.card.high .box{fill:#2b1a0e}.card.new .chip{fill:#0f2e1a}.card.new .chip-t{fill:#4ade80}
.dep .box{fill:#0d1117;stroke:#3d444d}.dep.broken .box{fill:#2a1215}
.warn{fill:#fb923c}.link,.inner{stroke:#6e7681}.ah{fill:#6e7681}
}
@media (prefers-reduced-motion:reduce){.link.broken,.ring{animation:none}}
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
    24 + 20 * (lines(c) + usize::from(!c.file.impacted.is_empty())) + 14
}

pub fn render(r: &Report) -> String {
    let v = view(r, MAX_CARDS, MAX_DEPS);

    // Layout: stack each column from TOP.
    let mut card_y = Vec::new();
    let mut y = TOP;
    for c in &v.cards {
        card_y.push(y);
        y += card_h(c) + 12;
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
    let issues_top = graph_end + 30;
    let shown = r.findings.len().min(MAX_ISSUES);
    let rows = shown.max(1) + usize::from(r.findings.len() > MAX_ISSUES);
    let height = issues_top + 28 + rows * 24 + 30;

    let mut o = String::with_capacity(16 * 1024);
    let _ = write!(
        o,
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{height}" viewBox="0 0 {W} {height}" role="img" aria-label="refract PR projection: risk {}">"#,
        r.risk.name()
    );
    let _ = write!(o, "\n<title>refract · {} → {} · risk {}</title>\n<style>{STYLE}</style>\n", xml(&r.base), xml(&r.head), r.risk.name());
    o.push_str(r#"<defs><marker id="rf-ah" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path class="ah" d="M0,0L10,5L0,10z"/></marker><marker id="rf-ah-bad" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="7" markerHeight="7" orient="auto"><path class="ah-bad" d="M0,0L10,5L0,10z"/></marker></defs>"#);
    let _ = writeln!(o, "\n<rect class=\"bg\" x=\"0.5\" y=\"0.5\" width=\"{}\" height=\"{}\" rx=\"12\"/>", W - 1, height - 1);

    header(&mut o, r);

    let right_title = if v.dependents.is_empty() { "NO OTHER FILE IMPORTS THESE" } else { "DEPEND ON THEM · NOT CHANGED" };
    let _ = writeln!(o, r#"<text class="col" x="{LX}" y="{}">CHANGED IN THIS PR</text>"#, TOP - 14);
    let _ = writeln!(o, r#"<text class="col" x="{RX}" y="{}">{right_title}</text>"#, TOP - 14);

    // Arcs between changed files, on the left margin.
    for (k, &(a, b)) in v.inner.iter().enumerate() {
        let (ya, yb) = (card_y[a] + 20, card_y[b] + 20);
        let cx = LX - 16 - 6 * (k % 4);
        let _ = writeln!(o, r#"<path class="inner" d="M{LX} {ya} C{cx} {ya} {cx} {yb} {} {yb}" marker-end="url(#rf-ah)"/>"#, LX - 1);
    }
    // Changed file → dependent.
    for l in &v.links {
        let (ax, ay) = (LX + LW, card_y[l.from] + 20);
        let (bx, by) = (RX - 2, dep_y[l.to] + DEP_H / 2);
        let (class, marker) = if l.broken { ("link broken", "rf-ah-bad") } else { ("link", "rf-ah") };
        let _ = writeln!(o, r#"<path class="{class}" d="M{ax} {ay} C{} {ay} {} {by} {bx} {by}" marker-end="url(#{marker})"/>"#, ax + 70, bx - 70);
    }

    for (c, &y) in v.cards.iter().zip(&card_y) {
        card(&mut o, r, c, y);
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
    let _ = writeln!(
        o,
        r#"<text class="faint" font-size="11" x="{PAD}" y="{}">refract · deterministic analysis of the diff · arrows point from a changed file to the files that import it</text>"#,
        height - 14
    );
    o.push_str("</svg>\n");
    o
}

fn header(o: &mut String, r: &Report) {
    let risk = r.risk.name();
    let pill_w = 24 + width(risk, 8.2);
    let _ = writeln!(
        o,
        r#"<rect x="{PAD}" y="22" width="{pill_w}" height="28" rx="14" fill="{}"/><text class="pill-t" x="{}" y="40.5" text-anchor="middle">{risk}</text>"#,
        r.risk.color(),
        PAD + pill_w / 2
    );
    let hx = PAD + pill_w + 14;
    let room = (W - PAD - hx) / 9;
    let _ = writeln!(o, r#"<text class="headline" x="{hx}" y="42">{}</text>"#, xml(&truncate(&headline(r), room)));
    let (adds, dels) = r.files.iter().fold((0, 0), |(a, d), f| (a + f.added.len(), d + f.removed));
    let tests = if r.tests_touched { "tests changed" } else { "no tests changed" };
    let sub = format!(
        "{} → {} · {} changed (+{adds} −{dels}) · {} · {tests}",
        r.base,
        r.head,
        plural(r.files.len(), "file", "files"),
        depend(r.blast.len(), "other file", "them"),
    );
    let _ = writeln!(o, r#"<text class="sub" x="{PAD}" y="70">{}</text>"#, xml(&sub));
    let _ = writeln!(o, r#"<line class="rule" x1="{PAD}" y1="88" x2="{}" y2="88"/>"#, W - PAD);
}

fn card(o: &mut String, r: &Report, c: &Card, y: usize) {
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
    let _ = writeln!(o, r#"<rect class="box" x="{x}" y="{y}" width="{LW}" height="{h}" rx="10"/>"#);
    let _ = writeln!(o, r#"<rect class="accent" x="{}" y="{}" width="4" height="{}" rx="2"/>"#, x + 6, y + 9, h - 18);

    // Status chip, file name, directory.
    let word = status_word(f.status);
    let chip_w = 12 + width(word, 6.6);
    let _ = writeln!(
        o,
        r#"<rect class="chip" x="{}" y="{}" width="{chip_w}" height="18" rx="4"/><text class="chip-t" x="{}" y="{}" text-anchor="middle">{word}</text>"#,
        x + 18,
        y + 10,
        x + 18 + chip_w / 2,
        y + 22
    );
    let name_x = x + 18 + chip_w + 8;
    let name = truncate(basename(&f.path), 30);
    let _ = writeln!(o, r#"<text class="name" x="{name_x}" y="{}">{}</text>"#, y + 24, xml(&name));

    // Issue markers, right-aligned in finding order.
    let markers: Vec<&(usize, Severity)> = c.issues.iter().take(4).collect();
    let markers_w = markers.len() * 24 + if c.issues.len() > 4 { 26 } else { 0 };
    let dir_x = name_x + width(&name, 8.0) + 8;
    let dir_room = (x + LW).saturating_sub(dir_x + markers_w + 12) / 7;
    if dir_room > 3 && !dirname(&f.path).is_empty() {
        let _ = writeln!(o, r#"<text class="dir" x="{dir_x}" y="{}">{}</text>"#, y + 24, xml(&truncate(dirname(&f.path), dir_room)));
    }
    for (k, (num, sev)) in markers.iter().enumerate() {
        let cx = x + LW - 20 - (markers.len() - 1 - k) * 24;
        let cy = y + 19;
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
        let _ = writeln!(o, r#"<text class="foot" x="{}" y="{}" text-anchor="end">+{}</text>"#, x + LW - 14 - markers.len() * 24, y + 23, c.issues.len() - 4);
    }

    // One line per changed symbol, in words.
    let mut row = 1;
    for d in f.deltas.iter().take(MAX_LINES) {
        let ly = y + 24 + 20 * row;
        let (glyph, gc) = match d.change {
            Change::Added => ("+", "g-add"),
            Change::Modified => ("~", "g-mod"),
            Change::SignatureChanged => ("!", "g-sig"),
            Change::Deleted => ("−", "g-del"),
        };
        let sym = truncate(&d.name, 30);
        let what_x = x + 36 + width(&sym, 7.6) + 10;
        let room = (x + LW).saturating_sub(what_x + 12) / 6;
        let _ = writeln!(
            o,
            r#"<text class="glyph {gc}" x="{}" y="{ly}">{glyph}</text><text class="sym" x="{}" y="{ly}">{}</text><text class="what" x="{what_x}" y="{ly}">{}</text>"#,
            x + 20,
            x + 36,
            xml(&sym),
            xml(&truncate(&change_words(d), room.max(4)))
        );
        row += 1;
    }
    if f.deltas.len() > MAX_LINES {
        let _ = writeln!(o, r#"<text class="what" x="{}" y="{}">+{} more</text>"#, x + 36, y + 24 + 20 * row, plural(f.deltas.len() - MAX_LINES, "symbol", "symbols"));
        row += 1;
    }
    if f.deltas.is_empty() {
        let what = match f.status {
            Status::Deleted => "file deleted".to_string(),
            _ => format!("+{} −{} lines, no exported symbol changed", f.added.len(), f.removed),
        };
        let _ = writeln!(o, r#"<text class="what" x="{}" y="{}">{}</text>"#, x + 20, y + 24 + 20 * row, xml(&what));
        row += 1;
    }
    if !f.impacted.is_empty() {
        let wide = f.impacted.len() >= HIGH_BLAST && !r.tests_touched;
        let text = format!(
            "↳ {}{}",
            depend(f.impacted.len(), "file", "this"),
            if wide { " · no tests changed" } else { "" }
        );
        let _ = writeln!(o, r#"<text class="foot{}" x="{}" y="{}">{}</text>"#, if wide { " warn" } else { "" }, x + 20, y + 24 + 20 * row, xml(&text));
    }
    o.push_str("</g>\n");
}

fn dependent(o: &mut String, d: &Dependent, y: usize) {
    let x = RX;
    let class = if d.broken { "dep broken" } else { "dep" };
    let _ = writeln!(o, r#"<g class="node {class}" data-file="{}"><title>{}</title>"#, xml(&d.path), xml(&d.path));
    let _ = writeln!(o, r#"<rect class="box" x="{x}" y="{y}" width="{RW}" height="{DEP_H}" rx="10"/>"#);
    let badge_w = if d.broken { 92 } else { 0 };
    let name = truncate(basename(&d.path), 30);
    let _ = writeln!(o, r#"<text class="dname" x="{}" y="{}">{}</text>"#, x + 14, y + 20, xml(&name));
    let dir_x = x + 14 + width(&name, 7.5) + 8;
    let dir_room = (x + RW).saturating_sub(dir_x + badge_w + 12) / 7;
    if dir_room > 3 && !dirname(&d.path).is_empty() {
        let _ = writeln!(o, r#"<text class="dir" x="{dir_x}" y="{}">{}</text>"#, y + 20, xml(&truncate(dirname(&d.path), dir_room)));
    }
    let uses = if d.uses.is_empty() { "imports a changed file".to_string() } else { format!("uses {}", d.uses.join(", ")) };
    let _ = writeln!(o, r#"<text class="uses" x="{}" y="{}">{}</text>"#, x + 14, y + 37, xml(&truncate(&uses, (RW - 28) / 7)));
    if d.broken {
        let bx = x + RW - 12 - badge_w;
        let _ = writeln!(
            o,
            r#"<rect class="bad" x="{bx}" y="{}" width="{badge_w}" height="18" rx="4"/><text class="bad-t" x="{}" y="{}" text-anchor="middle">NOT UPDATED</text>"#,
            y + 7,
            bx + badge_w / 2,
            y + 19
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
    if r.findings.is_empty() {
        let _ = writeln!(o, r#"<text class="msg" x="{PAD}" y="{}">No issues found by refract's checks.</text>"#, top + 28);
        return;
    }
    for (k, f) in r.findings.iter().take(MAX_ISSUES).enumerate() {
        let y = top + 28 + k * 24;
        let color = sev_color(f.severity);
        let at = match (f.file.as_str(), f.line) {
            ("", _) => String::new(),
            (file, 0) => file.to_string(),
            (file, line) => format!("{file}:{line}"),
        };
        let budget = 118usize.saturating_sub(at.chars().count() + f.severity.name().len());
        let _ = writeln!(
            o,
            r#"<circle cx="{}" cy="{}" r="10" fill="{color}"/><text class="num" x="{}" y="{}" text-anchor="middle">{}</text><text x="{}" y="{y}"><tspan class="sevw" fill="{color}">{}</tspan><tspan class="loc" dx="10">{}</tspan><tspan class="msg" dx="10">{}</tspan></text>"#,
            PAD + 10,
            y - 4,
            PAD + 10,
            y,
            k + 1,
            PAD + 30,
            f.severity.name().to_uppercase(),
            xml(&at),
            xml(&truncate(&plain(&f.message), budget))
        );
    }
    if r.findings.len() > MAX_ISSUES {
        let y = top + 28 + MAX_ISSUES * 24;
        let _ = writeln!(o, r#"<text class="foot" x="{}" y="{y}">+{} more in the full report</text>"#, PAD + 30, plural(r.findings.len() - MAX_ISSUES, "issue", "issues"));
    }
}
