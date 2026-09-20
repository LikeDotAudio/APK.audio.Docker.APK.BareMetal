#!/usr/bin/env python3
# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""Instrument container lifecycle manager for POD:APK_THICK.

Owns:
  - Docker daemon communication over /var/run/docker.sock (UNIX HTTP socket)
    with seamless CLI fallback when socket is unavailable.
  - Tracking discovered bench & protocol instruments on the bus.
  - Automatically creating, starting, and supervising a dedicated Docker
    container in POD:APK_THICK for each discovered instrument.
  - Providing status reports and operational controls (start/stop/restart)
    for instrument containers.
"""
from __future__ import annotations

import collections
import dataclasses
import http.client
import json
import logging
import os
import re
import shutil
import socket
import subprocess
import threading
import time
from datetime import datetime, timezone
from typing import Any, Callable, Dict, List, Optional, Tuple

logger = logging.getLogger("instrument_launcher")

DOCKER_SOCKET_PATH = os.environ.get("DOCKER_SOCKET", "/var/run/docker.sock")
DEFAULT_INSTRUMENT_IMAGE = os.environ.get(
    "APK_INSTRUMENT_IMAGE", "apk-plugins-python:local"
)
FALLBACK_IMAGES = ("apk-plugins-python:local", "node-baremetal:local", "python:3.12-slim")
CONTAINER_PREFIX = "apk-inst"
POD_NAME = "POD:APK_THICK"

NAME_SANITIZE_RE = re.compile(r"[^a-zA-Z0-9_.-]+")


def now_iso() -> str:
    return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def sanitize_container_name(name: str) -> str:
    """Sanitize arbitrary string into a valid docker container name."""
    clean = NAME_SANITIZE_RE.sub("-", name).strip("-.")
    return clean[:63] if clean else "device"


class UnixHTTPConnection(http.client.HTTPConnection):
    """HTTPConnection over a local UNIX domain socket."""

    def __init__(self, socket_path: str, timeout: float = 10.0):
        super().__init__("localhost", timeout=timeout)
        self.socket_path = socket_path

    def connect(self):
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        sock.settimeout(self.timeout)
        sock.connect(self.socket_path)
        self.sock = sock


class DockerEngineClient:
    """Direct client to Docker Engine API over Unix socket, with CLI fallback."""

    def __init__(self, socket_path: str = DOCKER_SOCKET_PATH):
        self.socket_path = socket_path
        self.use_socket = os.path.exists(socket_path)
        self._cli_path = shutil.which("docker")

    def _socket_request(
        self, method: str, path: str, body: Optional[dict] = None
    ) -> Tuple[int, Any]:
        """Perform raw HTTP request against the docker daemon unix socket."""
        conn = UnixHTTPConnection(self.socket_path, timeout=15.0)
        try:
            payload = json.dumps(body) if body is not None else None
            headers = {"Host": "localhost"}
            if payload is not None:
                headers["Content-Type"] = "application/json"
                headers["Content-Length"] = str(len(payload.encode("utf-8")))

            conn.request(method, path, body=payload, headers=headers)
            resp = conn.getresponse()
            raw = resp.read().decode("utf-8", "replace")
            try:
                data = json.loads(raw) if raw else {}
            except json.JSONDecodeError:
                data = {"raw": raw}
            return resp.status, data
        finally:
            conn.close()

    def ping(self) -> bool:
        """Check if Docker daemon is accessible."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, _ = self._socket_request("GET", "/_ping")
                return status in (200, 204)
            except Exception:
                pass
        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "info"],
                    stdout=subprocess.DEVNULL,
                    stderr=subprocess.DEVNULL,
                    timeout=5,
                )
                return res.returncode == 0
            except Exception:
                return False
        return False

    def list_containers(
        self, all_containers: bool = True, label_filter: Optional[str] = None
    ) -> List[dict]:
        """List containers on the system."""
        import urllib.parse
        params = []
        if all_containers:
            params.append("all=1")
        if label_filter:
            params.append(f"filters={urllib.parse.quote(json.dumps({'label': [label_filter]}))}")
        query = "/v1.45/containers/json"
        if params:
            query += "?" + "&".join(params)

        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request("GET", query)
                if status == 200 and isinstance(data, list):
                    return data
            except Exception as exc:
                logger.debug("Socket list_containers failed: %s", exc)

        if self._cli_path:
            try:
                cmd = [self._cli_path, "ps", "--format", "{{json .}}"]
                if all_containers:
                    cmd.append("-a")
                if label_filter:
                    cmd.extend(["--filter", f"label={label_filter}"])
                res = subprocess.run(cmd, capture_output=True, text=True, timeout=10)
                if res.returncode == 0:
                    containers = []
                    for line in res.stdout.strip().splitlines():
                        if line.strip():
                            try:
                                parsed = json.loads(line)
                                containers.append({
                                    "Id": parsed.get("ID", ""),
                                    "Names": ["/" + parsed.get("Names", "")],
                                    "State": parsed.get("State", "").lower(),
                                    "Status": parsed.get("Status", ""),
                                    "Image": parsed.get("Image", ""),
                                    "Labels": {},
                                })
                            except Exception:
                                continue
                    return containers
            except Exception as exc:
                logger.debug("CLI list_containers failed: %s", exc)

        return []

    def get_container(self, name_or_id: str) -> Optional[dict]:
        """Inspect a specific container."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request("GET", f"/v1.45/containers/{name_or_id}/json")
                if status == 200 and isinstance(data, dict):
                    return data
            except Exception:
                pass

        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "inspect", name_or_id],
                    capture_output=True,
                    text=True,
                    timeout=5,
                )
                if res.returncode == 0:
                    parsed = json.loads(res.stdout)
                    if parsed and isinstance(parsed, list):
                        return parsed[0]
            except Exception:
                pass
        return None

    def create_container(
        self,
        name: str,
        image: str,
        env: Optional[Dict[str, str]] = None,
        labels: Optional[Dict[str, str]] = None,
        network_mode: str = "host",
        command: Optional[List[str]] = None,
        binds: Optional[List[str]] = None,
        mounts: Optional[List[Dict[str, Any]]] = None,
    ) -> Optional[str]:
        """Create a new container. Returns container ID or None."""
        env_list = [f"{k}={v}" for k, v in (env or {}).items()]
        host_config: Dict[str, Any] = {
            "NetworkMode": network_mode,
            "RestartPolicy": {"Name": "unless-stopped"},
        }
        if binds:
            host_config["Binds"] = binds
        if mounts:
            host_config["Mounts"] = mounts

        body = {
            "Image": image,
            "Env": env_list,
            "Labels": labels or {},
            "HostConfig": host_config,
        }
        if command:
            body["Cmd"] = command

        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request(
                    "POST", f"/v1.45/containers/create?name={name}", body
                )
                if status in (201, 200) and isinstance(data, dict) and "Id" in data:
                    return data["Id"]
            except Exception as exc:
                logger.warning("Socket create_container failed for %s: %s", name, exc)

        if self._cli_path:
            try:
                cmd = [self._cli_path, "create", "--name", name, "--net", network_mode, "--restart", "unless-stopped"]
                for k, v in (labels or {}).items():
                    cmd.extend(["--label", f"{k}={v}"])
                for e in env_list:
                    cmd.extend(["-e", e])
                for b in (binds or []):
                    cmd.extend(["-v", b])
                for m in (mounts or []):
                    m_type = m.get("Type", "bind")
                    m_src = m.get("Source", "")
                    m_tgt = m.get("Target", "")
                    ro_flag = ",readonly" if m.get("ReadOnly") else ""
                    cmd.extend(["--mount", f"type={m_type},source={m_src},target={m_tgt}{ro_flag}"])
                cmd.append(image)
                if command:
                    cmd.extend(command)
                res = subprocess.run(cmd, capture_output=True, text=True, timeout=15)
                if res.returncode == 0:
                    return res.stdout.strip()
            except Exception as exc:
                logger.warning("CLI create_container failed for %s: %s", name, exc)
        return None

    def start_container(self, name_or_id: str) -> bool:
        """Start a container by name or ID."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, _ = self._socket_request("POST", f"/v1.45/containers/{name_or_id}/start")
                return status in (204, 304, 200)
            except Exception:
                pass

        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "start", name_or_id],
                    capture_output=True,
                    timeout=10,
                )
                return res.returncode == 0
            except Exception:
                pass
        return False

    def stop_container(self, name_or_id: str, timeout_seconds: int = 5) -> bool:
        """Stop a container gracefully."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, _ = self._socket_request(
                    "POST", f"/v1.45/containers/{name_or_id}/stop?t={timeout_seconds}"
                )
                return status in (204, 304, 200)
            except Exception:
                pass

        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "stop", "-t", str(timeout_seconds), name_or_id],
                    capture_output=True,
                    timeout=timeout_seconds + 5,
                )
                return res.returncode == 0
            except Exception:
                pass
        return False

    def remove_container(self, name_or_id: str, force: bool = True) -> bool:
        """Remove a container."""
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, _ = self._socket_request(
                    "DELETE", f"/v1.45/containers/{name_or_id}?force={'1' if force else '0'}"
                )
                return status in (204, 200, 404)
            except Exception:
                pass

        if self._cli_path:
            try:
                cmd = [self._cli_path, "rm"]
                if force:
                    cmd.append("-f")
                cmd.append(name_or_id)
                res = subprocess.run(cmd, capture_output=True, timeout=10)
                return res.returncode == 0
            except Exception:
                pass
        return False


@dataclasses.dataclass
class InstrumentRecord:
    """One discovered instrument and its container state."""

    device_id: str
    family: str
    model: str
    make: str
    resource: str
    serial: str = ""
    status: str = "discovered"  # discovered, online, offline, unresponsive
    write_topic: str = ""
    read_topic: str = ""
    first_seen: str = dataclasses.field(default_factory=now_iso)
    last_seen: str = dataclasses.field(default_factory=now_iso)
    container_name: str = ""
    container_id: str = ""
    container_status: str = "unlaunched"  # unlaunched, running, stopped, error
    last_error: str = ""
    mounts: List[str] = dataclasses.field(default_factory=list)

    def as_dict(self) -> dict:
        return dataclasses.asdict(self)


class InstrumentPodManager:
    """Supervisor component managing dynamic instrument containers in POD:APK_THICK."""

    def __init__(
        self,
        docker_client: Optional[DockerEngineClient] = None,
        broker_host: str = "127.0.0.1",
        broker_port: int = 1883,
        auto_launch: bool = True,
        preferred_image: str = DEFAULT_INSTRUMENT_IMAGE,
        instruments_dir: Optional[str] = None,
        plugins_dir: Optional[str] = None,
    ):
        self.docker = docker_client or DockerEngineClient()
        self.broker_host = broker_host
        self.broker_port = broker_port
        self.auto_launch = auto_launch
        self.preferred_image = preferred_image
        self.lock = threading.RLock()
        self.instruments: Dict[str, InstrumentRecord] = {}
        self.devices_by_topic: Dict[str, str] = {}
        self._chosen_image: Optional[str] = None

        # Resolve host directories for INSTRUMENTS and plugin to mount into containers
        try:
            import node_paths
            default_inst = getattr(node_paths, "INSTRUMENTS_DIRECTORY", "")
            default_plug = getattr(node_paths, "PLUGINS_DIRECTORY", "")
        except Exception:
            default_inst = ""
            default_plug = ""

        self.instruments_dir = instruments_dir or os.environ.get("APK_HOST_INSTRUMENTS_DIR") or default_inst
        if not self.instruments_dir or not os.path.isdir(self.instruments_dir):
            fallback_inst = "/home/anthony/Documents/GitProjects/APK.audio/APK:PODS/POD:APK_THICK/APK:INSTRUMENTS"
            if os.path.isdir(fallback_inst):
                self.instruments_dir = fallback_inst

        self.plugins_dir = plugins_dir or os.environ.get("APK_HOST_PLUGINS_DIR") or default_plug
        if not self.plugins_dir or not os.path.isdir(self.plugins_dir):
            fallback_plug = "/home/anthony/Documents/GitProjects/APK.audio/APK:PODS/POD:APK_THICK/APK:plugin"
            if os.path.isdir(fallback_plug):
                self.plugins_dir = fallback_plug

    def _resolve_image(self) -> str:
        """Choose best available image for instrument containers."""
        if self._chosen_image:
            return self._chosen_image
        # Check candidate images
        candidates = [self.preferred_image] + list(FALLBACK_IMAGES)
        existing = set()
        containers = self.docker.list_containers(all_containers=True)
        for c in containers:
            img = c.get("Image", "")
            if img:
                existing.add(img)

        # Fallback to preferred or first candidate
        for cand in candidates:
            if cand in existing or ":" in cand:
                self._chosen_image = cand
                return cand
        self._chosen_image = candidates[0]
        return self._chosen_image

    def make_container_name(self, family: str, model: str, device_id: str) -> str:
        """Generate deterministic Docker container name for an instrument."""
        f_slug = sanitize_container_name(family).lower()
        m_slug = sanitize_container_name(model).lower()
        id_slug = sanitize_container_name(device_id).lower()
        return f"{CONTAINER_PREFIX}-{f_slug}-{m_slug}-{id_slug}"

    def on_device_discovered(self, info: dict) -> InstrumentRecord:
        """Handle a device discovery event from MQTT or active sweep."""
        with self.lock:
            family = info.get("class") or info.get("family") or info.get("type") or "Generic"
            model = info.get("model") or "Device"
            make = info.get("make") or info.get("manufacturer") or ""
            resource = info.get("resource") or info.get("address") or info.get("ip") or ""
            serial = info.get("serial") or ""
            raw_id = info.get("id") or info.get("device_id") or ""

            # Standardize unique device ID
            if not raw_id:
                if resource:
                    raw_id = sanitize_container_name(resource)
                elif serial and serial != "0":
                    raw_id = sanitize_container_name(f"{model}-{serial}")
                else:
                    raw_id = sanitize_container_name(f"{family}-{model}")

            device_id = sanitize_container_name(raw_id)
            write_topic = info.get("write_topic") or (
                f"APK.audio/System/Protocols/visa/Device/{family}/{model}/{device_id}/Write"
            )
            read_topic = info.get("read_topic") or (
                f"APK.audio/System/Protocols/visa/Device/{family}/{model}/{device_id}/Read"
            )

            inst = self.instruments.get(device_id)
            if inst is None:
                c_name = self.make_container_name(family, model, device_id)
                inst = InstrumentRecord(
                    device_id=device_id,
                    family=family,
                    model=model,
                    make=make,
                    resource=resource,
                    serial=serial,
                    status=info.get("status", "discovered"),
                    write_topic=write_topic,
                    read_topic=read_topic,
                    container_name=c_name,
                )
                self.instruments[device_id] = inst
            else:
                inst.last_seen = now_iso()
                if resource and not inst.resource:
                    inst.resource = resource
                if make and not inst.make:
                    inst.make = make
                if serial and not inst.serial:
                    inst.serial = serial
                if info.get("status"):
                    inst.status = info["status"]

            # Map topics for incoming command correlations
            self.devices_by_topic[write_topic] = device_id
            prefix = write_topic.rsplit("/Write", 1)[0]
            self.devices_by_topic[prefix] = device_id

            if self.auto_launch and inst.container_status != "running":
                self._launch_container_locked(inst)

            return inst

    def _find_specific_instrument_dir(self, family: str, model: str) -> Optional[str]:
        """Locate specific instrument directory in APK:INSTRUMENTS (e.g. DMM/34401A)."""
        if not self.instruments_dir or not os.path.isdir(self.instruments_dir):
            return None
        fam_norm = family.strip().lower()
        mod_norm = model.strip().lower()
        try:
            for fam_name in os.listdir(self.instruments_dir):
                if fam_name.lower() == fam_norm:
                    fam_path = os.path.join(self.instruments_dir, fam_name)
                    if os.path.isdir(fam_path):
                        for mod_name in os.listdir(fam_path):
                            if mod_name.lower() == mod_norm:
                                mod_path = os.path.join(fam_path, mod_name)
                                if os.path.isdir(mod_path):
                                    return mod_path
                        return fam_path
        except OSError:
            pass
        return None

    def _build_mounts(self, inst: InstrumentRecord) -> List[Dict[str, Any]]:
        """Build bind mount specifications for discovered instrument container."""
        mounts: List[Dict[str, Any]] = []

        # 1. Main INSTRUMENTS directory (/instruments and repository relative path)
        if self.instruments_dir and os.path.isdir(self.instruments_dir):
            mounts.append({
                "Type": "bind",
                "Source": self.instruments_dir,
                "Target": "/instruments",
                "ReadOnly": False,
            })
            mounts.append({
                "Type": "bind",
                "Source": self.instruments_dir,
                "Target": "/APK:PODS/POD:APK_THICK/APK:INSTRUMENTS",
                "ReadOnly": False,
            })

        # 2. Main plugin directory (/plugins and repository relative path)
        if self.plugins_dir and os.path.isdir(self.plugins_dir):
            mounts.append({
                "Type": "bind",
                "Source": self.plugins_dir,
                "Target": "/plugins",
                "ReadOnly": False,
            })
            mounts.append({
                "Type": "bind",
                "Source": self.plugins_dir,
                "Target": "/APK:PODS/POD:APK_THICK/APK:plugin",
                "ReadOnly": False,
            })

        # 3. Specific instrument directory (e.g. DMM/34401A holding GUI, cad, _komand)
        spec_dir = self._find_specific_instrument_dir(inst.family, inst.model)
        if spec_dir and os.path.isdir(spec_dir):
            mounts.append({
                "Type": "bind",
                "Source": spec_dir,
                "Target": "/instrument",
                "ReadOnly": False,
            })

        return mounts

    def _launch_container_locked(self, inst: InstrumentRecord) -> bool:
        """Launch Docker container for the given instrument record with mounted assets."""
        c_name = inst.container_name
        image = self._resolve_image()
        mounts = self._build_mounts(inst)
        spec_dir = self._find_specific_instrument_dir(inst.family, inst.model)

        # Check existing container
        existing = self.docker.get_container(c_name)
        if existing:
            # Check whether existing container already has /instruments mounted
            existing_mounts = [
                m.get("Destination") or m.get("Target")
                for m in existing.get("Mounts", [])
                if isinstance(m, dict)
            ]
            has_mounts = "/instruments" in existing_mounts or "/plugins" in existing_mounts
            state = existing.get("State", {})
            is_running = state.get("Running", False) if isinstance(state, dict) else (state == "running")

            if has_mounts:
                if is_running:
                    inst.container_id = existing.get("Id", "")[:12]
                    inst.container_status = "running"
                    inst.mounts = [f"{m['Source']} -> {m['Target']}" for m in mounts]
                    return True
                # Stopped container with proper mounts, try starting
                inst.container_id = existing.get("Id", "")[:12]
                if self.docker.start_container(c_name):
                    inst.container_status = "running"
                    inst.mounts = [f"{m['Source']} -> {m['Target']}" for m in mounts]
                    return True
            else:
                # Existing container is missing the mounts; remove it so fresh container gets mounts
                self.docker.remove_container(c_name, force=True)

        # Environment configuration
        env = {
            "APK_POD": POD_NAME,
            "APK_ROLE": "instrument",
            "APK_INSTRUMENT_ID": inst.device_id,
            "APK_INSTRUMENT_FAMILY": inst.family,
            "APK_INSTRUMENT_MODEL": inst.model,
            "APK_INSTRUMENT_MAKE": inst.make,
            "APK_INSTRUMENT_RESOURCE": inst.resource,
            "APK_INSTRUMENT_WRITE_TOPIC": inst.write_topic,
            "APK_INSTRUMENT_READ_TOPIC": inst.read_topic,
            "APK_INSTRUMENTS_DIR": "/instruments",
            "APK_PLUGINS_DIR": "/plugins",
            "MQTT_HOST": self.broker_host,
            "MQTT_PORT": str(self.broker_port),
        }
        if spec_dir:
            env["APK_INSTRUMENT_DIR"] = "/instrument"
            if os.path.isdir(os.path.join(spec_dir, "GUI")):
                env["APK_INSTRUMENT_GUI_DIR"] = "/instrument/GUI"
            if os.path.isdir(os.path.join(spec_dir, "cad")):
                env["APK_INSTRUMENT_CAD_DIR"] = "/instrument/cad"
            if os.path.isdir(os.path.join(spec_dir, "_komand")):
                env["APK_INSTRUMENT_KOMAND_DIR"] = "/instrument/_komand"

        labels = {
            "apk.audio.pod": POD_NAME,
            "apk.audio.role": "instrument",
            "apk.audio.family": inst.family,
            "apk.audio.model": inst.model,
            "apk.audio.resource": inst.resource,
            "apk.audio.device_id": inst.device_id,
            "apk.audio.managed_by": "BareMetal-Manager",
            "apk.audio.instruments_mounted": "true",
            "apk.audio.plugins_mounted": "true",
        }

        # The worker command executed inside container
        worker_cmd = [
            "python3", "-u", "-c",
            "import os, sys, time, signal, socket, json\n"
            "dev = os.environ.get('APK_INSTRUMENT_ID', 'dev')\n"
            "res = os.environ.get('APK_INSTRUMENT_RESOURCE', '')\n"
            "inst_dir = os.environ.get('APK_INSTRUMENT_DIR', '')\n"
            "print(f'[INSTRUMENT-CONTAINER] Started for {dev} on {res} (dir: {inst_dir or \"all\"})', flush=True)\n"
            "def stop(*_): sys.exit(0)\n"
            "signal.signal(signal.SIGTERM, stop)\n"
            "signal.signal(signal.SIGINT, stop)\n"
            "while True: time.sleep(10)\n"
        ]

        cid = self.docker.create_container(
            name=c_name,
            image=image,
            env=env,
            labels=labels,
            network_mode="host",
            command=worker_cmd,
            mounts=mounts,
        )

        if not cid:
            inst.container_status = "error"
            inst.last_error = f"Failed to create docker container {c_name}"
            return False

        inst.container_id = cid[:12]
        started = self.docker.start_container(cid)
        if started:
            inst.container_status = "running"
            inst.mounts = [f"{m['Source']} -> {m['Target']}" for m in mounts]
            inst.last_error = ""
            return True
        else:
            inst.container_status = "error"
            inst.last_error = f"Failed to start container {c_name}"
            return False

    def reconcile(self) -> None:
        """Reconcile tracked instruments with actual Docker container states."""
        with self.lock:
            live_containers = self.docker.list_containers(all_containers=True, label_filter="apk.audio.role=instrument")
            by_name = {}
            for c in live_containers:
                names = [n.lstrip("/") for n in c.get("Names", [])]
                state = c.get("State", "")
                if isinstance(state, dict):
                    status = "running" if state.get("Running") else "stopped"
                else:
                    status = "running" if state.lower() == "running" else "stopped"
                cid = c.get("Id", "")[:12]
                c_name = names[0] if names else ""
                for n in names:
                    by_name[n] = (cid, status)

                # Adopt existing container into tracked instruments
                labels = c.get("Labels") or {}
                dev_id = labels.get("apk.audio.device_id")
                if dev_id and dev_id not in self.instruments:
                    family = labels.get("apk.audio.family", "Generic")
                    model = labels.get("apk.audio.model", "Device")
                    res = labels.get("apk.audio.resource", "")
                    rec = InstrumentRecord(
                        device_id=dev_id,
                        family=family,
                        model=model,
                        make="",
                        resource=res,
                        container_name=c_name,
                        container_id=cid,
                        container_status=status,
                    )
                    rec.mounts = [f"{m['Source']} -> {m['Target']}" for m in self._build_mounts(rec)]
                    self.instruments[dev_id] = rec

            for inst in self.instruments.values():
                if inst.container_name in by_name:
                    inst.container_id, inst.container_status = by_name[inst.container_name]
                elif inst.container_status == "running":
                    inst.container_status = "stopped"

    def stop_instrument(self, device_id: str) -> bool:
        """Stop container for specified instrument."""
        with self.lock:
            inst = self.instruments.get(device_id)
            if not inst:
                return False
            success = self.docker.stop_container(inst.container_name)
            if success:
                inst.container_status = "stopped"
            return success

    def start_instrument(self, device_id: str) -> bool:
        """Start container for specified instrument."""
        with self.lock:
            inst = self.instruments.get(device_id)
            if not inst:
                return False
            return self._launch_container_locked(inst)

    def stop_all(self) -> None:
        """Stop all managed instrument containers."""
        with self.lock:
            for inst in self.instruments.values():
                if inst.container_status == "running":
                    try:
                        self.docker.stop_container(inst.container_name, timeout_seconds=2)
                        inst.container_status = "stopped"
                    except Exception:
                        pass

    def report(self) -> dict:
        """Produce structured instrument status dictionary."""
        with self.lock:
            self.reconcile()
            records = [inst.as_dict() for inst in self.instruments.values()]
            running = sum(1 for r in records if r["container_status"] == "running")
            return {
                "count": len(records),
                "running": running,
                "dockerConnected": self.docker.ping(),
                "defaultImage": self._resolve_image(),
                "instrumentsDirectory": self.instruments_dir,
                "pluginsDirectory": self.plugins_dir,
                "instruments": records,
            }


# Singleton manager instance
_POD_MANAGER: Optional[InstrumentPodManager] = None


def get_pod_manager(
    broker_host: str = "127.0.0.1",
    broker_port: int = 1883,
    auto_launch: bool = True,
) -> InstrumentPodManager:
    global _POD_MANAGER
    if _POD_MANAGER is None:
        _POD_MANAGER = InstrumentPodManager(
            broker_host=broker_host,
            broker_port=broker_port,
            auto_launch=auto_launch,
        )
    return _POD_MANAGER
