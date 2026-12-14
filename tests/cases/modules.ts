import wrap, { bump as up, aHelper } from "./lib/mod_a.ts";
import * as b from "./lib/mod_b.ts";
import total from "./lib/mod_b.ts";
function helper(): string {
  const helper_2 = "local";
  return "main " + helper_2 + " " + aHelper();
}
console.log(wrap("x"), up(2), b.bump(3), b.helper(), helper(), total, b.count);
import * as c from "./lib/mod_c.ts";
import { inner } from "./lib/mod_c.ts";
console.log(c.inner.bump(1), inner.bump(1), c.bb.helper(), c.inner.count);
