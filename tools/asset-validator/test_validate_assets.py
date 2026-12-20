#!/usr/bin/env python3
"""Unit and negative tests for tools/asset-validator/validate_assets.py (A0-2, A0-3, A0-4)."""

from __future__ import annotations

import hashlib
import json
import os
import pathlib
import shutil
import struct
import subprocess
import sys
import unittest

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
VALIDATOR = REPO_ROOT / "tools" / "asset-validator" / "validate_assets.py"
TEMP_ROOT = REPO_ROOT / "temp" / "asset-validator-tests"


def _make_png(width: int = 64, height: int = 64) -> bytes:
    """Create a minimal valid PNG header with IHDR chunk for dimension inspection."""
    ihdr_data = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + struct.pack(">I", len(ihdr_data)) + b"IHDR" + ihdr_data + b"\x00\x00\x00\x00"


def _write_asset(
    base: pathlib.Path,
    rel: str,
    content: bytes,
    fmt: str = "svg",
    width: int = 64,
    height: int = 64,
) -> dict:
    p = base / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(content)
    entry = {
        "path": rel,
        "format": fmt,
        "bytes": len(content),
        "sha256": hashlib.sha256(content).hexdigest(),
        "aliases": [f"Alias/{rel}"],
    }
    if fmt == "svg":
        entry["viewBox"] = "0 0 24 24"
    else:
        entry["width"] = width
        entry["height"] = height
        entry["alphaChannel"] = True
    return entry


class TestAssetValidator(unittest.TestCase):
    def setUp(self) -> None:
        TEMP_ROOT.mkdir(parents=True, exist_ok=True)
        self.case_dir = TEMP_ROOT / self._testMethodName
        if self.case_dir.exists():
            shutil.rmtree(self.case_dir)
        self.case_dir.mkdir(parents=True)

        a1 = _write_asset(self.case_dir, "icons/a.svg", b"<svg viewBox='0 0 24 24'/>\n", "svg")
        a2 = _write_asset(
            self.case_dir, "icons/fallback.svg", b"<svg viewBox='0 0 24 24'><circle/></svg>\n", "svg"
        )
        a3 = _write_asset(self.case_dir, "masters/hero.png", _make_png(1024, 1024), "png", 1024, 1024)

        # Registered derived runtime artifact outside the archive manifest
        derived_bytes = _make_png(128, 128)
        derived_path = self.case_dir / "derived/hero-128.png"
        derived_path.parent.mkdir(parents=True, exist_ok=True)
        derived_path.write_bytes(derived_bytes)
        self.derived_entry = {
            "path": "derived/hero-128.png",
            "source_path": "masters/hero.png",
            "format": "png",
            "dimensions": "128x128",
            "bytes": len(derived_bytes),
            "sha256": hashlib.sha256(derived_bytes).hexdigest(),
            "reason": "Downsampled 128px runtime avatar from master",
        }

        self.manifest = {"version": 1, "bundles": {}, "assets": [a1, a2, a3]}
        self.usage = {
            "version": 1,
            "entries": [
                {"path": "icons/a.svg", "role": "runtime", "reason": "icon"},
                {"path": "icons/fallback.svg", "role": "runtime", "reason": "fallback icon"},
                {"path": "masters/hero.png", "role": "master", "reason": "high-res master"},
            ],
            "derived_artifacts": [dict(self.derived_entry)],
        }
        self.first_scene = {
            "version": 1,
            "scene": "test",
            "assets": [
                {
                    "id": "icon.a",
                    "purpose": "test icon",
                    "source_path": "icons/a.svg",
                    "runtime_path": "icons/a.svg",
                    "format": "svg",
                    "dimensions": "0 0 24 24",
                    "bytes": a1["bytes"],
                    "sha256": a1["sha256"],
                    "visibility": "always",
                    "load_timing": "eager",
                    "fallback_id": "icon.fallback",
                },
                {
                    "id": "avatar.hero",
                    "purpose": "hero derived avatar",
                    "source_path": "masters/hero.png",
                    "runtime_path": "derived/hero-128.png",
                    "format": "png",
                    "dimensions": "128x128",
                    "bytes": self.derived_entry["bytes"],
                    "sha256": self.derived_entry["sha256"],
                    "visibility": "always",
                    "load_timing": "eager",
                    "fallback_id": "icon.fallback",
                },
                {
                    "id": "icon.fallback",
                    "purpose": "fallback icon",
                    "source_path": "icons/fallback.svg",
                    "runtime_path": "icons/fallback.svg",
                    "format": "svg",
                    "dimensions": "0 0 24 24",
                    "bytes": a2["bytes"],
                    "sha256": a2["sha256"],
                    "visibility": "always",
                    "load_timing": "on_fallback",
                    "fallback_id": None,
                },
            ],
        }
        self._flush()

    def tearDown(self) -> None:
        if self.case_dir.exists():
            shutil.rmtree(self.case_dir)

    def _flush(self) -> None:
        (self.case_dir / "manifest.json").write_text(
            json.dumps(self.manifest, indent=2) + "\n", encoding="utf-8"
        )
        (self.case_dir / "asset-usage.json").write_text(
            json.dumps(self.usage, indent=2) + "\n", encoding="utf-8"
        )
        (self.case_dir / "first-scene-manifest.json").write_text(
            json.dumps(self.first_scene, indent=2) + "\n", encoding="utf-8"
        )

    def _run_cli(self, *extra: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [sys.executable, str(VALIDATOR), "--assets-root", str(self.case_dir), *extra],
            capture_output=True,
            text=True,
            check=False,
        )

    def test_valid_fixture_passes(self) -> None:
        proc = self._run_cli()
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        self.assertIn("STATUS: PASS", proc.stdout)

    def test_single_byte_flip_fails(self) -> None:
        target = self.case_dir / "icons/a.svg"
        raw = bytearray(target.read_bytes())
        raw[0] ^= 0x01
        target.write_bytes(bytes(raw))
        proc = self._run_cli("--archive-only")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("icons/a.svg", proc.stdout)
        self.assertIn("sha256 mismatch", proc.stdout)

    def test_missing_file_fails(self) -> None:
        (self.case_dir / "icons/a.svg").unlink()
        proc = self._run_cli("--archive-only")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("missing file 'icons/a.svg'", proc.stdout)

    def test_duplicate_path_fails(self) -> None:
        self.manifest["assets"].append(dict(self.manifest["assets"][0]))
        self._flush()
        proc = self._run_cli("--archive-only")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("duplicate path 'icons/a.svg'", proc.stdout)

    def test_path_traversal_fails(self) -> None:
        self.manifest["assets"].append(
            {
                "path": "../outside.svg",
                "format": "svg",
                "bytes": 1,
                "sha256": "0" * 64,
            }
        )
        self._flush()
        proc = self._run_cli("--archive-only")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("../outside.svg", proc.stdout)
        self.assertIn("parent traversal", proc.stdout)

    def test_master_in_first_scene_fails(self) -> None:
        hero = self.manifest["assets"][2]
        self.first_scene["assets"].append(
            {
                "id": "bad.master",
                "purpose": "master leaked",
                "source_path": "masters/hero.png",
                "runtime_path": "masters/hero.png",
                "format": "png",
                "dimensions": "1024x1024",
                "bytes": hero["bytes"],
                "sha256": hero["sha256"],
                "visibility": "always",
                "load_timing": "eager",
                "fallback_id": None,
            }
        )
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("forbidden role 'master'", proc.stdout)

    def test_dangling_and_cyclic_fallback_fails(self) -> None:
        self.first_scene["assets"][0]["fallback_id"] = "nonexistent.id"
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("dangling fallback_id 'nonexistent.id'", proc.stdout)

        # Now create a cycle: icon.a -> icon.fallback -> icon.a
        self.first_scene["assets"][0]["fallback_id"] = "icon.fallback"
        self.first_scene["assets"][2]["fallback_id"] = "icon.a"
        self._flush()
        proc2 = self._run_cli()
        self.assertNotEqual(proc2.returncode, 0)
        self.assertIn("cyclic fallback detected", proc2.stdout)

    def test_path_alias_dot_slash_and_double_slash_fails(self) -> None:
        # 1) Archive duplicate via './' prefix
        dup = dict(self.manifest["assets"][0])
        dup["path"] = "./icons/a.svg"
        self.manifest["assets"].append(dup)
        self._flush()
        proc = self._run_cli("--archive-only")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("./icons/a.svg", proc.stdout)
        self.assertIn("not a canonical", proc.stdout)

        # 2) First-scene master bypass via './' prefix
        self.manifest["assets"].pop()
        hero = self.manifest["assets"][2]
        self.first_scene["assets"][1].update(
            {
                "runtime_path": "./masters/hero.png",
                "dimensions": "1024x1024",
                "bytes": hero["bytes"],
                "sha256": hero["sha256"],
            }
        )
        self._flush()
        proc2 = self._run_cli()
        self.assertNotEqual(proc2.returncode, 0)
        self.assertIn("./masters/hero.png", proc2.stdout)
        self.assertIn("not a canonical", proc2.stdout)

        # 3) Repeated separator '//'
        self.first_scene["assets"][1]["runtime_path"] = "masters//hero.png"
        self._flush()
        proc3 = self._run_cli()
        self.assertNotEqual(proc3.returncode, 0)
        self.assertIn("masters//hero.png", proc3.stdout)
        self.assertIn("repeated separator", proc3.stdout)

    def test_symlink_alias_to_master_and_archive_dup_fails(self) -> None:
        link_path = self.case_dir / "derived/symlink-master.png"
        os.symlink(self.case_dir / "masters/hero.png", link_path)
        hero = self.manifest["assets"][2]

        # 1) Symlink in archive duplicates resolved target
        self.manifest["assets"].append(
            {
                "path": "derived/symlink-master.png",
                "format": "png",
                "bytes": hero["bytes"],
                "sha256": hero["sha256"],
            }
        )
        self._flush()
        proc = self._run_cli("--archive-only")
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("duplicate resolved path", proc.stdout)
        self.assertIn("masters/hero.png", proc.stdout)

        # 2) Symlink in first-scene resolves to master and is blocked
        self.manifest["assets"].pop()
        self.first_scene["assets"][1].update(
            {
                "runtime_path": "derived/symlink-master.png",
                "dimensions": "1024x1024",
                "bytes": hero["bytes"],
                "sha256": hero["sha256"],
            }
        )
        self._flush()
        proc2 = self._run_cli()
        self.assertNotEqual(proc2.returncode, 0)
        self.assertIn("forbidden role 'master'", proc2.stdout)

    def test_non_image_file_in_first_scene_fails(self) -> None:
        readme_bytes = b"# Not an image\n"
        readme_path = self.case_dir / "derived/README.md"
        readme_path.write_bytes(readme_bytes)
        self.usage["derived_artifacts"].append(
            {
                "path": "derived/README.md",
                "source_path": "masters/hero.png",
                "format": "png",
                "dimensions": "128x128",
                "bytes": len(readme_bytes),
                "sha256": hashlib.sha256(readme_bytes).hexdigest(),
                "reason": "malicious non-image entry",
            }
        )
        self.first_scene["assets"][1].update(
            {
                "runtime_path": "derived/README.md",
                "bytes": len(readme_bytes),
                "sha256": hashlib.sha256(readme_bytes).hexdigest(),
            }
        )
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("derived/README.md", proc.stdout)
        self.assertIn("non-image text file", proc.stdout)

    def test_unregistered_derived_artifact_fails(self) -> None:
        extra_bytes = _make_png(128, 128)
        extra_path = self.case_dir / "derived/unregistered-128.png"
        extra_path.write_bytes(extra_bytes)
        self.first_scene["assets"][1].update(
            {
                "runtime_path": "derived/unregistered-128.png",
                "bytes": len(extra_bytes),
                "sha256": hashlib.sha256(extra_bytes).hexdigest(),
            }
        )
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("derived/unregistered-128.png", proc.stdout)
        self.assertIn("not an archive runtime asset or registered derived artifact", proc.stdout)

    def test_format_mismatch_fails(self) -> None:
        self.first_scene["assets"][1]["format"] = "svg"
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("format mismatch", proc.stdout)
        self.assertIn("declared 'svg', actual 'png'", proc.stdout)

    def test_dimensions_mismatch_fails(self) -> None:
        self.first_scene["assets"][1]["dimensions"] = "1x1"
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("dimensions mismatch", proc.stdout)
        self.assertIn("declared '1x1', actual '128x128'", proc.stdout)

    def test_empty_purpose_fails(self) -> None:
        self.first_scene["assets"][1]["purpose"] = "   "
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("non-empty 'purpose'", proc.stdout)

    def test_missing_fallback_id_key_fails(self) -> None:
        del self.first_scene["assets"][1]["fallback_id"]
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("missing required field 'fallback_id'", proc.stdout)

    def test_after_identification_visibility_rules(self) -> None:
        # after_identification with eager load_timing or missing unidentified_fallback_id must fail
        self.first_scene["assets"][1]["visibility"] = "after_identification"
        self.first_scene["assets"][1]["load_timing"] = "eager"
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("must use load_timing 'on_identification'", proc.stdout)
        self.assertIn("requires 'unidentified_fallback_id'", proc.stdout)

        # Fixing both passes
        self.first_scene["assets"][1]["load_timing"] = "on_identification"
        self.first_scene["assets"][1]["unidentified_fallback_id"] = "icon.fallback"
        self._flush()
        proc2 = self._run_cli()
        self.assertEqual(proc2.returncode, 0, proc2.stdout + proc2.stderr)

    def test_unidentified_fallback_cycle_fails(self) -> None:
        # Unidentified chain: avatar.hero (after_identification) -> icon.fallback -> avatar.hero
        self.first_scene["assets"][1]["visibility"] = "after_identification"
        self.first_scene["assets"][1]["load_timing"] = "on_identification"
        self.first_scene["assets"][1]["unidentified_fallback_id"] = "icon.fallback"
        self.first_scene["assets"][2]["fallback_id"] = "avatar.hero"
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("avatar.hero", proc.stdout)
        self.assertIn("icon.fallback", proc.stdout)
        self.assertIn("cyclic unidentified fallback detected", proc.stdout)

    def test_unidentified_fallback_on_identification_timing_fails(self) -> None:
        # Placeholder keeps visibility='always' but delays load_timing to 'on_identification'
        self.first_scene["assets"][1]["visibility"] = "after_identification"
        self.first_scene["assets"][1]["load_timing"] = "on_identification"
        self.first_scene["assets"][1]["unidentified_fallback_id"] = "icon.fallback"
        self.first_scene["assets"][2]["visibility"] = "always"
        self.first_scene["assets"][2]["load_timing"] = "on_identification"
        self._flush()
        proc = self._run_cli()
        self.assertNotEqual(proc.returncode, 0)
        self.assertIn("avatar.hero", proc.stdout)
        self.assertIn("icon.fallback", proc.stdout)
        self.assertIn("on_identification", proc.stdout)

    def test_non_string_enum_returns_json_error(self) -> None:
        self.first_scene["assets"][0]["load_timing"] = ["eager"]
        self._flush()
        proc = self._run_cli("--json")
        self.assertNotEqual(proc.returncode, 0)
        data = json.loads(proc.stdout)
        self.assertFalse(data["ok"])
        joined = "\n".join(data["errors"])
        self.assertIn("icon.a", joined)
        self.assertIn("load_timing", joined)

    def test_real_archive_passes(self) -> None:
        proc = subprocess.run(
            [sys.executable, str(VALIDATOR), "--json"],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(proc.returncode, 0, proc.stdout + proc.stderr)
        data = json.loads(proc.stdout)
        self.assertTrue(data["ok"])
        self.assertEqual(data["archive_count"], 334)
        self.assertEqual(data["archive_formats"], {"png": 155, "svg": 156, "webp": 23})
        self.assertEqual(data["archive_total_bytes"], 220616458)
        self.assertEqual(data["derived_count"], 4)
        self.assertEqual(data["first_scene_count"], 23)
        self.assertEqual(data["first_scene_total_bytes"], 1953631)


if __name__ == "__main__":
    unittest.main()
