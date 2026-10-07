# Operations runbook

This build is an offline replay and shadow/dry-run service. It is not a live trading deployment: no exchange connector exists, `live` is rejected by the Rust code, and the server refuses non-loopback binds.

## Preflight

Run from a clean, reviewed checkout and record the commit before deployment:

```bash
git status --short --branch
git rev-parse HEAD
sha256sum models/model_v3.json backtests/v3_oos.csv models/source/model_v3.pkl
cargo test --workspace --all-targets
cargo build --workspace --release
npm --prefix panel test
```

The source pickle must remain SHA-256 `2515c404da74545694e5d2e66c2bdee4801cbc6e2d43adeaf09d819b6a29da3d`. The canonical replay evidence is recorded in `README.md`, `PROVENANCE.md`, and the parity fixture. Do not promote a model from a report alone.

## Local run

Keep the state outside the checkout and make it private to the service user:

```bash
install -d -m 700 /var/lib/money-printer
install -d -m 755 /opt/money-printer/panel
./target/release/money-printer-server \
  --bind 127.0.0.1:8080 \
  --model /opt/money-printer/models/model_v3.json \
  --data /opt/money-printer/backtests/v3_oos.csv \
  --state /var/lib/money-printer/runtime.json
```

Serve the panel on `127.0.0.1:4173` only. `/health` must return HTTP 200 and report `artifact_hashes_match:true` before the service is considered internally healthy. A 503, a changed artifact hash, an interrupted job, or a missing completed replay is a stop condition.

## Restart and recovery

The runtime writes an in-flight job before replay and publishes completion atomically. On restart it requeues an active job, invalidates results whose model/data hashes changed, and recomputes the deterministic job. The lock file is removed only when its recorded PID is absent; a live or malformed lock is an operator stop condition. Never delete the state or lock file to force recovery. Inspect the owning process and preserve the state for incident review.

Control changes (`pause`, `resume`, `dry-run`, `shadow`) are durable and audit-stamped. `shadow` and `dry-run` both send no orders. There are no secrets to rotate because this build accepts and stores no exchange credentials.

## Rollback

1. Pause the panel and stop the service through the service manager.
2. Preserve `runtime.json`, its lock if present, and the service logs as incident evidence.
3. Deploy a previously verified commit in a separate release directory; do not overwrite the preserved checkout or model artifacts in place.
4. Start with the same state path. Hash reconciliation will invalidate incompatible results and rerun the replay.
5. Require `/health` 200, the full test suite, and a recorded commit/hash comparison before resuming shadow or dry-run observation.

Rollback does not authorize live trading. A future connector would require a separate reviewed change with authenticated controls, durable order/idempotency state, exchange reconciliation, limits, circuit breakers, secrets management, monitoring, and an explicit multi-person promotion decision.

## Current blockers to live activation

- The canonical raw `data_history.jsonl` is still unavailable: `/home/facu/code/pm-lab/data_history.jsonl` points to an absent USB target. A separate 12,931-row local history export exists, but it ends on 2026-05-02 and is insufficient to rebuild the 25,908-row v3 source set or its full walk-forward folds.
- No exchange connector, order reconciliation, wallet verification, or live execution path exists in this repository.
- The retained v3 feature/prediction snapshots and parity fixtures support offline replay, not a claim that the model will perform in future markets.
- The claimed v6 result remains unverified because its exact artifact, preprocessing, validation window, and parity evidence were not recovered.
