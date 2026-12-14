"""Small independent probes, with repeat verification in fresh shells."""

import json
import tempfile
from pathlib import Path

import effects
import run


def examples():
    yield from effects.PROBES
    yield "nonnull_return", """function same(v: number[]): number[] { return v!; }
const a = [1]; const b = same(a); b.push(2); console.log(a.length);"""
    yield "nonnull_conditional", """function same(v: number[]): number[] { return v.length ? (v!) : []; }
const a = [1]; const b = same(a); b.push(2); console.log(a.length);"""
    yield "nonnull_loop", """const a = [1, 2]; let s = 0;
for (const x of a!) { a[1] = 4; s += x; } console.log(s);"""
    yield "ternary_loop", """const a = [1, 2]; let s = 0;
for (const x of a.length ? a : []) { a[1] = 4; s += x; } console.log(s);"""
    yield "parameter_copy", """const a = [1];
function read(v: number[]): number { a[0] = 2; return v[0]; }
console.log(read(a));"""
    yield "spread_pop", """const a = [1, 2];
const b = [...a, a.pop()!, ...a]; console.log(b.join());"""
    yield "method_rebind", """let a = [1, 2];
function sep(): string { a = [3]; return ","; }
console.log(a.join(sep()));"""
    yield "compound_index", """let i = 0; const a = [1, 4];
function inc(): number { i++; return 2; }
a[i] += inc(); console.log(a.join());"""
    yield "index_after_push", """const a = [1];
function grow(): number { a.push(2); return 1; }
console.log(a[grow()]);"""
    yield "old_length", """const a = [1];
function edit(): number { a.push(2); return 0; }
console.log((a).length, edit());"""
    yield "ordinary_rebind", """let a = [1, 2]; let s = 0;
for (const x of a) { a = [7]; s += x; } console.log(s);"""
    yield "recursive_scalar", """let n = 1;
function inc(k: number): number { if (k === 0) { n++; return n; } return n + inc(k - 1); }
console.log(n, inc(4), n);"""
    yield "empty_string", 'console.log("".replaceAll("", "x"), "".split("").length);'
    yield "unicode_polish", 'console.log("Zażółć".length, "Łódź".toUpperCase());'
    yield "unicode_case", 'console.log("straße".toUpperCase());'
    yield "unicode_whitespace", r'console.log("⁞" + "\u00a0ok\u00a0".trim() + "⁞");'
    yield "unicode_astral", 'console.log("a😀".length);'


def main():
    batch = list(examples())
    with tempfile.TemporaryDirectory() as tmp:
        expected = run.reference(batch, Path(tmp))
    directory = Path("target/audit")
    directory.mkdir(parents=True, exist_ok=True)
    failed = False
    with (directory / "witnesses.jsonl").open("w", encoding="utf-8") as log:
        for index, item in enumerate(zip(batch, expected)):
            locale = "C.UTF-8" if item[0][0].startswith("unicode_") else "C"
            row = run.execute(item, locale=locale)
            for _ in range(2):
                if row != run.execute(item, locale=locale):
                    raise RuntimeError(f"unstable result for {item[0][0]}")
            print(json.dumps(dict(row, index=index, locale=locale), sort_keys=True), file=log)
            print(row["family"], row["kind"], repr(row["expected"]), repr(row.get("stdout")))
            failed |= row["kind"] != "match"
    return int(failed)


if __name__ == "__main__":
    raise SystemExit(main())
