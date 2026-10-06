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
