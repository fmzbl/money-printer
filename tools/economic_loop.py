#!/usr/bin/env python3
"""Compare prediction snapshots using the repository's corrected fee model.

This is deliberately non-mutating: it writes a report and never promotes a
model. Candidate promotion still requires Rust/Python parity and provenance
review.
"""
import argparse, json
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
    candidate = pd.read_parquet(args.candidate)
    report = {"assumptions": {"start_wallet": START_WALLET, "spread_fee": SPREAD_FEE, "gas_fee": GAS_FEE, "slippage_abs": SLIPPAGE_ABS, "max_wallet_pct": MAX_WALLET_PCT, "max_stake": MAX_STAKE, "kelly_cap": KELLY_CAP}, "candidate": evaluate(candidate)}
    if args.baseline:
        baseline = pd.read_parquet(args.baseline)
        common = sorted(set(candidate.win_start).intersection(set(baseline.win_start)))
        c = candidate[candidate.win_start.isin(common)]
        b = baseline[baseline.win_start.isin(common)]
        report["baseline"] = evaluate(b)
        report["candidate_common_window"] = evaluate(c)
        report["promote"] = report["candidate_common_window"]["net_pnl"] > report["baseline"]["net_pnl"] and report["candidate_common_window"]["max_drawdown_pct"] <= report["baseline"]["max_drawdown_pct"]
    else:
        report["promote"] = False
        report["promotion_reason"] = "no baseline supplied; evidence report only"
    out = Path(args.output); out.parent.mkdir(parents=True, exist_ok=True); out.write_text(json.dumps(report, indent=2) + "\n"); print(json.dumps(report, indent=2))

if __name__ == "__main__":
    main()
