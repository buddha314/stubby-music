#!/usr/bin/env python3
"""Checks for our LOD authoring policy (jackdaw_lods.py), not Jackdaw's LOD implementation.
Self-contained: a model's import settings and a policy, written here."""
import copy
import json
from pathlib import Path
import struct
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import jackdaw_lods as lods  # noqa: E402

# A model's import settings as Jackdaw writes them, with two hand-made levels.
META = """(
    meta_format_version: "1.0",
    asset: Load(
        loader: "jackdaw_scene_types::model_import::ModelLoader",
        settings: (
            lod: Some((
                version: 1,
                source: NodeSuffixes,
                size: 0.5,
                fade: Snap,
                levels: [
                    (
                        show: Nodes([
                            "crate_LOD0",
                        ]),
                        screen_height: 0.5,
                    ),
                    (
                        show: Nodes([
                            "crate_LOD1",
                        ]),
                        screen_height: 0.1,
                    ),
                ],
            )),
        ),
    ),
)"""

POLICY = {
    "reference_vertical_fov_degrees": 45.0,
    "crossfade_fraction": 0.12,
    "families": [{"models": "props/crate/*.glb", "handover_metres": [20.0], "cull_metres": 90.0}],
    "generate": {"props/barrel/barrel.glb": 3},
}


def glb(node_names):
    """A minimal binary glTF holding only nodes with these names."""
    body = json.dumps({"nodes": [{"name": n} for n in node_names]}).encode()
    body += b" " * (-len(body) % 4)
    chunk = struct.pack("<I", len(body)) + b"JSON" + body
    return b"glTF" + struct.pack("<II", 2, 12 + len(chunk)) + chunk


class Tuning(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for target, value in (("MODELS", self.root), ("POLICY_PATH", self.root / "policy.json")):
            patcher = patch.object(lods, target, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        (self.root / "policy.json").write_text(json.dumps(POLICY))
        self.meta = self.root / "props/crate/crate.glb.meta"
        self.meta.parent.mkdir(parents=True)
        self.meta.write_text(META)
        self.policy = lods.tuning_policy()

    def test_switch_points_follow_the_policy_and_reapply_identically(self):
        heights = lods.set_switch_points(self.meta, self.policy)
        first = self.meta.read_text()
        self.assertEqual(len(heights), 2)
        self.assertGreater(heights[0], heights[1], "nearer handover, larger on screen")
        self.assertIn("fade: CrossFade(width: 0.12),", first)
        lods.set_switch_points(self.meta, self.policy)
        self.assertEqual(first, self.meta.read_text())
        self.assertIn("crate_LOD0", first)
        self.assertIn("crate_LOD1", first)

    def test_bad_distance_order_fails_without_writing(self):
        policy = copy.deepcopy(self.policy)
        policy["families"][0]["cull_metres"] = 5.0
        with self.assertRaisesRegex(ValueError, "increase strictly"):
            lods.set_switch_points(self.meta, policy)
        self.assertEqual(META, self.meta.read_text())

    def test_new_unconfigured_model_is_not_silently_skipped(self):
        other = self.root / "other.glb.meta"
        other.write_text(META)
        with self.assertRaisesRegex(ValueError, "expected one tuning policy"):
            lods.tuned_meta(other, self.policy)

    def test_the_plan_imports_hand_made_levels_and_generates_listed_ones(self):
        (self.root / "props/crate/crate.glb").write_bytes(glb(["crate_LOD0", "crate_LOD1"]))
        (self.root / "props/barrel").mkdir(parents=True)
        (self.root / "props/barrel/barrel.glb").write_bytes(glb(["barrel"]))
        (self.root / "props/rock.glb").write_bytes(glb(["rock"]))
        jobs = {path: op for path, op, _ in lods.plan()}
        self.assertEqual(jobs, {"props/crate/crate.glb": "model.lod.import",
                                "props/barrel/barrel.glb": "model.lod.generate"})

    def test_no_policy_means_nothing_to_do(self):
        (self.root / "policy.json").unlink()
        self.assertEqual(lods.tuning_policy()["families"], [])
        self.assertEqual(lods.plan(), [])


if __name__ == "__main__":
    unittest.main()
