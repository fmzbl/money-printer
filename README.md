# money-printer

An offline-safe Rust trading engine and local administration surface around the preserved pm-lab `model_v3.pkl` artifact. The repository is a new snapshot; it does not modify `/home/facu/code/pm-lab` or the older Polymarket application.

## Safety boundary

The default mode is `dry-run`. `shadow` is also non-ordering. This repository contains no exchange client and the Rust server reports `live_enabled:false`; there is no path that sends an order. `Live` is rejected even when an explicit enable flag is supplied: live trading is disabled in this build. Wallet and stake values are accounting assumptions, not a verified wallet balance.

The panel controls pause/resume, dry-run and shadow state and records audit events. Positions, orders and exchange balances are intentionally shown as disconnected until a separately reviewed connector exists.

## Exact model and provenance

The preserved source artifact is:

`models/source/model_v3.pkl`

SHA-256: `2515c404da74545694e5d2e66c2bdee4801cbc6e2d43adeaf09d819b6a29da3d`

It is a LightGBM binary classifier with 224 trees and a separate 60-knot isotonic calibrator, using the exact 58-feature order embedded in the pickle. `models/model_v3.json` is a deterministic export of those tree structures, leaf values, thresholds, feature order and calibrator values for the dependency-free Rust runtime. The pickle is retained as the identity-bearing source artifact; the JSON is not a retrained or approximated model.

The copied preprocessing and training sources are in `models/source/`. The derived feature and OOS prediction snapshots are retained with hashes in `PROVENANCE.md`. The original raw `data_history.jsonl` was expected under `/media/facu/CAE6-E529/polymarket-bot` but that drive is not present in this environment. Therefore the source-data lineage is recorded as unavailable, and no live-trading or model-promotion claim is made.

## Verified economics

The reproducible OOS snapshot has 21,058 rows from 2026-04-04 through 2026-09-20. The Rust replay uses the stored walk-forward calibrated probabilities, not the final full-data model, so it does not leak the test window. Assumptions:

- starting wallet: `$100.00`
- minimum stake: `$1.00`
- maximum stake: 2% of current wallet and `$20.00`
- Kelly fraction cap: 10%
- spread fee: 0.25% of stake
- gas fee: 1% of stake
- adverse fill slippage: `$0.02` added to the selected price
- a win pays `stake / fill`; net PnL subtracts the original stake and both fees

Observed replay: 8,913 bets, 6,174 wins, 69.269606% win rate, `$72,685.031715` net PnL, `$2,156.346820` fees, 16.703295% maximum drawdown, and `$72,785.031715` final accounting wallet. These are historical/offline backtest results, not a profitability guarantee.

Every backtest and server start reconciles `state/runtime.json` against SHA-256 hashes of the model and data. The run writes an in-flight job before computation and publishes completion atomically; an interrupted job is marked and requeued on the next start. A deterministic job ID makes a completed replay idempotent, and `state/runtime.json.lock` prevents concurrent writers. `/health` is HTTP 200 only when the state, both input hashes, and a completed backtest are present; otherwise it returns 503 with the missing evidence. Control changes are persisted with timestamped audit events rather than recreated with a new timestamp on every read.

## Build and test

From this directory:

```bash
cargo test --workspace
cargo build --release
cargo run -p money-printer-bot -- config
cargo run -p money-printer-bot -- backtest --model models/model_v3.json --data backtests/v3_oos.csv --state state/runtime.json
npm --prefix panel test
```

The model parity test compares 32 Rust predictions to Python/scikit-learn values generated from the preserved pickle. The fee-aware replay test checks the exact OOS row count, bets, wins, PnL, fees and drawdown.

## Run the server and panel

Terminal 1:

```bash
cargo run -p money-printer-server -- \
  --bind 127.0.0.1:8080 \
  --model models/model_v3.json \
  --data backtests/v3_oos.csv \
  --state state/runtime.json
```

Terminal 2:

```bash
npm --prefix panel start
```

Open `http://127.0.0.1:4173`. The server endpoints are `/health`, `/api/status`, `/api/config`, `/api/backtest`, `/api/audit`, and POST controls under `/api/control/`. The health response includes exact model/data hashes and the deterministic job ID. State is disposable operational evidence and is ignored by Git.

## Economic improvement loop

Run `python3 tools/economic_loop.py --candidate path/to/predictions.parquet --baseline path/to/current.parquet` with the pm-lab virtual environment or equivalent pandas/pyarrow installation. It validates required columns, finite values, prices, outcomes, unique timestamps and common validation windows; records exact input hashes; and atomically emits a deterministic comparison report. It never replaces an artifact. Promotion is recommended only when the candidate improves net PnL while not increasing drawdown, and parity/provenance must still be reviewed manually.

```bash
python3 tools/economic_loop.py \
  --candidate models/source/predictions_v3.parquet \
  --output reports/economic-loop.json
```

## Remaining limits

The raw USB history is absent, so rebuilding features from source bars and independently re-running the walk-forward training folds is not possible here. The retained feature/prediction parquet snapshots, copied source scripts, pickle hash, JSON export and Rust parity fixtures are verified. No model is promoted to live use, and the older claimed v6 77%/+11.7% result is not included because its exact artifact and provenance were never found.
