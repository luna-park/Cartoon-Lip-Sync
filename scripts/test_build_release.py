"""Run with python -B scripts/test_build_release.py. No build or real release required."""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import build_release as release


class CandidateTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.archive = Path(tmp.name) / "CartoonLipSync-1.0-win64.zip"
        self.revision = dict(commit="a" * 40, dirty=False)
        self.content = dict.fromkeys([release.APP, "ffmpeg.exe", *release.CRT_FILES, "DirectML.dll",
                                      "README.txt", "README.ru.txt", "licenses/license-coverage.json"], b"ok")
        self.manifest = dict(version="1.0", git=self.revision, platform=release.TARGET,
                             embedded_models={}, files={k: hashlib.sha256(v).hexdigest()
                                                        for k, v in self.content.items()})

    def pack(self):
        with zipfile.ZipFile(self.archive, "w") as z:
            for name, data in self.content.items():
                z.writestr(name, data)
            z.writestr("manifest.json", json.dumps(self.manifest))
        self.archive.with_suffix(".zip.sha256").write_text(
            f"{release.digest(self.archive)}  {self.archive.name}\n", encoding="ascii")

    def check(self, branch="main", dirty=False):
        with patch.object(release, "MODELS", {}), patch.object(release, "check_windowed"):
            return release.check_candidate(self.archive, "1.0", dict(self.revision, dirty=dirty), branch)

    def test_repeat_and_reject_bad_checksum(self):
        self.pack()
        self.assertEqual(self.check(), self.check())
        self.archive.write_bytes(b"corrupt")
        with self.assertRaisesRegex(ValueError, "checksum"):
            self.check()

    def test_checkout(self):
        for branch, dirty in [("main", True), ("feature", False)]:
            with self.assertRaisesRegex(ValueError, "clean main"):
                self.check(branch, dirty)

    def test_metadata(self):
        for key, value in [("version", "2.0"), ("git", dict(self.revision, dirty=True)),
                           ("git", dict(self.revision, commit="b" * 40))]:
            with patch.dict(self.manifest, {key: value}):
                self.pack()
                with self.assertRaisesRegex(ValueError, "metadata"):
                    self.check()

    def test_payload(self):
        self.content["ffmpeg.exe"] = b"changed"
        self.pack()
        with self.assertRaisesRegex(ValueError, "invalid archive entry"):
            self.check()

    def test_path(self):
        data = str(Path.home()).encode("utf-16le")
        self.content[release.APP] = data
        self.manifest["files"][release.APP] = hashlib.sha256(data).hexdigest()
        self.pack()
        with self.assertRaisesRegex(ValueError, "Local"):
            self.check()


if __name__ == "__main__":
    unittest.main()
