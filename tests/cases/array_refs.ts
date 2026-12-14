// Arrays are passed by reference, as in JavaScript.
function add(p: number[], x: number): void {
  p.push(x);
}
function setFirst(p: number[], x: number): void {
  p[0] = x;
}
function drop(p: string[]): string {
  if (p.length === 0) {
    return "none";
  }
  return p.pop()!;
}

const xs: number[] = [1, 2];
add(xs, 3);
setFirst(xs, 9);
console.log(xs.join(","));

// A parameter given a new array leaves the caller's array alone.
function rebind(p: number[]): number {
  p.push(4);
  p = [...p, 5];
  p.push(6);
  for (let i = 0; i < 2; i++) {
    p = [...p, i];
  }
  return p.length;
}
const ys: number[] = [1];
console.log(rebind(ys), ys.join(","));

// Locals, temporaries and recursion.
function fill(p: number[], n: number): void {
  if (n === 0) {
    return;
  }
  const mine: number[] = [];
  fill(mine, n - 1);
  p.push(n * 10 + mine.length);
  add(p, n);
}
function run(): string {
  const local: number[] = [];
  fill(local, 3);
  const words: string[] = ["a", "b"];
  const last = drop(words);
  return local.join(",") + " " + last + " " + words.join(",");
}
console.log(run());

// The same array twice, and passed along.
function twice(a: number[], b: number[]): number {
  a.push(1);
  return b.length;
}
function outer(p: number[]): number {
  add(p, 7);
  return twice(p, p);
}
const zs: number[] = [];
console.log(twice(zs, zs), outer(zs), zs.join(","));

// Reads before a call that changes the array come first.
const ws: number[] = [5];
function grow(p: number[]): number {
  p.push(0);
  return p.length;
}
console.log(ws.length + grow(ws), ws.length);

// A loop sees changes a call makes through a parameter.
const qs: number[] = [1, 2];
let seen = 0;
for (const q of qs) {
  seen += q;
  if (qs.length < 4) {
    add(qs, 10);
  }
}
console.log(seen, qs.join(","));

// A block-scoped array at the top level.
{
  const block: number[] = [3];
  add(block, 4);
  add([0], 1);
  console.log(block.join(","));
}

// A global given a new array while it is passed in: the parameter keeps the
// array it was given.
let gs: number[] = [1];
function swap(q: number[]): number {
  gs = [9];
  return q[0];
}
function via(p: number[]): number {
  return swap(p);
}
console.log(via(gs), swap(gs), gs.join(","));
