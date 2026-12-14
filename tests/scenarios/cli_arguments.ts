import { $ } from "typebash";

const fields = process.argv.slice(2);
if (fields.length > 0) {
    $`printf '<%s>\n' ${fields}`;
}
