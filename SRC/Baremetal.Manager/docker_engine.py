# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""DockerEngineClient: the Docker Engine API over the unix socket, CLI fallback.

Split out of instrument_launcher.py (ROAD-3756); re-exported from it. Kept for
the tests that drive the socket/CLI fallbacks — the node itself asks DockTor
(docktor_client.py). http.client reads the reply, so Docker 29's chunked
socket replies are dechunked before json.loads sees them.
"""
from __future__ import annotations

import http.client
import json
import logging
import os
import shutil
import socket
import subprocess
from typing import Any, Dict, List, Optional, Tuple


logger = logging.getLogger("instrument_launcher")

DOCKER_SOCKET_PATH = os.environ.get("DOCKER_SOCKET", "/var/run/docker.sock")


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

    def image_id(self, image: str) -> str:
        """The id (`sha256:…`) the tag `image` names right now ("" if unknown)."""
        import urllib.parse
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request(
                    "GET", f"/v1.45/images/{urllib.parse.quote(image, safe='')}/json")
                if status == 200 and isinstance(data, dict):
                    return str(data.get("Id") or "")
            except Exception:
                pass
        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "image", "inspect", "-f", "{{.Id}}", image],
                    capture_output=True, text=True, timeout=5,
                )
                if res.returncode == 0:
                    return res.stdout.strip()
            except Exception:
                pass
        return ""

    def image_labels(self, image: str) -> Dict[str, str]:
        """The labels `image` hands every container made from it ({} if unknown)."""
        import urllib.parse
        if self.use_socket and os.path.exists(self.socket_path):
            try:
                status, data = self._socket_request(
                    "GET", f"/v1.45/images/{urllib.parse.quote(image, safe='')}/json")
                if status == 200 and isinstance(data, dict):
                    return dict((data.get("Config") or {}).get("Labels") or {})
            except Exception:
                pass
        if self._cli_path:
            try:
                res = subprocess.run(
                    [self._cli_path, "image", "inspect", "-f", "{{json .Config.Labels}}", image],
                    capture_output=True, text=True, timeout=5,
                )
                if res.returncode == 0:
                    return dict(json.loads(res.stdout or "null") or {})
            except Exception:
                pass
        return {}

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
            "MemoryReservation": 6 * 1024 * 1024,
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
                cmd = [self._cli_path, "create", "--name", name, "--net", network_mode, "--restart", "unless-stopped", "--memory-reservation", "6M"]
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
