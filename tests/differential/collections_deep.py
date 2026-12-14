"""Generate bounded array programs stressing identity and evaluation order."""

import json


def iteration(rng, mode, values, n):
    # At most one edit, including through the recursive helper. Keep an
    # independent visit limit even when compiling against a broken iterator.
    change = rng.choice((f"xs.push({n});", f"xs[1] = {n};", "xs.pop();"))
    source = "xs"
    helper = ""
    if mode == "recursive":
        helper = f"""function edit(depth: number): void {{
    if (depth > 0) edit(depth - 1);
    else {{ {change} }}
}}
"""
        change = f"edit({rng.randint(1, 4)});"
    elif mode == "rebind":
        change = f"xs = [...xs.slice(1), {n}];"
    elif mode == "nonnull":
        source = "xs!"
    elif mode == "copy":
        source = "xs.length > 1 ? [...xs] : xs.slice()"
    return f"""let xs = {values};
{helper}const seen: number[] = [];
for (const item of {source}) {{
    seen.push(item);
    if (seen.length === 1) {{ {change} }}
    if (seen.length > 10) break;
}}
console.log(seen.join(), xs.join());
"""


def cases(rng, count):
    modes = ("recursive", "rebind", "nonnull", "copy", "live", "alias", "argument",
             "assignment", "push", "lookup", "pop", "spread", "strings", "nested")
    for index in range(count):
        mode = modes[index % len(modes)]
        nums = [rng.randint(-90, 90) for _ in range(rng.randint(2, 7))]
        values = json.dumps(nums)
        n = rng.randint(101, 190)
        pos = rng.randrange(len(nums))
        if mode in ("recursive", "rebind", "nonnull", "copy", "live"):
            code = iteration(rng, mode, values, n)
        elif mode == "alias":
            # The parameter is read-only. A different function changes the
            # same object through its global variable after parameter binding.
            code = f"""const xs = {values};
function edit(): void {{ xs[{pos}] = {n}; }}
function observe(items: number[]): string {{
    edit();
    return items.join();
}}
console.log(observe(xs), xs.join());
"""
        elif mode in ("argument", "assignment", "push"):
            operation = {
                "argument": """function combine(items: number[], x: number): string {
    return items.join() + ":" + String(x);
}
console.log(combine(xs, renew()), xs.join());""",
                "assignment": f"xs[{pos}] = renew();\nconsole.log(xs.join());",
                "push": "xs.push(renew());\nconsole.log(xs.join());",
            }[mode]
            code = f"""let xs = {values};
function renew(): number {{
    xs = [{n}, {n + 1}];
    return {n + 2};
}}
{operation}
"""
        elif mode == "lookup":
            code = f"""const xs = {values};
function edit(): number {{
    xs[{pos}] = {n};
    return {pos};
}}
console.log(xs[edit()], xs.join());
"""
        elif mode == "pop":
            code = f"""const xs = {values};
console.log(xs.length, xs.pop(), xs.length, xs.pop(), xs.length);
"""
        elif mode == "spread":
            code = f"""const xs = {values};
const ys = [...xs, xs.pop()!, ...xs];
console.log(ys.join(), xs.join());
"""
        elif mode == "strings":
            words = ("", " ", "two words", "*", "x:y", "abc", "A", "+", "9", "x,y")
            initial = json.dumps(rng.choices(words, k=len(nums)))
            sep = json.dumps(rng.choice((":", ",", "x", " ", "A", "+")))
            code = f"""const xs = {initial};
function splitPart(parts: string[], sep: string): string[] {{
    return parts.join(sep).toUpperCase().split(sep);
}}
const ys = splitPart(splitPart(xs.slice({pos}), {sep}), ",");
console.log(ys.length, ys.join("|"), ys.indexOf(""), ys.includes("A"));
"""
        else:
            code = f"""const xs = {values};
function weave(a: number[], b: number[], flag: boolean): number[] {{
    return flag ? [...a, ...b.slice(1)] : [...b, ...a.slice(-2)];
}}
const ys = weave(weave(xs, [{n}], xs[{pos}] > 0),
    weave(xs.slice({pos}), xs, xs.length > 3), xs[0] < 0);
console.log(ys.join(), ys.length);
"""
        yield "collections_" + mode, code
