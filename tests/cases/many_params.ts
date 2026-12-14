function many(a: number, b: number, c: number, d: number, e: number, f: number, g: number, h: number, i: number, j: number, k: string[], l: string, m: number[]): string {
  return `${a} ${i} ${j} ${k.join(",")} ${l} ${m.join(",")}`;
}
console.log(many(2, 0, 0, 0, 0, 0, 0, 0, 9, 7, ["x", "y"], "el", [4, 5]));
