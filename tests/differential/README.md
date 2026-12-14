# Differential tests

This is a strict, opt-in compiler audit. The regular CI gate runs the harness
unit tests, CLI contracts and fixed sandbox scenarios. A green gate does not
imply that the differential campaign passed.

Use Linux with the [sandbox prerequisites](../scenarios/README.md), Node.js
and tsc on PATH. The recorded campaign used Python 3.14.10, Node.js 26.15.0,
TypeScript 7.0.2, Bash 5.3.20, Bubblewrap 0.13.1 and Rust 1.99.0.
From the repository root run each command separately.

```sh
cargo build --locked
python3 tests/differential/test_runner.py
python3 tests/differential/run.py --seed 20261214 --count 2500
python3 tests/differential/run.py --seed 20261214 --pairs --count 512
```

The first campaign runs four generators with independent pseudorandom streams.
Each starts with fixed boundary probes, followed by bounded generated programs.
The second generates adjacent equivalent pairs and checks equality in Node
before comparing each member with Bash. Use an even count for pairs.
The default count is 64. Use --jobs 1 for serial execution, --out for another
log path. A repeated run replaces the selected log.

TypeScript checks each program inside its own function with strict checking,
ES2022 output and library checks skipped. The reference runs in a shared Node
process inside Bubblewrap. Numbered markers enforce one line per program.
The CLI compiles standalone sources on the host. Each generated script runs
in a fresh Bubblewrap namespace with the same limits as the scenario suite.
Use only reviewed generators. The reference assumes deterministic, terminating
programs with no external commands, imports, shared state or multiline output.

Exit 1 indicates at least one difference. Read target/differential.jsonl or
target/pairs.jsonl. Each record includes the original standalone source, seed,
zero-based index, generator family and expected output. A normal completion
also records actual streams and exit code. The categories are exclusive.

- match requires exact stdout, empty stderr and status zero.
- wrong means clean exit with incorrect stdout.
- diagnostic means exit zero with stderr, even if stdout also differs.
- runtime means nonzero exit from the generated program.
- rejected means an explicit compiler diagnostic. Unsupported features may be intentional.
- compiler_failure and timeout indicate unexpected failures.

Use the saved source to reproduce an individual result. For example, extract
the first double-negation witness after the 2500-per-generator campaign.

```sh
python3 -c 'import json,sys; print(next(r["source"] for r in map(json.loads,sys.stdin) if r["family"]=="numbers_double_negation"))' < target/differential.jsonl > target/witness.ts
target/debug/typebash build target/witness.ts
```

The suite intentionally preserves failing probes. Do not regenerate expected
outputs from the compiler under test. Where the language subset excludes
a construct, track a clear compile error separately from silent wrong output.

## Deep campaigns

The normal CI gate includes test_campaign.py and fix_checks.py. They check
generator structure and 18 independent contracts for the changes through
ba81244. The larger campaigns below are opt-in. Run the commands separately
from the repository root with the prerequisites above. A completed campaign
with any divergence returns 1, including a deliberate refusal. Investigate
exceptions, compiler failures and incomplete logs separately.

```sh
cargo build --locked
python3 tests/differential/fix_checks.py
python3 tests/differential/campaign.py --modules deep_math collections_deep effects equivalences --count 4096
python3 tests/differential/campaign.py --modules text_matrix --count 2048
python3 tests/differential/witnesses.py
```

By default each generator runs with seeds 314159, 271828 and 161803.
Use --seeds 314159 for a single seed. Each generator/seed gets its own
target/audit/GENERATOR-SEED.jsonl. Count is per generator per seed, including
both members of equivalent pairs. Choose even batch sizes for pairs. The
runner checks expected output in batches of 1024 and preserves the random
stream across batch boundaries. Logs contain sources and zero-based indices.
Re-running a generator replaces its selected logs. Use --out with a
different directory to retain earlier campaign results.

- deep_math builds nested numeric and boolean expressions, depth parameter
  6 through 14. Inputs keep intermediate results inside exact JS integers.
- collections_deep varies live iteration, reference identity, reassignments,
  slice, spread, pop, split, nested functions and argument order.
- effects traces calls and scalar state across loops, recursion, branches
  and assignments. Fixed probes precede generated cases.
- text_matrix processes 32 rows per program. It serializes every output as
  its length, a colon and the value. The comparison covers the entire line.
- equivalences runs adjacent pairs. A mismatch within a Node pair invalidates
  the generator and stops the run. Bash is checked against Node for both sides.
- witnesses.py repeats small reproductions three times each. It writes
  target/audit/witnesses.jsonl. Unicode examples need C.UTF-8. The astral
  character case exercises the documented UTF-16 difference.

These are deliberately uneven samples. Several families focus on a single
suspected failure mechanism. Counts describe the corpus, not deployed scripts.
The same small probes may occur across seeds. An accepted TypeScript program
can still exceed the documented TypeBash subset, particularly array aliasing.
