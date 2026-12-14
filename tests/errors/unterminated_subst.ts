// error: unterminated quote, substitution, test or heredoc
import { $ } from "typebash";
const x = "a";
$`echo "$(ls ${x}"`;
