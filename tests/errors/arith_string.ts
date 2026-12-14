// error: only numbers can be interpolated into shell arithmetic
import { $ } from "typebash";
const x = "1 + a[$(id)]";
$`echo $(( ${x} + 1 ))`;
