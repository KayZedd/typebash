"""Equivalent TypeScript program pairs. The runner checks equality in Node first."""

import json


def pair(rng, mode):
    a, b, c = rng.sample(range(1, 200), 3)
    decl = f"const xs = [{a}, {b}];\n"
    if mode == "read":
        prefix = decl + f"function edit(): number {{ xs[0] = {c}; return 1; }}\n"
        return prefix, "console.log(xs[0], edit());", "console.log((xs)[0], edit());"
    if mode == "snapshot":
        return decl, ("const n = xs.length; const tail = xs.pop();\n"
                      "console.log(n, tail, xs.join());"), "console.log(xs.length, xs.pop(), xs.join());"
    if mode == "index":
        prefix = decl + f"let i = 0; function edit(): number {{ i = 1; return {c}; }}\n"
        end = " = edit(); console.log(xs.join());"
        return prefix, "const slot = i; xs[slot]" + end, "xs[i]" + end
    if mode == "loop":
        end = f""") {{
    seen.push(x);
    if (seen.length === 1) xs[1] = {c};
}}
console.log(seen.join());"""
        prefix = decl + "const seen: number[] = [];\nfor (const x of "
        return prefix, "xs" + end, "xs.length ? xs : []" + end
    if mode == "copy":
        return decl, "console.log([...xs].join());", "console.log(xs.slice().join());"
    if mode == "identity":
        prefix = f"let x = {a}; let y = {b}; let z = {c};\n"
        expr = "Math.min(x, Math.abs(y - z))"
        return prefix, f"console.log({expr});", f"console.log(-(-({expr})));"
    if mode == "radix":
        n = rng.randint(1, 9999999)
        return "", f"console.log({n});", f'console.log(parseInt("0X{n:X}", 16));'
    if mode == "split":
        s = json.dumps("".join(rng.choices("abbc", k=rng.randint(3, 25))))
        prefix = f"const text = {s};\n"
        return prefix, 'console.log(text.split("b").join("xx"));', 'console.log(text.replaceAll("b", "xx"));'
    if mode == "param":
        prefix = decl + f"function edit(): void {{ xs[1] = {c}; }}\n"
        return prefix, "edit(); console.log(xs[1]);", (
            "function read(v: number[]): number { edit(); return v[1]; }\nconsole.log(read(xs));")
    if mode == "slice":
        prefix = decl + f"function edit(): number {{ xs[1] = {c}; return 0; }}\n"
        return prefix, "const i = edit(); console.log(xs.slice(i).join());", (
            "console.log(xs.slice(edit()).join());")
    if mode == "coercion":
        prefix = f"let x = {a}; let y = {b}; let z = {c};\n"
        return prefix, 'console.log(x < y && z > y ? "a" : "b");', (
            'console.log(!(x >= y || z <= y) ? "a" : "b");')
    prefix = f"let n = {a}; function inc(): number {{ n += {b}; return n; }}\n"
    return prefix, "const v = n; console.log(v + inc());", "console.log(n + inc());"


def cases(rng, count):
    modes = ("read", "snapshot", "index", "loop", "copy", "identity",
             "radix", "split", "param", "slice", "coercion", "scalar")
    for i in range(count // 2):
        mode = modes[i % len(modes)]
        prefix, left, right = pair(rng, mode)
        yield "pair." + mode + ".0", prefix + left
        yield "pair." + mode + ".1", prefix + right
