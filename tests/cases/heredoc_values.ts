import { $ } from "typebash";
const name = "a $HOME `b` \\ c";
const n = 4;
$`cat <<EOF
name: ${name}
n: ${n + 1}
EOF`;
const lines = ["x", "y"].join(",");
$`cat <<-END
	${lines} done
	END`;
