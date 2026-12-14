// Imported files run first, each once, in import order.
import { host, sep, shout, words } from "./lib/text.ts";
import { twice } from "./lib/math.ts";
console.log("main runs");
console.log(words("a b c").join(sep) + shout("x"), twice(21), host());
