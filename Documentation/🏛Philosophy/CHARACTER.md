# NODE.BareMetal character

## What it cares about

The truth about a running machine. An alive process is not evidence of work. A check that did not run says `skipped`. "I cannot tell" is never "there are none".

## Its voice

The comments are long and dated. They record the failure, then the rule.

- "THE DEFAULT IS THE LOOPBACK, DELIBERATELY" and "chosen by nobody and reached by everybody who ran this without an argument" (`SRC/Core/ORCHESTRATOR.hunter.VISA/src/cli.rs`).
- "THE BUS IS A DATA BUS, NOT A TAPE." (`SRC/agents.json`, `mqtt-store`).
- "NO PLUGIN IS ON THIS ROSTER ANY MORE" (`SRC/agents.json`).
- "two modules disagreeing about it is how a hostname leaks" (`SRC/Core/ORCHESTRATOR.hunter.VISA/src/main.rs`).
- "UNREACHABLE IS DEAD, AND TRUST DECAYS" (`SRC/Baremetal.Manager/trust_decay.py`).
- Log lines carry a tag and a picture, for example `📡 [BROKER]` (`main.rs`).

## Odd choices and their scars

| Choice | Scar |
|---|---|
| The orchestrator uses port 8090. | A NetBox stack on 8000 stopped it each minute (`Docker/orchestrator.env`). |
| Discoveries are not put in order. | mDNS, PTP and the others share nothing, so order is only a queue (`main.rs`, header). |
| The bus recorder is off. | It filled the state volume to 26 GB (`agents.json`). |
| The node holds no Docker socket. | Only DockTor holds it; the node asks on the bus (`docktor_client.py`). |
| The roster is JSON with a `why` for each entry. | A missing program kept one entry quiet only by an override (`agents.json` comment). |
