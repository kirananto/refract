#!/usr/bin/env python3
"""Pools bench/results/*.tsv (written by bench/backtest.sh) into bench/results/SUMMARY.md.

Python standard library only. Run it after bench/backtest.sh:

    python3 bench/summary.py
"""
import csv
import pathlib
import re

RESULTS = pathlib.Path(__file__).parent / "results"
LEVELS = ["CRITICAL", "HIGH", "MEDIUM", "LOW"]


def rate(reverted, of):
    return f"{100 * reverted / of:.2f}%" if of else "-"


def cell(reverted, of):
    return f"{reverted}/{of} ({rate(reverted, of)})" if of else "-"


def times(top, bottom):
    """How many times as often the first group was reverted as the second."""
    (a, n), (b, m) = top, bottom
    if not n or not m:
        return "-"
    if not b:
        return "never in the lower group" if a else "-"
    return f"{(a / n) / (b / m):.1f}x"


def count(rows):
    """(reverted, changes): a sampled change counts for all the changes it stands for."""
    return (sum(r["reverted"] for r in rows), sum(r["weight"] for r in rows))


def by_level(rows):
    return {l: count([r for r in rows if r["level"] == l]) for l in LEVELS}


def by_size(rows):
    """The same group sizes as the levels, filled with the largest changes first."""
    sizes = [by_level(rows)[l][1] for l in LEVELS]
    groups, g = [[0, 0] for _ in LEVELS], 0
    for r in sorted(rows, key=lambda r: (-r["lines"], r["sha"])):
        while g + 1 < len(groups) and groups[g][1] >= sizes[g]:
            g += 1
        groups[g][0] += r["reverted"]
        groups[g][1] += r["weight"]
    return {l: tuple(groups[i]) for i, l in enumerate(LEVELS)}


def add(a, b):
    return (a[0] + b[0], a[1] + b[1])


def main():
    repos = {}
    for path in sorted(RESULTS.glob("*.tsv")):
        if path.name == "timing.tsv":
            continue
        with path.open(newline="") as f:
            rows = list(csv.DictReader(f, delimiter="\t"))
        for r in rows:
            r["reverted"] = int(r["reverted"])
            for k in ("lines", "files", "reach", "diff_bytes", "brief_bytes", "tests_changed", "docs_only", "weight"):
                r[k] = int(r[k])
            r["findings"] = [f.split(":")[0] for f in r["findings"].split(",") if f]
            r["layers"] = [l for l in r["layers"].split(",") if l]
        repos[path.stem] = rows
    if not repos:
        raise SystemExit("no bench/results/*.tsv: run bench/backtest.sh first")

    out = ["# Backtest results", ""]
    out.append("Written by `bench/summary.py` from the tables `bench/backtest.sh` produces. A change")
    out.append("counts as reverted when a later commit in the window reverts it. Every reverted change was")
    out.append("scored and one in ten of the others, each of which counts ten times, so the change counts")
    out.append("are estimates and the reverted counts are exact. Cells are `reverted/changes (rate)`.")
    out.append("")

    out += ["## By refract's risk level", "", "| Repository | Changes | Reverted | Critical | High | Medium | Low | Critical+High against Low |", "| --- | --: | --: | --: | --: | --: | --: | --: |"]
    pooled = {l: (0, 0) for l in LEVELS}
    pooled_size = {l: (0, 0) for l in LEVELS}
    size_lines = []
    for name, rows in repos.items():
        lv, sz = by_level(rows), by_size(rows)
        for l in LEVELS:
            pooled[l] = add(pooled[l], lv[l])
            pooled_size[l] = add(pooled_size[l], sz[l])
        total = count(rows)
        out.append(f"| {name} | {total[1]} | {total[0]} ({rate(*total)}) | " + " | ".join(cell(*lv[l]) for l in LEVELS) + f" | {times(add(lv['CRITICAL'], lv['HIGH']), lv['LOW'])} |")
        size_lines.append(f"| {name} | " + " | ".join(cell(*sz[l]) for l in LEVELS) + f" | {times(add(sz['CRITICAL'], sz['HIGH']), sz['LOW'])} |")
    everything = [r for rows in repos.values() for r in rows]
    total = count(everything)
    out.append(f"| **All** | {total[1]} | {total[0]} ({rate(*total)}) | " + " | ".join(cell(*pooled[l]) for l in LEVELS) + f" | **{times(add(pooled['CRITICAL'], pooled['HIGH']), pooled['LOW'])}** |")

    out += ["", "## By lines changed alone", "", "The baseline: in each repository the same group sizes as above, filled with the largest", "changes first. A risk level has to separate reverted changes better than this.", "", "| Repository | Group 1 (largest) | Group 2 | Group 3 | Group 4 (smallest) | Groups 1+2 against 4 |", "| --- | --: | --: | --: | --: | --: |"]
    out += size_lines
    out.append("| **All** | " + " | ".join(cell(*pooled_size[l]) for l in LEVELS) + f" | **{times(add(pooled_size['CRITICAL'], pooled_size['HIGH']), pooled_size['LOW'])}** |")

    out += ["", "## What was on the changes", "", "All repositories together. \"Against the rest\" compares the changes with the fact to the", "changes without it.", "", "| Fact | Changes | Reverted | Against the rest |", "| --- | --: | --: | --: |"]
    facts = [
        ("no test files changed", lambda r: not r["tests_changed"]),
        ("docs and assets only", lambda r: r["docs_only"]),
        ("reaches 5+ unchanged files", lambda r: r["reach"] >= 5),
        ("reaches no unchanged file", lambda r: r["reach"] == 0),
        ("more than 500 lines changed", lambda r: r["lines"] > 500),
        ("10 lines changed or fewer", lambda r: r["lines"] <= 10),
    ]
    for layer in sorted({l for r in everything for l in r["layers"]}):
        facts.append((f"touches {layer}", lambda r, layer=layer: layer in r["layers"]))
    for finding in sorted({f for r in everything for f in r["findings"]}):
        facts.append((f"finding: {finding}", lambda r, finding=finding: finding in r["findings"]))
    for name, keep in facts:
        has = [r for r in everything if keep(r)]
        rest = [r for r in everything if not keep(r)]
        a, b = count(has), count(rest)
        if a[1]:
            out.append(f"| {name} | {a[1]} | {a[0]} ({rate(*a)}) | {times(a, b)} |")

    out += ["", "## Brief against diff", "", "Over the one-in-ten sample. Tokens are bytes divided by four.", "", "| Repository | Changes | Diff tokens | Brief tokens | Brief against diff | Median diff | Median brief |", "| --- | --: | --: | --: | --: | --: | --: |"]

    def median(values):
        values = sorted(values)
        return values[len(values) // 2] if values else 0

    def sizes(rows):
        rows = [r for r in rows if r["weight"] > 1 or not r["reverted"]]  # the one-in-ten sample
        diff, brief = sum(r["diff_bytes"] for r in rows) // 4, sum(r["brief_bytes"] for r in rows) // 4
        return f"{len(rows):,} | {diff:,} | {brief:,} | {100 * (brief / max(diff, 1) - 1):+.0f}% | {median(r['diff_bytes'] for r in rows) // 4:,} | {median(r['brief_bytes'] for r in rows) // 4:,}"

    for name, rows in repos.items():
        out.append(f"| {name} | {sizes(rows)} |")
    out.append(f"| **All** | {sizes(everything)} |")
    sample = [r for r in everything if r["weight"] > 1 or not r["reverted"]]
    larger = sum(1 for r in sample if r["brief_bytes"] > r["diff_bytes"])
    out += ["", f"The brief was larger than the diff on {larger:,} of {len(sample):,} changes ({100 * larger / len(sample):.0f}%)."]

    # bench/timing.sh: one run at a time, every 20th change.
    timing = RESULTS / "timing.tsv"
    if timing.exists():
        with timing.open(newline="") as f:
            runs = list(csv.DictReader(f, delimiter="\t"))
        out += ["", "## Time for one run", "", "`refract --base <sha>^ --head <sha> --format agent`, one at a time on an idle machine, for every", "20th of the newest 2,000 changes (`bench/timing.sh`). Seconds.", "", "| Repository | Runs | Median | Mean | 9 in 10 under | Slowest |", "| --- | --: | --: | --: | --: | --: |"]

        def line(name, seconds):
            seconds = sorted(seconds)
            return f"| {name} | {len(seconds)} | {median(seconds):.2f} | {sum(seconds) / len(seconds):.2f} | {seconds[int(len(seconds) * 0.9)]:.2f} | {seconds[-1]:.2f} |"

        for name in repos:
            seconds = [float(r["seconds"]) for r in runs if r["repository"] == name]
            if seconds:
                out.append(line(name, seconds))
        out.append(line("**All**", [float(r["seconds"]) for r in runs]))

    logs = [(name, re.search(r"scored (\d+) changes in ([\d.]+) s", (RESULTS / f"{name}.log").read_text())) for name in repos if (RESULTS / f"{name}.log").exists()]
    logs = [(name, m) for name, m in logs if m]
    if logs:
        out += ["", "## Time for the backtest itself", "", "All cores scoring at once.", "", "| Repository | Changes scored | Seconds | Per change |", "| --- | --: | --: | --: |"]
        for name, m in logs:
            out.append(f"| {name} | {int(m.group(1)):,} | {float(m.group(2)):,.0f} | {1000 * float(m.group(2)) / int(m.group(1)):.0f} ms |")

    (RESULTS / "SUMMARY.md").write_text("\n".join(out) + "\n")
    print("\n".join(out))


if __name__ == "__main__":
    main()
