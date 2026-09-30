#!/usr/bin/env python3
"""Compare prediction snapshots using the repository's corrected fee model.

This is deliberately non-mutating: it writes a report and never promotes a
model. Candidate promotion still requires Rust/Python parity and provenance
review.
"""
import argparse, hashlib, json, os
from pathlib import Path
import pandas as pd

START_WALLET = 100.0
MIN_BET = 1.0
MAX_WALLET_PCT = 0.02
MAX_STAKE = 20.0
KELLY_CAP = 0.10
MIN_EDGE = 0.15
MIN_FILL = 0.18
MAX_FILL = 0.75
SPREAD_FEE = 0.0025
GAS_FEE = 0.01
SLIPPAGE_ABS = 0.02
REQUIRED_COLUMNS = ("win_start", "outcome_up", "up_at_120", "dn_at_120", "proba_up_cal")


def snapshot(path, label):
    path = Path(path).expanduser().resolve()
    if not path.is_file():
        raise SystemExit(f"{label} snapshot does not exist: {path}")
    frame = pd.read_parquet(path)
    missing = [column for column in REQUIRED_COLUMNS if column not in frame.columns]
    if missing:
        raise SystemExit(f"{label} snapshot is missing columns: {', '.join(missing)}")
    if frame.empty:
        raise SystemExit(f"{label} snapshot is empty")
    numeric = frame[list(REQUIRED_COLUMNS)].apply(pd.to_numeric, errors="coerce")
    if numeric.isna().any().any():
        raise SystemExit(f"{label} snapshot has non-numeric or missing required values")
    frame = frame.copy()
    for column in REQUIRED_COLUMNS:
        frame[column] = numeric[column]
    if frame.win_start.duplicated().any():
        raise SystemExit(f"{label} snapshot has duplicate win_start values")
    if not frame.win_start.is_monotonic_increasing:
        frame = frame.sort_values("win_start").reset_index(drop=True)
    if not frame.outcome_up.isin([0, 1]).all():
        raise SystemExit(f"{label} snapshot has outcomes other than 0 or 1")
    for column in ("up_at_120", "dn_at_120"):
        if not frame[column].between(0.0, 1.0, inclusive="neither").all():
            raise SystemExit(f"{label} snapshot has an invalid {column}")
    if not frame.proba_up_cal.between(0.0, 1.0).all():
        raise SystemExit(f"{label} snapshot has an invalid proba_up_cal")
    return frame, {"path": str(path), "sha256": hashlib.sha256(path.read_bytes()).hexdigest(), "rows": len(frame), "first_win_start": int(frame.win_start.iloc[0]), "last_win_start": int(frame.win_start.iloc[-1])}

def evaluate(frame):
    frame = frame.sort_values("win_start")
    wallet = START_WALLET
    peak = wallet
    drawdown = 0.0
    bets = wins = 0
    fees = 0.0
    for row in frame.itertuples(index=False):
        p = float(row.proba_up_cal)
        up = min(0.99, float(row.up_at_120) + SLIPPAGE_ABS)
        down = min(0.99, float(row.dn_at_120) + SLIPPAGE_ABS)
        up_edge = p / up - 1.0
        down_edge = (1.0 - p) / down - 1.0
        if max(up_edge, down_edge) < MIN_EDGE:
            continue
        probability, fill, won = ((p, up, int(row.outcome_up) == 1) if up_edge >= down_edge else (1.0 - p, down, int(row.outcome_up) == 0))
        if probability < 0.5 or not MIN_FILL <= fill <= MAX_FILL:
            continue
        b = 1.0 / fill - 1.0
        kelly = max(0.0, (probability * b - (1.0 - probability)) / b) if b > 0 else 0.0
        stake = min(wallet * MAX_WALLET_PCT, wallet * kelly * KELLY_CAP, MAX_STAKE)
        stake = max(MIN_BET, min(stake, wallet))
        if stake < MIN_BET:
            continue
        fee = stake * (SPREAD_FEE + GAS_FEE)
        # A win pays shares, then returns are reduced by the funded stake.
        pnl = stake / fill - stake - fee if won else -stake - fee
        wallet += pnl
        fees += fee
        bets += 1
        wins += int(won)
        peak = max(peak, wallet)
        drawdown = max(drawdown, (peak - wallet) / peak if peak > 0 else 0.0)
    return {"rows": len(frame), "bets": bets, "wins": wins, "win_rate_pct": 100 * wins / bets if bets else 0.0, "net_pnl": wallet - START_WALLET, "fees": fees, "final_wallet": wallet, "max_drawdown_pct": 100 * drawdown}

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--candidate", required=True)
    parser.add_argument("--baseline")
    parser.add_argument("--output", default="reports/economic-loop.json")
    args = parser.parse_args()
    candidate, candidate_evidence = snapshot(args.candidate, "candidate")
    if args.baseline and Path(args.candidate).expanduser().resolve() == Path(args.baseline).expanduser().resolve():
        raise SystemExit("candidate and baseline must be different snapshots")
    report = {"schema_version": 1, "assumptions": {"start_wallet": START_WALLET, "min_bet": MIN_BET, "spread_fee": SPREAD_FEE, "gas_fee": GAS_FEE, "slippage_abs": SLIPPAGE_ABS, "max_wallet_pct": MAX_WALLET_PCT, "max_stake": MAX_STAKE, "kelly_cap": KELLY_CAP, "min_edge": MIN_EDGE, "min_fill": MIN_FILL, "max_fill": MAX_FILL}, "candidate_evidence": candidate_evidence, "candidate": evaluate(candidate)}
    if args.baseline:
        baseline, baseline_evidence = snapshot(args.baseline, "baseline")
        common = sorted(set(candidate.win_start).intersection(set(baseline.win_start)))
        c = candidate[candidate.win_start.isin(common)]
        b = baseline[baseline.win_start.isin(common)]
        if c.empty:
            raise SystemExit("candidate and baseline have no common validation window")
        report["baseline"] = evaluate(b)
        report["candidate_common_window"] = evaluate(c)
        report["baseline_evidence"] = baseline_evidence
        report["promote"] = report["candidate_common_window"]["net_pnl"] > report["baseline"]["net_pnl"] and report["candidate_common_window"]["max_drawdown_pct"] <= report["baseline"]["max_drawdown_pct"]
    else:
        report["promote"] = False
        report["promotion_reason"] = "no baseline supplied; evidence report only"
    out = Path(args.output).expanduser().resolve()
    if out in (Path(args.candidate).expanduser().resolve(), Path(args.baseline).expanduser().resolve() if args.baseline else None):
        raise SystemExit("report output must not overwrite an input snapshot")
    out.parent.mkdir(parents=True, exist_ok=True)
    temporary = out.with_name(f".{out.name}.tmp.{os.getpid()}")
    temporary.write_text(json.dumps(report, indent=2, sort_keys=True) + "\n")
    temporary.replace(out)
    print(json.dumps(report, indent=2, sort_keys=True))

if __name__ == "__main__":
    main()
