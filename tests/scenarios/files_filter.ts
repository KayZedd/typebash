import { $ } from "typebash";

$`grep '^ERROR ' events.log | sort -u > errors.txt`;
console.log("errors indexed");
