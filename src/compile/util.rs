//! Small text helpers for bash arithmetic and words.

use super::*;

/// A relative import path such as `./lib.ts` or `../util.ts`.
pub(crate) fn is_local(path: &str) -> bool {
    path.starts_with("./") || path.starts_with("../")
}

pub(super) fn is_ident(e: &Expression, name: &str) -> bool {
    matches!(e, Expression::Identifier(id) if id.name.as_str() == name)
}

pub(super) fn valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

pub(super) fn is_int(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// Precedence of a bash arithmetic binary operator (C rules, which agree
/// with JavaScript for every operator typebash emits).
pub(super) fn prec(op: &str) -> Option<u8> {
    Some(match op {
        "**" => 14,
        "*" | "/" | "%" => 13,
        "+" | "-" => 12,
        "<" | "<=" | ">" | ">=" => 10,
        "==" | "!=" => 9,
        "&&" => 5,
        "||" => 4,
        "?" | ":" => 3,
        _ => return None,
    })
}

/// Lowest precedence among the top-level binary operators of arithmetic text.
/// Generated binary operators are always surrounded by single spaces.
pub(super) fn top_prec(s: &str) -> Option<u8> {
    let mut depth = 0i32;
    let mut low: Option<u8> = None;
    for (i, c) in s.bytes().enumerate() {
        match c {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b' ' if depth == 0 => {
                let rest = &s[i + 1..];
                if let Some(end) = rest.find(' ')
                    && let Some(p) = prec(&rest[..end])
                {
                    low = Some(low.map_or(p, |l| l.min(p)));
                }
            }
            _ => {}
        }
    }
    low
}

/// `e` without parentheses and `!` assertions, which change nothing in bash.
pub(super) fn bare<'b, 'a>(e: &'b Expression<'a>) -> &'b Expression<'a> {
    match e {
        Expression::ParenthesizedExpression(p) => bare(&p.expression),
        Expression::TSNonNullExpression(x) => bare(&x.expression),
        _ => e,
    }
}

/// The variable `e` reads, if it is just a name.
pub(super) fn array_ident<'b>(e: &'b Expression) -> Option<&'b IdentifierReference<'b>> {
    match bare(e) {
        Expression::Identifier(id) => Some(id),
        _ => None,
    }
}

/// Variables an array expression may evaluate to without copying.
pub(super) fn array_sources<'a>(e: &'a Expression) -> Vec<&'a str> {
    match bare(e) {
        Expression::Identifier(id) => vec![id.name.as_str()],
        Expression::ConditionalExpression(c) => {
            let mut v = array_sources(&c.consequent);
            v.extend(array_sources(&c.alternate));
            v
        }
        _ => Vec::new(),
    }
}

/// The bash reference to positional parameter `n`: `$10` would be `${1}0`.
pub(super) fn positional(n: usize) -> String {
    if n < 10 {
        format!("${n}")
    } else {
        format!("${{{n}}}")
    }
}

/// Parenthesizes `s` for use as the operand of a unary operator.
pub(super) fn paren(s: &str) -> String {
    if top_prec(s).is_some() {
        format!("({s})")
    } else {
        s.to_string()
    }
}

/// Parenthesizes `s` for use as the left or right operand of `op`.
pub(super) fn operand(s: &str, op: &str, right: bool) -> String {
    let p = prec(op).unwrap();
    let wrap = match top_prec(s) {
        None => false,
        Some(q) if q != p => q < p,
        // Same level: `**` groups right to left, nested ternaries are always wrapped.
        Some(_) => p == 3 || (op == "**") != right,
    };
    if wrap {
        format!("({s})")
    } else {
        s.to_string()
    }
}

/// True when arithmetic text is one parameter expansion, usable as a word.
pub(super) fn is_expansion(s: &str) -> bool {
    s.starts_with("${") && s[2..].find('}') == Some(s.len() - 3)
}

/// True when arithmetic text is an array element read such as `a[i + 1]`.
pub(super) fn is_element(s: &str) -> bool {
    s.find('[')
        .is_some_and(|open| valid_ident(&s[..open]) && s.ends_with(']') && top_prec(s).is_none())
}

/// A non-negative integer literal.
pub(super) fn is_index(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

/// `${v:i:1}`, empty for a negative `i` as in JavaScript (bash counts from the end).
pub(super) fn char_at(v: &str, i: &str) -> String {
    if is_index(i) {
        format!("${{{v}:{i}:1}}")
    } else {
        format!(
            "${{{v}:$(({} < 0 ? ${{#{v}}} : {})):1}}",
            operand(i, "?", false),
            operand(i, "?", true)
        )
    }
}

/// Groups a command so it can be an operand of `&&`, `||` or `!`.
pub(super) fn group(c: &str) -> String {
    if ["&&", "||", ";", "|", "\n"].iter().any(|t| c.contains(t)) {
        format!("{{ {c}; }}")
    } else {
        c.to_string()
    }
}

/// `$((a))` simplified for an assignment right-hand side.
pub(super) fn num_rhs(a: &str) -> String {
    if is_int(a) {
        a.to_string()
    } else if valid_ident(a) {
        format!("${a}")
    } else if is_expansion(a) {
        a.to_string()
    } else if is_element(a) {
        format!("${{{a}}}")
    } else {
        format!("$(({a}))")
    }
}

pub(super) fn num_word(a: &str) -> Word {
    if is_int(a) {
        Word::lit(a)
    } else if valid_ident(a) {
        Word::var(a)
    } else if is_expansion(a) {
        Word::exp(a)
    } else if is_element(a) {
        Word::exp(format!("${{{a}}}"))
    } else {
        Word::exp(format!("$(({a}))"))
    }
}

pub(super) fn js_str(s: Option<&str>, span: Span) -> R<String> {
    match s {
        Some(s) => Ok(s.to_string()),
        None => err(span, "strings with lone surrogates are not supported"),
    }
}

pub(super) fn ty_name(v: &Val) -> &'static str {
    v.ty().map_or("an empty array", |t| t.name())
}

pub(super) fn env_name_member(m: &StaticMemberExpression) -> Option<String> {
    match &m.object {
        Expression::StaticMemberExpression(obj)
            if is_ident(&obj.object, "process") && obj.property.name.as_str() == "env" =>
        {
            let name = m.property.name.as_str();
            valid_ident(name).then(|| name.to_string())
        }
        _ => None,
    }
}

pub(super) fn env_name(e: &Expression) -> Option<String> {
    match e {
        Expression::StaticMemberExpression(m) => env_name_member(m),
        Expression::ParenthesizedExpression(p) => env_name(&p.expression),
        _ => None,
    }
}
