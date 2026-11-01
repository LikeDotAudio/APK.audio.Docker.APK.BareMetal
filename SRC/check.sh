#!/bin/sh
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
# NODE.BareMetal's checks, in one command (2026-10-30 audit). The gate is the
# operator — no CI runs this (PRINCIPLES.md rule 12); run it before a push:
#
#     PODS/POD.THICK/NODE.BareMetal/SRC/check.sh            # this repository only
#     APK_PARITY=1 PODS/POD.THICK/NODE.BareMetal/SRC/check.sh   # + the monorepo parity tests
#
# Runs, failing on the first that fails: the pre-build structural gate, the
# image preflight (every COPY source resolves, no daemon), the six standalone
# manager probes (`test/check-*.py`), the oaRustCore import-name contract, and the Core workspace's
# cargo tests offline. APK_PARITY=1 adds `--features monorepo-parity`, the tests
# that read WEB.Frontend-Assets', POD.THIN/OS's and AUDIO.Sampler's files.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
python3 test_rust.py --verify
python3 build_container.py preflight
for t in test/check-*.py; do echo "== $t"; python3 "$t"; done
python3 -m pytest -q test/test_agent_supervision.py   # ROAD-3472: alive is not serving
(cd Core && PYTHONPATH="$PWD" python3 -m pytest -q "TEST.runner.PYTHON")
features=""
[ "${APK_PARITY:-0}" = 1 ] && features="--features monorepo-parity"
# shellcheck disable=SC2086
(cd Core && cargo test --offline --workspace $features)
echo "NODE.BareMetal: all checks passed"
