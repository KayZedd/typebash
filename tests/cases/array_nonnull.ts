// `!` changes nothing in bash, so it must not hide the array it wraps.
const a = [1, 2];
let s = 0;
for (const x of a!) { a[1] = 4; s += x; }
console.log(s);
const b = [1, 2];
let t = 0;
for (const x of (b)) { b[1] = 4; t += x; }
console.log(t);
