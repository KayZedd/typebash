// exit: 1
// A failing command inside a function called from a condition still stops the script.
import { $ } from "typebash";
function fails(): boolean {
    $`false`;
    return true;
}
console.log("before");
if (1 < 0) console.log("no");
else if (fails()) console.log("unreachable");
console.log("unreachable");
