import { $ } from "typebash";
const x = "a  b* $HOME";
const n = 2;
$`echo "$(printf '<%s>' ${x})" $(( ${n} + 1 ))`;
$`cat <<< ${x}`;
$`cat <<'END'
literal $HOME
END
echo after ${x}`;
