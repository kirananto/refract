//! Self-contained HTML: the animated SVG with pan/zoom and a clickable findings list.

use std::fmt::Write;

use super::{svg, xml};
use crate::report::Report;

const CSS: &str = r#"
:root{color-scheme:light dark;--bg:#f8fafc;--panel:#ffffff;--fg:#0f172a;--muted:#64748b;--line:#e2e8f0;--hi:#eef2ff}
@media (prefers-color-scheme:dark){:root{--bg:#010409;--panel:#0d1117;--fg:#e6edf3;--muted:#8b949e;--line:#30363d;--hi:#161b22}}
*{box-sizing:border-box}
body{margin:0;font:14px/1.5 ui-sans-serif,system-ui,-apple-system,"Segoe UI",Helvetica,Arial,sans-serif;background:var(--bg);color:var(--fg)}
header{display:flex;align-items:center;gap:12px;padding:14px 20px;border-bottom:1px solid var(--line);background:var(--panel)}
header h1{font-size:16px;margin:0}
header .meta{color:var(--muted)}
.pill{color:#fff;font-weight:700;font-size:12px;padding:3px 10px;border-radius:999px}
main{display:grid;grid-template-columns:minmax(0,1fr) 380px;height:calc(100vh - 57px)}
.stage{position:relative;overflow:hidden}
#viewport{position:absolute;inset:0;overflow:hidden;cursor:grab;touch-action:none}
#viewport.dragging{cursor:grabbing}
#canvas{transform-origin:0 0;padding:20px;width:max-content}
.controls{position:absolute;right:16px;top:16px;z-index:2;display:flex;gap:6px}
.controls button{font:inherit;min-width:36px;padding:4px 10px;border:1px solid var(--line);border-radius:8px;background:var(--panel);color:var(--fg);cursor:pointer}
aside{border-left:1px solid var(--line);background:var(--panel);overflow:auto;padding:0 16px 16px}
aside h2{font-size:14px;margin:16px 0 8px}
ol{list-style:none;margin:0;padding:0}
.finding{border:1px solid var(--line);border-left-width:4px;border-radius:8px;padding:8px 10px;margin-bottom:8px;cursor:pointer}
.finding:hover,.finding.active{background:var(--hi)}
.finding p{margin:4px 0 0}
.finding pre{margin:6px 0 0;white-space:pre-wrap;word-break:break-all;font-size:12px;color:var(--muted)}
.sev-critical{border-left-color:#ef4444}.sev-high{border-left-color:#f97316}.sev-medium{border-left-color:#f59e0b}.sev-info{border-left-color:#3b82f6}
.finding.accepted{opacity:.65}
.sev{font-weight:700}.cat{color:var(--muted);font-size:12px}
code{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:12px}
.node{cursor:pointer}
.node.focus .box{stroke-width:4}
@media (max-width:900px){main{grid-template-columns:1fr;grid-template-rows:60vh auto;height:auto}aside{border-left:0;border-top:1px solid var(--line)}}
"#;

const JS: &str = r#"
(() => {
  const vp = document.getElementById('viewport');
  const cv = document.getElementById('canvas');
  let s = 1, x = 0, y = 0, drag = null;
  const apply = () => { cv.style.transform = `translate(${x}px, ${y}px) scale(${s})`; };
  const zoomAt = (f, cx, cy) => {
    const ns = Math.min(4, Math.max(0.25, s * f));
    x = cx - (cx - x) * ns / s; y = cy - (cy - y) * ns / s; s = ns; apply();
  };
  vp.addEventListener('wheel', e => {
    e.preventDefault();
    const r = vp.getBoundingClientRect();
    zoomAt(e.deltaY < 0 ? 1.1 : 1 / 1.1, e.clientX - r.left, e.clientY - r.top);
  }, { passive: false });
  vp.addEventListener('pointerdown', e => { drag = { px: e.clientX - x, py: e.clientY - y }; vp.classList.add('dragging'); });
  window.addEventListener('pointermove', e => { if (drag) { x = e.clientX - drag.px; y = e.clientY - drag.py; apply(); } });
  window.addEventListener('pointerup', () => { drag = null; vp.classList.remove('dragging'); });
  document.querySelectorAll('[data-zoom]').forEach(b => b.addEventListener('click', () => {
    const r = vp.getBoundingClientRect();
    if (b.dataset.zoom === 'reset') { s = 1; x = 0; y = 0; apply(); }
    else zoomAt(b.dataset.zoom === 'in' ? 1.25 : 0.8, r.width / 2, r.height / 2);
  }));
  const focus = file => {
    cv.querySelectorAll('.node.focus').forEach(n => n.classList.remove('focus'));
    const node = [...cv.querySelectorAll('.node')].find(n => n.dataset.file === file);
    if (!node) return;
    node.classList.add('focus');
    const v = vp.getBoundingClientRect(), b = node.getBoundingClientRect();
    x += v.left + v.width / 2 - (b.left + b.width / 2);
    y += v.top + v.height / 2 - (b.top + b.height / 2);
    apply();
  };
  const findings = [...document.querySelectorAll('.finding')];
  findings.forEach(li => {
    const go = () => { findings.forEach(f => f.classList.toggle('active', f === li)); focus(li.dataset.file); };
    li.addEventListener('click', go);
    li.addEventListener('keydown', e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); go(); } });
  });
  cv.querySelectorAll('.node').forEach(n => n.addEventListener('click', () => {
    const hits = findings.filter(f => f.dataset.file === n.dataset.file);
    findings.forEach(f => f.classList.toggle('active', hits.includes(f)));
    if (hits[0]) hits[0].scrollIntoView({ block: 'nearest', behavior: 'smooth' });
  }));
})();
"#;

pub fn render(r: &Report) -> String {
    let mut o = String::from("<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n");
    o.push_str("<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n");
    let _ = writeln!(o, "<title>refract · {} → {}</title>", xml(&r.base), xml(&r.head));
    let _ = writeln!(o, "<style>{CSS}</style>\n</head>\n<body>");
    let _ = writeln!(
        o,
        "<header><h1>refract</h1><span class=\"pill\" style=\"background:{}\">RISK {}</span><span class=\"meta\">{} → {} · {} files · {} impacted · {} findings{}</span></header>",
        r.risk.color(),
        r.risk.name(),
        xml(&r.base),
        xml(&r.head),
        r.files.len(),
        r.blast.len(),
        r.findings.len(),
        super::vendored_note(r).map(|v| format!(" · {}", xml(&v))).unwrap_or_default()
    );
    o.push_str("<main>\n<section class=\"stage\">\n<div class=\"controls\"><button data-zoom=\"in\" aria-label=\"Zoom in\">+</button><button data-zoom=\"out\" aria-label=\"Zoom out\">−</button><button data-zoom=\"reset\">Reset</button></div>\n");
    o.push_str("<div id=\"viewport\"><div id=\"canvas\">\n");
    o.push_str(&svg::render(r));
    o.push_str("</div></div>\n</section>\n<aside>\n");
    let _ = writeln!(o, "<h2>Findings ({})</h2>\n<ol>", r.findings.len());
    if r.findings.is_empty() {
        o.push_str("<li>No findings.</li>\n");
    }
    for (i, f) in r.findings.iter().enumerate() {
        let at = if f.line > 0 { format!("{}:{}", f.file, f.line) } else { f.file.clone() };
        let evidence = if f.evidence.is_empty() { String::new() } else { format!("<pre>{}</pre>", xml(&f.evidence)) };
        let _ = writeln!(
            o,
            "<li class=\"finding sev-{}\" data-file=\"{}\" tabindex=\"0\"><span class=\"sev\">#{} {}</span> <span class=\"cat\">{}</span><br><code>{}</code><p>{}</p>{evidence}</li>",
            f.severity.key(),
            xml(&f.file),
            i + 1,
            f.severity.name(),
            f.category,
            xml(&at),
            code_spans(&f.message)
        );
    }
    if !r.accepted.is_empty() {
        let _ = writeln!(o, "</ol>\n<h2>Accepted ({})</h2>\n<ol>", r.accepted.len());
        for (f, why) in &r.accepted {
            let _ = writeln!(
                o,
                "<li class=\"finding accepted sev-{}\" data-file=\"{}\" tabindex=\"0\"><span class=\"sev\">{}</span> <span class=\"cat\">{}</span><br><code>{}</code><p>{}</p><p class=\"cat\">Accepted by {}</p></li>",
                f.severity.key(),
                xml(&f.file),
                f.severity.name(),
                f.category,
                xml(&super::location(f)),
                code_spans(&f.message),
                xml(why)
            );
        }
    }
    let _ = write!(o, "</ol>\n</aside>\n</main>\n<script>{JS}</script>\n</body>\n</html>\n");
    o
}

/// Escapes text and turns `backtick` spans into <code>.
fn code_spans(s: &str) -> String {
    s.split('`')
        .enumerate()
        .map(|(i, part)| if i % 2 == 1 { format!("<code>{}</code>", xml(part)) } else { xml(part) })
        .collect()
}
