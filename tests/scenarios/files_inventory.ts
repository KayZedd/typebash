import { $, ok } from "typebash";

const paths = process.argv.slice(2);
let missing = 0;
for (const path of paths) {
    if (!ok`test -f ${path}`) {
        console.error(`absent: ${path}`);
        missing++;
        continue;
    }
    const size = $`wc -c < ${path}`;
    console.log(`${path}: ${size}`);
}
if (missing > 0) {
    process.exit(2);
}
