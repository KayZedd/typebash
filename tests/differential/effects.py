"""Call ordering, observable side effects and live versus captured array reads."""


PROBES = (
    ("effect_target", """let i = 0;
const xs = [4, 5];
function advance(): number { i++; return 9; }
xs[i] = advance();
console.log(xs.join());"""),
    ("effect_subscript", """const xs = [1];
function index(): number { xs[0] = 4; return 0; }
console.log(xs[index()]);"""),
    ("effect_pop", "const xs = [1, 2]; console.log(xs.length, xs.pop(), xs.length);"),
    ("effect_pop_read", "const xs = [1, 2]; console.log(xs[1], xs.pop());"),
    ("effect_parentheses", """const xs = [1];
function edit(): number { xs[0] = 4; return 2; }
console.log((xs)[0], edit());"""),
    ("effect_rebind_write", """let xs = [1];
function swap(): number { xs = [3]; return 7; }
xs[0] = swap();
console.log(xs.join());"""),
    ("effect_rebind_push", """let xs = [1];
function swap(): number { xs = [3]; return 7; }
xs.push(swap());
console.log(xs.join());"""),
    ("effect_rebind_argument", """let xs = [1];
function swap(): number { xs = [3]; return 7; }
function first(a: number[], b: number): number { return a[0]; }
console.log(first(xs, swap()));"""),
)


def _expression(rng, depth):
    """Integer expression with bounded call tree and observable evaluation order."""
    if depth == 0:
        return rng.choice(("state", "n", f"step({rng.randint(1, 9)})"))
    left = _expression(rng, depth - 1)
    right = _expression(rng, depth - 1)
    op = rng.choice(("+", "-", "&&", "||", "?:", "call"))
    if op == "?:":
        return f"(step({rng.randint(1, 9)}) % 2 === 0 ? {left} : {right})"
    if op == "call":
        return f"combine({left}, {right})"
    return f"({left} {op} {right})"


def _programs(rng):
    yield from PROBES
    while True:
        start, delta = rng.randint(-20, 20), rng.randint(1, 9)
        limit = rng.randint(1, 5)
        # Each step records its argument and changes a global visible to siblings.
        prefix = f"""let state = {start};
let trace = "";
function step(tag: number): number {{
    trace += String(tag);
    state += {delta};
    return state;
}}
function combine(a: number, b: number): number {{ return a - b; }}
"""
        expr = _expression(rng, 3)
        yield "effect_tree", prefix + f"""const n = {limit};
const value = {expr};
console.log(value, state, trace);"""

        expr = _expression(rng, 2)
        yield "effect_recursive", prefix + f"""function descend(n: number): number {{
    if (n === 0) return step(0);
    const saved = state;
    return (n % 2 === 0 ? saved : step(n)) + descend(n - 1) - {expr};
}}
const value = descend({limit});
console.log(value, state, trace);"""

        a, b = rng.sample(range(1, 10), 2)
        op = rng.choice(("&&", "||"))
        expr = _expression(rng, 2)
        yield "effect_loop", prefix + f"""let value = 0;
let n = 0;
while (n < {limit} && step({a}) < {start + delta * limit + 1}) {{
    n++;
    if (n === {limit} {op} step({b}) % 2 === 0) continue;
    value += {expr};
}}
console.log(value, state, trace);"""

        expr = _expression(rng, 2)
        yield "effect_nested", prefix + f"""const n = {limit};
const value = step({a}) > 0
    ? (step({b}) % 2 === 0 ? {expr} : state)
    : (state < 0 ? step({b}) : step({a}));
console.log(value, state, trace);"""

        # Both candidate slots exist even after the right operand changes i.
        op = rng.choice(("=", "+=", "-=", "*="))
        yield "effect_target", f"""let i = {a % 2};
const xs = [{start}, {delta}];
function advance(): number {{ i = 1 - i; return {b}; }}
xs[i] {op} advance();
console.log(xs.join(), i);"""

        yield "effect_subscript", f"""const xs = [{start}, {delta}];
function index(k: number): number {{ xs[k] += {b}; return k; }}
console.log(xs[index({a % 2})], xs.join());"""

        read = rng.choice(("xs.length", "xs[2]", "xs[1]"))
        yield "effect_pop", f"""const xs = [{start}, {delta}, {a}];
console.log({read}, xs.pop(), xs.length, xs.pop(), xs.join());"""


def cases(rng, count):
    programs = _programs(rng)
    for _ in range(count):
        yield next(programs)
