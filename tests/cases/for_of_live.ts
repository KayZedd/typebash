const xs = [1];
let sum = 0;
for (const x of xs) { sum += x; if (xs.length < 3) xs.push(1); }
console.log(sum);
const ys = [1, 2, 3, 4];
const seen: number[] = [];
function drop(): void { ys.pop(); }
for (const y of ys) { seen.push(y); if (y === 1) ys[1] = 9; if (y === 3) continue; drop(); }
console.log(seen.join(","), ys.join(","));
function inner(): string {
  const zs = ["a"];
  let out = "";
  for (const z of zs) { out += z; if (zs.length < 3) zs.push(z + "b"); }
  return out;
}
console.log(inner());
let ws = [1, 2];
for (const w of ws) { ws = [w + 2]; }
console.log(ws.join(","));
