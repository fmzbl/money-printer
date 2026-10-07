# pm-lab — Polymarket BTC 5-min Up/Down research

## Evidence status

This preserved source copy is historical provenance, not the canonical replay input. Its
`cycle_report.json` is explicitly **stale**: it retains pre-correction metrics and must not
be used for model promotion. The copied `backtest_fees_v3.py` used `GAS = 0.10` despite
the 1% comment and used `stake / fill - fees` instead of subtracting the original stake
from winning PnL. Do not regenerate
or substitute this report while the canonical raw USB history is unavailable.

Canonical fee-aware replay evidence is the Rust test
`cargo test -p money-printer-bot --test model_parity corrected_fee_aware_oos_replay_is_reproducible -- --exact --nocapture`
over `backtests/v3_oos.csv` (SHA-256
`9d70e965ace51499c2c9a8d1e9739b53112c52324a0800919507a00785c4692b`) and
`models/model_v3.json` (SHA-256
`16b767a21281edef494124c7fe31c47d7a667cfb9939ccf45b796e61282a25fa`). Rust and the
corrected Python replay agree: 21,058 rows, 8,913 bets, 69.269606% win rate,
`$72,685.031715` net PnL, `$2,156.346820` fees, `$72,785.031715` final wallet,
and 16.703295% maximum drawdown.

Mine of the USB polymarket-bot data (folder /media/facu/CAE6-E529/polymarket-bot).
Heavy artifacts are symlinks into the USB; small derived artifacts live here.

## Data
- data_history.jsonl — 25,908 resolved 5-min windows, 2026-03-18..2026-09-20
  (win_start, btc_open/close, outcome Up/Down, liq, up_hist/down_hist trade flow, m1 bars).
- predictions_v2.parquet — 21,058 walk-forward OOS predictions of v2 LightGBM+isotonic
  (42 features + outcome_up, proba_up_raw, proba_up_cal).
- features_v3.parquet — 25,830 windows x 60 features, strictly no-lookahead (ts <= win_start+120).
- predictions_v3.parquet — 21,058 OOS predictions of v3 model.
- data/trades.jsonl -> USB ml_bot_v2_trades.jsonl — live ledger: 2,200 records
  (595 bets, 781 skips, 824 fails), 2026-04-18..2026-04-23.
- data/model_v2.pkl -> USB model_v2.pkl.

## Coverage
- History gap 2026-05-10..2026-08-14 (bot offline); OOS set has no May-Aug coverage.
- 21,058/25,908 windows predicted (75 days, up to 288/day).

## Model quality (v2, walk-forward OOS)
- AUC 0.7766; Brier 0.1926 raw / 0.1966 cal; threshold acc 0.705 / 0.698.
- Calibration good mid-range (p>0.7 -> base 0.801; p<0.3 -> base 0.202).
- v3 is a wash: AUC 0.7766, Brier 0.1952, corr(v2,v3 cal) 0.948.

## Live trading (ledger)
- 595 bets, 42.7% win, PnL -17.65 on 1189.33 staked (ROI -1.5%), bal 120 -> 67.85.
- Mean EV 0.311 vs mean fill 0.437 (EV col lacks taker slippage).

## Backtest (backtest.py on v2 OOS)
Single runs (full 6,480-config sweep too slow in python loop):
  edge .05 kelly .05 slip .02: 11198 bets, WR 67.5, net +223,980, DD 8.9
  edge .15 kelly .10 slip .02: 8825 bets,  WR 68.4, net +191,423, DD 13.8
  edge .30 kelly .10 slip .02: 5818 bets,  WR 68.7, net +140,857, DD 9.6
Upper bound (same OOS predictions re-staked); live ROI -1.5% is the honest number.

## Scripts
- features_v3.py, train_v3.py (walk-forward 15d/2d/3d), backtest.py (--json),
  stability.py, sweep2.py.
