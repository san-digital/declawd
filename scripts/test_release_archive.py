#!/usr/bin/env python3
import os
from pathlib import Path
import stat
import subprocess
import sys
import tarfile
import tempfile
import unittest

import release_archive

SCRIPT = Path(release_archive.__file__)


class ReleaseArchiveTest(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.stage = self.root / "stage"
        self.stage.mkdir()
        (self.stage / "declawd").write_bytes(b"program")
        (self.stage / "NOTICE").write_bytes(b"notice\n")

    def pack(self, name):
        archive = self.root / name
        subprocess.run(
            [sys.executable, SCRIPT, self.stage, "--output", archive], check=True, capture_output=True
        )
        return archive

    def test_entries_are_root_files_with_the_commit_time(self):
        with tarfile.open(self.pack("first.tar.gz")) as archive:
            entries = [
                (entry.name, entry.isreg(), entry.mode, entry.uid, entry.gid, entry.uname, entry.gname, entry.mtime)
                for entry in archive
            ]
        owner = (0, 0, "root", "root", release_archive.git_epoch())
        self.assertEqual(entries, [
            ("./NOTICE", True, 0o644, *owner),
            ("./declawd", True, 0o755, *owner),
        ])

    def test_unpacking_keeps_the_mode_of_the_folder(self):
        folder = self.root / "unpacked"
        folder.mkdir()
        folder.chmod(0o700)
        subprocess.run(["tar", "-xzf", self.pack("first.tar.gz"), "-C", folder], check=True)
        self.assertEqual(stat.S_IMODE(folder.stat().st_mode), 0o700)
        self.assertEqual((folder / "NOTICE").read_bytes(), b"notice\n")
        self.assertTrue(os.access(folder / "declawd", os.X_OK))

    def test_the_same_files_give_the_same_bytes(self):
        first, second = (self.pack(name).read_bytes() for name in ("first.tar.gz", "second.tar.gz"))
        self.assertEqual(first, second)
        # Both archives are made within a second, so this checks the time in the gzip header on its own.
        self.assertEqual(int.from_bytes(first[4:8], "little"), release_archive.git_epoch())


if __name__ == "__main__":
    unittest.main()
