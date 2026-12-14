"""Run bounded batches to keep TypeScript memory usage independent of campaign size."""

import argparse
import collections
import concurrent.futures
import importlib
import json
import random
import tempfile
from pathlib import Path

import run

GENERATORS = ("deep_math", "collections_deep", "effects", "text_matrix", "equivalences")
SEEDS = (314159, 271828, 161803)


def batches(module, seed, count, size):
    rng = random.Random(f"{seed}/{module.__name__}")
    programs = iter(module.cases(rng, count))
    for start in range(0, count, size):
        yield [next(programs) for _ in range(min(count - start, size))]
    if next(programs, None) is not None:
        raise ValueError(f"{module.__name__}: too many programs")


def campaign(module, seed, args, pool):
    stats = collections.Counter()
    output = args.out / f"{module.__name__}-{seed}.jsonl"
    with output.open("w", encoding="utf-8") as log:
        for batch in batches(module, seed, args.count, args.batch):
            with tempfile.TemporaryDirectory() as tmp:
                expected = run.reference(batch, Path(tmp))
            if module.__name__ == "equivalences" and expected[::2] != expected[1::2]:
                raise ValueError("invalid metamorphic pair in reference")
            for row in pool.map(run.execute, zip(batch, expected)):
                row.update(seed=seed, index=sum(stats.values()))
                stats[row["kind"]] += 1
                print(json.dumps(row, sort_keys=True), file=log)
            log.flush()
            print(output.name, dict(stats), flush=True)
    return stats


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--count", type=int, default=2048)
    parser.add_argument("--jobs", type=int, default=4)
    parser.add_argument("--batch", type=int, default=1024)
    parser.add_argument("--seeds", nargs="+", type=int, default=SEEDS)
    parser.add_argument("--modules", nargs="+", choices=GENERATORS, default=GENERATORS)
    parser.add_argument("--out", type=Path, default=Path("target/audit"))
    args = parser.parse_args()
    if min(args.count, args.jobs, args.batch) < 1:
        parser.error("all sizes must be positive")
    if "equivalences" in args.modules and (args.count % 2 or args.batch % 2):
        parser.error("pair mode requires even batch and count")
    args.out.mkdir(parents=True, exist_ok=True)
    stats = collections.Counter()
    with concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        for module in args.modules:
            for seed in args.seeds:
                stats.update(campaign(importlib.import_module(module), seed, args, pool))
    print("Total", dict(stats))
    return int(sum(stats.values()) != stats["match"])


if __name__ == "__main__":
    raise SystemExit(main())
