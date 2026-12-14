"""Reproducible differential tests for the pure TypeScript subset."""

import argparse
import collections
import concurrent.futures
import json
import random
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import arrays
import control
import integers
import strings
import relations

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import sandbox


def reference(batch, root):
    """One checked function scope per program. No shell extensions in this corpus."""
    (root / "empty").mkdir()
    src = root / "oracle.ts"
    src.write_text("".join(f"function test{i}() {{\n{code}\n}}\nconsole.log(\"@{i}\"); test{i}();\n"
                           for i, (_, code) in enumerate(batch)), encoding="utf-8")
    subprocess.run(["tsc", "--strict", "--skipLibCheck", "--target", "es2022",
                    "--typeRoots", root / "empty", "--noEmitOnError", src],
                   check=True, cwd=root, timeout=90)
    node = shutil.which("node")
    if not node:
        raise RuntimeError("node missing")
    cmd = sandbox.namespace(src.with_suffix(".js"), root / "empty", {})
    cmd[1:1] = ["--ro-bind", node, "/node"]
    cmd.extend(["--", "/node", "--input-type=commonjs", "-"])
    output = subprocess.run(cmd, input=src.with_suffix(".js").read_bytes(), capture_output=True, timeout=15)
    if output.returncode:
        raise RuntimeError(output.stderr)
    lines = output.stdout.split(b"\n")
    markers = [f"@{i}".encode() for i in range(len(batch))]
    if lines[:-1:2] != markers or len(lines) != 2 * len(batch) + 1 or lines[-1] or output.stderr:
        raise ValueError(f"expected exactly one line per program: {output.stderr!r}")
    return [line + b"\n" for line in lines[1:-1:2]]


def classify(result, expected):
    if result.returncode:
        return "runtime"
    if result.stderr:
        return "diagnostic"
    return "match" if result.stdout == expected else "wrong"


def execute(item, *, locale="C"):
    (family, source), expected = item
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        src = root / "probe.ts"
        src.write_text(source, encoding="utf-8")
        script = root / "probe.sh"
        work = root / "work"
        work.mkdir()
        record = dict(family=family, source=source, expected=expected.decode())
        try:
            result = subprocess.run([sandbox.COMPILER, "build", src, "-o", script],
                                    capture_output=True, timeout=3)
            if result.returncode:
                kind = "rejected" if result.returncode == 2 and b"error:" in result.stderr else "compiler_failure"
            else:
                result = subprocess.run(sandbox.command(script, work, {"env": {"LC_ALL": locale}}),
                                        input=b"", capture_output=True, timeout=3)
                if result.stderr.startswith((b"bwrap:", b"prlimit:")):
                    raise RuntimeError(result.stderr)
                kind = classify(result, expected)
                if any(work.iterdir()):
                    raise RuntimeError("pure program produced files")
        except subprocess.TimeoutExpired:
            return dict(record, kind="timeout")
        return dict(record, kind=kind, exit=result.returncode,
                    stdout=result.stdout.decode(errors="backslashreplace"),
                    stderr=result.stderr.decode(errors="backslashreplace").replace(str(root), "."))


def corpus(seed, count, paired=False):
    modules = (relations,) if paired else (arrays, control, integers, strings)
    for module in modules:
        rng = random.Random(f"{seed}/{module.__name__}")
        programs = list(module.cases(rng, count))
        if len(programs) != count:
            raise ValueError(module.__name__)
        yield from programs


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--seed", type=int, default=20261214)
    parser.add_argument("--count", type=int, default=64, help="programs per generator")
    parser.add_argument("--pairs", action="store_true", help="run equivalent pairs only")
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--out", type=Path, help="JSONL log path")
    args = parser.parse_args()
    if args.out is None:
        args.out = Path("target/pairs.jsonl" if args.pairs else "target/differential.jsonl")
    if args.count < 1:
        parser.error("count must be positive")
    if args.pairs and args.count % 2:
        parser.error("--pairs requires an even count")
    batch = list(corpus(args.seed, args.count, args.pairs))
    with tempfile.TemporaryDirectory() as tmp:
        expected = reference(batch, Path(tmp))
    if args.pairs and expected[::2] != expected[1::2]:
        raise ValueError("invalid metamorphic pair: results differ in Node")
    args.out.parent.mkdir(parents=True, exist_ok=True)
    stats = collections.Counter()
    with args.out.open("w", encoding="utf-8") as log, concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        for index, row in enumerate(pool.map(execute, zip(batch, expected))):
            stats[row["kind"]] += 1
            print(json.dumps(dict(row, index=index, seed=args.seed), sort_keys=True), file=log)
    print(f"{len(batch)} programs, {len({code for _, code in batch})} distinct sources, {dict(stats)}")
    return int(stats["match"] != len(batch))


if __name__ == "__main__":
    sys.exit(main())
