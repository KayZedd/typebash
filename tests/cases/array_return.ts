function pick(n: number): number[] {
  const a = [1, 2];
  const b: number[] = [];
  return (n > 0 ? (a) : b);
}
const g = [5];
function fresh(xs: number[]): number[] { return xs.length ? [...xs] : []; }
const c = fresh(g);
c.push(1);
console.log(pick(1).length, pick(0).length, g.length, c.length);
