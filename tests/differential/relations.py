"""Equivalent pairs. Both members must produce identical results in Node."""

def cases(rng, count):
    for i in range(0, count, 2):
        x, y = rng.sample(range(1, 50), 2)
        variant = (i // 2) % 8
        if variant in (0, 1):
            name = "alias_parentheses" if variant == 0 else "alias_conditional"
            template = f"""function identity(xs: number[]): number[] {{ return EXPR; }}
const a = [{x}];
const b = identity(a);
b.push({y});
console.log(a.length, b.length);"""
            pair = ("xs", "(xs)" if variant == 0 else "xs.length ? xs : []")
        elif variant == 2:
            name = "negation_identity"
            template = f"let n = {x}; console.log(EXPR, n);"
            pair = ("n", "-(-n)")
        elif variant == 3:
            name = "dead_branch"
            template = f"""let n = {x};
function add(): number {{ n += {y}; return n; }}
const value = EXPR;
console.log(value, n);"""
            pair = ("n", "n > 0 ? n : add()")
        elif variant == 4:
            name = "char_boundary"
            template = f'const text = "abc{x}"; console.log(EXPR);'
            pair = ('""', f'text.charAt(-{x % 3 + 1})')
        elif variant == 5:
            name = "array_read"
            template = f"const xs = [{x}, {y}]; console.log(EXPR);"
            pair = ("xs[1]", "xs.slice(-1)[0]")
        elif variant == 6:
            name = "literal_replacement"
            template = f'const text = "a{x}a{y}"; console.log(EXPR);'
            pair = ("text", 'text.replaceAll("a", "$&")')
        else:
            name = "mixed_default"
            template = f'let n = {x}; console.log(EXPR);'
            pair = ('n ? n : "empty"', 'n || "empty"')
        for side, expr in enumerate(pair):
            if i + side < count:
                yield f"{name}.{side}", template.replace("EXPR", expr)
