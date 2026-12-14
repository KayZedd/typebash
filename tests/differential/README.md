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
