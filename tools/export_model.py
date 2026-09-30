#!/usr/bin/env python3
"""Recreate models/model_v3.json from the identity-bearing pickle."""
import json, pickle
from pathlib import Path

root = Path(__file__).resolve().parents[1]
source = root / "models/source/model_v3.pkl"
target = root / "models/model_v3.json"
payload = pickle.loads(source.read_bytes())
booster = payload["model"].booster_.dump_model()
iso = payload["iso"]
export = {
    "schema_version": 1,
    "model_version": "v3",
    "source_artifact": "models/source/model_v3.pkl",
    "features": payload["features"],
    "lightgbm": {"objective": booster["objective"], "num_trees": booster["num_tree_per_iteration"], "tree_count": len(booster["tree_info"]), "feature_names": booster["feature_names"], "tree_info": booster["tree_info"]},
    "isotonic": {"out_of_bounds": "clip", "x_thresholds": iso.X_thresholds_.tolist(), "y_thresholds": iso.y_thresholds_.tolist()},
    "fold_stats": payload["fold_stats"],
}
target.write_text(json.dumps(export, sort_keys=True, separators=(",", ":")) + "\n")
print(target)
