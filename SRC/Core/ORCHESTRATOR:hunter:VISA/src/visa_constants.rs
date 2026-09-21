// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! Constant payloads `main.rs` hands to something outside itself.
//!
//! Two complete Python programs and the retained-topic key list. None of it is
//! Rust the compiler reasons about — it is text shipped to `python3 -c` and to
//! the broker — and it does not belong in the file the line-count ratchet holds
//! shut. Attached with `#[path]`, so these stay `main`'s own constants.
//!
//! Nothing here may interpolate a caller value: both scripts take their inputs
//! through argv precisely so no resource or command string can rewrite them.

/// Executes one SCPI write or query against one instrument.
///
/// Takes `sys.argv[1]` = VISA resource, `sys.argv[2]` = SCPI command. Nothing is
/// interpolated into this source — it is a constant, so no caller-supplied value
/// can alter the program. Invoked as `python3 -c SCRIPT <resource> <command>`,
/// which yields `sys.argv == ['-c', resource, command]`.
///
/// Phase 4 replaces this with native Rust VXI-11; until then argv is what keeps
/// the subshell safe.
pub const VISA_WRITE_SCRIPT: &str = r#"
import pyvisa
import sys

resource = sys.argv[1]
command = sys.argv[2]

# HOW LONG A REPLY IS ALLOWED TO TAKE IS A PROPERTY OF THE QUESTION.
#
# One flat 2000 ms covered both `*IDN?` and a thousand-point ASCII waveform.
# The 54641D answers `:WAVeform:DATA?` with roughly 18 KB over a GPIB-to-LAN
# gateway, which takes several seconds — so the read timed out MID-TRANSFER,
# every time, while the scope went on pushing the rest of the trace into a
# link nobody was reading. The next command opened a second link onto that
# and got VI_ERROR_IO, and closing it timed out: "the instrument seems to
# have stopped responding". It had not. It was still answering the question
# before last.
#
# Split by what the number means: open_timeout is REACHABILITY and stays
# short, so an absent instrument still fails fast and does not stall the
# queue behind it. The read timeout is TRANSFER, and only applies once the
# instrument has already answered the door.
BULK = (':DATA?', 'WAV', 'CURV', 'TRAC', 'FETC')
timeout_ms = 30000 if any(k in command.upper() for k in BULK) else 5000

try:
    rm = pyvisa.ResourceManager('@py')
except Exception:
    rm = pyvisa.ResourceManager()

inst = None
try:
    inst = rm.open_resource(resource, open_timeout=2000)
    inst.timeout = timeout_ms
    inst.read_termination = '\n'
    inst.write_termination = '\n'
    if '?' in command:
        print(inst.query(command).strip())
    else:
        inst.write(command)
except Exception as e:
    print("ERROR:", str(e))
    # A failed exchange leaves the instrument mid-sentence. Device clear is
    # how GPIB says "forget what you were saying", and sending it here is
    # what keeps ONE bad query from taking the next several down with it —
    # the failure in the log was three commands wide, and only the first was
    # actually too slow.
    if inst is not None:
        try:
            inst.clear()
        except Exception:
            pass
finally:
    # Closed on EVERY path. It used to be the line after the query, so the
    # one case that most needed it — the timeout — was the one case that
    # skipped it, abandoning the link for the garbage collector to close
    # later, out of order, against an instrument still talking.
    if inst is not None:
        try:
            inst.close()
        except Exception:
            pass
"#;

/// Probes one VISA resource for its `*IDN?` identity and prints a JSON record.
///
/// Takes `sys.argv[1]` = VISA resource. Same argv discipline as
/// [`VISA_WRITE_SCRIPT`]: the resource string comes from the local enumerator
/// rather than the network, but it is passed as data regardless — a resource
/// name is not a place to rely on the trustworthiness of its source.
pub const VISA_PROBE_SCRIPT: &str = r#"
import pyvisa
import json
import sys

resource = sys.argv[1]

try:
    rm = pyvisa.ResourceManager('@py')
except:
    try:
        rm = pyvisa.ResourceManager()
    except Exception as e:
        print(json.dumps({"error": str(e)}))
        sys.exit(1)

inst = None
try:
    inst = rm.open_resource(resource, open_timeout=2000)
    inst.timeout = 2000
    inst.read_termination = '\n'
    inst.write_termination = '\n'
    idn = inst.query('*IDN?')

    parts = [p.strip() for p in idn.split(',')]
    print(json.dumps({
        "manufacturer": parts[0] if len(parts) > 0 else 'Unknown',
        "model": parts[1] if len(parts) > 1 else 'Unknown',
        "serial": parts[2] if len(parts) > 2 else '',
        "firmware": parts[3] if len(parts) > 3 else '',
        "raw_idn": idn.strip()
    }))
except Exception as e:
    err_str = str(e)
    if 'error creating link: 3' in err_str or 'VI_ERROR_IO' in err_str:
        try:
            import re, socket
            m = re.search(r'TCPIP[0-9]*::([0-9.]+)::', resource)
            if m:
                s = socket.socket()
                s.settimeout(1.0)
                s.connect((m.group(1), 80))
                s.sendall(b'GET /html/instrumentspage.html?whichbutton=toexpire HTTP/1.1\r\nHost: ' + m.group(1).encode() + b'\r\nConnection: close\r\n\r\n')
                s.recv(512)
                s.close()
        except Exception:
            pass
    print(json.dumps({"error": err_str}))
    if inst is not None:
        try:
            inst.clear()
        except Exception:
            pass
finally:
    if inst is not None:
        try:
            inst.close()
        except Exception:
            pass
"#;

/// Every attribute key published under a discovered-device prefix.
///
/// Shared by the per-scan cleanup and the CLEAR button, because deleting
/// retained state means publishing an empty payload to each exact topic — so
/// both paths must agree on the full key list or they leave fragments behind.
pub const DEVICE_TOPIC_KEYS: [&str; 21] = [
    "manufacturer", "model", "serial", "firmware", "raw_idn", "resource",
    "status", "device_type", "notes", "last_online", "connected", "Write", "Read",
    // `-1` while the instrument answers, and the moment it last answered once
    // it stops — see `apkaudio_contracts::presence`. `online_since` is written
    // beside it and is just as retained, so it belongs in the wipe list for the
    // same reason `reachable` does.
    "online_since",
    // Written by the heartbeat, not the scan — and just as retained, so it has
    // to be in the wipe list or a cleared device keeps a stale liveness flag.
    "reachable",
    // Serial discovery. A port that never identified still publishes a row —
    // see serial_hunter — and these carry the evidence that makes an
    // unidentified row worth having. They are as retained as everything above,
    // so a port that later answers must not keep yesterday's diagnosis.
    "port", "adapter", "usb_serial", "line_state", "line_settings", "evidence",
];
