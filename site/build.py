#!/usr/bin/env python3
"""Builds the website from site/index.tpl.html and refract's real output.

    mkdir -p /tmp/refract-sample
    REFRACT_SAMPLE_DIR=/tmp/refract-sample cargo test -- --ignored print_sample
    python3 site/build.py /tmp/refract-sample

It fills the template's {{PLACEHOLDERS}} with the samples and writes docs/index.html,
docs/assets/sample.svg and docs/demo/report.html. Standard library only.
"""
import difflib
import html
import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
if len(sys.argv) != 2:
    sys.exit(__doc__)
samples = Path(sys.argv[1])
read = lambda name: (samples / name).read_text(encoding="utf-8")
e = html.escape

tpl = (ROOT / "site" / "index.tpl.html").read_text(encoding="utf-8")
brief = read("sample.brief.txt").rstrip("\n").split("\n")
md = read("sample.md").split("\n")
workflow = read("workflow.yml").rstrip("\n")
workflow_sarif = read("workflow-sarif.yml").rstrip("\n")

# ---------------------------------------------------------------- the brief

SEV = {"CRITICAL": "c-crit", "HIGH": "c-high", "MEDIUM": "c-med", "INFO": "c-dim"}
ISSUE = re.compile(r"(#\d+) (CRITICAL|HIGH|MEDIUM|INFO) (\S+) (\S+) (.*)")


def issue_line(line):
    m = ISSUE.match(line)
    if not m:
        return e(line)
    n, sev, cat, loc, msg = m.groups()
    return f'<span class="c-dim">{n}</span> <span class="{SEV[sev]}">{sev}</span> <span class="c-cat">{e(cat)}</span> <span class="c-loc">{e(loc)}</span> {e(msg)}'


def color(line, section):
    if line.startswith("REFRACT BRIEF"):
        return f'<span class="c-head">{e(line)}</span>'
    if line.split(" (")[0] in ("ISSUES", "FILES", "DIFF") or line.startswith("NOT SHOWN"):
        head, _, rest = line.partition(" (")
        return f'<span class="c-head">{e(head)}</span>' + (f'<span class="c-dim"> ({e(rest)}</span>' if rest else "")
    if line.startswith(("key:", "size:")):
        return f'<span class="c-dim">{e(line)}</span>'
    if line.startswith("#"):
        return issue_line(line)
    if line.startswith("  >"):
        return f'<span class="c-ev">{e(line)}</span>'
    if section == "DIFF":
        if line.startswith(("@@", "…")):
            return f'<span class="c-dim">{e(line)}</span>'
        if line.startswith("+"):
            return f'<span class="c-add">{e(line)}</span>'
        if line.startswith("-"):
            return f'<span class="c-del">{e(line)}</span>'
    return e(line)


def colorize(lines):
    out, section = [], ""
    for line in lines:
        for name in ("ISSUES", "FILES", "DIFF"):
            if line.startswith(name):
                section = name
        out.append(color(line, section))
    return "\n".join(out)


# The hero shows the header and the first issue of each kind, up to five.
issues = [l for l in brief if ISSUE.match(l)]
shown, kinds = [], set()
for line in issues:
    kind = ISSUE.match(line).group(3)
    if kind not in kinds and len(shown) < 5:
        kinds.add(kind)
        shown.append(line)
heading = next(i for i, l in enumerate(brief) if l.startswith("ISSUES"))
more = len(issues) - len(shown)
hero = (
    '<span class="c-prompt">$</span> <span class="c-cmd">refract --format agent</span>\n'
    + colorize([brief[0], brief[1], "", brief[heading]] + shown)
    + f'\n<span class="c-dim">… {more} more issue{"" if more == 1 else "s"} · FILES · DIFF (risky hunks only)</span>'
)

# ---------------------------------------------------------------- the Markdown comment


TAG = re.compile(r'<img src="https://kirananto\.github\.io/refract/(assets/brand/tag/[\w-]+\.svg)"[^>]*? alt="([^"]+)">(?:&nbsp;)?')


def inline(text):
    """Code spans, bold, and the tag images, which the page serves from its own copy."""
    out, at = "", 0
    for m in TAG.finditer(text):
        out += e(text[at:m.start()]) + f'<img class="tag" src="{m.group(1)}" height="20" alt="{e(m.group(2))}">'
        at = m.end()
    out += e(text[at:])
    out = re.sub(r"\*\*([^*]+)\*\*", r"<b>\1</b>", out)
    return re.sub(r"`([^`]+)`", r"<code>\1</code>", out)


rows, out = [], []
for line in md:
    if line.startswith("### Impact map"):
        break
    brand = re.match(r'<a href="[^"]+"><img [^>]+></a>&nbsp; \*\*refract\*\* · (.*)$', line)
    if brand:
        # The comment names the mark on the live site; the page shows its own copy.
        out.append(f'<p class="brandline"><img src="assets/brand/mark.svg" width="20" height="20" alt=""><b>refract</b> · {inline(brand.group(1))}</p>')
    elif line.startswith("### <img "):
        out.append(f"<h4>{inline(line[4:])}</h4>")
    elif line.startswith("### "):
        out.append(f"<h5>{inline(line[4:])}</h5>")
    elif line.startswith("|"):
        cells = [c.strip() for c in line.strip("|").split("|")]
        if not all(set(c) <= set(":- ") for c in cells):
            rows.append(cells)
    elif line.strip():
        out.append(f'<p class="meta">{inline(line)}</p>')
if rows:
    table = "<table><thead><tr>" + "".join(f"<th>{inline(c)}</th>" for c in rows[0]) + "</tr></thead><tbody>"
    table += "".join("<tr>" + "".join(f"<td>{inline(c)}</td>" for c in r) + "</tr>" for r in rows[1:]) + "</tbody></table>"
    out.append(table)
md_html = "\n".join(out)

# ---------------------------------------------------------------- the workflow


def yaml(text):
    res = []
    for line in text.split("\n"):
        if line.lstrip().startswith("#"):
            res.append(f'<span class="y-c">{e(line)}</span>')
            continue
        m = re.match(r"^(\s*-?\s*)([A-Za-z_][\w-]*)(:)(.*)$", line)
        if m:
            pre, key, colon, rest = m.groups()
            res.append(f'{e(pre)}<span class="y-k">{e(key)}</span>{colon}<span class="y-s">{e(rest)}</span>')
        else:
            res.append(e(line))
    return "\n".join(res)


def narrow(text):
    """Drops comments (the page says the same beside the file) and breaks long `run:` lines
    with shell continuations, which run the same."""
    text = re.sub(r"\n *#[^\n]*", "", text)
    out = []
    for line in text.split("\n"):
        m = re.match(r"^(\s*)run: (.{60,})$", line)
        cut = m and re.search(r" (--format |\|\| )", m.group(2))
        if cut:
            pad, cmd = m.group(1), m.group(2)
            out += [f"{pad}run: |", f"{pad}  {cmd[:cut.start()]} \\", f"{pad}    {cmd[cut.start() + 1:]}"]
        else:
            out.append(line)
    return "\n".join(out)


full = narrow(workflow)
project = full[full.index("      - name: Project the PR"):full.index("      - name: Comment on the PR")]
gate = full[full.index("      - name: Gate on severity"):]
short = "    steps:\n      # checkout, install and comment steps: see the whole file\n" + project + gate

# What `--sarif` adds: the lines the second workflow has and the first does not.
added = [l[2:] for l in difflib.ndiff(workflow.split("\n"), workflow_sarif.split("\n")) if l.startswith("+ ")]
permission = [l for l in added if l.startswith("  security-events")]
steps = narrow("\n" + "\n".join(l[6:] for l in added if l.startswith("      "))).strip("\n")
assert permission and "upload-sarif" in steps, added
sarif = "# what `refract init --ci --sarif` adds to the workflow\npermissions:\n" + "\n".join(permission) + "\nsteps:\n" + "\n".join(("  " + l).rstrip() for l in steps.split("\n"))

# ---------------------------------------------------------------- artwork

HILLS = '''<svg viewBox="0 0 1440 600" preserveAspectRatio="xMidYMax slice">
<defs>
<filter id="hb" x="-10%" y="-30%" width="120%" height="160%"><feGaussianBlur stdDeviation="11"/></filter>
<filter id="hs" x="-10%" y="-60%" width="120%" height="220%"><feGaussianBlur stdDeviation="6"/></filter>
<linearGradient id="h1" x1="0" x2="1"><stop offset="0" stop-color="#B49BFF"/><stop offset=".35" stop-color="#7E78F4"/><stop offset=".7" stop-color="#5D72F0"/><stop offset="1" stop-color="#8C78F2"/></linearGradient>
<linearGradient id="h2" x1="0" x2="1"><stop offset="0" stop-color="#F24FB2"/><stop offset=".4" stop-color="#B45CE6"/><stop offset=".75" stop-color="#6A70F0"/><stop offset="1" stop-color="#9B63E6"/></linearGradient>
<linearGradient id="h3" x1="0" x2="1"><stop offset="0" stop-color="#EA4E7E"/><stop offset=".45" stop-color="#C7B55E"/><stop offset=".7" stop-color="#9C7A86"/><stop offset="1" stop-color="#7D6BE4"/></linearGradient>
<linearGradient id="h4" x1="0" x2="1"><stop offset="0" stop-color="#FF3A35"/><stop offset=".4" stop-color="#FF5A3C"/><stop offset=".7" stop-color="#E24A6B"/><stop offset="1" stop-color="#B34AAE"/></linearGradient>
<linearGradient id="h5" x1="0" x2="1"><stop offset="0" stop-color="#B9302E"/><stop offset=".35" stop-color="#FF6B3D"/><stop offset=".7" stop-color="#E2453F"/><stop offset="1" stop-color="#8E2F55"/></linearGradient>
</defs>
<g filter="url(#hb)">
<path d="M-40 330C180 300 320 175 520 162C700 150 820 268 1000 250C1160 232 1300 196 1480 228V640H-40Z" fill="url(#h1)"/>
<path d="M-40 380C160 350 300 330 470 360C640 390 760 326 940 338C1120 350 1280 308 1480 330V640H-40Z" fill="url(#h2)"/>
<path d="M-40 468C220 428 420 398 640 418C860 438 1000 470 1200 450C1320 440 1400 428 1480 438V640H-40Z" fill="url(#h3)"/>
<path d="M-40 520C200 480 420 468 640 498C860 528 1080 488 1260 498C1360 504 1420 498 1480 503V640H-40Z" fill="url(#h4)"/>
<path d="M-40 565C260 532 520 562 760 546C1000 530 1240 562 1480 540V640H-40Z" fill="url(#h5)"/>
</g>
<path d="M120 452C320 420 480 404 660 420C820 434 920 452 1060 452" fill="none" stroke="#FFF6C8" stroke-width="5" opacity=".55" filter="url(#hs)"/>
<path d="M60 512C260 486 430 478 620 500" fill="none" stroke="#FFE3D0" stroke-width="4" opacity=".45" filter="url(#hs)"/>
</svg>'''
GH_ICON = '<svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path d="M12 .5a11.5 11.5 0 0 0-3.64 22.41c.58.1.79-.25.79-.56v-2c-3.2.7-3.88-1.37-3.88-1.37-.52-1.33-1.28-1.69-1.28-1.69-1.04-.71.08-.7.08-.7 1.16.08 1.77 1.19 1.77 1.19 1.03 1.76 2.7 1.25 3.36.96.1-.75.4-1.25.73-1.54-2.55-.29-5.24-1.28-5.24-5.68 0-1.26.45-2.28 1.19-3.09-.12-.29-.52-1.46.11-3.05 0 0 .97-.31 3.17 1.18a11 11 0 0 1 5.77 0c2.2-1.49 3.17-1.18 3.17-1.18.63 1.59.23 2.76.11 3.05.74.81 1.19 1.83 1.19 3.09 0 4.41-2.69 5.38-5.26 5.67.41.36.78 1.06.78 2.14v3.17c0 .31.21.67.8.56A11.5 11.5 0 0 0 12 .5Z"/></svg>'
COPY_ICON = '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><rect x="9" y="9" width="12" height="12" rx="3"/><path d="M5 15V6a3 3 0 0 1 3-3h9"/></svg>'

# ---------------------------------------------------------------- write

fill = {
    "BRIEF_FULL": colorize(brief),
    "BRIEF_HERO": hero,
    "MD_HTML": md_html,
    "WORKFLOW": yaml(full),
    "WORKFLOW_SHORT": yaml(short),
    "SARIF_YAML": yaml(sarif),
    "HILLS": HILLS,
    "GH_ICON": GH_ICON,
    "COPY_ICON": COPY_ICON,
}
for key, value in fill.items():
    assert "{{" + key + "}}" in tpl, key
    tpl = tpl.replace("{{" + key + "}}", value)
left = re.findall(r"\{\{[A-Z_]+\}\}", tpl)
assert not left, left
# The site loads nothing from another host.
remote = re.findall(r'(?:src|href)="(https?://[^"]+\.(?:js|css|svg|woff2?|png))"', tpl) + re.findall(r"import\('(https?:[^']+)'\)", tpl)
assert not remote, remote

(ROOT / "docs" / "index.html").write_text(tpl, encoding="utf-8")
shutil.copyfile(samples / "sample.svg", ROOT / "docs" / "assets" / "sample.svg")
shutil.copyfile(samples / "sample.html", ROOT / "docs" / "demo" / "report.html")
print(f"docs/index.html {len(tpl)} bytes; docs/assets/sample.svg and docs/demo/report.html replaced")
