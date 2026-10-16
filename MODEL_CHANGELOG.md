# Model changelog — money-printer

Standing rule (Fate `model-changelog`, decreed 1791219767116, live in pm-lab laws.json): one
dated entry is appended here on every champion replacement, before anything else is said about
it, and every field is read from evidence on disk — never from assertion. No promotion without
its entry; past entries are never rewritten.

## 2026-10-05 — v3 (initial baseline)

- **Version:** v3
- **Date:** 2026-10-05
- **Replaced champion:** none — initial baseline. Champion binding was declared in
  `PROVENANCE.md` ("Declared champion binding (2026-10-05)", recorded 2026-10-05T03:14Z);
  nothing has been promoted since.
- **Held-out win rate:** 69.27% (6,174 of 8,913 bets)
- **Net PnL after fees:** USD 72,685.03 (fees 2,156.35; final wallet 72,785.03 from a
  100.00 start wallet)
- **Drawdown:** 16.7% max (16.7033%)
- **Validation window:** 2026-04-04 → 2026-09-20 — 21,058-row out-of-sample parquet,
  25 walk-forward folds
- **Artifact hash:** `models/source/model_v3.pkl` SHA-256
  `2515c404da74545694e5d2e66c2bdee4801cbc6e2d43adeaf09d819b6a29da3d`
- **Economic verdict:** `reports/economic-loop.json` SHA-256
  `499d88ffce9a5d3732a31a19976de443ea519ae55d825e67a34b1439031b62d4`
  (status `verified_offline_not_for_promotion`, promote=false)
- **Repo HEAD:** `cc76285c89bb08d9d789b4164e81ca95fa4d8d9b` (branch main)
- **Entry provenance:** every field above re-read this turn from `PROVENANCE.md`
  (champion-binding section), `reports/economic-loop.json` (metrics block), a fresh
  `sha256sum` of both artifacts, and `git rev-parse HEAD`.

Standing note: candidates v3g (min_fill 0.12) and v3h/mf012_kc0.15 (min_fill 0.12 +
kelly_cap 0.15) stand recorded PASS on the cycle-5 canonical gate but were NEVER promoted —
they take NO changelog entry. No further entry is due until a promotion actually happens;
the file rides the next authorized archive snapshot and receives no separate commit.

## 2026-10-06 — v3g promoted (auto-champion Fate)

- **Version:** v3g
- **Date:** 2026-10-06
- **Replaced champion:** v3 (champion binding, `PROVENANCE.md` 2026-10-05)
- **Held-out win rate:** 69.26% (6,228 of 8,992 bets) — read from this turn's fresh replay output
- **Net PnL after fees:** USD 77,906.15 (final wallet 78,006.15 from a 100.00 start wallet)
- **Drawdown:** 16.70% max (16.7 as printed by `run()`), equal to the replaced champion's
  16.70% — the Fate's no-worse-drawdown condition holds with equality
- **Validation window:** 2026-04-04 → 2026-09-20 — 21,058-row out-of-sample parquet
  (fresh metadata read this turn: 21,058 × 65), 25 walk-forward folds (fresh
  `len(fold_stats)` = 25 from `walkforward_stats_v3.json`)
- **Artifact hash:** `models/source/model_v3.pkl` SHA-256
  `2515c404da74545694e5d2e66c2bdee4801cbc6e2d43adeaf09d819b6a29da3d` UNCHANGED.
  v3g is a parameter-level promotion (min_fill 0.12 in the fee-aware replay; min_edge 0.15,
  kelly_cap 0.10, max_fill 0.75, require_agree True, use_cal True all unchanged); no new
  model artifact exists to swap, and none was swapped.
- **Gate verdict (fresh replay, `scratch/v3g_promotion/run_gate.json`, finished epoch
  1791273595):** champion reproduced exactly (8,913 bets / 69.27% / USD 72,685.03 / 16.70%
  maxDD); v3g net 77,906.15 > 72,685.03 at drawdown 16.70% ≤ 16.70% → QUALIFIES per the
  auto-champion Fate (pm-lab laws.json, decreed 1791268236949); v3h (min_fill 0.12 +
  kelly_cap 0.15) evaluated and REJECTED — net 77,920.11 higher but max drawdown 16.82%
  worse than the champion being replaced (16.70%).
- **Replay inputs:** `/home/facu/code/pm-lab/backtest_fees_v3.py` md5
  `6028eb812ba11e3f55389c0bda18bc65` asserted before and after the run, `run()` imported
  unmodified; canonical `predictions_v3.parquet` md5 `8626976b485b849a60632f51e976c92c`
  (SHA-256 `1b8b65b08ac75a7166620e42d46af2bec6ae098628b3d5b230b914104ea5d189`),
  pm-lab and money-printer copies verified byte-identical before the run.
- **Repo HEAD:** `cc76285c89bb08d9d789b4164e81ca95fa4d8d9b` (branch main), read fresh via
  `git rev-parse HEAD` this turn.
- **Entry provenance:** every field above was read from this turn's fresh gate run
  (`scratch/v3g_promotion/run_gate.json` and its stdout), fresh `sha256sum` of the bound
  artifacts, and `git rev-parse HEAD` — never from assertion. No commit, no push, no
  artifact swap; push mechanics are being settled with the steward and arrive as a later
  instruction.

## 2026-10-13 — routing change (no champion replacement)

- **Version:** unchanged champion (no promotion — the bar still reads `no-champion, the bar is zero profit` in status.tsv)
- **Date:** 2026-10-13
- **Change:** `rebis/money/speech.rebis` switched from single-model bindings to the 70/30 smart mix — heavy actors (`s-do`, `s-scout`, `s-hard`, and the chaos composers their routes carry) route to `openrouter:qwen/qwen3.8-27b` (~70% of calls), the verdict stream (`s-check`, `s-judge`) to `openrouter:z-ai/glm-5.3-flash` (~30%). Effort per voice set with the `:` operator (`: high` s-do/s-hard, `: medium` s-scout/s-check, `: low` s-judge), overriding the session's blanket think per subtree. Prompt text untouched, so a resumed journal replays earlier positions at zero cost.
- **Evidence:** applied only after fresh evidence showed the hunt (pid 2921135) wedged — 0 CPU ticks over a 20s sample, zero open TCP sockets, checkpoint frozen since 10:52Z — so the armed STOP could not be honored. Dry re-validated the new speech.rebis (same FAILED no-answer outcome as the live file). Hash `ec79be37…` recorded in `rebis/log/protected.sha256` line 148.
- **Authorizer:** the person, turns #10018 (06:23Z) and #10022 (06:39Z), applied per the staged endgame in scheduled request 3370721.

## 2026-10-14 — benchmark redefined: kaos_5m live-price run replaces the stale-price v3 bar

- **Version:** not replaced — champion v3g stands. The CHANGE this entry records is the
  benchmark every future candidate must beat: the person's instruction "forget v3, beat
  kaos 5m" (2026-10-14 23:09Z) retires v3's stale-price backtest as the promotion bar.
- **Date:** 2026-10-14
- **Replaced bar:** the v3 / v3g stale-price backtest economics — v3 baseline
  (min_fill 0.18: 69.27% WR / $72,685 net / 16.70% maxDD) and the promoted v3g
  (min_fill 0.12: 69.26% WR / $77,906 net / 16.70% maxDD), both on the 21,058-row
  stale-price parquet — already void as evidence by the `real-prices` Fate
  (2026-10-07): the modeled cost stack behind those numbers disagrees with real
  execution.
- **New bar — kaos_5m live-price run:** run dir
  `research/kaos_5m_20261014_0232`, code `tools/kaos_5m.py` + `dual_btc_core.py`
  (paper account, fee stack 0.25% + 1% gas-of-stake + 2% slippage-inside-fill,
  fractional payout_up settlement). Window 2026-10-14 05:32:25Z → 17:55:13Z stop
  (12.4h wall), Binance klines + real Polymarket books, no order ever placed.
  Verified fresh this turn from events.jsonl against state.json — exact match:
  **31 settled fills, 18 wins / 13 losses (58.06% WR), net realized +$5.97 after
  $18.69 fees on $657.05 deployed (+0.91% on deployed), maxDD 11.92% of peak
  $1,111.93** (equity-at-cost). Events: `state.json` SHA-256
  `85670663681ee6b6cf38914bd55ef911bcd29a6c71f640cbfd3a6daac3808544`;
  `events.jsonl` SHA-256
  `e2441c5c432de2b50b53d7d07fd323fd4141154353f8e8d1d7eae6277975192f`.
- **Going forward:** a candidate replaces the standing champion only when its fresh
  held-out replay shows net PnL after real fees at drawdown no worse than
  **+$5.97 net / 11.92% maxDD** on live-price data — the v3 stale-price figures
  (69.27% / $72,685 / 16.70%) are no longer the promotion bar. The `real-prices`
  Fate's other clauses stand: real order-book prices at execution time, real fee
  schedule, official outcomes; live trading fail-closed.
- **Authorizer:** the person, turn #10240 (2026-10-14 23:09:41Z).

## 2026-10-15 — KAOS research corrections and v2 candidates (no promotion)

- Fixed the research runner's DOWN signals reading UP last-trade prices; the
  live service already selected the correct token. REST BTC history now records
  actual receipt times.
- Added a frozen 15-feature BTC probability model. On 3,401 chronological test
  markets it achieves 75.36% accuracy and 0.50221 log loss, versus 0.57443 for a
  trained momentum-sign control. This is a predictive improvement only.
- The candidate's original-side book replay loses $50.72 versus the archived
  KAOS run's +$5.97. A separate later, two-sided shadow replay earns $53.98 versus
  corrected KAOS's -$75.98, under different timing and share assumptions. The
  selected market-calibrated follow-up takes zero trades. No consistent
  executable improvement has been established, so no model is promoted.
- Artifacts, protocols, accounting, and limitations:
  [KAOS v2 report](reports/kaos-v2-2026-10-15.md). The existing trading service
  and live configuration were not changed.

## 2026-10-16 — p34 promoted: beats champion v3g on the same frozen held-out rows

Read from disk this turn before anything else was written about the promotion:
`research/p34/p34_result.json` in the money-printer-p34 worktree
(`/home/facu/code/money-printer-p34`), produced by `tools/p34_candidate.py`
(sha256 `46feb3cf7b88953ce5c2b8815da5922d471eeaa3ae8316b6f0111c0ff4821a15`,
matched byte-for-byte). Ledger sha256
`1fc7d4708309dc8b6b6eb2bdc67dd269c11a95200bc6d9abf170bb31a17d8e38`.

- **New version:** p34 — wallet-skill tape features (P34a) + entry-timing gate
  (P34b), selection `tape_r100_m0.02`, ridge 100, margin 0.02, gate
  large=100/ns=15/m=120; flat-$20 replay.
- **Replaced champion:** v3g.
- **Held-out win rate:** 59.32% (35 of 59 trades).
- **Net PnL after real fees:** +$127.59 on $1,000 (fees $21.14, 59 trades).
- **Settlement drawdown:** 6.65%.
- **Validation window:** 2026-10-11T00:02:04Z → 2026-10-14T23:57:04Z,
  955 rows / 4 days, scored at TEST_START=1791676800 (2026-10-11T00:00Z);
  selection rows (536) scored before TEST_START only — selection and
  confirmation stay separate.
- **Same-rows champion v3g:** net +$47.68 (161 trades, 47.83% WR, fees $59.55,
  settlement drawdown 10.76%) — p34 net higher at drawdown no worse, so the
  auto-champion gate qualifies; verdict PASS.
- **Artifact / code hash:** no pickled artifact exists; the promotion is a
  parameter-level promotion carried by the candidate script
  `tools/p34_candidate.py` sha256
  `46feb3cf7b88953ce5c2b8815da5922d471eeaa3ae8316b6f0111c0ff4821a15` plus the
  frozen run directory `research/p34/` (features.json 39.9 MB,
  wallet_tapes*.jsonl.gz ~13 MB each — kept out of git, on disk at
  `/home/facu/code/money-printer-p34/research/p34/`).

Boundaries: TRADING_ENABLED stays false; no orders, no live keys;
~/code/pm-lab untouched.

Caveats, read from disk or recomputed first-party from the frozen features on
2026-10-16 (agent 33, auto-champion Fate verification):

- Day-cluster bootstrap CI95 on the 59 trades: −1.17% .. +35.66% ROI/bet —
  the point estimate is not statistically separated from zero at 4 days.
- The P34b opposite-skill gate suppressed 105 of 164 gated signals on the
  held-out segment (`candidate.flat_20.gates.opposite_skill = 105` in
  p34_result.json).
- 2c fill-stress on the same 955 rows: net +$177.56 (59 trades), recomputed
  from frozen `research/p34/features.json` with the candidate script's own
  functions; assignment-quoted selection-segment net of −$31.06 could NOT be
  reproduced — the gated selection replay on the frozen 536 selection rows
  recomputes to +$185.78 (43 trades, both days positive: +$83.73 / +$102.05).
