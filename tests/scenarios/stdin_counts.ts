import { $ } from "typebash";

const counts = $`sort | uniq -c`;
console.log(counts.trim());
