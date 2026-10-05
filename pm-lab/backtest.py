"""
pm-lab backtester. Vectorized sweep over strategy configs.
"""
import os, itertools, json
import numpy as np
import pandas as pd

HERE = os.path.dirname(os.path.abspath(__file__))
DF = pd.read_parquet(os.path.join(HERE, "predictions_v2.parquet"))
DF = DF.sort_values("win_start").reset_index(drop=True)

START_BAL = 100.0
MIN_BET = 1.0
MAX_BET_PCT = 0.02
MAX_STAKE_ABS = 20.0


def kelly_frac(p, fill):
    b = (1.0 / fill) - 1.0
    if b <= 0:
        return 0.0
    q = 1.0 - p
    return max(0.0, (p * b - q) / b)


def run(df, min_edge=0.20, kelly_cap=0.10, slippage=0.02,
        min_fill=0.18, max_fill=0.75, min_prob_margin=0.0,
        require_agree=True, use_cal=True, start_bal=START_BAL,
        max_consec_loss=0, skip_windows=0):
    """
    slippage: added to chosen side's fill (taker ask premium).
    min_prob_margin: skip bets where |p-0.5| < margin.
    require_agree: only bet the side the model prefers.
    max_consec_loss / skip_windows: circuit breaker.
    """
    bal = start_bal
    peak = start_bal
    max_dd = 0.0
    bets = []
    consec = 0
    skip_until = -1
    i = 0
    n = len(df)
    prob_col = "proba_up_cal" if use_cal else "proba_up_raw"

    while i < n:
        row = df.iloc[i]
        i += 1
        if i <= skip_until:
            continue
        p = row[prob_col]
        ref_up, ref_dn = row.up_at_120, row.dn_at_120
        if not (0 < ref_up < 1 and 0 < ref_dn < 1):
            continue

        fill_up = min(0.99, ref_up + slippage)
        fill_dn = min(0.99, ref_dn + slippage)
        ev_up = p / fill_up - 1.0
        ev_dn = (1 - p) / fill_dn - 1.0
        if max(ev_up, ev_dn) < min_edge:
            continue
        if ev_up >= ev_dn:
            side, fill, prob, won = "Up", fill_up, p, row.outcome_up == 1
        else:
            side, fill, prob, won = "Down", fill_dn, 1 - p, row.outcome_up == 0
        if require_agree and prob < 0.5:
            continue
        if abs(prob - 0.5) < min_prob_margin:
            continue
        if not (min_fill <= fill <= max_fill):
            continue
        f = kelly_frac(prob, fill) * kelly_cap
        stake = max(MIN_BET, min(bal * MAX_BET_PCT, bal * f, MAX_STAKE_ABS))
        if stake > bal:
            stake = bal
        if stake < MIN_BET:
            continue
        shares = stake / fill
        pnl = shares if won else -stake
        bal += pnl
        peak = max(peak, bal)
        dd = (peak - bal) / peak if peak > 0 else 0.0
        max_dd = max(max_dd, dd)
        consec = consec + 1 if not won else 0
        if max_consec_loss and consec >= max_consec_loss:
            consec = 0
            if skip_windows:
                skip_until = i + skip_windows
        bets.append((int(row.win_start), side, prob, fill, stake, pnl, won))

    nb = len(bets)
    wins = sum(1 for b in bets if b[6])
    net = sum(b[5] for b in bets)
    return dict(
        bets=nb,
        wins=wins,
        wr=100.0 * wins / nb if nb else 0.0,
        net=net,
        roi=100.0 * net / start_bal if start_bal else 0.0,
        final_bal=bal,
        max_dd=100.0 * max_dd,
        trades=bets,
    )


def sweep(df, grid):
    keys = list(grid)
    results = []
    for vals in itertools.product(*[grid[k] for k in keys]):
        kw = dict(zip(keys, vals))
        r = run(df, **kw)
        r.update(kw)
        results.append(r)
    results.sort(key=lambda r: (r["bets"] > 50, r["net"], r["wr"]))
    return results


if __name__ == "__main__":
    import argparse
    ap = argparse.ArgumentParser()
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args()

    grid = {
        "min_edge": [0.05, 0.10, 0.15, 0.20, 0.25, 0.30],
        "kelly_cap": [0.05, 0.10, 0.15, 0.25],
        "slippage": [0.00, 0.01, 0.02, 0.03],
        "min_fill": [0.10, 0.18, 0.30],
        "max_fill": [0.70, 0.75, 0.80],
        "min_prob_margin": [0.0, 0.02, 0.05],
    }
    results = sweep(DF, grid)
    print(f"swept {len(results)} configs over {len(DF)} OOS windows "
          f"({DF['date'].min()}..{DF['date'].max()})")
    print(f"{'min_edge':>8} {'kelly':>5} {'slip':>4} {'minf':>4} {'maxf':>4} "
          f"{'marg':>4} {'bets':>5} {'WR%':>5} {'net$':>8} {'ROI%':>6} {'DD%':>5}")
    for r in results[:40]:
        print(f"{r['min_edge']:>8.2f} {r['kelly_cap']:>5.2f} {r['slippage']:>4.2f} "
              f"{r['min_fill']:>4.2f} {r['max_fill']:>4.2f} {r['min_prob_margin']:>4.2f} "
              f"{r['bets']:>5} {r['wr']:>5.1f} {r['net']:>8.2f} {r['roi']:>6.1f} {r['max_dd']:>5.1f}")
    if args.json:
        top = [{k: v for k, v in r.items() if k != "trades"} for r in results[:10]]
        print(json.dumps(top, indent=1))
