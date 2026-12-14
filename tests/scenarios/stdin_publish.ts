import { $, ok } from "typebash";

$`cat > pending`;
if (!ok`test -s pending`) {
    $`unlink pending`;
    throw new Error("empty input");
}
$`mv pending current`;
console.log("published");
