import { $ } from "typebash";

const result = $`sha256sum`;
console.log(result.slice(0, 64));
