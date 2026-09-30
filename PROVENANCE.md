# Model provenance

Verified on 2026-09-30 from `/home/facu/code/pm-lab`.

| item | SHA-256 | observation |
|---|---|---|
| `models/source/model_v3.pkl` | `2515c404da74545694e5d2e66c2bdee4801cbc6e2d43adeaf09d819b6a29da3d` | exact source artifact; 58 features, 25 walk-forward folds, 224 LightGBM trees |
| `models/source/features_v3.parquet` | `e23fca0b244a6e0d47f9caf78d653ba169bf85a71a579de532427a34f2e0b037` | 25,830 rows × 62 columns; no nulls observed |
| `models/source/predictions_v3.parquet` | `1b8b65b08ac75a7166620e42d46af2bec6ae098628b3d5b230b914104ea5d189` | 21,058 OOS rows, 2026-04-04 → 2026-09-20 |
| `models/model_v3.json` | `16b767a21281edef494124c7fe31c47d7a667cfb9939ccf45b796e61282a25fa` | deterministic LightGBM/isotonic export consumed by Rust |
| `backtests/v3_oos.csv` | `9d70e965ace51499c2c9a8d1e9739b53112c52324a0800919507a00785c4692b` | 21,058-row replay fixture with stored OOS calibrated probability |

Copied source hashes: `features_v3.py` `956fc30c13d82211e46f4389fb73706a444602f895a52ef5e15edab66ad0f70d`; `train_v3.py` `69a570ddd61922d5d7d9faa6dbd7a79b97b533d9623cc24bc13964aa55792ce5`; corrected `backtest_fees_v3.py` `baa972bac7ec7f2cc67d4239f693eb58e6b0b633a4f29065a1bad19170797e14`.

The model payload was inspected with Python 3.13.5, LightGBM/sklearn installed in `/home/facu/code/pm-lab/.venv`, and contains keys `model`, `iso`, `features`, and `fold_stats`. The LightGBM booster reports objective `binary sigmoid:1`, 58 features and 224 trees; the calibrator has 60 thresholds. Rust parity passes against source-generated vectors.

Raw-source status: `/media/facu/CAE6-E529` and its `polymarket-bot` directory are absent. The feature and prediction parquet files are therefore verified derived inputs, not independently regenerated raw data. This is a material provenance limit.
