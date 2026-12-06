import json
from pathlib import Path
import tempfile
import unittest

from cargo_audio_helper import resolve_helper


class CargoAudioHelperTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        self.addCleanup(self.temp.cleanup)

    def make_helper(self, relative_path):
        helper = self.root / relative_path
        helper.parent.mkdir(parents=True, exist_ok=True)
        helper.write_text("#!/bin/sh\n")
        return helper

    def test_resolves_from_cargo_1_100_build_dir_env(self):
        helper = self.make_helper("target/build/moss-audio/unit-abc123/out/moss-audio-helper")
        lines = [
            "non-json log line\n",
            json.dumps(
                {
                    "reason": "build-script-executed",
                    "package_id": "registry+https://github.com/rust-lang/crates.io-index#libc@0.2.191",
                    "env": [],
                    "out_dir": str(self.root / "target/build/libc/unit-000/out"),
                }
            ),
            json.dumps(
                {
                    "reason": "build-script-executed",
                    "package_id": "path+file:///repo/crates/moss-audio#0.1.0",
                    "env": [["MOSS_AUDIO_HELPER_PATH", str(helper)]],
                    "out_dir": str(helper.parent),
                }
            ),
        ]
        self.assertEqual(resolve_helper(lines), helper)

    def test_resolves_from_legacy_layout_out_dir_fallback(self):
        helper = self.make_helper("target/release/build/moss-audio-deadbeef/out/moss-audio-helper")
        lines = [
            json.dumps(
                {
                    "reason": "build-script-executed",
                    "package_id": "path+file:///repo/crates/moss-audio#0.1.0",
                    "env": [],
                    "out_dir": str(helper.parent),
                }
            )
        ]
        self.assertEqual(resolve_helper(lines), helper)

    def test_raises_when_reported_helper_is_missing_on_disk(self):
        missing = self.root / "target/build/moss-audio/unit-abc123/out/moss-audio-helper"
        lines = [
            json.dumps(
                {
                    "reason": "build-script-executed",
                    "package_id": "path+file:///repo/crates/moss-audio#0.1.0",
                    "env": [["MOSS_AUDIO_HELPER_PATH", str(missing)]],
                    "out_dir": str(missing.parent),
                }
            )
        ]
        with self.assertRaisesRegex(FileNotFoundError, "moss-audio-helper"):
            resolve_helper(lines)

    def test_raises_when_no_moss_audio_message_is_present(self):
        with self.assertRaisesRegex(FileNotFoundError, "MOSS_AUDIO_HELPER_PATH"):
            resolve_helper([json.dumps({"reason": "build-finished", "success": True})])


if __name__ == "__main__":
    unittest.main()
