#!/usr/bin/env python3
"""WebDND Phase 0 Asset Archive, Usage Classification & First-Scene Validator.

Validates:
1. Archive manifest (docs/images/web-assets/manifest.json):
   - Path uniqueness, relative-path safety (no traversal/escape), existence,
     exact raw byte size, and SHA-256.
   - `aliases` are informational only and never double-counted.
2. Usage classification (docs/images/web-assets/asset-usage.json):
   - 1-to-1 coverage of all archive paths with unique role in
     {master, reference, runtime, retired}.
3. First-scene runtime sub-manifest (docs/images/web-assets/first-scene-manifest.json):
   - Stable public IDs, source_path provenance, runtime_path byte size & SHA-256.
   - Prohibits master, reference/screenshot, or retired assets from entering first-scene.
   - Verifies fallback_id referential integrity and acyclicity.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import pathlib
import sys
from collections import Counter
from dataclasses import dataclass, field
from typing import Any

ALLOWED_ROLES = frozenset({"master", "reference", "runtime", "retired"})
FORBIDDEN_RUNTIME_SEGMENTS = ("/review/", "/evidence/", "mobile-preview", "viewport-", "board-")


@dataclass
class ValidationResult:
    errors: list[str] = field(default_factory=list)
    archive_count: int = 0
    archive_formats: dict[str, int] = field(default_factory=dict)
    archive_total_bytes: int = 0
    role_counts: dict[str, int] = field(default_factory=dict)
    first_scene_count: int = 0
    first_scene_total_bytes: int = 0

    @property
    def ok(self) -> bool:
        return len(self.errors) == 0


def _resolve_safe_relative_path(base_dir: pathlib.Path, rel_path: Any, label: str) -> tuple[pathlib.Path | None, str | None]:
    if not isinstance(rel_path, str) or not rel_path.strip():
        return None, f"{label}: path must be a non-empty string"
    if "\\" in rel_path:
        return None, f"{label}: path '{rel_path}' contains backslash"
    pure = pathlib.PurePosixPath(rel_path)
    if pure.is_absolute() or rel_path.startswith("/"):
        return None, f"{label}: path '{rel_path}' must be relative (escapes root)"
    if any(part == ".." for part in pure.parts):
        return None, f"{label}: path '{rel_path}' contains parent traversal '..'"

    base_resolved = base_dir.resolve()
    candidate = (base_dir / pathlib.Path(*pure.parts)).resolve()
    try:
        candidate.relative_to(base_resolved)
    except ValueError:
        return None, f"{label}: path '{rel_path}' resolves outside base directory"
    return candidate, None


def _sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def validate_archive(
    assets_root: pathlib.Path,
    manifest_path: pathlib.Path,
    result: ValidationResult,
) -> dict[str, dict[str, Any]]:
    """Validate manifest.json against raw bytes on disk. Returns path -> entry map."""
    if not manifest_path.is_file():
        result.errors.append(f"manifest: file not found at '{manifest_path}'")
        return {}

    try:
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        result.errors.append(f"manifest: failed to parse JSON '{manifest_path}': {exc}")
        return {}

    assets = manifest.get("assets")
    if not isinstance(assets, list):
        result.errors.append("manifest: top-level 'assets' must be a list")
        return {}

    seen: dict[str, dict[str, Any]] = {}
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
        seen[raw_path] = entry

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
    return seen


def validate_usage(
    usage_path: pathlib.Path,
    archive_map: dict[str, dict[str, Any]],
    result: ValidationResult,
) -> dict[str, str]:
    """Validate asset-usage.json 1-to-1 classification. Returns path -> role map."""
    if not usage_path.is_file():
        result.errors.append(f"usage: file not found at '{usage_path}'")
        return {}

    try:
        doc = json.loads(usage_path.read_text(encoding="utf-8"))
    except Exception as exc:  # noqa: BLE001
        result.errors.append(f"usage: failed to parse JSON '{usage_path}': {exc}")
        return {}

    entries = doc.get("entries")
    if not isinstance(entries, list):
        result.errors.append("usage: top-level 'entries' must be a list")
        return {}

    role_map: dict[str, str] = {}
    role_counter: Counter[str] = Counter()

    for idx, item in enumerate(entries):
        if not isinstance(item, dict):
            result.errors.append(f"usage: entries[{idx}] is not an object")
            continue
        p = item.get("path")
        role = item.get("role")
        if not isinstance(p, str) or not p:
            result.errors.append(f"usage: entries[{idx}] missing valid 'path'")
            continue
        if p in role_map:
            result.errors.append(f"usage: duplicate classification for '{p}'")
            continue
        if role not in ALLOWED_ROLES:
            result.errors.append(
                f"usage: invalid role '{role}' for '{p}' (allowed: {sorted(ALLOWED_ROLES)})"
            )
            continue
        if p not in archive_map:
            result.errors.append(f"usage: path '{p}' is not in archive manifest.json")
            continue
        role_map[p] = role
        role_counter[role] += 1

    unclassified = sorted(set(archive_map.keys()) - set(role_map.keys()))
    for p in unclassified:
        result.errors.append(f"usage: unclassified archive path '{p}'")

    result.role_counts = dict(sorted(role_counter.items()))
    return role_map


def validate_first_scene(
    assets_root: pathlib.Path,
    first_scene_path: pathlib.Path,
    archive_map: dict[str, dict[str, Any]],
    role_map: dict[str, str],
    result: ValidationResult,
) -> None:
    """Validate first-scene-manifest.json runtime separation and fallback graph."""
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

        for req_field in ("purpose", "source_path", "runtime_path", "dimensions", "bytes", "sha256"):
            if req_field not in item:
                result.errors.append(f"first-scene: '{asset_id}' missing required field '{req_field}'")

        source_path = item.get("source_path")
        _, src_err = _resolve_safe_relative_path(assets_root, source_path, f"first-scene[{asset_id}].source_path")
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

        # Enforce runtime-only boundary: no master, reference, or retired assets in first-scene
        if runtime_path in role_map:
            rt_role = role_map[runtime_path]
            if rt_role != "runtime":
                result.errors.append(
                    f"first-scene: '{asset_id}' runtime_path '{runtime_path}' has forbidden role '{rt_role}'"
                )
        else:
            # Derived artifact outside the 334 archive: reject review/screenshot paths
            padded = f"/{runtime_path}"
            if any(seg in padded for seg in FORBIDDEN_RUNTIME_SEGMENTS):
                result.errors.append(
                    f"first-scene: '{asset_id}' runtime_path '{runtime_path}' looks like a review/screenshot asset"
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

        total_bytes += len(data)

    # Validate fallback referential integrity and acyclicity
    for asset_id, item in by_id.items():
        fb = item.get("fallback_id")
        if fb is None:
            continue
        if not isinstance(fb, str) or fb not in by_id:
            result.errors.append(
                f"first-scene: '{asset_id}' has dangling fallback_id '{fb}'"
            )

    # Cycle detection (0=unvisited, 1=visiting, 2=visited)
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

    result.first_scene_count = len(by_id)
    result.first_scene_total_bytes = total_bytes


def run_validation(
    assets_root: pathlib.Path,
    manifest_path: pathlib.Path,
    usage_path: pathlib.Path | None = None,
    first_scene_path: pathlib.Path | None = None,
) -> ValidationResult:
    result = ValidationResult()
    archive_map = validate_archive(assets_root, manifest_path, result)
    role_map: dict[str, str] = {}
    if usage_path is not None:
        role_map = validate_usage(usage_path, archive_map, result)
    if first_scene_path is not None:
        validate_first_scene(assets_root, first_scene_path, archive_map, role_map, result)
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
                    "first_scene_count": result.first_scene_count,
                    "first_scene_total_bytes": result.first_scene_total_bytes,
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
            print(f"Usage roles: {role_str}")
        if result.first_scene_count:
            print(
                f"First-scene runtime: {result.first_scene_count} assets, "
                f"{result.first_scene_total_bytes:,} bytes"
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
