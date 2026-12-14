// Ternaries that produce arrays, at top level and in functions.
const args = process.argv.slice(2);
const picked = args.length > 0 ? [...args] : ["api", "worker"];
console.log(picked.join("|"));
const none: string[] = [];
const fallback = none.length > 0 ? [...none] : ["default"];
console.log(fallback.join("|"));

function evens(limit: number, wanted: boolean): number[] {
    const out = wanted ? [] : [-1];
    for (let i = 0; i < limit; i += 2) {
        out.push(i);
    }
    return out;
}
console.log(evens(7, true).join(","), evens(3, false).join(","));
const copy = picked.length > 1 ? [...picked, "x"] : [...picked];
copy.push("y");
console.log(picked.length, copy.length);
