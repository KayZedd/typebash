// exit: 1
import { $ } from "typebash";
console.log("before");
const result = $`false; echo success`;
console.log(result);
