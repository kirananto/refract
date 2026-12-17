#!/bin/sh
# How long one `refract --head` run takes, one change at a time on an otherwise idle machine:
# every 20th of the newest 2,000 changes since 2025-09-01 in each repository bench/backtest.sh
# cloned (about 100 a repository). Writes bench/results/timing.tsv: repository, seconds, files.
#
# usage: bench/timing.sh <work dir> [refract binary]
set -eu
work=${1:?usage: bench/timing.sh <work dir> [refract binary]}
refract=${2:-refract}
here=$(cd "$(dirname "$0")" && pwd)
out=$here/results/timing.tsv
printf 'repository\tseconds\tfiles\n' >"$out"

for name in django rails home-assistant flutter grafana next.js kubernetes kafka; do
  head=$(sed -n "s|^$name [^ ]* [^ ]* ||p" "$here/backtest.sh")
  cd "$work/$name"
  git rev-list --first-parent --since=2025-09-01T00:00:00Z --max-count=2000 "$head" | awk 'NR % 20 == 1' | while read -r sha; do
    git rev-parse -q --verify "$sha^" >/dev/null 2>&1 || continue
    python3 - "$refract" "$sha" "$name" >>"$out" <<'PY'
import subprocess, sys, time
refract, sha, name = sys.argv[1:4]
start = time.time()
brief = subprocess.run([refract, "--base", sha + "^", "--head", sha, "--format", "agent"], capture_output=True, text=True).stdout
files = brief.splitlines()[1].split(" ")[0] if brief.count("\n") > 1 else "0"
print(f"{name}\t{time.time() - start:.3f}\t{files}")
PY
  done
  echo "$name done"
done
