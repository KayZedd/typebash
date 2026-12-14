const xs = ["", " 42 ", "-7", "0x1F", "0o17", "0b101", "1e3", "1.0", "12.50e1", "0.0", "1500e-2", "+3", "7.", " 5 "];
for (const x of xs) console.log(Number(x));
const r = 16;
console.log(parseInt("ff", r), parseInt("z", r + 20), parseInt("0x10", 0), parseInt("11", r - 14));
