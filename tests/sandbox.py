"""Run generated Bash in a new Linux namespace per scenario."""

import json
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
CASES = ROOT / "tests/scenarios"
COMPILER = ROOT / "target/debug/typebash"


def namespace(script, work, case):
    cmd = ["bwrap", "--unshare-all", "--die-with-parent", "--new-session",
           "--clearenv", "--ro-bind", "/usr", "/usr", "--dev", "/dev"]
    for path in ("/bin", "/lib", "/lib64"):
        if Path(path).exists():
            cmd.extend(["--ro-bind", path, path])
    env = {"HOME": "/work", "PATH": "/usr/bin:/bin", "LC_ALL": "C"}
    for key, value in (env | case.get("env", {})).items():
        cmd.extend(["--setenv", key, value])
    return cmd + [
        "--ro-bind", script, "/case.sh", "--bind", work, "/work",
        "--remount-ro", "/", "--chdir", "/work",
    ]


def command(script, work, case):
    return namespace(script, work, case) + [
        "--",
        "prlimit", "--cpu=1", "--fsize=1048576", "--as=268435456", "--",
        "bash", "--noprofile", "--norc", "/case.sh", *case.get("args", []),
    ]


class Scenarios(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        tmp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(tmp.cleanup)
        cls.build_dir = Path(tmp.name)

    def run_case(self, script, case):
        allowed = {"name", "args", "stdin", "env", "before", "after", "exit", "stdout", "stderr"}
        self.assertFalse(case.keys() - allowed, "unknown scenario field")
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp) / "work"
            work.mkdir()
            for name, value in case.get("before", {}).items():
                self.assertEqual(Path(name).name, name)
                self.assertNotIn(name, ("", ".", ".."))
                (work / name).write_bytes(value.encode())

            with tempfile.TemporaryFile() as out, tempfile.TemporaryFile() as err:
                result = subprocess.run(
                    command(script, work, case), input=case.get("stdin", "").encode(),
                    stdout=out, stderr=err, timeout=2,
                )
                out.seek(0)
                err.seek(0)
                actual = (result.returncode, out.read(), err.read())
            self.assertEqual(actual, (case.get("exit", 0), case.get("stdout", "").encode(),
                                      case.get("stderr", "").encode()))
            expected = case.get("after", {})
            self.assertCountEqual([p.name for p in work.iterdir()], expected.keys())
            for path in work.iterdir():
                self.assertTrue(not path.is_symlink() and path.is_file(), path.name)
                self.assertEqual(path.read_bytes(), expected[path.name].encode(), path.name)

    def test_isolation(self):
        with tempfile.TemporaryDirectory() as tmp:
            script = Path(tmp) / "probe.sh"
            script.write_text(
                'set -eu\n'
                '[[ "$PWD" == /work && "$HOME" == /work ]]\n'
                '[[ ! -e /etc/passwd && ! -e /home && ! -w /usr ]]\n'
                '[[ ! -e /work/probe.sh && ! -w /case.sh ]]\n'
            )
            self.run_case(script, {"name": "isolation"})

    def test_pairs(self):
        names = {p.stem for p in CASES.glob("*.ts")}
        self.assertTrue(names)
        self.assertEqual(names, {p.stem for p in CASES.glob("*.json")})


def scenario_test(source, case):
    def test(self):
        script = self.build_dir / (source.stem + ".sh")
        if not script.exists():
            subprocess.run([COMPILER, "build", source, "-o", script], check=True, timeout=5)
        self.run_case(script, case)

    test.__doc__ = case["name"]
    return test


for source in sorted(CASES.glob("*.ts")):
    cases = json.loads(source.with_suffix(".json").read_text(encoding="utf-8"))
    if not isinstance(cases, list) or not cases:
        raise ValueError(f"{source}: expected a nonempty scenario list")
    for index, case in enumerate(cases, 1):
        setattr(Scenarios, f"test_{source.stem}_{index}", scenario_test(source, case))

if __name__ == "__main__":
    unittest.main(verbosity=2)
