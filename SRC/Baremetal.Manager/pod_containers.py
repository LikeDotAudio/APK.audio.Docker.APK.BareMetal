# Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
# MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
"""InstrumentPodManager's container half: make, supersede, adopt, remove.

Split out of instrument_launcher.py (ROAD-3756) as PodContainersMixin, which
InstrumentPodManager inherits; the image and pod constants live here and are
re-exported from instrument_launcher.
"""
from __future__ import annotations

import logging
import os
import urllib.parse
from typing import Any, Dict, List, Optional

from instrument_identity import (
    carries_compose_labels,
    compose_labels_blanked,
    device_id_for,
    extract_hostname,
    extract_ip,
    family_name,
    image_superseded,
    is_gateway_entity,
    is_ignored_device,
    is_ignored_ip,
)
from instrument_record import InstrumentRecord

logger = logging.getLogger("instrument_launcher")

# apk-plugins:local, the one plugin image: apk-plugins-python is gone (every
# plugin is a Rust runner binary now), and the worker below needs only `sh`.
DEFAULT_INSTRUMENT_IMAGE = os.environ.get(
    "APK_INSTRUMENT_IMAGE", "apk-plugins:local"
)
FALLBACK_IMAGES = ("apk-plugins:local", "node-baremetal:local")
CONTAINER_PREFIX = "apk"
POD_NAME = "POD:APK_THICK"


class PodContainersMixin:
    """One docker container per trusted instrument: launch, reconcile, stop."""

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

    def _current_image_id(self, image: str) -> str:
        """The image id `image` names now; "" when Docker cannot say."""
        try:
            found = self.docker.image_id(image)
        except Exception:
            return ""
        return found if isinstance(found, str) else ""

    def _find_specific_instrument_dir(self, family: str, model: str) -> Optional[str]:
        """Locate specific instrument directory in APK:INSTRUMENTS (e.g. DMM/34401A)."""
        search_root = self.local_instruments_dir or self.instruments_dir
        if not search_root or not os.path.isdir(search_root):
            return None
        fam_norm = family.strip().lower()
        mod_norm = model.strip().lower()
        try:
            for fam_name in os.listdir(search_root):
                if family_name(fam_name).lower() == fam_norm:
                    fam_path = os.path.join(search_root, fam_name)
                    if os.path.isdir(fam_path):
                        for mod_name in os.listdir(fam_path):
                            if mod_name.lower() == mod_norm:
                                mod_path = os.path.join(fam_path, mod_name)
                                if os.path.isdir(mod_path):
                                    return os.path.join(self.host_instruments_dir, fam_name, mod_name)
                        return os.path.join(self.host_instruments_dir, fam_name)
        except OSError:
            pass
        return None

    def _build_mounts(self, inst: InstrumentRecord) -> List[Dict[str, Any]]:
        """Build bind mount specifications for discovered instrument container."""
        mounts: List[Dict[str, Any]] = []

        # 1. Main INSTRUMENTS directory (/instruments and repository relative path)
        inst_dir = self.host_instruments_dir or self.instruments_dir
        if inst_dir:
            mounts.append({
                "Type": "bind",
                "Source": inst_dir,
                "Target": "/instruments",
                "ReadOnly": False,
            })
            mounts.append({
                "Type": "bind",
                "Source": inst_dir,
                "Target": "/APK:PODS/POD:APK_THICK/APK:INSTRUMENTS",
                "ReadOnly": False,
            })

        # 2. Main plugin directory (/plugins and repository relative path)
        plug_dir = self.host_plugins_dir or self.plugins_dir
        if plug_dir:
            mounts.append({
                "Type": "bind",
                "Source": plug_dir,
                "Target": "/plugins",
                "ReadOnly": False,
            })
            mounts.append({
                "Type": "bind",
                "Source": plug_dir,
                "Target": "/APK:PODS/POD:APK_THICK/APK:plugin",
                "ReadOnly": False,
            })

        # 3. Specific instrument directory (e.g. DMM/34401A holding GUI, cad, _komand)
        spec_dir = self._find_specific_instrument_dir(inst.family, inst.model)
        if spec_dir:
            mounts.append({
                "Type": "bind",
                "Source": spec_dir,
                "Target": "/instrument",
                "ReadOnly": False,
            })

        return mounts

    def _launch_container_locked(self, inst: InstrumentRecord) -> bool:
        """Launch or adopt container for this instrument record."""
        c_name = inst.container_name or self.make_container_name(
            inst.family, inst.model, inst.device_id, inst.serial, inst.mac, inst.uuid)
        inst.container_name = c_name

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
            # One made before compose labels were blanked is remade, once —
            # adopting it would keep it in a compose project it is not part of.
            if carries_compose_labels((existing.get("Config") or {}).get("Labels")):
                has_mounts = False
            # One on an image the tag has moved off (a rebuild since) is
            # remade too — adopting it would run the superseded image forever.
            if image_superseded(existing.get("Image"), self._current_image_id(image)):
                has_mounts = False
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

        found_ip = extract_ip(inst.resource) or extract_ip(inst.device_id) or ""
        # Environment configuration
        env = {
            "APK_POD": POD_NAME,
            "APK_ROLE": "instrument",
            "APK_INSTRUMENT_ID": inst.device_id,
            # The BUS identity, derived by the D2 contract rather than by the
            # container name. The worker used to publish its presence under
            # APK_INSTRUMENT_ID (`{model}-{serial}`), which is the container's
            # name and not the instrument's id — so the same box appeared once
            # under that spelling and again under `visa:{serial}` where the VISA
            # hunter had already filed it.
            "APK_INSTRUMENT_DEVICE_ID": device_id_for(
                inst.protocol or "visa",
                inst.serial,
                inst.resource or found_ip,
                inst.make,
                inst.model,
            ),
            "APK_INSTRUMENT_SERIAL": inst.serial,
            "APK_INSTRUMENT_FAMILY": inst.family,
            "APK_INSTRUMENT_MODEL": inst.model,
            "APK_INSTRUMENT_MAKE": inst.make,
            "APK_INSTRUMENT_RESOURCE": inst.resource or found_ip,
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
            # CARRIED SO A RESTART CAN RE-DERIVE THE TYPE. reconcile() rebuilds
            # records from labels alone; without this the protocol — the type of
            # last resort for everything that will never answer *IDN? — is lost
            # the moment the manager restarts, and the name would decay back.
            "apk.audio.protocol": inst.protocol,
            "apk.audio.resource": inst.resource or found_ip,
            "apk.audio.ip": found_ip,
            "apk.audio.device_id": inst.device_id,
            "apk.audio.managed_by": "BareMetal-Manager",
            "apk.audio.instruments_mounted": "true",
            "apk.audio.plugins_mounted": "true",
            "apk.audio.api_url": f"/api/instrument/api?model={urllib.parse.quote(inst.model)}&family={urllib.parse.quote(inst.family)}",
            "apk.audio.api_spec": f"/api/instrument/{inst.family}/{inst.model}/{inst.model}.api.json",
            "apk.audio.socket_ws": f"/ws/instrument/{inst.family}/{inst.model}",
        }
        # Not compose's: overwrite what the image would copy in. Our own keys
        # win any clash, and none of ours starts with the compose prefix.
        try:
            image_labels = self.docker.image_labels(image)
        except Exception:
            image_labels = {}
        labels = {**compose_labels_blanked(image_labels if isinstance(image_labels, dict) else {}), **labels}

        # The worker command executed inside container
        # POSIX sh, not python: the plugin image carries no interpreter. The
        # sleep runs in the background and is `wait`ed on so the TERM trap
        # fires at once — a foreground sleep as PID 1 would sit out `docker
        # stop`'s whole grace period.
        # ONE SLEEP FOR THE CONTAINER'S LIFE (2026-11-23). `sleep 10` in the
        # loop forked a fresh process every 10 s per container — ~5 forks/s
        # across 48 instruments, a wall of red "Exited" rows in the system
        # monitor. `sleep infinity` (GNU coreutils in the bookworm image) is
        # one process, ~0 CPU, for ever; the loop only re-arms it if it is
        # ever killed on its own. Every container-life event is one log line:
        # started (with its instant), and stopped (signal + seconds up), so
        # `docker logs` tells why and when it ended without the manager.
        worker_cmd = [
            "sh", "-c",
            "t0=$(date +%s); "
            'echo "[INSTRUMENT-CONTAINER] Started for ${APK_INSTRUMENT_ID:-dev} '
            'on ${APK_INSTRUMENT_RESOURCE} (dir: ${APK_INSTRUMENT_DIR:-all}) '
            'at $(date -u +%Y-%m-%dT%H:%M:%SZ), idle on one sleep"; '
            "bye() { kill $! 2>/dev/null; "
            'echo "[INSTRUMENT-CONTAINER] Stopped by $1 after $(( $(date +%s) - t0 )) s"; '
            "exit 0; }; "
            "trap 'bye TERM' TERM; trap 'bye INT' INT; "
            "while :; do sleep infinity & wait $!; done",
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
            image_of: Dict[str, str] = {}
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
                    image_of[n] = c.get("ImageID") or ""

                labels = c.get("Labels") or {}
                dev_id = labels.get("apk.audio.device_id") or ""
                protocol = labels.get("apk.audio.protocol", "")
                clean_name = c_name.removeprefix("apk-").removeprefix("inst-")
                if is_ignored_device(dev_id, protocol) or is_ignored_device(clean_name, protocol) or is_ignored_device(c_name, protocol):
                    try:
                        self.docker.remove_container(c_name, force=True)
                    except Exception:
                        pass
                    continue
                res = labels.get("apk.audio.resource") or labels.get("apk.audio.ip") or ""
                lbl_family = labels.get("apk.audio.family", "")
                lbl_model = labels.get("apk.audio.model", "")
                is_gw = is_gateway_entity(lbl_family, lbl_model, res)
                c_ip = extract_ip(res) or extract_ip(dev_id) or extract_ip(clean_name)
                if c_ip and is_ignored_ip(c_ip):
                    try:
                        self.docker.remove_container(c_name, force=True)
                    except Exception:
                        pass
                    continue
                # ANOTHER RECORD CLAIMING THIS IP IS NOT A REASON TO DELETE: DHCP
                # hands addresses on, so it may be a different device entirely.
                # The container is adopted as what its labels say it is, and
                # like every adopted container it is STALE until verified — the
                # patrol buries it once VERIFIED_TTL_SECS pass without proof.
                # THE SAME BOX UNDER ANOTHER PROTOCOL'S SPELLING, adopted from
                # a container with no address on it: by host, as discovery
                # groups it. Without this a restart re-adopted every duplicate.
                c_host = None if is_gw else extract_hostname(dev_id, protocol)
                if c_host and c_host in self.by_host:
                    existing_rec = self.instruments.get(self.by_host[c_host])
                    if existing_rec and existing_rec.container_name and existing_rec.container_name != c_name:
                        try:
                            self.docker.remove_container(c_name, force=True)
                        except Exception:
                            pass
                        continue
                if dev_id.lower().startswith("dev") and lbl_model:
                    dev_id = f"{lbl_model.lower()}-{dev_id.lower()}"
                if dev_id and dev_id not in self.instruments:
                    # THE DEFAULTS HERE USED TO BE THE PLACEHOLDERS THEMSELVES,
                    # so every adopted container re-acquired the name the rest
                    # of this file exists to prevent. Resolve instead, from the
                    # same three sources a fresh discovery uses.
                    protocol = labels.get("apk.audio.protocol", "")
                    family, model = self.resolve_identity(
                        lbl_family,
                        lbl_model,
                        protocol,
                    )
                    rec = InstrumentRecord(
                        device_id=dev_id,
                        family=family,
                        model=model,
                        make="",
                        resource=res,
                        protocol=protocol,
                        container_name=c_name,
                        container_id=cid,
                        container_status=status,
                    )
                    rec.mounts = [f"{m['Source']} -> {m['Target']}" for m in self._build_mounts(rec)]
                    self.instruments[dev_id] = rec
                    self.tracked_since[dev_id] = self.clock()
                    # An unverified adoption never takes an address from a
                    # record that still exists.
                    if not is_gw and c_ip and self.by_ip.get(c_ip) not in self.instruments:
                        self.by_ip[c_ip] = dev_id
                    if c_host:
                        self.by_host[c_host] = dev_id
                    self._rename_to_current_identity(rec)

            for inst in self.instruments.values():
                if inst.container_name in by_name:
                    inst.container_id, inst.container_status = by_name[inst.container_name]
                elif inst.container_status == "running":
                    inst.container_status = "stopped"

            # A REBUILD MOVES THE TAG, NOT OUR CONTAINERS. up-stack recreates
            # compose services only; every container this launcher made kept
            # the superseded image (measured 2026-10-30: apk-media-player-*
            # still on 4040f3715582 after up-stack DISCOVERY.Engine). Each
            # running one is remade on the image its tag names now — once,
            # since the remade one carries the current id. Only a VERIFIED
            # record is remade: one adopted from labels alone lacks the serial
            # and make the env is built from, and is remade after its sighting.
            if self.auto_launch:
                current = self._current_image_id(self._resolve_image())
                for dev_id, inst in list(self.instruments.items()):
                    if (inst.container_status == "running"
                            and self._is_trusted(dev_id)
                            and image_superseded(image_of.get(inst.container_name), current)):
                        logger.info("Remaking %s: image superseded by %s",
                                    inst.container_name, current[:19])
                        self._launch_container_locked(inst)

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
