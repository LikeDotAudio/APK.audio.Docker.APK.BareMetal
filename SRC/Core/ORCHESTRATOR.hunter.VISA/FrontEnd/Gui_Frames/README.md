# `Gui_Frames/` — the orchestrator's own display manifests

**Read by `orchestrator/src/api.rs`**, and by nothing else. Two call sites:
`api.rs:83` lists this tree for the frames API, and `api.rs:193` resolves a
write against it — with an explicit containment check on the next line, because
a path that escapes this directory is a write anywhere on the bench.
No test reads this tree: the `discovered/` panel tests write their own
`0_discovered/` under `std::env::temp_dir()`.

## Why this is a third manifest vocabulary

The repository has three manifest shapes and this is the third: not `display.json`
(the registry the old `check.sh registry` lane held; today the root
`check.sh softapp-entries` lane holds its entry files and app paths), and not the `OcaBin` shape the spec
trees use. That was raised as a defect in the Bare Metal consistency audit and
carried into PLAN-131.05.

It is kept, and here is the reason: these files are **written back** through the
API above. `display.json` and `OcaBin` are both read-only declarations checked by
a gate; this tree is editable state the orchestrator serves and accepts edits to.
Folding it into either of the other two would put a mutable document under a
checker that asserts byte-stability.

**What is not settled:** nothing gates this shape. There is no schema and no
lane, so a frame that loses a field fails at render rather than at commit. That
is the open half of PLAN-131.05, and it is where to start if you are the next
person here.

## Must not

- Do not add a frame that names a topic outside `APK.audio/Gui/#` or
  `APK.audio/System/#`. The widget engine subscribes to those two families and
  nothing else — a frame on any other root is a panel nobody can hear.
- Do not resolve a path from here without the containment check `api.rs:199`
  already performs.
