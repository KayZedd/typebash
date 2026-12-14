for (let i = 0; i < 5; i++) {
    if (i === 1) {
        continue;
    } else if (i === 3) {
        console.log("three");
    } else {
        console.log(i);
    }
}

let n = 10;
while (n > 0) {
    n -= 3;
    if (n < 2) break;
}
console.log("n", n);

for (let i = 10, j = 0; i > j; i -= 3, j++) {
    console.log(i, j);
}

const words = ["alpha", "beta gamma", "delta"];
for (const w of words) {
    console.log(`<${w}>`);
}

for (const x of [3, 1, 2]) {
    console.log(x > 1 ? "big" : "small", x > 1 ? x * 10 : x);
}

let total = 0;
for (let i = 1; i <= 100; i++) total += i;
console.log(total);

if (words.length) {
    console.log("non-empty");
}
let label = "";
if (!label) console.log("empty label");
