import numpy as np, itertools, time
import pandas as pd
HERE = "/home/facu/code/pm-lab"
DF = pd.read_parquet(f"{HERE}/predictions_v2.parquet").sort_values("win_start").reset_index(drop=True)
START_BAL, MIN_BET, MAX_BET_PCT, MAX_STAKE_ABS = 100.0, 1.0, 0.02, 20.0

p = DF.proba_up_cal.to_numpy()
u = DF.up_at_120.to_numpy()
d = DF.dn_at_120.to_numpy()
y = DF.outcome_up.to_numpy()
N = len(DF)

def kelly(pv, f):
    b = (1.0/f) - 1.0
    return np.maximum(0.0, (pv*b - (1-pv))/b)

def run(min_edge, kelly_cap, slippage, min_fill, max_fill, min_margin):
    bal = START_BAL; peak = START_BAL; max_dd = 0.0
    nb = 0; wins = 0; net = 0.0
    for i in range(N):
        pu, pd_ = p[i], 1-p[i]
        fu = min(0.99, u[i] + slippage)
        fd = min(0.99, d[i] + slippage)
        evu = pu/fu - 1.0
        evd = pd_/fd - 1.0
        if evu >= evd:
            prob, fill, won = pu, fu, y[i] == 1
        else:
            prob, fill, won = pd_, fd, y[i] == 0
        if max(evu, evd) < min_edge: continue
        if prob < 0.5: continue
        if abs(prob-0.5) < min_margin: continue
        if not (min_fill <= fill <= max_fill): continue
        f = kelly(prob, fill)*kelly_cap
        stake = max(MIN_BET, min(bal*MAX_BET_PCT, bal*f, MAX_STAKE_ABS))
        if stake > bal: stake = bal
        if stake < MIN_BET: continue
        pnl = stake/fill if won else -stake
        bal += pnl; peak = max(peak, bal)
        max_dd = max(max_dd, (peak-bal)/peak if peak else 0.0)
        nb += 1; wins += won; net += pnl
    return dict(bets=nb, wr=100.0*wins/nb if nb else 0.0, net=net,
               roi=100*net/START_BAL, max_dd=100*max_dd)

grid = {
    "min_edge": [0.05,0.10,0.15,0.20,0.25,0.30],
    "kelly_cap": [0.05,0.10,0.15,0.25],
    "slippage": [0.0,0.01,0.02,0.03],
    "min_fill": [0.10,0.18,0.30],
    "max_fill": [0.70,0.75,0.80],
    "min_margin": [0.0,0.02,0.05],
}
t0 = time.time()
results = []
for me, kc, sl, mf, xf, mm in itertools.product(*[grid[k] for k in grid]):
    r = run(me,kc,sl,mf,xf,mm)
    r.update(min_edge=me,kelly_cap=kc,slippage=sl,min_fill=mf,max_fill=xf,min_margin=mm)
    results.append(r)
results.sort(key=lambda r:(r["bets"]>50, r["net"], r["wr"]))
print(f"swept {len(results)} configs in {time.time()-t0:.1f}s over {N} OOS windows")
print(f"{'me':>5} {'kc':>5} {'sl':>4} {'mf':>4} {'xf':>4} {'mm':>4} {'bets':>5} {'WR%':>5} {'net$':>8} {'ROI%':>6} {'DD%':>5}")
for r in results[:30]:
    print(f"{r['min_edge']:>5.2f} {r['kelly_cap']:>5.2f} {r['slippage']:>4.2f} {r['min_fill']:>4.2f} {r['max_fill']:>4.2f} {r['min_margin']:>4.2f} {r['bets']:>5} {r['wr']:>5.1f} {r['net']:>8.2f} {r['roi']:>6.1f} {r['max_dd']:>5.1f}")
