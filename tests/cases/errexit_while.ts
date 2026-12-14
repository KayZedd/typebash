// exit: 1
// A failing command inside a function called from a condition still stops the script.
import { $ } from "typebash";
function fails(): boolean {
    $`false`;
    return true;
}
console.log("before");
let i = 0;
while (fails() && i < 1) i++;
if (i) console.log("unreachable");
console.log("unreachable");
