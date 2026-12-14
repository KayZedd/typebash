"""Small exact integers. Keep intermediate values within JS's safe range."""


PROBES = (
    ("double_negation", "let x = 2; console.log(-(-x), x);"),
    ("zero_string", "console.log(String(-0));"),
    ("implicit_radix", 'console.log(parseInt("0xF"));'),
    ("binary_string", 'console.log(Number("0b10"));'),
    ("exponent_string", 'console.log(Number("1e2"));'),
    ("decimal_radix", 'console.log(parseInt("0xF", 10));'),
    ("signed_decimal", 'console.log(Number("  +0008 "), parseInt(" -09px", 10));'),
    ("empty_number", 'console.log(Number(""), Number("  "));'),
    ("safe_limit", "console.log(9007199254740991 - 9007199254740990);"),
    ("power_grouping", "console.log((2 ** 3) ** 2, 2 ** (3 ** 2));"),
    ("truthiness", "let x = 0; console.log(x || 9, x && 9, !x);"),
    ("remainder", "console.log(-7 % 3, 7 % -3, Math.trunc(-7 / 3));"),
)


def expression(rng, depth):
    # At most eight leaves of absolute value <= 31. No division in this tree.
    if not depth or rng.randrange(5) == 0:
        return rng.choice(["x", "y", "z", str(rng.randint(-31, 31))])
    left = expression(rng, depth - 1)
    right = expression(rng, depth - 1)
    op = rng.choice(["+", "-", "*", "min", "max", "abs"])
    if op in ("min", "max"):
        return f"Math.{op}({left}, {right})"
    if op == "abs":
        return f"Math.abs({left})"
    return f"({left} {op} {right})"


def cases(rng, count):
    for index in range(count):
        if index < len(PROBES):
            family, source = PROBES[index]
        else:
            x, y, z = [rng.randint(-31, 31) for _ in range(3)]
            declarations = f"let x = {x}; let y = {y or 1}; let z = {z};"
            # String normalizes -0 for comparisons with integer-only Bash.
            options = (
                ("precedence", expression(rng, 3)),
                ("division", "Math.trunc((x - z) / y) + (x % y) * z"),
                ("boolean", "!(x > y && z <= y) === (x !== z || y < x)"),
                ("ternary", "(x < y ? x : z) * (y < z ? y : x)"),
                ("fallback", "(x && z) || (y && x)"),
                ("power", f"(-x) ** {rng.randrange(6)} + y * z"),
                ("decimal", f'Number(" {x:+05d} ") + parseInt("{z:04d}kg", 10)'),
                ("roundtrip", "Number(String(x * y - z))"),
                ("extrema", "Math.max(x, y, z) - Math.min(x, y, z)"),
            )
            family, body = options[(index - len(PROBES)) % len(options)]
            source = f"{declarations} console.log(String({body}));"
        yield "numbers_" + family, source
