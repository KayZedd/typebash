// error: interpolation in a heredoc body is not supported
import { $ } from "typebash";
const x = "a";
$`cat <<END
${x}
END`;
