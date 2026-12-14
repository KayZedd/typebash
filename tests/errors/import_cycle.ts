// error: circular import
import { a } from "./lib/cycle_a.ts";
console.log(a);
