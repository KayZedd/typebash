// error: `read()` changes `a`, but bash passes arrays by value
const a = [1];
function read(v: number[]): number { a[0] = 2; return v[0]; }
console.log(read(a));
