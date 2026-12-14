let xs: number[] = [1, 2];
let i = 0;
function grow(): number {
  xs.push(7);
  i = 1;
  return xs.length;
}
xs[i] = grow();
console.log(xs.join(","), i);
xs[4] = grow();
console.log(xs.join(","));
function bump(): number {
  xs[0] = 100;
  return 1;
}
xs[0] += bump();
console.log(xs.join(","));
const ss: string[] = ["a"];
function more(): string {
  ss.push("z");
  ss[0] = "q";
  return "b";
}
ss[0] += more();
ss[ss.length] = more();
console.log(ss.join(","));
