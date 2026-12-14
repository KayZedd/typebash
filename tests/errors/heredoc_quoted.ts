// error: a heredoc with a quoted delimiter does not expand values
import { $ } from "typebash";
const x = "a";
$`cat <<'END'
${x}
END`;
