# Backtest results

Written by `bench/summary.py` from the tables `bench/backtest.sh` produces. A change
counts as reverted when a later commit in the window reverts it. Every reverted change was
scored and one in ten of the others, each of which counts ten times, so the change counts
are estimates and the reverted counts are exact. Cells are `reverted/changes (rate)`.

## By refract's risk level

| Repository | Changes | Reverted | Critical | High | Medium | Low | Critical+High against Low |
| --- | --: | --: | --: | --: | --: | --: | --: |
| django | 1387 | 7 (0.50%) | 0/10 (0.00%) | 1/171 (0.58%) | 0/20 (0.00%) | 6/1186 (0.51%) | 1.1x |
| flutter | 7520 | 140 (1.86%) | 7/127 (5.51%) | 18/618 (2.91%) | 6/146 (4.11%) | 109/6629 (1.64%) | 2.0x |
| grafana | 15873 | 83 (0.52%) | 3/303 (0.99%) | 29/4579 (0.63%) | 3/1183 (0.25%) | 48/9808 (0.49%) | 1.3x |
| home-assistant | 26683 | 63 (0.24%) | 0/110 (0.00%) | 11/3011 (0.37%) | 3/663 (0.45%) | 49/22899 (0.21%) | 1.6x |
| kafka | 2716 | 6 (0.22%) | 0/170 (0.00%) | 0/580 (0.00%) | 0/180 (0.00%) | 6/1786 (0.34%) | 0.0x |
| kubernetes | 4569 | 29 (0.63%) | 0/80 (0.00%) | 10/700 (1.43%) | 2/312 (0.64%) | 17/3477 (0.49%) | 2.6x |
| next.js | 6821 | 71 (1.04%) | 1/111 (0.90%) | 27/1837 (1.47%) | 11/471 (2.34%) | 32/4402 (0.73%) | 2.0x |
| rails | 3122 | 12 (0.38%) | 0/60 (0.00%) | 4/714 (0.56%) | 1/11 (9.09%) | 7/2337 (0.30%) | 1.7x |
| **All** | 68691 | 411 (0.60%) | 11/971 (1.13%) | 100/12210 (0.82%) | 26/2986 (0.87%) | 274/52524 (0.52%) | **1.6x** |

## By lines changed alone

The baseline: in each repository the same group sizes as above, filled with the largest
changes first. A risk level has to separate reverted changes better than this.

| Repository | Group 1 (largest) | Group 2 | Group 3 | Group 4 (smallest) | Groups 1+2 against 4 |
| --- | --: | --: | --: | --: | --: |
| django | 0/10 (0.00%) | 1/171 (0.58%) | 0/20 (0.00%) | 6/1186 (0.51%) | 1.1x |
| flutter | 19/129 (14.73%) | 41/621 (6.60%) | 4/154 (2.60%) | 76/6616 (1.15%) | 7.0x |
| grafana | 0/310 (0.00%) | 26/4586 (0.57%) | 5/1185 (0.42%) | 52/9792 (0.53%) | 1.0x |
| home-assistant | 0/110 (0.00%) | 10/3020 (0.33%) | 3/663 (0.45%) | 50/22890 (0.22%) | 1.5x |
| kafka | 0/170 (0.00%) | 0/580 (0.00%) | 1/181 (0.55%) | 5/1785 (0.28%) | 0.0x |
| kubernetes | 0/80 (0.00%) | 6/706 (0.85%) | 4/314 (1.27%) | 19/3469 (0.55%) | 1.4x |
| next.js | 2/112 (1.79%) | 30/1840 (1.63%) | 2/472 (0.42%) | 37/4397 (0.84%) | 1.9x |
| rails | 0/60 (0.00%) | 2/722 (0.28%) | 0/20 (0.00%) | 10/2320 (0.43%) | 0.6x |
| **All** | 21/981 (2.14%) | 116/12246 (0.95%) | 19/3009 (0.63%) | 255/52455 (0.49%) | **2.1x** |

## What was on the changes

All repositories together. "Against the rest" compares the changes with the fact to the
changes without it.

| Fact | Changes | Reverted | Against the rest |
| --- | --: | --: | --: |
| no test files changed | 29542 | 132 (0.45%) | 0.6x |
| docs and assets only | 2474 | 4 (0.16%) | 0.3x |
| reaches 5+ unchanged files | 33603 | 273 (0.81%) | 2.1x |
| reaches no unchanged file | 29214 | 114 (0.39%) | 0.5x |
| more than 500 lines changed | 8221 | 101 (1.23%) | 2.4x |
| 10 lines changed or fewer | 18229 | 69 (0.38%) | 0.6x |
| touches API/Routes | 3370 | 30 (0.89%) | 1.5x |
| touches Auth/Security | 1730 | 10 (0.58%) | 1.0x |
| touches Core Logic | 53631 | 331 (0.62%) | 1.2x |
| touches Data/Schema | 3318 | 38 (1.15%) | 2.0x |
| touches Docs and assets | 6351 | 41 (0.65%) | 1.1x |
| touches Infra/Config | 10829 | 89 (0.82%) | 1.5x |
| touches Tests | 39149 | 279 (0.71%) | 1.6x |
| finding: breaking-change | 7145 | 75 (1.05%) | 1.9x |
| finding: circular-import | 1580 | 10 (0.63%) | 1.1x |
| finding: dangerous-sink | 221 | 1 (0.45%) | 0.8x |
| finding: destructive-migration | 61 | 1 (1.64%) | 2.7x |
| finding: new-dependency | 1171 | 11 (0.94%) | 1.6x |
| finding: no-tests | 4863 | 13 (0.27%) | 0.4x |
| finding: secret | 130 | 0 (0.00%) | 0.0x |
| finding: unauth-route | 10 | 0 (0.00%) | 0.0x |
| finding: untested-blast-radius | 8380 | 50 (0.60%) | 1.0x |

## Brief against diff

Over the one-in-ten sample. Tokens are bytes divided by four.

| Repository | Changes | Diff tokens | Brief tokens | Brief against diff | Median diff | Median brief |
| --- | --: | --: | --: | --: | --: | --: |
| django | 138 | 190,242 | 43,547 | -77% | 630 | 176 |
| flutter | 738 | 2,907,068 | 331,057 | -89% | 443 | 147 |
| grafana | 1,579 | 13,965,647 | 1,753,732 | -87% | 2,063 | 329 |
| home-assistant | 2,662 | 11,106,379 | 975,118 | -91% | 966 | 193 |
| kafka | 271 | 1,644,178 | 229,332 | -86% | 2,125 | 364 |
| kubernetes | 454 | 3,973,295 | 316,525 | -92% | 2,073 | 240 |
| next.js | 675 | 9,156,754 | 839,865 | -91% | 2,697 | 371 |
| rails | 311 | 560,389 | 135,072 | -76% | 646 | 233 |
| **All** | 6,828 | 43,503,954 | 4,624,251 | -89% | 1,277 | 220 |

The brief was larger than the diff on 492 of 6,828 changes (7%).

## Time for one run

`refract --base <sha>^ --head <sha> --format agent`, one at a time on an idle machine, for every
20th of the newest 2,000 changes (`bench/timing.sh`). Seconds.

| Repository | Runs | Median | Mean | 9 in 10 under | Slowest |
| --- | --: | --: | --: | --: | --: |
| django | 70 | 0.17 | 0.26 | 0.47 | 0.81 |
| flutter | 100 | 0.17 | 0.66 | 1.56 | 1.93 |
| grafana | 100 | 1.34 | 1.34 | 2.27 | 3.55 |
| home-assistant | 100 | 0.59 | 1.48 | 3.16 | 5.24 |
| kafka | 100 | 2.62 | 2.01 | 3.64 | 4.24 |
| kubernetes | 100 | 2.83 | 2.07 | 3.38 | 3.95 |
| next.js | 100 | 1.61 | 1.28 | 2.34 | 3.02 |
| rails | 100 | 1.12 | 0.98 | 1.23 | 1.72 |
| **All** | 770 | 1.11 | 1.30 | 2.99 | 5.24 |

## Time for the backtest itself

All cores scoring at once.

| Repository | Changes scored | Seconds | Per change |
| --- | --: | --: | --: |
| django | 145 | 12 | 85 ms |
| flutter | 878 | 240 | 273 ms |
| grafana | 1,662 | 607 | 365 ms |
| home-assistant | 2,725 | 1,487 | 546 ms |
| kafka | 277 | 193 | 696 ms |
| kubernetes | 483 | 309 | 640 ms |
| next.js | 746 | 264 | 354 ms |
| rails | 323 | 77 | 239 ms |
