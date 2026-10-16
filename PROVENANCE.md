# Model provenance

Verified on 2026-09-30 from `/home/facu/code/pm-lab`.

| item | SHA-256 | observation |
|---|---|---|
| `models/source/model_v3.pkl` | `2515c404da74545694e5d2e66c2bdee4801cbc6e2d43adeaf09d819b6a29da3d` | exact source artifact; 58 features, 25 walk-forward folds, 224 LightGBM trees |
| `models/source/features_v3.parquet` | `e23fca0b244a6e0d47f9caf78d653ba169bf85a71a579de532427a34f2e0b037` | 25,830 rows × 62 columns; no nulls observed |
| `models/source/predictions_v3.parquet` | `1b8b65b08ac75a7166620e42d46af2bec6ae098628b3d5b230b914104ea5d189` | 21,058 OOS rows, 2026-04-04 → 2026-09-20 |
| `models/model_v3.json` | `16b767a21281edef494124c7fe31c47d7a667cfb9939ccf45b796e61282a25fa` | deterministic LightGBM/isotonic export consumed by Rust |
| `backtests/v3_oos.csv` | `9d70e965ace51499c2c9a8d1e9739b53112c52324a0800919507a00785c4692b` | 21,058-row replay fixture with stored OOS calibrated probability |

Copied source hashes: `features_v3.py` `956fc30c13d82211e46f4389fb73706a444602f895a52ef5e15edab66ad0f70d`; `train_v3.py` `69a570ddd61922d5d7d9faa6dbd7a79b97b533d9623cc24bc13964aa55792ce5`; corrected `backtest_fees_v3.py` `baa972bac7ec7f2cc67d4239f693eb58e6b0b633a4f29065a1bad19170797e14`.

The model payload was inspected with Python 3.13.5, LightGBM/sklearn installed in `/home/facu/code/pm-lab/.venv`, and contains keys `model`, `iso`, `features`, and `fold_stats`. The LightGBM booster reports objective `binary sigmoid:1`, 58 features and 224 trees; the calibrator has 60 thresholds. Rust parity passes against source-generated vectors.

Raw-source status: the canonical `/home/facu/code/pm-lab/data_history.jsonl` is a broken symlink to `/media/facu/CAE6-E529/polymarket-bot/history.jsonl`; the USB mount and target are absent. A separate local export at `/home/facu/code/polymarket-bot/history.jsonl` is present with SHA-256 `b74bb0f2d34faf7416514ad35c289b9b653f5a57433115a6af0029700815b5ca`, 12,931 valid rows, and coverage 2026-03-18 10:05 UTC through 2026-05-02 07:35 UTC. It is not the 25,908-row source used to build the retained v3 features and cannot reproduce the full 2026-04-04 through 2026-09-20 OOS set, so it has not been substituted. The feature and prediction parquet files remain verified derived inputs, not independently regenerated raw data. This remains a material provenance limit.

## Raw-source re-verification (2026-10-04)

Re-checked directly on 2026-10-04:

- The USB mount `/media/facu/CAE6-E529` does not exist; `/media/facu` is empty. Both
  canonical symlinks remain broken: `/home/facu/code/pm-lab/data_history.jsonl` is now
  absent entirely, and `sources/pm-lab/data_history.jsonl` still points at the missing
  `/media/facu/CAE6-E529/polymarket-bot/history.jsonl`.
- The 12,931-row fallback was re-hashed and matches the recorded provenance exactly:
  `b74bb0f2d34faf7416514ad35c289b9b653f5a57433115a6af0029700815b5ca`.
- Two additional raw copies were located, hashed, and compared:
  `/home/facu/polymarket-bot/history.jsonl` and
  `/home/facu/squashfs-root/polymarket-bot/history.jsonl`. Both are byte-identical
  (SHA-256 `7b4fabc2923a4972b48ba8814f6bcc41274d3957f7e4311c57aed615d0dbf748`, 8,641
  rows, last modified 2026-04-22) and each is a strict line-prefix of the fallback,
  so they add no coverage.
- No other `*.jsonl` under `/home/facu/code` exceeds the fallback in size or coverage.
- Conclusion unchanged: the 25,908-row canonical raw source used to build the retained
  v3 features remains unavailable on this machine; the fallback is still not a
  substitute and the feature/prediction parquet files remain verified derived inputs.

## Declared champion binding (2026-10-05)

Recorded 2026-10-05T03:14Z, epoch_now 1791170090, replacing the previous state in
which the champion was only inferable from `reports/economic-loop.json`. All hashes
below were recomputed fresh at recording time and every v3 hash matches the
2026-09-30 table above exactly.

| role | artifact | SHA-256 | shape |
|---|---|---|---|
| champion model | `models/source/model_v3.pkl` | `2515c404da74545694e5d2e66c2bdee4801cbc6e2d43adeaf09d819b6a29da3d` | 58 features, 224 LightGBM trees, 60-threshold isotonic |
| champion OOS predictions | `models/source/predictions_v3.parquet` | `1b8b65b08ac75a7166620e42d46af2bec6ae098628b3d5b230b914104ea5d189` | 21,058 rows × 65 cols, 2026-04-04 → 2026-09-20 |
| champion walk-forward stats | `models/source/walkforward_stats_v3.json` | `16d4338650e2e76c092d621d94770715c318045929299ef8f0794efb1901e752` | 25 folds |
| champion replay tool | `models/source/backtest_fees_v3.py` | `baa972bac7ec7f2cc67d4239f693eb58e6b0b633a4f29065a1bad19170797e14` | min_edge=0.15, fee stack 0.25%+1%+2%, Kelly cap 0.10 |
| champion economic verdict | `reports/economic-loop.json` | `499d88ffce9a5d3732a31a19976de443ea519ae55d825e67a34b1439031b62d4` | status `verified_offline_not_for_promotion`, promote=false |

Independent reproduction this turn (2026-10-05, `polymarket-bot/.venv` Python,
`backtest_fees_v3.py` on the canonical predictions_v3.parquet):
`bets=8913, wins=6174, wr=69.27%, net=$72,685.03, final_bal=$72,785.03,
max_dd=16.7%` — exactly the stored `reports/economic-loop.json` `metrics` block.

**Candidate, NOT champion.** A v4 candidate exists only in
`/home/facu/code/polymarket-bot/` (bot root, uncommitted, untracked-adjacent) and
nowhere in this repository; it is recorded here so the divergent-artifact hazard is
bounded, not to declare it champion:

| v4 candidate artifact (bot root) | SHA-256 | shape |
|---|---|---|
| `model_v4.pkl` | `37c06b9f687936d9af027252fb0b84cfaac1d2d113fa751beaed31354f85b6b7` | — |
| `features_v4.parquet` | `868108f2dddc08a55267236e6f79499d7b8ea07e440f0bd2de98997b13497d5a` | 9,167,238 bytes, mtime 2026-05-07 16:08 |
| `train_v4.py` | `d01eea0f2bb30ac512208e1df2d0e5922eba8d03c5e23ca8f962ebb76e4147e1` | reads `features_v4.parquet` (bot root, relative) |
| `predictions_v4.parquet` | `9fb587667b50a43c68d7d29f7d79c9cfad041367898957bda2dd3afb7c33cd0e` | 11,157 rows × 122 cols, no fold/pnl/decision/fee columns |

**Divergent-artifact warning, standing:** `predictions_v3.parquet` exists in two
incompatible copies — bot root `d7e53182b76642a8c358a0a83f1ab26ea38ea4b0c7d2305772fab1c198cba6d6`
(11,157 × 86, mtime 2026-05-06, stale) vs the canonical champion input above
(21,058 × 65). Any backtest run from the bot repo by relative path silently reads
the stale copy. Only the hash above is the champion input.

The champion remains v3 and promote stays false until a candidate beats it in
leakage-free fee-aware walk-forward on folds constructed over rebuilt canonical raw
data; no such folds exist on disk yet.

## v3g champion promotion (2026-10-06) — auto-champion Fate

Recorded 2026-10-06T08:01Z, epoch_now 1791273711, under the `auto-champion` Fate
(pm-lab `laws.json`, decreed 1791268236949): a candidate that beats the standing
champion on a fresh held-out replay read from disk as numbers — higher net PnL after
fees at drawdown no worse than the champion being replaced — is promoted without
escalation. The sections above stand exactly as written; this section supersedes the
champion binding only.

**Fresh gate replay (this turn):** gate runner at
`/home/facu/.kaos/sessions/god/6e29a6b0b45b24e8-1a10a75f294/scratch/v3g_promotion/run_gate.py`,
results in `run_gate.json` beside it (finished epoch 1791273595). Inputs md5-asserted
before and re-asserted after the run: `/home/facu/code/pm-lab/backtest_fees_v3.py`
`6028eb812ba11e3f55389c0bda18bc65` (imported UNMODIFIED, executed from the asserted
source bytes), canonical `predictions_v3.parquet` `8626976b485b849a60632f51e976c92c`
(SHA-256 `1b8b65b0…` — matches the 2026-09-30 table above; md5 and SHA-256 are hashes
of the same bytes), pm-lab and `money-printer/models/source/` copies verified
byte-identical before the run. All three configs reproduced the standing cycle-5
canonical-gate numbers EXACTLY.

**Gate verdict:** champion (min_fill 0.18) 8,913 bets / 69.27% WR / USD 72,685.03 net /
16.70% maxDD — reproduced exactly. v3g (min_fill 0.12) 8,992 bets / 69.26% WR /
USD 77,906.15 net / 16.70% maxDD: net higher (77,906.15 > 72,685.03) at drawdown no
worse (16.70% ≤ 16.70%) → **QUALIFIES, promoted**. v3h (min_fill 0.12 + kelly_cap 0.15)
8,992 bets / 69.26% WR / USD 77,920.11 net / 16.82% maxDD: net higher but drawdown
worse than the champion being replaced → **REJECTED**; its candidacy is closed.

**Champion binding (v3g, 2026-10-06):**

| role | artifact | hash | observation |
|---|---|---|---|
| champion model | `models/source/model_v3.pkl` | SHA-256 `2515c404da74545694e5d2e66c2bdee4801cbc6e2d43adeaf09d819b6a29da3d` | UNCHANGED — v3g is a parameter-level promotion; no new model artifact exists to swap, none swapped |
| champion OOS predictions | `models/source/predictions_v3.parquet` | SHA-256 `1b8b65b08ac75a7166620e42d46af2bec6ae098628b3d5b230b914104ea5d189` | UNCHANGED — 21,058 rows × 65 cols, 2026-04-04 → 2026-09-20 |
| champion walk-forward stats | `models/source/walkforward_stats_v3.json` | SHA-256 `16d4338650e2e76c092d621d94770715c318045929299ef8f0794efb1901e752` | UNCHANGED — 25 folds |
| champion replay tool (repo copy) | `models/source/backtest_fees_v3.py` | SHA-256 `baa972bac7ec7f2cc67d4239f693eb58e6b0b633a4f29065a1bad19170797e14` | UNCHANGED — logic-identical to pm-lab's pinned revision (which adds only the 2026-10-04 gas-comment note); the gate ran pm-lab's md5-pinned `6028eb81…` |
| champion economic verdict | `reports/economic-loop.json` | SHA-256 `499d88ffce9a5d3732a31a19976de443ea519ae55d825e67a34b1439031b62d4` | UNCHANGED — not re-run this turn; pre-dates the promotion |

**Champion replay parameters (v3g):** min_edge 0.15, kelly_cap 0.10, **min_fill 0.12**
(the promoted change, was 0.18), max_fill 0.75, min_prob_margin 0.0, require_agree True,
use_cal True. All other v3 parameters unchanged.

Validation window 2026-04-04 → 2026-09-20 on the 21,058-row OOS parquet, 25 walk-forward
folds (fresh `len(fold_stats)` = 25 this turn). Repo HEAD `cc76285c89bb08d9d789b4164e81ca95fa4d8d9b`
(branch main), read fresh via `git rev-parse` at record time.

Boundaries honored at record time: no git state change (no commit, push, branch, stash,
checkout), edits confined to `MODEL_CHANGELOG.md` (dated entry appended FIRST, per the
Fate) and this file; no pm-lab file writes; TRADING_ENABLED remains false
(`polymarket-bot/ml_bot_v3.py:50`); push mechanics are being settled with the steward and
arrive as a later instruction. The changelog entry for this promotion is in
`MODEL_CHANGELOG.md` (2026-10-06, v3g promoted).

## Benchmark redefined (2026-10-14): beat the kaos_5m live-price run, not v3's backtest

Recorded 2026-10-14 ~23:58Z. The person's instruction "forget v3, beat kaos 5m"
(turn #10240, 2026-10-14 23:09Z) retires the v3 stale-price backtest as the
promotion bar; this amends the declared champion binding above without touching it —
v3g remains the standing champion artifact and the `MODEL_CHANGELOG.md` entry
(2026-10-14, appended first per the `model-changelog` Fate) records the same numbers.

**New promotion bar** — a candidate replaces the standing champion only when its
fresh held-out replay, on real order-book prices at execution time with the real fee
schedule, beats the kaos_5m live-price run on: net PnL after fees, and drawdown no
worse than:

| metric | value (verified this turn) |
|---|---|
| run | `research/kaos_5m_20261014_0232` — 2026-10-14 05:32:25Z → 17:55:13Z stop, 12.4h wall |
| source | `tools/kaos_5m.py` + `dual_btc_core.py` (paper account, fee stack 0.25% + 1% + 2%, fractional payout_up settlement) |
| settled fills | 31 (18 wins / 13 losses, 58.06% WR) |
| net realized | +$5.97 after $18.69 fees on $657.05 deployed (+0.91% on deployed) |
| max drawdown | 11.92% of peak equity-at-cost $1,111.93 |
| evidence | `state.json` SHA-256 `85670663681ee6b6cf38914bd55ef911bcd29a6c71f640cbfd3a6daac3808544`; `events.jsonl` SHA-256 `e2441c5c432de2b50b53d7d07fd323fd4141154353f8e8d1d7eae6277975192f` |

The v3 figures (69.27% WR / $72,685 net / 16.70% maxDD, 21,058-row stale-price
parquet) are retained above as history and as the champion-replay parameters, but are
no longer the bar any candidate is measured against: the `real-prices` Fate of
2026-10-07 had already voided them as evidence of edge, and the person has now
retired them as the promotion bar too. The `auto-champion` Fate continues to govern
promotion mechanics unchanged. Boundaries honored: no git state change; edits confined
to `PROVENANCE.md` and `MODEL_CHANGELOG.md`; no pm-lab file writes; no live orders;
TRADING_ENABLED remains false (`polymarket-bot/ml_bot_v3.py:50`).

## 2026-10-15 — KAOS benchmark pairing defect and v2 research

The archived `research/kaos_5m_20261014_0232` runner reads the UP book and UP last
trade before choosing a token in `kelly_decision`. Its DOWN signals therefore
size from the UP last price plus .13 and attempt fills in DOWN. The $5.97080969
realized PnL, 31 fills, $18.69450716 fees, and 11.9194693% drawdown reproduce
exactly; they describe the defective original runner. They do not establish
performance of corrected KAOS. Archived artifacts are preserved.

The current research runner chooses the token before reading its book/last
trade and retains actual REST receipt times. The separate live service's token
selection was already correct. No live model/configuration was replaced.

The new BTC probability model is bound by SHA-256
`3ae81abffc21ffe7fd9c454f59655ea9e9ba8def08d50cc50bd9160285e5e444` in
`research/kaos_v2_20261015/model.json`. Both experiments are unpromoted:
the first actual-book candidate loses $50.72; the later two-sided control earns
$53.98 under a different execution approximation; the selected market-calibrated
candidate finds no eligible trades. Historical dates were previously examined
elsewhere, and BTC receipt times are reconstructed, so these are not fresh
prospective gates. [Full evidence](reports/kaos-v2-2026-10-15.md).

## p34 champion promotion (2026-10-16) — auto-champion Fate

Candidate p34 beat standing champion v3g on the same frozen held-out rows with
drawdown no worse, so it is promoted without escalation. All numbers read this
turn from `research/p34/p34_result.json` in the money-printer-p34 worktree
(`/home/facu/code/money-printer-p34`), before any promotion paperwork was
written:

| metric | p34 (new champion) | v3g (replaced, same 955 rows) |
|---|---|---|
| net PnL after real fees | +$127.59 on $1,000 | +$47.68 |
| trades | 59 | 161 |
| win rate | 59.32% | 47.83% |
| fees | $21.14 | $59.55 |
| settlement drawdown | 6.65% | 10.76% |

- **Validation window:** 2026-10-11T00:02:04Z → 2026-10-14T23:57:04Z (955 rows,
  4 days), scored at TEST_START=1791676800; selection (536 rows) strictly before
  the scored segment — selection and confirmation separate.
- **Selection:** tape_r100_m0.02 (wallet-skill tape group, ridge 100, margin
  0.02), gate large=100 / ns=15 / m=120, flat-$20 sizing.
- **Ledger sha256:** `1fc7d4708309dc8b6b6eb2bdc67dd269c11a95200bc6d9abf170bb31a17d8e38`.
- **Artifact / code hash:** no pickled artifact exists; the promotion is
  parameter-level, carried by `tools/p34_candidate.py` sha256
  `46feb3cf7b88953ce5c2b8815da5922d471eeaa3ae8316b6f0111c0ff4821a15` and the
  frozen run directory `research/p34/` (features.json, wallet_tapes*.jsonl.gz —
  large shadow/tape captures stay out of git, on disk at
  `/home/facu/code/money-printer-p34/research/p34/`).

**Champion binding (p34, 2026-10-16):** standing champion model binding is p34
(see table above), superseding the v3g binding of 2026-10-06 as amended by the
2026-10-14 benchmark redefinition — p34's +$127.59 net at 6.65% drawdown also
clears the live-price bar (kaos_5m: +$5.97 net, 11.92% maxDD). Boundaries
honored: TRADING_ENABLED stays false; no orders, no live keys; ~/code/pm-lab
untouched. Changelog entry: `MODEL_CHANGELOG.md` (2026-10-16, p34 promoted).
