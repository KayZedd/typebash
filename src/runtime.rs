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
    # JavaScript's Number() for strings that hold an integer.
    local s sign d f e es k t
    __tb_trim "$1"
    s=$__ret
    if [[ -z $s ]]; then
        __ret=0
        return 0
    fi
    if [[ $s =~ ^0([xX][0-9a-fA-F]+|[oO][0-7]+|[bB][01]+)$ ]]; then
        case ${s:1:1} in
            [xX]) __ret=$((16#${s:2})) ;;
            [oO]) __ret=$((8#${s:2})) ;;
            *) __ret=$((2#${s:2})) ;;
        esac
        return 0
    fi
    # Digits, a fraction and an exponent, when they make an integer.
    if [[ $s =~ ^([+-]?)([0-9]*)\.?([0-9]*)([eE]([+-]?)([0-9]+))?$ && -n ${BASH_REMATCH[2]}${BASH_REMATCH[3]} ]]; then
        sign=${BASH_REMATCH[1]} d=${BASH_REMATCH[2]}${BASH_REMATCH[3]} f=${#BASH_REMATCH[3]}
        e=${BASH_REMATCH[6]:-0} es=${BASH_REMATCH[5]}
        e=${e#"${e%%[!0]*}"}
        if ((${#e} > 6)); then e=999999; fi
        k=$((${es}10#${e:-0} - f))
        if ((k < 0)); then
            # The digits after the point must all be zero.
            if ((-k >= ${#d})); then t=$d d=""; else t=${d:${#d}+k} d=${d:0:${#d}+k}; fi
            [[ $t =~ ^0*$ ]] || d=x
            k=0
        fi
        d=${d#"${d%%[!0]*}"}
        if [[ -z $d ]]; then
            __ret=0
            return 0
        fi
        if [[ $d != x ]] && ((${#d} + k <= 18)); then
            printf -v t '%*s' "$k" ''
            __ret=$((${sign}10#$d${t// /0}))
            return 0
        fi
    fi
    printf 'typebash: Number: not an integer: %s\n' "$1" >&2
    exit 1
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
    elif ((b < 2 || b > 36)); then
        printf 'typebash: parseInt: radix %s is not 0 or from 2 to 36\n' "$2" >&2
        exit 1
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
    # JavaScript's whitespace and line terminators, as UTF-8 bytes.
    local s=$1 w more=1
    local -a ws=(' ' $'\t' $'\n' $'\v' $'\f' $'\r' $'\xc2\xa0' $'\xe1\x9a\x80'
        $'\xe2\x80\x80' $'\xe2\x80\x81' $'\xe2\x80\x82' $'\xe2\x80\x83' $'\xe2\x80\x84'
        $'\xe2\x80\x85' $'\xe2\x80\x86' $'\xe2\x80\x87' $'\xe2\x80\x88' $'\xe2\x80\x89'
        $'\xe2\x80\x8a' $'\xe2\x80\xa8' $'\xe2\x80\xa9' $'\xe2\x80\xaf' $'\xe2\x81\x9f'
        $'\xe3\x80\x80' $'\xef\xbb\xbf')
    while ((more)); do
        more=0
        for w in "${ws[@]}"; do
            if [[ $s == "$w"* ]]; then s=${s#"$w"}; more=1; fi
            if [[ $s == *"$w" ]]; then s=${s%"$w"}; more=1; fi
        done
    done
    __ret=$s
}"#,
    ),
    (
        "__tb_upper",
        r#"__tb_upper() {
    # Characters whose capital is more than one character (Unicode SpecialCasing).
    local s=$1 i
    local -a m=(
        'ß' 'SS' 'ŉ' 'ʼN' 'ǰ' 'J̌' 'ΐ' 'Ϊ́' 'ΰ' 'Ϋ́' 'և' 'ԵՒ' 'ẖ' 'H̱' 'ẗ' 'T̈' 'ẘ' 'W̊' 'ẙ'
        'Y̊' 'ẚ' 'Aʾ' 'ὐ' 'Υ̓' 'ὒ' 'Υ̓̀' 'ὔ' 'Υ̓́' 'ὖ' 'Υ̓͂' 'ᾀ' 'ἈΙ' 'ᾁ' 'ἉΙ' 'ᾂ' 'ἊΙ' 'ᾃ' 'ἋΙ'
        'ᾄ' 'ἌΙ' 'ᾅ' 'ἍΙ' 'ᾆ' 'ἎΙ' 'ᾇ' 'ἏΙ' 'ᾈ' 'ἈΙ' 'ᾉ' 'ἉΙ' 'ᾊ' 'ἊΙ' 'ᾋ' 'ἋΙ' 'ᾌ' 'ἌΙ' 'ᾍ' 'ἍΙ'
        'ᾎ' 'ἎΙ' 'ᾏ' 'ἏΙ' 'ᾐ' 'ἨΙ' 'ᾑ' 'ἩΙ' 'ᾒ' 'ἪΙ' 'ᾓ' 'ἫΙ' 'ᾔ' 'ἬΙ' 'ᾕ' 'ἭΙ' 'ᾖ' 'ἮΙ' 'ᾗ' 'ἯΙ'
        'ᾘ' 'ἨΙ' 'ᾙ' 'ἩΙ' 'ᾚ' 'ἪΙ' 'ᾛ' 'ἫΙ' 'ᾜ' 'ἬΙ' 'ᾝ' 'ἭΙ' 'ᾞ' 'ἮΙ' 'ᾟ' 'ἯΙ' 'ᾠ' 'ὨΙ' 'ᾡ' 'ὩΙ'
        'ᾢ' 'ὪΙ' 'ᾣ' 'ὫΙ' 'ᾤ' 'ὬΙ' 'ᾥ' 'ὭΙ' 'ᾦ' 'ὮΙ' 'ᾧ' 'ὯΙ' 'ᾨ' 'ὨΙ' 'ᾩ' 'ὩΙ' 'ᾪ' 'ὪΙ' 'ᾫ' 'ὫΙ'
        'ᾬ' 'ὬΙ' 'ᾭ' 'ὭΙ' 'ᾮ' 'ὮΙ' 'ᾯ' 'ὯΙ' 'ᾲ' 'ᾺΙ' 'ᾳ' 'ΑΙ' 'ᾴ' 'ΆΙ' 'ᾶ' 'Α͂' 'ᾷ' 'Α͂Ι' 'ᾼ'
        'ΑΙ' 'ῂ' 'ῊΙ' 'ῃ' 'ΗΙ' 'ῄ' 'ΉΙ' 'ῆ' 'Η͂' 'ῇ' 'Η͂Ι' 'ῌ' 'ΗΙ' 'ῒ' 'Ϊ̀' 'ΐ' 'Ϊ́' 'ῖ' 'Ι͂'
        'ῗ' 'Ϊ͂' 'ῢ' 'Ϋ̀' 'ΰ' 'Ϋ́' 'ῤ' 'Ρ̓' 'ῦ' 'Υ͂' 'ῧ' 'Ϋ͂' 'ῲ' 'ῺΙ' 'ῳ' 'ΩΙ' 'ῴ' 'ΏΙ' 'ῶ'
        'Ω͂' 'ῷ' 'Ω͂Ι' 'ῼ' 'ΩΙ' 'ﬀ' 'FF' 'ﬁ' 'FI' 'ﬂ' 'FL' 'ﬃ' 'FFI' 'ﬄ' 'FFL' 'ﬅ' 'ST' 'ﬆ' 'ST'
        'ﬓ' 'ՄՆ' 'ﬔ' 'ՄԵ' 'ﬕ' 'ՄԻ' 'ﬖ' 'ՎՆ' 'ﬗ' 'ՄԽ'
    )
    for ((i = 0; i < ${#m[@]}; i += 2)); do
        s=${s//"${m[i]}"/"${m[i + 1]}"}
    done
    __ret=${s^^}
}"#,
    ),
    (
        "__tb_lower",
        r#"__tb_lower() {
    local s=${1//İ/i̇} out="" i c
    if [[ $s == *Σ* ]]; then
        # A capital sigma that ends a word is ς.
        for ((i = 0; i < ${#s}; i++)); do
            c=${s:i:1}
            if [[ $c == Σ ]] && ((i > 0)) && [[ ${s:i-1:1} == [[:alpha:]] && ${s:i+1:1} != [[:alpha:]] ]]; then
                c=ς
            fi
            out+=$c
        done
        s=$out
    fi
    __ret=${s,,}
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
