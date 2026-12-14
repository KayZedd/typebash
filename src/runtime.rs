//! Bash helpers emitted into a script only when it uses them. Each one returns
//! through `__ret` (scalars) or `__reta` (arrays) and always exits with status 0
//! unless it is meant to be used as a condition, so `set -e` stays safe.

pub const HELPERS: &[(&str, &str)] = &[
    (
        "__tb_has",
        r#"__tb_has() {
    local needle=$1 x
    shift
    for x in "$@"; do
        [[ $x == "$needle" ]] && return 0
    done
    return 1
}"#,
    ),
    (
        "__tb_index_of",
        r#"__tb_index_of() {
    local s=$1 w=$2 p
    __ret=-1
    if [[ $s == *"$w"* ]]; then
        p=${s%%"$w"*}
        __ret=${#p}
    fi
}"#,
    ),
    (
        "__tb_index_of_arr",
        r#"__tb_index_of_arr() {
    local needle=$1 i=0 x
    shift
    __ret=-1
    for x in "$@"; do
        if [[ $x == "$needle" ]]; then
            __ret=$i
            return 0
        fi
        i=$((i + 1))
    done
}"#,
    ),
    (
        "__tb_join",
        r#"__tb_join() {
    local sep=$1 out="" x
    shift
    if (($#)); then
        out=$1
        shift
        for x in "$@"; do
            out+=$sep$x
        done
    fi
    __ret=$out
}"#,
    ),
    (
        "__tb_max",
        r#"__tb_max() {
    local m=$1 x
    for x in "$@"; do
        if ((x > m)); then m=$x; fi
    done
    __ret=$m
}"#,
    ),
    (
        "__tb_min",
        r#"__tb_min() {
    local m=$1 x
    for x in "$@"; do
        if ((x < m)); then m=$x; fi
    done
    __ret=$m
}"#,
    ),
    (
        "__tb_number",
        r#"__tb_number() {
    if [[ $1 =~ ^[[:space:]]*$ ]]; then
        __ret=0
    elif [[ $1 =~ ^[[:space:]]*([+-]?)([0-9]+)[[:space:]]*$ ]]; then
        __ret=$((${BASH_REMATCH[1]}10#${BASH_REMATCH[2]}))
    else
        printf 'typebash: Number: not an integer: %s\n' "$1" >&2
        exit 1
    fi
}"#,
    ),
    (
        "__tb_parse_int",
        r#"__tb_parse_int() {
    local s=$1 b=$2 sign="" digits=0123456789abcdefghijklmnopqrstuvwxyz lo n=0
    s=${s#"${s%%[![:space:]]*}"}
    if [[ $s == [+-]* ]]; then
        sign=${s:0:1}
        s=${s:1}
    fi
    if [[ ($b == 0 || $b == 16) && $s == 0[xX]* ]]; then
        b=16
        s=${s:2}
    elif ((b == 0)); then
        b=10
    fi
    digits=${digits:0:b}
    lo=${s,,}
    while [[ -n ${lo:n:1} && $digits == *"${lo:n:1}"* ]]; do
        n=$((n + 1))
    done
    if ((n == 0)); then
        printf 'typebash: parseInt: not a number: %s\n' "$1" >&2
        exit 1
    fi
    __ret=$((${sign}${b}#${s:0:n}))
}"#,
    ),
    (
        "__tb_replace",
        r#"__tb_replace() {
    local s=$1 p=$2 r=$3 all=$4 out="" k=0 at rest head x c
    while rest=${s:k}; [[ $rest == *"$p"* ]]; do
        head=${rest%%"$p"*}
        at=$((k + ${#head}))
        out+=$head
        # JavaScript replacement patterns: $$ $& $` $'
        x=$r
        while [[ $x == *'$'* ]]; do
            out+=${x%%'$'*}
            x=${x#*'$'}
            c=${x:0:1}
            case $c in
                '$') out+='$' ;;
                '&') out+=$p ;;
                '`') out+=${s:0:at} ;;
                "'") out+=${s:at+${#p}} ;;
                *) out+='$'; c="" ;;
            esac
            x=${x:${#c}}
        done
        out+=$x
        k=$((at + ${#p}))
        [[ $all == 1 ]] || break
        if [[ -z $p ]]; then
            ((k < ${#s})) || break
            out+=${s:k:1}
            k=$((k + 1))
        fi
    done
    __ret=$out${s:k}
}"#,
    ),
    (
        "__tb_slot",
        r#"__tb_slot() {
    if (($2 < 0 || $2 > $1)); then
        printf 'typebash: array index %s is outside 0..%s; bash arrays cannot have gaps\n' "$2" "$1" >&2
        exit 1
    fi
}"#,
    ),
    (
        "__tb_repeat",
        r#"__tb_repeat() {
    local out="" i
    if (($2 < 0)); then
        echo "RangeError: Invalid count value: $2" >&2
        exit 1
    fi
    for ((i = 0; i < $2; i++)); do
        out+=$1
    done
    __ret=$out
}"#,
    ),
    (
        "__tb_slice",
        r#"__tb_slice() {
    local s=$1 n=${#1} a=$2 b=${3:-${#1}}
    if ((a < 0)); then a=$((a + n < 0 ? 0 : a + n)); fi
    if ((a > n)); then a=$n; fi
    if ((b < 0)); then b=$((b + n < 0 ? 0 : b + n)); fi
    if ((b > n)); then b=$n; fi
    if ((b < a)); then b=$a; fi
    __ret=${s:a:b-a}
}"#,
    ),
    (
        "__tb_slice_arr",
        r#"__tb_slice_arr() {
    local a=$1 b=$2 n
    shift 2
    n=$#
    if [[ -z $b ]]; then b=$n; fi
    if ((a < 0)); then a=$((a + n < 0 ? 0 : a + n)); fi
    if ((a > n)); then a=$n; fi
    if ((b < 0)); then b=$((b + n < 0 ? 0 : b + n)); fi
    if ((b > n)); then b=$n; fi
    if ((b < a)); then b=$a; fi
    __reta=("${@:a+1:b-a}")
}"#,
    ),
    (
        "__tb_split",
        r#"__tb_split() {
    local s=$1 sep=$2 i
    __reta=()
    if [[ -z $sep ]]; then
        for ((i = 0; i < ${#s}; i++)); do
            __reta+=("${s:i:1}")
        done
        return 0
    fi
    while [[ $s == *"$sep"* ]]; do
        __reta+=("${s%%"$sep"*}")
        s=${s#*"$sep"}
    done
    __reta+=("$s")
}"#,
    ),
    (
        "__tb_trim",
        r#"__tb_trim() {
    local s=$1
    s=${s#"${s%%[![:space:]]*}"}
    s=${s%"${s##*[![:space:]]}"}
    __ret=$s
}"#,
    ),
];

pub fn helper(name: &str) -> &'static str {
    HELPERS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, body)| *body)
        .unwrap_or_else(|| panic!("unknown helper {name}"))
}
