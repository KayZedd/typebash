import { $, env } from "typebash";

const actor = env.get("ACTOR", "guest");
const action = process.argv[2];
$`printf '%s: %s\n' ${actor} ${action} >> audit.log`;
