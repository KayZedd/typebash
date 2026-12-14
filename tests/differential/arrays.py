"""Dense random arrays and targeted probes for array iteration and index semantics."""

import json


PROBES = (
    ("array_iter_append", """const xs = [1];
let sum = 0;
for (const x of xs) {
    sum += x;
    if (xs.length === 1) xs.push(2);
}
console.log(sum);"""),
    ("array_iter_replace", """const xs = [1, 2];
let sum = 0;
for (const x of xs) {
    xs[1] = 3;
    sum += x;
}
console.log(sum);"""),
    ("array_iter_pop", """const xs = [1, 2];
let sum = 0;
for (const x of xs) {
    if (xs.length > 1) xs.pop();
    sum += x;
}
console.log(sum);"""),
    ("array_sparse_write", """const xs = [1];
xs[2] = 3;
console.log(xs.length, xs.join("|"));"""),
    ("array_negative_write", """const xs = [1];
xs[-1] = 2;
console.log(xs[0]);"""),
    ("array_empty_pop", """const xs: number[] = [];
xs.pop();
console.log(xs.length);"""),
    ("array_self_spread", """let xs = [1, 2];
xs = [...xs, ...xs];
console.log(xs.join());"""),
    ("array_push_result", """const xs = [1];
console.log(xs.push(2));"""),
    ("array_rebind", """let xs = [1, 2];
let sum = 0;
for (const x of xs) {
    xs = [3];
    sum += x;
}
console.log(sum);"""),
)


def cases(rng, count):
    for i in range(count):
        if i < len(PROBES):
            family, source = PROBES[i]
            yield family, source + "\n"
            continue

        size = rng.randrange(9)
        values = [rng.randint(-30, 30) for _ in range(size)]
        xs = json.dumps(values)
        a, b = (rng.randint(-size - 3, size + 3) for _ in range(2))
        kind = (i - len(PROBES)) % 5
        if kind == 0:
            yield "array_slice", f"""const xs: number[] = {xs};
const ys = xs.slice({a}, {b});
console.log(ys.length, ys.join("::"), xs.slice({b}).join());
"""
        elif kind == 1:
            yield "array_mutate", f"""const xs: number[] = {xs};
xs.push({a}, {b});
xs[{rng.randrange(size + 2)}] += {rng.randint(-5, 5)};
const last = xs.pop();
console.log(last, xs.length, xs.join("|"));
"""
        elif kind == 2:
            yield "array_return", f"""function select(xs: number[], flag: boolean): number[] {{
    return flag ? [...xs, {a}] : xs.slice({b});
}}
const xs: number[] = {xs};
const ys = select(xs, xs.length > {rng.randrange(8)});
ys.push({b});
console.log(xs.join(), ys.join(), select(ys, false).join());
"""
        elif kind == 3:
            words = ("", " ", "two words", "a", "aa", "0", "*", "?", "[ab]", "x:y", "-n")
            strings = json.dumps(rng.choices(words, k=size))
            key = json.dumps(rng.choice(words))
            sep = json.dumps(rng.choice(words))
            yield "array_search", f"""const xs: string[] = {strings};
console.log(xs.includes({key}), xs.indexOf({key}), xs.join({sep}));
"""
        else:
            yield "array_copy", f"""let xs: number[] = {xs};
const ys = [...xs];
xs = [...xs.slice({a}), {b}, ...xs.slice(0, {a})];
ys.push({a});
console.log(xs.join(), ys.join());
"""
