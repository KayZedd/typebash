// error: the loop changes `a`; loop over it by name
const a = [1, 2];
let s = 0;
for (const x of a.length ? a : []) { a[1] = 4; s += x; }
console.log(s);
