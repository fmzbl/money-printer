"""
pm_lab_cycle.py — one full cycle of the pm-lab pipeline.

Steps:
  1. Mine new windows from data_history.jsonl (row count + last win_start).
  2. Build features (features_v3.py).
  3. Retrain LightGBM+isotonic with walk-forward validation (train_v3.py).
  4. Run the proper fee backtest (backtest_fees_v3.py).
  5. Report new winrate, net PnL and max drawdown.
  6. Flag if WR drops below 65% (retrain trigger) or new data landed.

Prints a JSON summary to stdout and writes it to cycle_report.json.
"""
import os, json, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
PY = os.path.join(HERE, ".venv", "bin", "python")
REPORT = os.path.join(HERE, "cycle_report.json")

WR_FLOOR = 65.0


def run(cmd):
    r = subprocess.run([PY, *cmd], cwd=HERE, capture_output=True, text=True)
    if r.returncode != 0:
        raise RuntimeError(f"{cmd} failed:\n{r.stderr[-2000:]}")
    return r.stdout


def mine_history():
    n = 0
    last = None
    with open(os.path.join(HERE, "data_history.jsonl")) as f:
        for ln in f:
            try:
                r = json.loads(ln)
            except json.JSONDecodeError:
                continue
            if r.get("outcome") in ("Up", "Down"):
                n += 1
                last = r.get("win_start", last)
    return n, last


def main():
    hist_n, hist_last = mine_history()
    run(["features_v3.py"])
    run(["train_v3.py"])
    out = run(["backtest_fees_v3.py"])
    bt = json.loads(out)
    stats = json.load(open(os.path.join(HERE, "walkforward_stats_v3.json")))
    rep = {
        "history_rows": hist_n,
        "history_last_win_start": hist_last,
        "overall": stats["overall"],
        "backtest": {
            "bets": bt["bets"], "wr": bt["wr"], "net": bt["net"],
            "final_bal": bt["final_bal"], "max_dd": bt["max_dd"],
        },
        "weekly_wr": [w["wr"] for w in bt["weeks"]],
        "wr_floor": WR_FLOOR,
        "wr_below_floor": bt["wr"] < WR_FLOOR,
    }
    with open(REPORT, "w") as f:
        json.dump(rep, f, indent=1)
    print(json.dumps(rep, indent=1))


if __name__ == "__main__":
    main()
