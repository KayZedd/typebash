// error: strings cannot be interpolated into [[ ]]
import { $ } from "typebash";
const x = "a";
$`[[ ${x} -eq 1 ]]`;
