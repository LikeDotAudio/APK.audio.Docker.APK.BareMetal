# 🤝Standards and Protocols — NODE.BareMetal

The external specifications this code conforms to.

← [Wiki home](../README.md)

<!-- wiki:index -->
| Page | What |
|---|---|
| [CONTRACTS.md](CONTRACTS.md) | NODE.BareMetal contracts |
<!-- /wiki:index -->

The five protocol testers that sat here (`Protocols/{dnssd,mdns,midi,ptp,sap}/*_tester.py`) were removed on 2026-10-30: every one imported a `_proto_util` module that no longer exists, so none of them ran, and `midi_tester.py` had diverged from the one live copy, `PODS/POD.THICK/PLUGINS/PLUGIN.MIDI/SRC/Test/midi_tester.py`. Each protocol's tests are its plugin's (`cargo test` in that plugin). Recover any of them from this repository's history if a plugin wants a Python probe.
