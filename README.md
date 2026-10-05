# money-machine

This directory is a namespaced, non-destructive archive of the two resolved source roots:

- `pm-lab/` — `/home/facu/code/pm-lab`, including model artifacts, data artifacts, scripts, the local virtual environment, hidden files, and symlinks.
- `kaos-universe/` — `/home/facu/code/kaos/kaos-universe`, the active Kaos universe crate, including its current tracked and untracked source files and tests.

The source copies are kept in place. No source file was moved, deleted, or overwritten. Symlinks were copied as symlinks and were not dereferenced; the external `/media/facu/CAE6-E529/...` links therefore remain links and may be unavailable on this host.

`provenance/source-state.txt` records the source checkout and safety boundary. The active Kaos checkout is dirty, so its exact current files—not only committed files—were copied. Kaos runtime/control data under `/home/facu/.kaos` and the checkout's `.kaos` directory were not copied. The source Kaos `.git` directory was not copied because this archive has its own Git metadata and remote.

Live trading remains disabled by preservation: this operation only archives files and does not start a bot, alter trading configuration, or promote a model. Credentials and secret-like files were excluded from the archive if found; none were present in the resolved source roots by the pre-copy path scan. The generated `MANIFEST.tsv` records every copied item, metadata, and regular-file SHA-256.
