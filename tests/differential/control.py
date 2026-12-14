"""Bounded control-flow programs. Each source writes a single result line."""


def _parameter(width, first, last, array=False):
    params = [f"p{i}: number" for i in range(1, width)]
    params.append(f"p{width}: number" + ("[]" if array else ""))
    args = [str(first)] * (width - 1) + [f"[{last}]" if array else str(last)]
    result = f"p{width}" + ("[0]" if array else "")
    return (f"function pick({', '.join(params)}): number {{ return {result}; }}\n"
            f"console.log(pick({', '.join(args)}));")


def _programs(rng):
    # Fixed witnesses cover discontinuities that small random programs rarely hit.
    yield "mixed_logic", "const flag = true; console.log(flag && 7);"
    yield "live_iteration", """const xs = [1];
let n = 0;
for (const x of xs) {
    n++;
    if (n === 1) xs.push(2);
}
console.log(n);"""
    yield "parameter", _parameter(10, 2, 7)
    yield "array_parameter", _parameter(10, 2, 7, True)
    for op in ("||=", "**=", "&&=", ">>>="):
        yield "for_assignment", f"""let n = 2;
for (let i = 0; i < 1; i++, n {op} 3) {{}}
console.log(n);"""

    while True:
        # Keep the branch indicator independent of the value. Evaluating a
        # skipped branch or evaluating a branch twice changes the trace.
        a, b, c = (rng.choice(("true", "false")) for _ in range(3))
        left, right = (rng.choice(("&&", "||")) for _ in range(2))
        yield "logical_trace", f"""let trace = "";
function mark(label: string, value: boolean): boolean {{
    trace += label;
    return value;
}}
const result = (mark("a", {a}) {left} mark("b", {b})) {right} mark("c", {c});
console.log(result, trace);"""

        start, stop, step = rng.randint(-6, 2), rng.randint(0, 9), rng.randint(1, 4)
        skip, limit = rng.randint(-3, 5), rng.randint(1, 8)
        yield "nested_loops", f"""let total = 0;
for (let i = {start}; i < {stop}; i += {step}) {{
    if (i === {skip}) continue;
    for (let j = 0; j < {limit}; j++) {{
        if (j === i) break;
        total += i - j;
    }}
}}
console.log(total);"""

        yield "while_call", f"""let checks = 0;
function more(n: number): boolean {{
    checks++;
    return n < {stop};
}}
let pos = {start};
while (more(pos)) {{
    pos += {step};
    if (checks > 20) break;
}}
console.log(pos, checks);"""

        depth, base = rng.randint(0, 7), rng.randint(1, 5)
        yield "recursive_locals", f"""function fold(n: number): number {{
    if (n < 1) return {base};
    const saved = n * {step};
    return fold(n - 1) + saved;
}}
console.log(fold({depth}));"""

        yield "branch_return", f"""let calls = 0;
function record(n: number): number {{
    calls++;
    return n;
}}
function choose(n: number): number {{
    if (n < 0) return record(-n);
    return n === 0 ? record({step}) : record(n + {base});
}}
const value = choose({start});
console.log(value, calls);"""

        yield "mixed_logic", f"""const n = {start};
const s = "{'x' if b == 'true' else ''}";
console.log(n {left} s, s {right} n);"""

        yield "live_iteration", f"""const xs = [{start}, {stop}];
let seen = "";
for (const x of xs) {{
    seen += String(x);
    xs[1] = {limit};
}}
console.log(seen);"""

        width = rng.choice((1, 8, 9, 10, 11, 12))
        yield "parameter", _parameter(width, base, stop, rng.choice((True, False)))


def cases(rng, count):
    programs = _programs(rng)
    for _ in range(count):
        family, source = next(programs)
        yield family, source + "\n"
