import { $, ok } from "typebash";

const source = process.argv[2];
const backup = `${source}.bak`;
if (ok`test -e ${backup}`) {
    console.warn(`already backed up: ${source}`);
    process.exit(3);
}
$`cp -- ${source} ${backup}`;
console.log(backup);
