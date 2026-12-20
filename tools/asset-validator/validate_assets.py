#!/usr/bin/env python3
"""WebDND Phase 0 Asset Archive, Usage Classification & First-Scene Validator.

Validates:
1. Archive manifest (docs/images/web-assets/manifest.json):
   - Canonical relative POSIX paths, resolved-realpath uniqueness (blocks `./`,
     `//`, `..`, symlinks, and path aliases), existence, exact raw byte size,
     and SHA-256.
   - `aliases` are informational only and never double-counted.
2. Usage classification (docs/images/web-assets/asset-usage.json):
   - 1-to-1 coverage of all archive paths with unique role in
     {master, reference, runtime, retired}.
   - Positive registry (`derived_artifacts`) for optimized runtime artifacts
     derived outside the archive manifest, verifying provenance, bytes, SHA-256,
     and actual image format/dimensions.
3. First-scene runtime sub-manifest (docs/images/web-assets/first-scene-manifest.json):
   - Stable public IDs, non-empty purpose, explicit fallback_id, visibility &
     load_timing metadata, source_path provenance, and runtime_path validation.
   - Prohibits master, reference/screenshot, retired, or unregistered files from
     entering first-scene (checked via canonical path AND resolved realpath).
   - Inspects actual PNG/WebP headers or SVG XML root/viewBox against declared
     format and dimensions.
   - Verifies fallback_id referential integrity, acyclicity, and unidentified
     fallback safety.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import struct
import sys
import xml.etree.ElementTree as ET
from collections import Counter
from dataclasses import dataclass, field
from typing import Any

ALLOWED_ROLES = frozenset({"master", "reference", "runtime", "retired"})
ALLOWED_FORMATS = frozenset({"png", "webp", "svg"})
ALLOWED_VISIBILITY = frozenset({"always", "after_identification"})
ALLOWED_LOAD_TIMING = frozenset({"eager", "on_identification", "on_fallback"})


@dataclass
class ValidationResult:
    errors: list[str] = field(default_factory=list)
    archive_count: int = 0
    archive_formats: dict[str, int] = field(default_factory=dict)
    archive_total_bytes: int = 0
    role_counts: dict[str, int] = field(default_factory=dict)
    derived_count: int = 0
    first_scene_count: int = 0
    first_scene_total_bytes: int = 0
    first_scene_timing_bytes: dict[str, int] = field(default_factory=dict)

    @property
    def ok(self) -> bool:
        return len(self.errors) == 0


def _resolve_safe_relative_path(
    base_dir: pathlib.Path,
    rel_path: Any,
    label: str,
) -> tuple[pathlib.Path | None, str | None]:
    if not isinstance(rel_path, str) or not rel_path or rel_path != rel_path.strip():
        return None, f"{label}: path must be a non-empty string without leading/trailing whitespace"
    if "\\" in rel_path:
        return None, f"{label}: path '{rel_path}' contains backslash"
    if rel_path.startswith("/"):
        return None, f"{label}: path '{rel_path}' must be relative (escapes root)"
    if rel_path.endswith("/"):
        return None, f"{label}: path '{rel_path}' is not canonical (trailing slash)"
    if "//" in rel_path:
        return None, f"{label}: path '{rel_path}' is not canonical (repeated separator '//')"

    parts = rel_path.split("/")
    if any(part == ".." for part in parts):
        return None, f"{label}: path '{rel_path}' contains parent traversal '..'"
    if any(part in ("", ".") for part in parts):
        return None, f"{label}: path '{rel_path}' is not a canonical relative POSIX path"

    base_resolved = base_dir.resolve()
    candidate = (base_dir / pathlib.Path(*parts)).resolve()
    try:
        candidate.relative_to(base_resolved)
    except ValueError:
        return None, f"{label}: path '{rel_path}' resolves outside base directory"
    return candidate, None


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def _inspect_image(data: bytes) -> tuple[str | None, str | None, str | None]:
    """Inspect raw bytes and return (format, dimensions, error)."""
    # PNG: 8-byte signature + IHDR chunk (4 len + 4 'IHDR' + 4 width + 4 height)
    if data.startswith(b"\x89PNG\r\n\x1a\n"):
        if len(data) < 24 or data[12:16] != b"IHDR":
            return None, None, "corrupt PNG header (missing IHDR)"
        width, height = struct.unpack(">II", data[16:24])
        if width == 0 or height == 0:
            return None, None, f"invalid PNG dimensions {width}x{height}"
        return "png", f"{width}x{height}", None

    # WebP: RIFF....WEBP + VP8X / VP8L / VP8
    if len(data) >= 16 and data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        chunk = data[12:16]
        if chunk == b"VP8X" and len(data) >= 30:
            width = 1 + int.from_bytes(data[24:27], "little")
            height = 1 + int.from_bytes(data[27:30], "little")
            return "webp", f"{width}x{height}", None
        if chunk == b"VP8L" and len(data) >= 25 and data[20] == 0x2F:
            bits = int.from_bytes(data[21:25], "little")
            width = (bits & 0x3FFF) + 1
            height = ((bits >> 14) & 0x3FFF) + 1
            return "webp", f"{width}x{height}", None
        if chunk == b"VP8 " and len(data) >= 30 and data[23:26] == b"\x9d\x01\x2a":
            width = int.from_bytes(data[26:28], "little") & 0x3FFF
            height = int.from_bytes(data[28:30], "little") & 0x3FFF
            return "webp", f"{width}x{height}", None
        return None, None, f"corrupt or unsupported WebP chunk '{chunk!r}'"

    # SVG: UTF-8 XML with root <svg> and viewBox
    try:
        text = data.decode("utf-8").lstrip("\ufeff \t\r\n")
    except UnicodeDecodeError:
        return None, None, "unrecognized binary file (expected PNG, WebP, or SVG)"

    if not text.startswith("<"):
        return None, None, "non-image text file (expected PNG, WebP, or SVG)"

    try:
        root = ET.fromstring(text)
    except ET.ParseError as exc:
        return None, None, f"invalid XML/SVG: {exc}"

    local_tag = root.tag.rsplit("}", 1)[-1]
    if local_tag != "svg":
        return None, None, f"XML root is <{local_tag}>, expected <svg>"

    view_box = root.attrib.get("viewBox")
    if not isinstance(view_box, str) or not view_box.strip():
        return None, None, "SVG missing required viewBox attribute"

    normalized_vb = " ".join(view_box.split())
    return "svg", normalized_vb, None


def validate_archive(
    assets_root: pathlib.Path,
    manifest_path: pathlib.Path,
    result: ValidationResult,
) -> tuple[dict[str, dict[str, Any]], dict[pathlib.Path, str]]:
    """Validate manifest.json against raw bytes on disk.

    Returns (path -> entry map, resolved_realpath -> canonical_path map).
    """
    if not manifest_path.is_file():
        result.errors.append(f"manifest: file not found at '{manifest_path}'")
        return {}, {}

    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        result.errors.append(f"manifest: failed to parse JSON '{manifest_path}': {exc}")
        return {}, {}

    assets = manifest.get("assets")
    if not isinstance(assets, list):
        result.errors.append("manifest: top-level 'assets' must be a list")
        return {}, {}

    seen: dict[str, dict[str, Any]] = {}
    seen_resolved: dict[pathlib.Path, str] = {}
    fmt_counter: Counter[str] = Counter()
    total_bytes = 0

    for idx, entry in enumerate(assets):
        if not isinstance(entry, dict):
            result.errors.append(f"manifest: assets[{idx}] is not an object")
            continue
        raw_path = entry.get("path")
        resolved, err = _resolve_safe_relative_path(assets_root, raw_path, f"manifest[{idx}]")
        if err:
            result.errors.append(err)
            continue
        assert isinstance(raw_path, str) and resolved is not None

        if raw_path in seen:
            result.errors.append(f"manifest: duplicate path '{raw_path}'")
            continue
        if resolved in seen_resolved:
            result.errors.append(
                f"manifest: duplicate resolved path '{raw_path}' "
                f"(conflicts with '{seen_resolved[resolved]}')"
            )
            continue
        seen[raw_path] = entry
        seen_resolved[resolved] = raw_path

        if not resolved.is_file():
            result.errors.append(f"manifest: missing file '{raw_path}'")
            continue

        data = resolved.read_bytes()
        expected_bytes = entry.get("bytes")
        expected_sha = entry.get("sha256")
        fmt = entry.get("format", "unknown")

        if not isinstance(expected_bytes, int) or len(data) != expected_bytes:
            result.errors.append(
                f"manifest: byte size mismatch for '{raw_path}' "
                f"(expected {expected_bytes}, actual {len(data)})"
            )
        actual_sha = _sha256_bytes(data)
        if not isinstance(expected_sha, str) or actual_sha != expected_sha:
            result.errors.append(
                f"manifest: sha256 mismatch for '{raw_path}' "
                f"(expected {expected_sha}, actual {actual_sha})"
            )

        fmt_counter[str(fmt)] += 1
        total_bytes += len(data)

    result.archive_count = len(seen)
    result.archive_formats = dict(sorted(fmt_counter.items()))
    result.archive_total_bytes = total_bytes
    return seen, seen_resolved


def validate_usage(
    assets_root: pathlib.Path,
    usage_path: pathlib.Path,
    archive_map: dict[str, dict[str, Any]],
    archive_resolved: dict[pathlib.Path, str],
    result: ValidationResult,
) -> tuple[
    dict[str, str],
    dict[pathlib.Path, tuple[str, str]],
    dict[str, dict[str, Any]],
    dict[pathlib.Path, str],
]:
    """Validate asset-usage.json 1-to-1 classification and derived_artifacts registry."""
    if not usage_path.is_file():
        result.errors.append(f"usage: file not found at '{usage_path}'")
        return {}, {}, {}, {}

    try:
        doc = json.loads(usage_path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        result.errors.append(f"usage: failed to parse JSON '{usage_path}': {exc}")
        return {}, {}, {}, {}

    entries = doc.get("entries")
    if not isinstance(entries, list):
        result.errors.append("usage: top-level 'entries' must be a list")
        return {}, {}, {}, {}

    role_map: dict[str, str] = {}
    resolved_role_map: dict[pathlib.Path, tuple[str, str]] = {}
    role_counter: Counter[str] = Counter()

    for idx, item in enumerate(entries):
        if not isinstance(item, dict):
            result.errors.append(f"usage: entries[{idx}] is not an object")
            continue
        p = item.get("path")
        role = item.get("role")
        resolved, err = _resolve_safe_relative_path(assets_root, p, f"usage.entries[{idx}]")
        if err:
            result.errors.append(err)
            continue
        assert isinstance(p, str) and resolved is not None

        if p in role_map:
            result.errors.append(f"usage: duplicate classification for '{p}'")
            continue
        if resolved in resolved_role_map:
            result.errors.append(
                f"usage: duplicate resolved path '{p}' "
                f"(conflicts with '{resolved_role_map[resolved][0]}')"
            )
            continue
        if not isinstance(role, str) or role not in ALLOWED_ROLES:
            result.errors.append(
                f"usage: invalid role '{role}' for '{p}' (allowed: {sorted(ALLOWED_ROLES)})"
            )
            continue
        if p not in archive_map:
            result.errors.append(f"usage: path '{p}' is not in archive manifest.json")
            continue
        role_map[p] = role
        resolved_role_map[resolved] = (p, role)
        role_counter[role] += 1

    unclassified = sorted(set(archive_map.keys()) - set(role_map.keys()))
    for p in unclassified:
        result.errors.append(f"usage: unclassified archive path '{p}'")

    # Validate optional positive registry for derived runtime artifacts outside the 334 archive
    derived_map: dict[str, dict[str, Any]] = {}
    derived_resolved: dict[pathlib.Path, str] = {}
    derived_raw = doc.get("derived_artifacts", [])
    if not isinstance(derived_raw, list):
        result.errors.append("usage: top-level 'derived_artifacts' must be a list")
        derived_raw = []

    for idx, item in enumerate(derived_raw):
        if not isinstance(item, dict):
            result.errors.append(f"usage: derived_artifacts[{idx}] is not an object")
            continue
        p = item.get("path")
        resolved, err = _resolve_safe_relative_path(
            assets_root, p, f"usage.derived_artifacts[{idx}]"
        )
        if err:
            result.errors.append(err)
            continue
        assert isinstance(p, str) and resolved is not None

        if p in archive_map or resolved in archive_resolved:
            conflict = archive_resolved.get(resolved, p)
            result.errors.append(
                f"usage: derived_artifacts path '{p}' conflicts with archive asset '{conflict}'"
            )
            continue
        if p in derived_map or resolved in derived_resolved:
            result.errors.append(f"usage: duplicate derived_artifacts path '{p}'")
            continue

        src = item.get("source_path")
        _, src_err = _resolve_safe_relative_path(
            assets_root, src, f"usage.derived_artifacts[{idx}].source_path"
        )
        if src_err:
            result.errors.append(src_err)
            continue
        if src not in archive_map:
            result.errors.append(
                f"usage: derived_artifacts '{p}' source_path '{src}' not found in archive manifest"
            )
            continue

        reason = item.get("reason")
        if not isinstance(reason, str) or not reason.strip():
            result.errors.append(f"usage: derived_artifacts '{p}' missing non-empty 'reason'")

        if not resolved.is_file():
            result.errors.append(f"usage: derived_artifacts missing file '{p}'")
            continue

        data = resolved.read_bytes()
        expected_bytes = item.get("bytes")
        expected_sha = item.get("sha256")
        if not isinstance(expected_bytes, int) or len(data) != expected_bytes:
            result.errors.append(
                f"usage: derived_artifacts byte size mismatch for '{p}' "
                f"(expected {expected_bytes}, actual {len(data)})"
            )
        actual_sha = _sha256_bytes(data)
        if not isinstance(expected_sha, str) or actual_sha != expected_sha:
            result.errors.append(
                f"usage: derived_artifacts sha256 mismatch for '{p}' "
                f"(expected {expected_sha}, actual {actual_sha})"
            )

        actual_fmt, actual_dims, img_err = _inspect_image(data)
        if img_err:
            result.errors.append(f"usage: derived_artifacts invalid image '{p}': {img_err}")
        else:
            decl_fmt = item.get("format")
            decl_dims = item.get("dimensions")
            if decl_fmt != actual_fmt:
                result.errors.append(
                    f"usage: derived_artifacts format mismatch for '{p}' "
                    f"(declared '{decl_fmt}', actual '{actual_fmt}')"
                )
            if decl_dims != actual_dims:
                result.errors.append(
                    f"usage: derived_artifacts dimensions mismatch for '{p}' "
                    f"(declared '{decl_dims}', actual '{actual_dims}')"
                )

        derived_map[p] = item
        derived_resolved[resolved] = p

    result.role_counts = dict(sorted(role_counter.items()))
    result.derived_count = len(derived_map)
    return role_map, resolved_role_map, derived_map, derived_resolved


def validate_first_scene(
    assets_root: pathlib.Path,
    first_scene_path: pathlib.Path,
    archive_map: dict[str, dict[str, Any]],
    role_map: dict[str, str],
    resolved_role_map: dict[pathlib.Path, tuple[str, str]],
    derived_map: dict[str, dict[str, Any]],
    derived_resolved: dict[pathlib.Path, str],
    result: ValidationResult,
) -> None:
    """Validate first-scene-manifest.json runtime separation, real image metadata, and fallback graph."""
    if not first_scene_path.is_file():
        result.errors.append(f"first-scene: file not found at '{first_scene_path}'")
        return

    try:
        doc = json.loads(first_scene_path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        result.errors.append(f"first-scene: failed to parse JSON '{first_scene_path}': {exc}")
        return

    items = doc.get("assets")
    if not isinstance(items, list) or not items:
        result.errors.append("first-scene: top-level 'assets' must be a non-empty list")
        return

    by_id: dict[str, dict[str, Any]] = {}
    total_bytes = 0
    timing_bytes: Counter[str] = Counter()

    for idx, item in enumerate(items):
        if not isinstance(item, dict):
            result.errors.append(f"first-scene: assets[{idx}] is not an object")
            continue

        asset_id = item.get("id")
        if not isinstance(asset_id, str) or not asset_id.strip():
            result.errors.append(f"first-scene: assets[{idx}] missing valid 'id'")
            continue
        if asset_id in by_id:
            result.errors.append(f"first-scene: duplicate id '{asset_id}'")
            continue
        by_id[asset_id] = item

        # Required fields & non-empty checks
        for req_field in (
            "purpose",
            "source_path",
            "runtime_path",
            "format",
            "dimensions",
            "bytes",
            "sha256",
            "fallback_id",
            "visibility",
            "load_timing",
        ):
            if req_field not in item:
                result.errors.append(
                    f"first-scene: '{asset_id}' missing required field '{req_field}'"
                )

        purpose = item.get("purpose")
        if "purpose" in item and (not isinstance(purpose, str) or not purpose.strip()):
            result.errors.append(f"first-scene: '{asset_id}' must have a non-empty 'purpose'")

        decl_fmt = item.get("format")
        if "format" in item and (not isinstance(decl_fmt, str) or decl_fmt not in ALLOWED_FORMATS):
            result.errors.append(
                f"first-scene: '{asset_id}' invalid format '{decl_fmt}' "
                f"(allowed: {sorted(ALLOWED_FORMATS)})"
            )

        decl_dims = item.get("dimensions")
        if "dimensions" in item and (not isinstance(decl_dims, str) or not decl_dims.strip()):
            result.errors.append(f"first-scene: '{asset_id}' must have non-empty 'dimensions'")

        visibility = item.get("visibility")
        if "visibility" in item and (
            not isinstance(visibility, str) or visibility not in ALLOWED_VISIBILITY
        ):
            result.errors.append(
                f"first-scene: '{asset_id}' invalid visibility '{visibility}' "
                f"(allowed: {sorted(ALLOWED_VISIBILITY)})"
            )

        load_timing = item.get("load_timing")
        if "load_timing" in item and (
            not isinstance(load_timing, str) or load_timing not in ALLOWED_LOAD_TIMING
        ):
            result.errors.append(
                f"first-scene: '{asset_id}' invalid load_timing '{load_timing}' "
                f"(allowed: {sorted(ALLOWED_LOAD_TIMING)})"
            )

        if visibility == "after_identification" and load_timing != "on_identification":
            result.errors.append(
                f"first-scene: '{asset_id}' has visibility 'after_identification' "
                f"and must use load_timing 'on_identification' (got '{load_timing}')"
            )

        source_path = item.get("source_path")
        _, src_err = _resolve_safe_relative_path(
            assets_root, source_path, f"first-scene[{asset_id}].source_path"
        )
        if src_err:
            result.errors.append(src_err)
        elif source_path not in archive_map:
            result.errors.append(
                f"first-scene: '{asset_id}' source_path '{source_path}' not found in archive manifest"
            )

        runtime_path = item.get("runtime_path")
        resolved_rt, rt_err = _resolve_safe_relative_path(
            assets_root, runtime_path, f"first-scene[{asset_id}].runtime_path"
        )
        if rt_err:
            result.errors.append(rt_err)
            continue
        assert isinstance(runtime_path, str) and resolved_rt is not None

        # Enforce runtime-only & positive allowlist boundary via resolved realpath
        if resolved_rt in resolved_role_map:
            arch_path, rt_role = resolved_role_map[resolved_rt]
            if rt_role != "runtime":
                result.errors.append(
                    f"first-scene: '{asset_id}' runtime_path '{runtime_path}' resolves to "
                    f"'{arch_path}' with forbidden role '{rt_role}'"
                )
            elif runtime_path != arch_path:
                result.errors.append(
                    f"first-scene: '{asset_id}' runtime_path '{runtime_path}' aliases "
                    f"archive path '{arch_path}' (must use canonical archive path)"
                )
        elif runtime_path in derived_map and derived_resolved.get(resolved_rt) == runtime_path:
            reg_src = derived_map[runtime_path].get("source_path")
            if source_path != reg_src:
                result.errors.append(
                    f"first-scene: '{asset_id}' source_path '{source_path}' does not match "
                    f"registered derived artifact source_path '{reg_src}'"
                )
        else:
            result.errors.append(
                f"first-scene: '{asset_id}' runtime_path '{runtime_path}' is not an archive "
                f"runtime asset or registered derived artifact"
            )

        if not resolved_rt.is_file():
            result.errors.append(f"first-scene: '{asset_id}' missing runtime file '{runtime_path}'")
            continue

        data = resolved_rt.read_bytes()
        expected_bytes = item.get("bytes")
        expected_sha = item.get("sha256")
        if not isinstance(expected_bytes, int) or len(data) != expected_bytes:
            result.errors.append(
                f"first-scene: '{asset_id}' byte size mismatch for '{runtime_path}' "
                f"(expected {expected_bytes}, actual {len(data)})"
            )
        actual_sha = _sha256_bytes(data)
        if not isinstance(expected_sha, str) or actual_sha != expected_sha:
            result.errors.append(
                f"first-scene: '{asset_id}' sha256 mismatch for '{runtime_path}' "
                f"(expected {expected_sha}, actual {actual_sha})"
            )

        # Inspect actual image file format and dimensions/viewBox
        actual_fmt, actual_dims, img_err = _inspect_image(data)
        if img_err:
            result.errors.append(
                f"first-scene: '{asset_id}' invalid image '{runtime_path}': {img_err}"
            )
        else:
            if "format" in item and decl_fmt != actual_fmt:
                result.errors.append(
                    f"first-scene: '{asset_id}' format mismatch for '{runtime_path}' "
                    f"(declared '{decl_fmt}', actual '{actual_fmt}')"
                )
            if "dimensions" in item and decl_dims != actual_dims:
                result.errors.append(
                    f"first-scene: '{asset_id}' dimensions mismatch for '{runtime_path}' "
                    f"(declared '{decl_dims}', actual '{actual_dims}')"
                )

        total_bytes += len(data)
        if isinstance(load_timing, str) and load_timing in ALLOWED_LOAD_TIMING:
            timing_bytes[load_timing] += len(data)

    # Validate fallback_id and unidentified_fallback_id referential integrity
    for asset_id, item in by_id.items():
        if "fallback_id" in item:
            fb = item["fallback_id"]
            if fb is not None:
                if not isinstance(fb, str) or not fb.strip() or fb not in by_id:
                    result.errors.append(
                        f"first-scene: '{asset_id}' has dangling fallback_id '{fb}'"
                    )

        visibility = item.get("visibility")
        unid_fb = item.get("unidentified_fallback_id")
        if visibility == "after_identification":
            if not isinstance(unid_fb, str) or not unid_fb.strip():
                result.errors.append(
                    f"first-scene: '{asset_id}' with visibility 'after_identification' "
                    f"requires 'unidentified_fallback_id'"
                )
            elif unid_fb not in by_id:
                result.errors.append(
                    f"first-scene: '{asset_id}' has dangling unidentified_fallback_id '{unid_fb}'"
                )
            else:
                if by_id[unid_fb].get("visibility") != "always":
                    result.errors.append(
                        f"first-scene: '{asset_id}' unidentified_fallback_id '{unid_fb}' "
                        f"must have visibility 'always'"
                    )
                if by_id[unid_fb].get("load_timing") == "on_identification":
                    result.errors.append(
                        f"first-scene: '{asset_id}' unidentified_fallback_id '{unid_fb}' "
                        f"cannot have load_timing 'on_identification'"
                    )
        elif unid_fb is not None:
            if not isinstance(unid_fb, str) or unid_fb not in by_id:
                result.errors.append(
                    f"first-scene: '{asset_id}' has dangling unidentified_fallback_id '{unid_fb}'"
                )

    # 1) Identified-state cycle detection along fallback_id (0=unvisited, 1=visiting, 2=visited)
    state: dict[str, int] = {}
    for start_id in by_id:
        if state.get(start_id, 0) != 0:
            continue
        path_stack: list[str] = []
        curr: str | None = start_id
        while curr is not None and curr in by_id:
            st = state.get(curr, 0)
            if st == 1:
                cycle_start = path_stack.index(curr)
                cycle = " -> ".join(path_stack[cycle_start:] + [curr])
                result.errors.append(f"first-scene: cyclic fallback detected: {cycle}")
                break
            if st == 2:
                break
            state[curr] = 1
            path_stack.append(curr)
            fb = by_id[curr].get("fallback_id")
            curr = fb if isinstance(fb, str) else None
        for node in path_stack:
            state[node] = 2

    # 2) Unidentified-state effective fallback chain: must terminate without cycles and
    #    never depend on post-identification (after_identification / on_identification) assets.
    for start_id, start_item in by_id.items():
        if start_item.get("visibility") == "after_identification":
            first_step = start_item.get("unidentified_fallback_id")
            if not isinstance(first_step, str) or first_step not in by_id:
                continue
            chain: list[str] = [start_id]
            curr = first_step
            while curr is not None and curr in by_id:
                if curr in chain:
                    cycle_start = chain.index(curr)
                    cycle = " -> ".join(chain[cycle_start:] + [curr])
                    result.errors.append(
                        f"first-scene: cyclic unidentified fallback detected: {cycle}"
                    )
                    break
                node_item = by_id[curr]
                node_vis = node_item.get("visibility")
                node_timing = node_item.get("load_timing")
                if node_vis != "always":
                    result.errors.append(
                        f"first-scene: '{start_id}' unidentified fallback chain depends on "
                        f"non-always asset '{curr}' (visibility='{node_vis}')"
                    )
                if node_timing == "on_identification":
                    result.errors.append(
                        f"first-scene: '{start_id}' unidentified fallback chain depends on "
                        f"post-identification asset '{curr}' (load_timing='on_identification')"
                    )
                chain.append(curr)
                if node_vis == "after_identification":
                    nxt = node_item.get("unidentified_fallback_id")
                else:
                    nxt = node_item.get("fallback_id")
                curr = nxt if isinstance(nxt, str) else None
        elif start_item.get("visibility") == "always":
            chain = [start_id]
            fb = start_item.get("fallback_id")
            curr = fb if isinstance(fb, str) else None
            while curr is not None and curr in by_id:
                if curr in chain:
                    break
                node_item = by_id[curr]
                if node_item.get("visibility") != "always" or (
                    node_item.get("load_timing") == "on_identification"
                ):
                    result.errors.append(
                        f"first-scene: '{start_id}' public fallback chain depends on "
                        f"post-identification asset '{curr}'"
                    )
                    break
                chain.append(curr)
                fb = node_item.get("fallback_id")
                curr = fb if isinstance(fb, str) else None

    result.first_scene_count = len(by_id)
    result.first_scene_total_bytes = total_bytes
    result.first_scene_timing_bytes = dict(sorted(timing_bytes.items()))


def run_validation(
    assets_root: pathlib.Path,
    manifest_path: pathlib.Path,
    usage_path: pathlib.Path | None = None,
    first_scene_path: pathlib.Path | None = None,
) -> ValidationResult:
    result = ValidationResult()
    archive_map, archive_resolved = validate_archive(assets_root, manifest_path, result)
    role_map: dict[str, str] = {}
    resolved_role_map: dict[pathlib.Path, tuple[str, str]] = {}
    derived_map: dict[str, dict[str, Any]] = {}
    derived_resolved: dict[pathlib.Path, str] = {}
    if usage_path is not None:
        role_map, resolved_role_map, derived_map, derived_resolved = validate_usage(
            assets_root, usage_path, archive_map, archive_resolved, result
        )
    if first_scene_path is not None:
        validate_first_scene(
            assets_root,
            first_scene_path,
            archive_map,
            role_map,
            resolved_role_map,
            derived_map,
            derived_resolved,
            result,
        )
    return result


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(
        description="Validate WebDND web-assets archive, usage classification, and first-scene manifest."
    )
    parser.add_argument(
        "--assets-root",
        type=pathlib.Path,
        default=pathlib.Path("docs/images/web-assets"),
        help="Root directory of the web-assets archive.",
    )
    parser.add_argument(
        "--manifest",
        type=pathlib.Path,
        default=None,
        help="Path to archive manifest.json (defaults to <assets-root>/manifest.json).",
    )
    parser.add_argument(
        "--usage",
        type=pathlib.Path,
        default=None,
        help="Path to asset-usage.json (defaults to <assets-root>/asset-usage.json unless --archive-only).",
    )
    parser.add_argument(
        "--first-scene",
        type=pathlib.Path,
        default=None,
        help="Path to first-scene-manifest.json (defaults to <assets-root>/first-scene-manifest.json unless --archive-only).",
    )
    parser.add_argument(
        "--archive-only",
        action="store_true",
        help="Validate only manifest.json without usage or first-scene checks.",
    )
    parser.add_argument(
        "--json",
        action="store_true",
        help="Print machine-readable JSON summary.",
    )
    args = parser.parse_args(argv)

    assets_root: pathlib.Path = args.assets_root
    manifest_path = args.manifest or (assets_root / "manifest.json")
    usage_path = None if args.archive_only else (args.usage or (assets_root / "asset-usage.json"))
    first_scene_path = (
        None if args.archive_only else (args.first_scene or (assets_root / "first-scene-manifest.json"))
    )

    result = run_validation(
        assets_root=assets_root,
        manifest_path=manifest_path,
        usage_path=usage_path,
        first_scene_path=first_scene_path,
    )

    if args.json:
        print(
            json.dumps(
                {
                    "ok": result.ok,
                    "archive_count": result.archive_count,
                    "archive_formats": result.archive_formats,
                    "archive_total_bytes": result.archive_total_bytes,
                    "role_counts": result.role_counts,
                    "derived_count": result.derived_count,
                    "first_scene_count": result.first_scene_count,
                    "first_scene_total_bytes": result.first_scene_total_bytes,
                    "first_scene_timing_bytes": result.first_scene_timing_bytes,
                    "errors": result.errors,
                },
                indent=2,
                ensure_ascii=False,
            )
        )
    else:
        fmt_str = ", ".join(f"{k}={v}" for k, v in result.archive_formats.items())
        print(
            f"Archive: {result.archive_count} assets ({fmt_str}), "
            f"{result.archive_total_bytes:,} bytes"
        )
        if result.role_counts:
            role_str = ", ".join(f"{k}={v}" for k, v in result.role_counts.items())
            print(f"Usage roles: {role_str} (derived_artifacts={result.derived_count})")
        if result.first_scene_count:
            timing_str = ", ".join(
                f"{k}={v:,}B" for k, v in result.first_scene_timing_bytes.items()
            )
            print(
                f"First-scene runtime: {result.first_scene_count} assets, "
                f"{result.first_scene_total_bytes:,} bytes ({timing_str})"
            )
        if result.ok:
            print("STATUS: PASS (0 errors)")
        else:
            print(f"STATUS: FAIL ({len(result.errors)} errors)")
            for err in result.errors:
                print(f"  - {err}")

    return 0 if result.ok else 1


if __name__ == "__main__":
    sys.exit(main())
