const count = 100;
function helper(): string {
  return "b-helper " + count;
}
export { helper };
export default count + 5;
export * from "./mod_a.ts";
