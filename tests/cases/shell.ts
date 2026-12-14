// exit: 3
import { $, ok, env } from "typebash";

const evil = "a; echo pwned";
const files = ["one file", "two"];
$`printf '<%s>\n' ${evil} ${files}`;
const upper = $`echo ${evil} | tr a-z A-Z`;
console.log(upper);
const lines = $`printf 'x\ny\n'`.split("\n");
console.log(lines.length, lines[1]);
if (ok`test -d /`) console.log("root is a dir");
if (!ok`grep -q nope /dev/null`) console.log("grep failed as expected");
console.log(env.require("TB_TEST"), `[${env.get("TB_MISSING")}]`, env.get("TB_MISSING", "dflt"));
const args = process.argv.slice(2);
console.log(args.length, args.join("|"));
for (const a of args) console.log(`arg <${a}>`);
let HOME = "not the real home";
console.log(HOME, process.env.HOME === HOME);
function check(path: string): boolean {
    return ok`test -e ${path}`;
}
console.log(check("/"), check("/definitely/missing"));
process.exit(3);
console.log("unreachable");
