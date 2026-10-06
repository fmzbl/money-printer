"""
Proper backtest with full fees:
- 0.25% spread cost per fill (flat cost on stake)
- 1% gas fee (flat cost on stake)
- 2% slippage (added to chosen side's fill, taker ask premium)

Kelly: b = (1/fill) - 1; kelly = max(0, (p*b - (1-p))/b)
Win: +shares - stake*(spread+gas); Loss: -stake - stake*(spread+gas)
"""
import os, json
import numpy as np
import pandas as pd

HERE = os.path.dirname(os.path.abspath(__file__))
DF = pd.read_parquet(os.path.join(HERE, "predictions_v3.parquet"))
DF = DF.sort_values("win_start").reset_index(drop=True)

START_BAL = 100.0
MIN_BET = 1.0
MAX_BET_PCT = 0.02
MAX_STAKE_ABS = 20.0

SPREAD = 0.0025
GAS = 0.01   # 1% gas (canonical money-printer value; was 0.10 by typo until 2026-10-04)
SLIP = 0.02


def kelly_frac(p, fill):
    b = (1.0 / fill) - 1.0
    if b <= 0:
        return 0.0
    q = 1.0 - p
    return max(0.0, (p * b - q) / b)


def run(df, min_edge=0.20, kelly_cap=0.10, min_fill=0.18, max_fill=0.75,
        min_prob_margin=0.0, require_agree=True, use_cal=True):
    bal = START_BAL
    peak = START_BAL
    max_dd = 0.0
    bets = []
    prob_col = "proba_up_cal" if use_cal else "proba_up_raw"

    for _, row in df.iterrows():
        p = row[prob_col]
        ref_up, ref_dn = row["up_at_120"], row["dn_at_120"]
        if not (0 < ref_up < 1 and 0 < ref_dn < 1):
            continue

        fill_up = min(0.99, ref_up + SLIP)
        fill_dn = min(0.99, ref_dn + SLIP)
        ev_up = p / fill_up - 1.0
        ev_dn = (1 - p) / fill_dn - 1.0
        if max(ev_up, ev_dn) < min_edge:
            continue
        if ev_up >= ev_dn:
            side, fill, prob, won = "Up", fill_up, p, row["outcome_up"] == 1
        else:
            side, fill, prob, won = "Down", fill_dn, 1 - p, row["outcome_up"] == 0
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
        fees = stake * (SPREAD + GAS)
        pnl = (stake / fill) - stake - fees if won else -stake - fees
        bal += pnl
        peak = max(peak, bal)
        dd = (peak - bal) / peak if peak > 0 else 0.0
        max_dd = max(max_dd, dd)
        bets.append((int(row["win_start"]), side, prob, fill, stake, pnl, won))

    nb = len(bets)
    wins = sum(1 for b in bets if b[6])
    net = sum(b[5] for b in bets)

    from collections import defaultdict
    wk = defaultdict(lambda: [0, 0, 0.0])
    for t in bets:
        key = t[0] // 604800
        wk[key][0] += 1
        wk[key][1] += t[6]
        wk[key][2] += t[5]
    weeks = []
    for k in sorted(wk):
        n_, w_, pn = wk[k]
        weeks.append(dict(week=k, bets=n_, wins=w_, wr=round(100.0 * w_ / n_, 1), pnl=round(pn, 2)))

    return dict(
        bets=nb,
        wins=wins,
        wr=round(100.0 * wins / nb, 2) if nb else 0.0,
        net=round(net, 2),
        roi=round(100.0 * net / START_BAL, 2),
        final_bal=round(bal, 2),
        max_dd=round(100.0 * max_dd, 2),
        weeks=weeks,
    )


if __name__ == "__main__":
    cfg = dict(min_edge=0.15, kelly_cap=0.10, min_fill=0.18, max_fill=0.75,
               min_prob_margin=0.0, require_agree=True, use_cal=True)
    r = run(DF, **cfg)
    print(json.dumps(r, indent=1))
