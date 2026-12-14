import { $, ok } from "typebash";

const parts = process.argv.slice(2);
for (const part of parts) {
    if (!ok`test -f ${part}`) {
        throw new Error(`missing part: ${part}`);
    }
}
$`cat -- ${parts} > combined.txt`;
