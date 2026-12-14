"""One program checks 32 input rows with unambiguous length-framed output."""

import json

WIDTH = 32


def cases(rng, count):
    for i in range(count):
        family = ("replace", "radix", "pipeline", "offset")[i % 4]
        if family == "radix":
            radix = 2 + (i // 4) % 35
            digits = "0123456789abcdefghijklmnopqrstuvwxyz"[:radix]
            rows = []
            for _ in range(WIDTH):
                body = "".join(rng.choices(digits, k=rng.randint(1, 8)))
                if rng.getrandbits(1):
                    body = body.upper()
                prefix = rng.choice(("", "0x", "0X")) if radix == 16 else ""
                rows.append(rng.choice((" +", "-", "  ", "")) + prefix + body + "!")
            expr = f"String(parseInt(s, {radix}))"
        else:
            alphabet = "AAbbx?[]* .:/&$"
            rows = ["", "a", "AAA", "aabbaa"]
            for _ in range(WIDTH - len(rows)):
                rows.append("".join(rng.choices(alphabet, k=rng.randint(1, 12))))
            if family == "replace":
                pat = json.dumps(rng.choice(["", "A", "AA", "*", "?", "[", "$", " ", "a", "b"]))
                tokens = ("$$", "$&", "$`", "$'", "$1", "$", "x", "&", " ")
                rep = json.dumps("".join(rng.choices(tokens, k=rng.randint(1, 4))))
                method = rng.choice(("replaceAll", "replace"))
                expr = f"s.{method}({pat}, {rep})"
            elif family == "pipeline":
                sep = json.dumps(rng.choice(["", "b", "A", "AA", " ", "*", "?", "$"]))
                start, end = rng.sample(range(-10, 11), 2)
                expr = (f"s.trim().split({sep}).slice({start}, {end})"
                        '.join("_").toLowerCase().replaceAll("a", "A").repeat(2)')
            else:
                start, end = rng.sample(range(-15, 16), 2)
                expr = (f's.charAt({start}) + ":" + s.slice({start}, {end}) + ":" + '
                        f'String(s.indexOf(s.charAt({end})))')
        yield "matrix." + family, f"""function transform(s: string): string {{
    return {expr};
}}
const rows = {json.dumps(rows)};
let output = "";
for (const row of rows) {{
    const item = transform(row);
    output += String(item.length) + ":" + item;
}}
console.log(output);
"""
