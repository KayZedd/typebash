let hits = 0;

function touch(v: boolean): boolean {
    hits++;
    return v;
}

if (touch(false) && touch(true)) console.log("no");
console.log("hits", hits);
if (touch(true) || touch(true)) console.log("yes");
console.log("hits", hits);
const both = touch(true) && touch(false);
console.log(both, hits);

const a = 3;
const b = 5;
const inRange = a > 0 && b < 10;
console.log(inRange, !(a > b) || false);

const user = "";
const shown = user || "guest";
let me = "me";
const kept = me || "guest";
console.log(shown, kept);

const home = process.env.TB_TEST ?? "unset";
const missing = process.env.TB_MISSING ?? "fallback";
console.log(home, missing);
console.log(a > 1 ? (b > 4 ? "both" : "a") : "none");
let word: string = "x";
if (word === "x" && a === 3) console.log("match");
if (word !== "y" || touch(false)) console.log("short", hits);
