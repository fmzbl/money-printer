"""
pm_lab_watch_check.py — watch gate.

Decides whether a full cycle is needed:
  - new data landed (history row count or last win_start changed since last report)
  - last reported WR dropped below the 65% floor

If a cycle is needed, runs pm_lab_cycle.py. Always prints a one-line status.
Exit code 0 = nothing to do / cycle ran fine; non-zero on error.
"""
import os, json, subprocess, sys

HERE = os.path.dirname(os.path.abspath(__file__))
PY = os.path.join(HERE, ".venv", "bin", "python")
REPORT = os.path.join(HERE, "cycle_report.json")
WR_FLOOR = 65.0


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


def load_report():
    try:
        with open(REPORT) as f:
            return json.load(f)
    except FileNotFoundError:
        return None


def main():
    hist_n, hist_last = mine_history()
    rep = load_report()

    need = False
    reason = "idle"
    if rep is None:
        need = True
        reason = "no prior report"
    else:
        if hist_n != rep.get("history_rows") or hist_last != rep.get("history_last_win_start"):
            need = True
            reason = f"new data ({rep.get('history_rows')}->{hist_n} rows, last {rep.get('history_last_win_start')}->{hist_last})"
        elif rep.get("backtest", {}).get("wr", 100) < WR_FLOOR:
            need = True
            reason = f"WR {rep['backtest']['wr']} below floor {WR_FLOOR}"

    if need:
        out = subprocess.run([PY, os.path.join(HERE, "pm_lab_cycle.py")],
                            cwd=HERE, capture_output=True, text=True)
        if out.returncode != 0:
            print("CYCLE FAILED:", out.stderr[-1500:])
            return 1
        rep2 = json.load(open(REPORT))
        print(f"CYCLE RUN ({reason}): WR={rep2['backtest']['wr']} net={rep2['backtest']['net']} "
              f"maxDD={rep2['backtest']['max_dd']} below_floor={rep2['wr_below_floor']}")
        return 0

    print(f"IDLE: no new data, WR {rep['backtest']['wr']} >= floor {WR_FLOOR}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
