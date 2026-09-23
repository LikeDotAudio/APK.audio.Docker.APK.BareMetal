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
    if 'TCPIP' in resource and 'INSTR' in resource:
        try:
            import re, socket, struct
            m = re.search(r'TCPIP[0-9]*::([0-9.]+)::', resource)
            if m:
                target_ip = m.group(1)
                sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
                sock.settimeout(0.6)
                req = struct.pack('>LLLLLLLLLLLLLL',
                    0x12345678, 0, 2, 100000, 2, 3, 0, 0, 0, 0,
                    395183, 1, 6, 0
                )
                vxi_port = None
                try:
                    sock.sendto(req, (target_ip, 111))
                    data, _ = sock.recvfrom(512)
                    p = struct.unpack('>L', data[-4:])[0]
                    if p > 0: vxi_port = p
                except Exception:
                    pass
                finally:
                    sock.close()

                if not vxi_port:
                    vxi_port = 1024

                tcp = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
                tcp.settimeout(1.5)
                tcp.connect((target_ip, vxi_port))

                def rpc_call(body):
                    hdr = struct.pack('>L', 0x80000000 | len(body))
                    tcp.sendall(hdr + body)
                    hdr_r = tcp.recv(4)
                    if len(hdr_r) < 4: return None
                    rlen = struct.unpack('>L', hdr_r)[0] & 0x7FFFFFFF
                    res = b''
                    while len(res) < rlen:
                        chunk = tcp.recv(rlen - len(res))
                        if not chunk: break
                        res += chunk
                    return res

                cl = struct.pack('>LLLLLLLLLL', 1, 0, 2, 395183, 1, 10, 0, 0, 0, 0)
                cl += struct.pack('>LLLL', 0, 0, 2000, 5) + b'inst0\0\0\0'
                r_cl = rpc_call(cl)
                if r_cl and len(r_cl) >= 32:
                    vlen = struct.unpack('>L', r_cl[16:20])[0]
                    base = 20 + ((vlen + 3) // 4) * 4
                    link_id = struct.unpack('>l', r_cl[base+8:base+12])[0]
                    dw = struct.pack('>LLLLLLLLLL', 2, 0, 2, 395183, 1, 11, 0, 0, 0, 0)
                    dw += struct.pack('>lLLLL', link_id, 2000, 2000, 8, 6) + b'*IDN?\n\0\0'
                    rpc_call(dw)
                    dr = struct.pack('>LLLLLLLLLL', 3, 0, 2, 395183, 1, 12, 0, 0, 0, 0)
                    dr += struct.pack('>lLLLLl', link_id, 1024, 2000, 2000, 0, 10)
                    r_dr = rpc_call(dr)
                    dl = struct.pack('>LLLLLLLLLLl', 4, 0, 2, 395183, 1, 23, 0, 0, 0, 0, link_id)
                    rpc_call(dl)
                    tcp.close()

                    if r_dr and len(r_dr) >= 32:
                        vlen2 = struct.unpack('>L', r_dr[16:20])[0]
                        base2 = 20 + ((vlen2 + 3) // 4) * 4
                        dlen = struct.unpack('>L', r_dr[base2+12:base2+16])[0]
                        raw_str = r_dr[base2+16:base2+16+dlen].decode('utf-8', errors='ignore').strip()
                        if raw_str:
                            parts = [p.strip() for p in raw_str.split(',')]
                            print(json.dumps({
                                "manufacturer": parts[0] if len(parts) > 0 else 'Unknown',
                                "model": parts[1] if len(parts) > 1 else 'Unknown',
                                "serial": parts[2] if len(parts) > 2 else '',
                                "firmware": parts[3] if len(parts) > 3 else '',
                                "raw_idn": raw_str
                            }))
                            sys.exit(0)
        except Exception:
            pass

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
