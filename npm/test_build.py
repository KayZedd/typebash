#!/usr/bin/env python3
"""Tests for npm/build.py and the launcher. Needs node on PATH."""

import io
import json
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import build  # noqa: E402

VERSION = "1.2.3"
FAKE = b'#!/bin/sh\nprintf "args:%s\\n" "$*"\ncase "$1" in fail) exit 7;; term) kill -TERM $$;; esac\n'


def archive(path, name="typebash", data=FAKE):
    with tarfile.open(path, "w:gz") as tar:
        for member, content in [(name, data), ("LICENSE", b"x")]:
            info = tarfile.TarInfo(member)
            info.size = len(content)
            info.mode = 0o755
            tar.addfile(info, io.BytesIO(content))


class Build(unittest.TestCase):
    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp)
        self.archives = self.tmp / "archives"
        self.archives.mkdir()
        for target in build.TARGETS:
            archive(self.archives / f"typebash-v{VERSION}-{target}.tar.gz")
        self.out = self.tmp / "out"

    def manifest(self, name):
        return json.loads((self.out / name / "package.json").read_text())

    def test_packages(self):
        names = build.build(VERSION, self.archives, self.out)
        self.assertEqual(names[-1], "typebash", "the main package is published last")
        main = self.manifest("typebash")
        self.assertEqual(main["version"], VERSION)
        self.assertEqual(main["bin"], {"typebash": "bin/typebash.js"})
        self.assertEqual(main["optionalDependencies"], {n: VERSION for n in names[:-1]})
        self.assertEqual(sorted(names[:-1]), sorted(f"typebash-{o}-{c}" for o, c in build.TARGETS.values()))
        for name in names[:-1]:
            m = self.manifest(name)
            os_, cpu = name.split("-")[1:]
            self.assertEqual((m["os"], m["cpu"], m["version"]), ([os_], [cpu], VERSION))
            exe = self.out / name / "bin" / "typebash"
            self.assertEqual(exe.read_bytes(), FAKE)
            self.assertTrue(os.access(exe, os.X_OK))

    def test_types_are_a_module(self):
        build.build(VERSION, self.archives, self.out)
        types = (self.out / "typebash" / "index.d.ts").read_text()
        self.assertNotIn("declare module", types)
        self.assertNotIn("Copy this file", types)
        self.assertIn("\nexport function $(strings: TemplateStringsArray, ...values: Arg[]): string;\n", types)
        self.assertIn("\nexport const env: {\n", types)

    def test_missing_archive(self):
        next(self.archives.iterdir()).unlink()
        with self.assertRaises(FileNotFoundError):
            build.build(VERSION, self.archives, self.out)

    def test_archive_without_binary(self):
        archive(self.archives / f"typebash-v{VERSION}-x86_64-apple-darwin.tar.gz", name="other")
        with self.assertRaisesRegex(ValueError, "expected one typebash binary"):
            build.build(VERSION, self.archives, self.out)

    def test_bad_version(self):
        with self.assertRaisesRegex(ValueError, "not a version"):
            build.build("v1.2.3", self.archives, self.out)


class Launcher(unittest.TestCase):
    """Runs bin/typebash.js from an installed layout with node."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp)
        archives = self.tmp / "archives"
        archives.mkdir()
        for target in build.TARGETS:
            archive(archives / f"typebash-v{VERSION}-{target}.tar.gz")
        out = self.tmp / "out"
        build.build(VERSION, archives, out)
        self.modules = self.tmp / "node_modules"
        self.modules.mkdir()
        shutil.copytree(out / "typebash", self.modules / "typebash")
        self.platform = subprocess.run(
            ["node", "-p", "`typebash-${process.platform}-${process.arch}`"],
            capture_output=True, text=True, check=True,
        ).stdout.strip()
        if (out / self.platform).exists():
            shutil.copytree(out / self.platform, self.modules / self.platform)

    def run_launcher(self, *args):
        return subprocess.run(
            ["node", str(self.modules / "typebash" / "bin" / "typebash.js"), *args],
            capture_output=True, text=True,
        )

    def test_passes_arguments_and_status(self):
        if not (self.modules / self.platform).exists():
            self.skipTest(f"no package for {self.platform}")
        r = self.run_launcher("fail", "a b")
        self.assertEqual((r.returncode, r.stdout), (7, "args:fail a b\n"))
        r = self.run_launcher("ok")
        self.assertEqual((r.returncode, r.stdout), (0, "args:ok\n"))

    def test_passes_signal(self):
        if not (self.modules / self.platform).exists():
            self.skipTest(f"no package for {self.platform}")
        self.assertEqual(self.run_launcher("term").returncode, -15)

    def test_missing_platform_package(self):
        shutil.rmtree(self.modules / self.platform, ignore_errors=True)
        r = self.run_launcher("x")
        self.assertEqual(r.returncode, 1)
        self.assertIn(f"no binary for", r.stderr)
        self.assertIn("cargo install typebash", r.stderr)


if __name__ == "__main__":
    unittest.main()
