//! Bash words: concatenations of literal text and expansions, rendered with
//! the least quoting that is still safe.

#[derive(Clone, Debug)]
pub enum Seg {
    /// Literal text, quoted on render.
    Lit(String),
    /// A plain variable, rendered as `$name` or `${name}`.
    Var(String),
    /// An expansion that is valid inside double quotes, e.g. `${#a[@]}`.
    Exp(String),
}

#[derive(Clone, Debug, Default)]
pub struct Word(pub Vec<Seg>);

impl Word {
    pub fn lit(s: impl Into<String>) -> Self {
        Word(vec![Seg::Lit(s.into())])
    }
    pub fn var(name: impl Into<String>) -> Self {
        Word(vec![Seg::Var(name.into())])
    }
    pub fn exp(s: impl Into<String>) -> Self {
        Word(vec![Seg::Exp(s.into())])
    }
    pub fn push(&mut self, other: Word) {
        self.0.extend(other.0);
    }

    pub fn render(&self) -> String {
        let segs = merge(&self.0);
        if segs.iter().all(|s| matches!(s, Seg::Lit(_))) {
            let text: String = segs
                .iter()
                .map(|s| if let Seg::Lit(t) = s { t.as_str() } else { "" })
                .collect();
            return quote(&text);
        }
        let mut out = String::new();
        let mut open = false;
        for (i, seg) in segs.iter().enumerate() {
            match seg {
                Seg::Lit(t) => {
                    for chunk in split_control(t) {
                        if chunk.chars().any(is_control) {
                            if open {
                                out.push('"');
                                open = false;
                            }
                            out.push_str(&ansi_c(chunk));
                        } else {
                            if !open {
                                out.push('"');
                                open = true;
                            }
                            out.push_str(&dq_escape(chunk));
                        }
                    }
                }
                Seg::Var(name) => {
                    if !open {
                        out.push('"');
                        open = true;
                    }
                    out.push_str(&var_ref(name, segs.get(i + 1)));
                }
                Seg::Exp(e) => {
                    if !open {
                        out.push('"');
                        open = true;
                    }
                    out.push_str(e);
                }
            }
        }
        if open {
            out.push('"');
        }
        out
    }
}

impl Word {
    /// The word as text for the inside of a double-quoted string.
    pub fn render_inner(&self) -> String {
        let segs = merge(&self.0);
        let mut out = String::new();
        for (i, seg) in segs.iter().enumerate() {
            match seg {
                Seg::Lit(t) => out.push_str(&dq_escape(t)),
                Seg::Var(name) => out.push_str(&var_ref(name, segs.get(i + 1))),
                Seg::Exp(e) => out.push_str(e),
            }
        }
        out
    }
}

/// `$name`, or `${name}` when the next text would extend the name.
fn var_ref(name: &str, next: Option<&Seg>) -> String {
    let joins = match next {
        Some(Seg::Lit(t)) => t
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_'),
        _ => false,
    };
    if joins {
        format!("${{{name}}}")
    } else {
        format!("${name}")
    }
}

fn merge(segs: &[Seg]) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::new();
    for s in segs {
        match (out.last_mut(), s) {
            (Some(Seg::Lit(a)), Seg::Lit(b)) => a.push_str(b),
            (_, Seg::Lit(b)) if b.is_empty() => {}
            _ => out.push(s.clone()),
        }
    }
    out
}

fn is_control(c: char) -> bool {
    c.is_control()
}

/// Splits text into runs of control and non-control characters.
fn split_control(t: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev: Option<bool> = None;
    for (i, c) in t.char_indices() {
        let ctl = is_control(c);
        if prev.is_some_and(|p| p != ctl) {
            out.push(&t[start..i]);
            start = i;
        }
        prev = Some(ctl);
    }
    if start < t.len() {
        out.push(&t[start..]);
    }
    out
}

fn dq_escape(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    for c in t.chars() {
        if matches!(c, '\\' | '$' | '"' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn ansi_c(t: &str) -> String {
    let mut out = String::from("$'");
    for c in t.chars() {
        match c {
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            '\\' => out.push_str("\\\\"),
            '\'' => out.push_str("\\'"),
            c if is_control(c) => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

/// Quotes literal text as a single bash word: integers bare, anything else
/// in double quotes.
pub fn quote(t: &str) -> String {
    if t.chars().any(is_control) {
        return ansi_c(t);
    }
    let digits = t.strip_prefix('-').unwrap_or(t);
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        return t.into();
    }
    format!("\"{}\"", dq_escape(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting() {
        assert_eq!(quote(""), r#""""#);
        assert_eq!(quote("42"), "42");
        assert_eq!(quote("a b"), r#""a b""#);
        assert_eq!(quote("it's"), r#""it's""#);
        assert_eq!(quote(r#"$x "y" `z` \"#), r#""\$x \"y\" \`z\` \\""#);
        assert_eq!(quote("a\nb"), r"$'a\nb'");
    }

    #[test]
    fn words() {
        let mut w = Word::lit("hi ");
        w.push(Word::var("name"));
        w.push(Word::lit("!"));
        assert_eq!(w.render(), r#""hi $name!""#);
        let mut w = Word::var("x");
        w.push(Word::lit("y"));
        assert_eq!(w.render(), r#""${x}y""#);
        let mut w = Word::lit("$a\n");
        w.push(Word::var("b"));
        assert_eq!(w.render(), r#""\$a"$'\n'"$b""#);
        let mut w = Word::lit("a\"$");
        w.push(Word::var("v"));
        w.push(Word::lit("_\n"));
        assert_eq!(w.render_inner(), "a\\\"\\$${v}_\n");
    }
}
