// Interpolations are single arguments, also inside quotes the command already has.
import { $ } from "typebash";

const x = "a  b";
const xs = ["p", "q r"];
const dir = "my dir";
$`printf '<%s>' ${x} "${x}" '${x}' "pre ${x} post" '[${x}]' ${xs} ${x}${x}; echo`;
$`printf '<%s>' ./${dir}/bin ${dir}/${x}.txt k=${x} "it's ${x}"; echo`;
const tricky = `"$(echo pwned)" 'q' \\ $HOME`;
$`printf '<%s>' ${tricky} "${tricky}" '${tricky}'; echo`;
