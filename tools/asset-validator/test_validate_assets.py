#!/usr/bin/env python3
"""Unit and negative tests for tools/asset-validator/validate_assets.py (A0-2, A0-3, A0-4)."""

from __future__ import annotations

import hashlib
import json
import pathlib
import shutil
import subprocess
import sys
import unittest

REPO_ROOT = pathlib.Path(__file__).resolve().parents[2]
VALIDATOR = REPO_ROOT / "tools" / "asset-validator" / "validate_assets.py"
TEMP_ROOT = REPO_ROOT / "temp" / "asset-validator-tests"


def _write_asset(base: pathlib.Path, rel: str, content: bytes, fmt: str = "svg") -> dict:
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
        entry["width"] = 64
        entry["height"] = 64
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
        a2 = _write_asset(self.case_dir, "icons/fallback.svg", b"<svg viewBox='0 0 24 24'><circle/></svg>\n", "svg")
        a3 = _write_asset(self.case_dir, "masters/hero.png", b"\x89PNG\r\n\x1a\nMASTER", "png")

        self.manifest = {"version": 1, "bundles": {}, "assets": [a1, a2, a3]}
        self.usage = {
            "version": 1,
            "entries": [
                {"path": "icons/a.svg", "role": "runtime", "reason": "icon"},
                {"path": "icons/fallback.svg", "role": "runtime", "reason": "fallback icon"},
                {"path": "masters/hero.png", "role": "master", "reason": "high-res master"},
            ],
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
                "dimensions": "64x64",
                "bytes": hero["bytes"],
                "sha256": hero["sha256"],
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
        self.first_scene["assets"][1]["fallback_id"] = "icon.a"
        self._flush()
        proc2 = self._run_cli()
        self.assertNotEqual(proc2.returncode, 0)
        self.assertIn("cyclic fallback detected", proc2.stdout)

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


if __name__ == "__main__":
    unittest.main()
