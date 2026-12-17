#!/bin/sh
# Reruns the published backtest. For each repository below it clones the history (no files are
# checked out, nothing from the repository is run), takes the changes that landed on the
# default branch between 2025-09-01 and the recorded commit, scores every one that was later
# reverted and one in ten of the others (which then count ten times), and writes
#   bench/results/<name>.txt   the summary `refract backtest` prints
#   bench/results/<name>.tsv   one line per change scored
#   bench/results/<name>.log   how long it took
# `python3 bench/summary.py` then pools them into bench/results/SUMMARY.md.
#
# usage: bench/backtest.sh <work dir> [refract binary]
#
# The list was fixed before any result was seen and every repository on it is reported.
# `full` histories are needed where pull requests land as merge commits: a clone cut off by
# date loses the first-parent chain there.
set -eu
work=${1:?usage: bench/backtest.sh <work dir> [refract binary]}
refract=${2:-refract}
out=$(cd "$(dirname "$0")" && pwd)/results
mkdir -p "$work" "$out"

while read -r name url history head; do
  [ -n "$name" ] || continue
  dir=$work/$name
  if [ ! -d "$dir" ]; then
    case $history in
      full) git clone -q --single-branch --no-checkout --no-tags "$url" "$dir" ;;
      *) git clone -q --single-branch --no-checkout --no-tags --shallow-since=2025-09-01 "$url" "$dir" ;;
    esac
  fi
  (cd "$dir" && "$refract" backtest --head "$head" --since 2025-09-01T00:00:00Z --sample 10 --out "$out/$name.tsv" >"$out/$name.txt" 2>"$out/$name.log")
  echo "$name: $(head -1 "$out/$name.txt")"
done <<'REPOS'
django https://github.com/django/django.git since 7045038d1c888baf7efa694770e04b04fbfbce6b
rails https://github.com/rails/rails.git full 0ec629afdf2051c26f43f427e226fb03f2fcc7f1
home-assistant https://github.com/home-assistant/core.git since 889c860bdd5b4cfe113b711398f1459e4c4a65a9
flutter https://github.com/flutter/flutter.git since a37f21bd8351461b1ae3ba397fe7417fa28d1343
grafana https://github.com/grafana/grafana.git since 8ecd5b91dfbd5418b12d6e2b9e389a455e398d5b
next.js https://github.com/vercel/next.js.git since 7a59e1732a803cebe26b04451a6b94b87a85bbec
kubernetes https://github.com/kubernetes/kubernetes.git full 8cd3ebf09a7fbdaa72abe0d8c60f16dc01ebd6c0
kafka https://github.com/apache/kafka.git since d30acd140881fa35d836ebca07097a63149b0bf4
REPOS
