"""Exercise the installer with a tiny local CPU runtime archive."""

import errno
import hashlib
import io
import os
from pathlib import Path
import runpy
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch


class RuntimeSetup(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.output = Path(directory.name)
        script = runpy.run_path(".github/scripts/onnxruntime.py")
        self.install = script["main"]
        version = script["VERSION"]
        target = "x86_64-unknown-linux-gnu"
        root = f"onnxruntime-linux-x64-{version}"
        buffer = io.BytesIO()
        with tarfile.open(fileobj=buffer, mode="w:gz") as archive:
            for name, data in [
                (f"lib/libonnxruntime.so.{version}", b"x" * 8192),
                ("LICENSE", b"license"),
                ("ThirdPartyNotices.txt", b"notices"),
            ]:
                entry = tarfile.TarInfo(f"{root}/{name}")
                entry.size = len(data)
                archive.addfile(entry, io.BytesIO(data))
        self.data = buffer.getvalue()
        script["ARTIFACTS"][target] = ("linux-x64", "tgz", len(self.data), hashlib.sha256(self.data).hexdigest())
        self.argv = ["onnxruntime.py", "--target", target, "--output", str(self.output)]

    def run_setup(self):
        with (patch.object(sys, "argv", self.argv), patch.dict(os.environ, GITHUB_ENV=""),
              patch("urllib.request.urlopen", return_value=io.BytesIO(self.data))):
            self.install()

    def test_verified_runtime_is_installed(self):
        self.run_setup()
        self.assertEqual((self.output / "libonnxruntime.so").read_bytes(), b"x" * 8192)

    def check_repeat_setup(self, limit):
        import resource
        import signal

        self.run_setup()
        before = {p.name: p.read_bytes() for p in self.output.iterdir()}
        limits = resource.getrlimit(resource.RLIMIT_FSIZE)
        previous = signal.signal(signal.SIGXFSZ, signal.SIG_IGN)
        try:
            resource.setrlimit(resource.RLIMIT_FSIZE, (limit, limits[1]))
            try:
                self.run_setup()
            except OSError as error:
                self.assertEqual(error.errno, errno.EFBIG)
        finally:
            resource.setrlimit(resource.RLIMIT_FSIZE, limits)
            signal.signal(signal.SIGXFSZ, previous)
        self.assertEqual({p.name: p.read_bytes() for p in self.output.iterdir()}, before)

    @unittest.skipUnless(os.name == "posix", "requires POSIX file size limits")
    def test_short_archive_write_preserves_existing_cache(self):
        self.check_repeat_setup(len(self.data) // 2)

    @unittest.skipUnless(os.name == "posix", "requires POSIX file size limits")
    def test_short_library_write_preserves_existing_install(self):
        self.check_repeat_setup(4096)
