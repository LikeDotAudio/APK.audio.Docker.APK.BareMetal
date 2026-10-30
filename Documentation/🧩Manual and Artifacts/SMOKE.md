# Smoke test — NODE.BareMetal

Is `NODE.BareMetal` deployed? Written by `.apk.scripts/smoke.py` from the module's own shape; what each check means is in that script's header.

← [Wiki home](../README.md)

**✅ PASS** — 3/3 checks, since 2026-10-30 12:50 EDT

| Check | Target | Result | Detail |
|---|---|---|---|
| pushed | [APK.audio.Docker.APK.BareMetal](https://github.com/LikeDotAudio/APK.audio.Docker.APK.BareMetal.git) | ✅ | HEAD is on origin |
| container | `Node-BareMetal` | ✅ | running, healthy |
| container | `Node-FramesRelay` | ✅ | running |

Re-run: `python3 .apk.scripts/smoke.py PODS/POD.THICK/NODE.BareMetal`

<!-- smoke:sig a0109b7bac34 since 2026-10-30 12:50 EDT -->
