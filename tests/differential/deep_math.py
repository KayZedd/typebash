"""Generate typed, linear-size expression trees with one deep branch."""

HELPER = """function blend(a: number, b: number): number {
    return a < b ? Math.max(-a, b) : Math.min(a, -b);
}
"""


def number(rng, depth):
    # Every layer increases max(7, abs(value)) by a factor of at most 7.
    # Including a final compound multiplication, the bound is 7**16 < 2**53.
    expr = rng.choice("xyz")
    for _ in range(depth):
        atom = rng.choice("xyz")
        divisor = rng.choice((-7, -3, -1, 1, 2, 5))
        expr = rng.choice((
            f"({atom} - {expr})",
            f"({expr} + {atom})",
            f"({expr} * {atom})",
            f"({expr} % {divisor})",
            f"Math.trunc({expr} / {divisor})",
            f"Math.abs({expr})",
            f"Math.min(x, {expr}, -z)",
            f"Math.max({expr}, {atom})",
            f"(-{expr})",
            f"blend({expr}, {atom})",
            f"blend({atom}, {expr})",
            f"(x < y ? {expr} : {atom})",
            f"(z !== y ? {atom} : {expr})",
            f"(({expr} % 7) ** 2)",
        ))
    return expr


def predicate(rng, depth):
    expr = "(x <= y)"
    for _ in range(depth):
        op = rng.choice(("&&", "||", "===", "!=="))
        comparison = rng.choice(("<", ">", "===", "!==", "<=", ">="))
        rhs = f"({number(rng, 1)} {comparison} z)"
        left, right = (expr, rhs) if rng.getrandbits(1) else (rhs, expr)
        expr = f"({left} {op} {right})"
        if rng.getrandbits(1):
            expr = f"(!{expr})"
    return expr


def cases(rng, count):
    for i in range(count):
        declarations = " ".join(f"let {n} = {rng.randint(-7, 7)};" for n in "xyz")
        depth = rng.randint(6, 14)
        family = ("expression", "assignment", "boolean", "branch", "call")[i % 5]
        prefix = ""
        if family == "boolean":
            result = predicate(rng, depth)
        elif family == "branch":
            condition = predicate(rng, depth)
            result = f"{condition} ? {number(rng, 3)} : {number(rng, 3)}"
        elif family == "call":
            result = f"blend({number(rng, depth - 1)}, {number(rng, 3)})"
        elif family == "assignment":
            op = rng.choice(("+=", "-=", "*="))
            prefix = f"x {op} {number(rng, depth)};\n"
            result = "x"
        else:
            result = number(rng, depth)
        body = f"{declarations}\n{prefix}console.log(String({result}));"
        yield "deep_math." + family, (HELPER if "blend(" in body else "") + body
