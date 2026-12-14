"""Independent executable contracts for the changes through ba81244."""

import string
import subprocess
import unittest

import run


class FixChecks(unittest.TestCase):
    def output(self, source, expected):
        row = run.execute(((self.id(), source), expected.encode()))
        self.assertEqual(row["kind"], "match", row)

    def stops(self, statement, diagnostic):
        source = f'console.log("start");\n{statement}\nconsole.log("end");'
        row = run.execute(((self.id(), source), b"start\n"))
        self.assertEqual(row["kind"], "runtime", row)
        self.assertEqual((row["exit"], row["stdout"]), (1, "start\n"), row)
        if diagnostic == "unbound variable":
            # Bash embeds its generated line number and subscript in the message.
            self.assertIn(diagnostic, row["stderr"], row)
        else:
            self.assertEqual(row["stderr"], diagnostic, row)

    def rejects(self, source, diagnostic):
        result = subprocess.run(
            [run.sandbox.COMPILER, "build", "-"], input=source, text=True,
            capture_output=True, timeout=3,
        )
        self.assertEqual((result.returncode, result.stdout), (2, ""), source)
        self.assertIn("error:", result.stderr)
        self.assertIn(diagnostic, result.stderr)

    def test_reads_before_nested_writes(self):
        self.output("""
let score = 7;
function bump(): number { score += 2; return 3; }
function relay(): number { return bump(); }
console.log(score * relay() + score);
score *= relay();
console.log(score);
""", "30\n27\n")

    def test_capture_spaces(self):
        self.output(r"""
import { $ } from "typebash";
const person = "Rita Lane";
const greeting = $`printf '[%s]' "$(printf 'hi %s' ${person})"`;
console.log(greeting);
""", "[hi Rita Lane]\n")

    def test_capture_stops(self):
        self.stops('import { $ } from "typebash";\nconst result = $`false; printf done`;', "")

    def test_ok_continues(self):
        self.output("""
import { ok } from "typebash";
ok`false`;
console.log(ok`false` ? "yes" : "no");
""", "no\n")

    def test_interpolation_rejections(self):
        prefix = 'import { $ } from "typebash"; const value = "seven";\n'
        for command, reason in [
            ("printf %s $(( ${value} + 2 ))", "only numbers can be interpolated"),
            ("[[ ${value} == seven ]]", "strings cannot be interpolated"),
            ("cat <<'TEXT'\nnumber ${value}\nTEXT", "a heredoc with a quoted delimiter"),
        ]:
            with self.subTest(command=command):
                self.rejects(prefix + f"$`{command}`;", reason)

    def test_heredoc_inserts_text(self):
        self.output(r"""
import { $ } from "typebash";
const value = "$HOME `id` \\ $(x)";
$`cat <<TEXT
number ${value}
TEXT`;
""", "number $HOME `id` \\ $(x)\n")

    def test_outside_string_is_empty(self):
        self.output("""
const s = "hello";
const lo = -2;
const hi = s.length;
console.log(s.charAt(lo) + s.charAt(hi) + "|" + s[lo] + s[hi]);
""", "|\n")

    def test_negative_repeat(self):
        self.stops('console.log("day".repeat(-3));', "RangeError: Invalid count value: -3\n")

    def test_double_negation_and_zero(self):
        self.output("let v = 13; console.log(-(-v), v, String(-0));", "13 13 0\n")

    def test_long_parameter_list(self):
        slots = range(1, 16)
        params = ", ".join(f"p{i}: number" for i in slots)
        args = ", ".join(str(i * 3) for i in slots)
        self.output(f"""
function combine({params}): number {{ return p10 + p11 + p15; }}
console.log(combine({args}));
""", "108\n")

    def test_array_return_rules(self):
        for result in ("((items))", "items.length === 0 ? [] : (items)"):
            with self.subTest(result=result):
                self.rejects(f"function f(items: string[]): string[] {{ return {result}; }}",
                             "return [...name] instead")

    def test_mixed_logical_conditions(self):
        self.output("""
let limit = 2;
const label = "open";
if (limit && label) console.log(label);
if (limit || label) console.log(limit);
""", "open\n2\n")
        for operator in ("&&", "||"):
            with self.subTest(operator=operator):
                self.rejects(f'let n = 2; const value = n {operator} "none";',
                             "gives one of the two values")

    def test_live_iteration(self):
        self.output("""
const line = ["a", "b"];
let seen = "";
for (const letter of line) {
    if (letter === "a") { line[1] = "c"; line.push("d"); }
    seen += letter;
}
console.log(seen);
""", "acd\n")

    def test_bad_array_slots(self):
        for index in (-2, 4):
            with self.subTest(index=index):
                pre = f"const list = [8, 9]; const slot = {index}; "
                self.stops(pre + "console.log(list[slot]);", "unbound variable")
                self.stops(pre + "list[slot] = 3;",
                           f"typebash: array index {index} is outside 0..2; bash arrays cannot have gaps\n")

    def test_for_update(self):
        self.output("""
let total = 0;
for (let v = 3; v < 90; v **= 2) total += v;
console.log(total);
""", "93\n")
        for op, reason in [("<<=", "is not supported in a for loop update"),
                           ("/=", "integer division")]:
            with self.subTest(op=op):
                self.rejects(f"for (let v = 8; v > 1; v {op} 2) {{ break; }}", reason)

    def test_replacement_tokens(self):
        self.output("""
const s = "fox";
console.log(s.replace("", "+"), s.replaceAll("", "+"));
console.log(s.replace("o", "[$$:$&:$`:$']"));
console.log("aba".replaceAll("a", "[$$:$&:$`:$']"));
""", "+fox +f+o+x+\nf[$:o:f:x]x\n[$:a::ba]b[$:a:ab:]\n")

    def test_empty_pop(self):
        self.output("const queue: string[] = []; queue.pop(); console.log(queue.length);", "0\n")
        self.stops("const queue: string[] = []; const last = queue.pop();",
                   "typebash: pop() of an empty array\n")

    def test_all_radices(self):
        digits = string.digits + string.ascii_uppercase
        statements = []
        expected = []
        for base in range(2, 37):
            text = f"1{digits[base - 1]}0"
            statements.append(f'console.log({base}, parseInt(" -{text}!", {base}));')
            expected.append(f"{base} {-int(text, base)}\n")
        self.output("\n".join(statements), "".join(expected))

    def test_prefix_and_radix_limits(self):
        self.output("""
console.log(parseInt(" +0X2b"), parseInt("-0xC", 0), parseInt("0xF", 10));
""", "43 -12 0\n")
        for radix in ("1", "37"):
            with self.subTest(radix=radix):
                self.rejects(f'console.log(parseInt("12", {radix}));',
                             "radix must be 0 or from 2 to 36")
        self.output('const r = 8; console.log(parseInt("12", r));', "10\n")


if __name__ == "__main__":
    unittest.main(verbosity=2)
