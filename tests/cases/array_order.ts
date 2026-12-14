// Reads of an array see the calls that run before them in JavaScript, and
// not the ones after.
let i = 0;
const xs = [4, 5];
function advance(): number { i++; return 9; }
xs[i] = advance();
console.log(xs.join());

let k = 0;
const ks = [1, 4];
function inc(): number { k++; return 2; }
ks[k] += inc();
console.log(ks.join());

const ps = [1, 2];
console.log(ps.length, ps.pop(), ps.length);
const qs = [1, 2];
console.log(qs[1], qs.pop());
const rs = [1, 2];
const spread = [...rs, rs.pop()!, ...rs];
console.log(spread.join());

const ys = [1];
function index(): number { ys[0] = 4; return 0; }
console.log(ys[index()]);
const gs = [1];
function grow(): number { gs.push(2); return 1; }
console.log(gs[grow()]);

const es = [1, 2];
function edit(): number { es[0] = 4; return 2; }
console.log((es)[0], edit());
const ls = [1];
function add(): number { ls.push(2); return 0; }
console.log((ls).length, add());
function more(): number { ls.push(3); return 0; }
console.log(ls.includes(3), more(), ls.includes(3));

let zs = [1];
function swap(): number { zs = [3]; return 7; }
function first(v: number[], n: number): number { return v[0] + n - n; }
console.log(first(zs, swap()), zs.join());

let js = [1, 2];
function sep(): string { js = [3]; return ","; }
console.log(js.join(sep()), js.join());
