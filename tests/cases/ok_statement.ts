import { ok } from "typebash";
ok`false`;
ok`false && true`;
console.log("still running");
if (!ok`false; true`) {
  console.log("not reached");
} else {
  console.log("last status counts");
}
