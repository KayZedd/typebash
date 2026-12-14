"""Generate short, single-line ASCII results independent of locale and UTF-16."""

import json


def cases(rng, count):
    probes = [
        ("charAt.negative", '"a".charAt(-1)'),
        ("replace.empty", '"a".replace("", "x")'),
        ("replaceAll.empty", '"a".replaceAll("", "x")'),
        ("replace.token", '"a".replace("a", "$&")'),
        ("replaceAll.token", '"aa".replaceAll("a", "$$")'),
        ("replace.prefix", '"ab".replace("b", "$`")'),
        ("replace.suffix", '"ab".replace("a", "$\\u0027")'),
        ("charAt.end", '"a".charAt(1)'),
        ("split.empty", '"".split("").length'),
        ("split.overlap", '"aaaaa".split("aa").join(":")'),
        ("indexOf.empty", '"abc".indexOf("")'),
        ("trim.controls", '"\\r\\t a \\n".trim()'),
    ]
    for family, expr in probes[:count]:
        yield family, f"console.log({expr});"
    for _ in range(count - len(probes)):
        raw = "".join(rng.choices("abAB_ *?[]:/&", k=rng.randrange(15)))
        part = rng.choice(["", "*", "?", "[", "a", "ab", raw[:2], raw[-1:]])
        repl = rng.choice(["", "X", "&", "$$", "$&", "$'", "$`", "a/b"])
        s, p, r = map(json.dumps, (raw, part, repl))
        i, j = rng.sample(range(-16, 17), 2)
        method = rng.choice(["charAt", "replace", "replaceAll", "slice", "split", "indexOf",
                             "startsWith", "endsWith", "includes", "repeat", "trim"])
        family = method
        args = p
        tail = ""
        if method == "charAt":
            args = str(i)
            if i < 0:
                family += ".negative"
        elif method.startswith("replace"):
            args = f"{p}, {r}"
            if not part:
                family += ".empty"
            elif repl.startswith("$"):
                family += ".token"
        elif method == "slice":
            args = f"{i}, {j}"
        elif method == "split":
            tail = '.join("|")'
        elif method == "repeat":
            args = str(abs(i))
        elif method == "trim":
            args = ""
            tail = ".toLowerCase().toUpperCase()"
        yield family, f"console.log({s}.{method}({args}){tail});"
