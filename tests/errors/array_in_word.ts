// error: an array must be a separate argument
import { $ } from "typebash";
const xs = ["a"];
$`echo pre-${xs}`;
