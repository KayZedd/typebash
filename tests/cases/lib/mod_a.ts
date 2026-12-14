export let count = 1;
export function bump(n: number): number {
  count = count + n;
  return count;
}
function helper(): string {
  return "a-helper";
}
export { helper as aHelper };
export default function (s: string): string {
  return "[" + s + "]";
}
