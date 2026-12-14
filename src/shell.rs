//! Where the literal text of a `$` template leaves off: at command level,
//! inside quotes, a command substitution, arithmetic, a `[[ ]]` test or a
//! heredoc body. Each place needs an interpolation written differently.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ctx {
    Command,
    Single,
    Double,
    /// Inside `$( )`: a new command level.
    Subst,
    /// Inside `$(( ))` or `(( ))`.
    Arith,
    /// Inside `[[ ]]`.
    Test,
    /// Inside a heredoc body, whose delimiter is unquoted.
    Heredoc,
    /// Inside a heredoc body with a quoted delimiter: nothing expands.
    QuotedHeredoc,
}

struct Frame {
    ctx: Ctx,
    /// Parentheses opened inside this frame.
    depth: u32,
}

struct Heredoc {
    delim: String,
    strip_tabs: bool,
    quoted: bool,
}

#[derive(Default)]
pub struct Lexer {
    stack: Vec<Frame>,
    /// Heredocs started on the current line, whose bodies begin after it.
    pending: Vec<Heredoc>,
    body: Option<Heredoc>,
    line: String,
}

impl Lexer {
    pub fn ctx(&self) -> Ctx {
        if let Some(h) = &self.body {
            if h.quoted {
                Ctx::QuotedHeredoc
            } else {
                Ctx::Heredoc
            }
        } else {
            self.stack.last().map_or(Ctx::Command, |f| f.ctx)
        }
    }

    /// True when every quote, substitution and heredoc that was opened is closed.
    pub fn closed(&self) -> bool {
        let body_closed = match &self.body {
            None => true,
            Some(h) => self.body_line_ends(h),
        };
        self.stack.is_empty() && self.pending.is_empty() && body_closed
    }

    fn body_line_ends(&self, h: &Heredoc) -> bool {
        let line = if h.strip_tabs {
            self.line.trim_start_matches('\t')
        } else {
            &self.line
        };
        line == h.delim
    }

    fn push(&mut self, ctx: Ctx) {
        self.stack.push(Frame { ctx, depth: 0 });
    }

    pub fn feed(&mut self, text: &str) {
        let cs: Vec<char> = text.chars().collect();
        let at = |i: usize| cs.get(i).copied();
        let mut i = 0;
        while i < cs.len() {
            let c = cs[i];
            if let Some(h) = self.body.take() {
                if c == '\n' {
                    if !self.body_line_ends(&h) {
                        self.body = Some(h);
                    } else if !self.pending.is_empty() {
                        self.body = Some(self.pending.remove(0));
                    }
                    self.line.clear();
                } else {
                    self.line.push(c);
                    self.body = Some(h);
                }
                i += 1;
                continue;
            }
            let ctx = self.ctx();
            match (ctx, c) {
                (Ctx::Single, '\'') => {
                    self.stack.pop();
                }
                (Ctx::Single, _) => {}
                (_, '\\') => i += 1,
                (Ctx::Double, '"') => {
                    self.stack.pop();
                }
                (_, '$') if at(i + 1) == Some('(') => {
                    if at(i + 2) == Some('(') {
                        self.push(Ctx::Arith);
                        i += 2;
                    } else {
                        self.push(Ctx::Subst);
                        i += 1;
                    }
                }
                (Ctx::Double, _) => {}
                (_, '\'') => self.push(Ctx::Single),
                (_, '"') => self.push(Ctx::Double),
                (Ctx::Arith, '(') => self.stack.last_mut().unwrap().depth += 1,
                (Ctx::Arith, ')') => {
                    let f = self.stack.last_mut().unwrap();
                    if f.depth > 0 {
                        f.depth -= 1;
                    } else {
                        self.stack.pop();
                        if at(i + 1) == Some(')') {
                            i += 1;
                        }
                    }
                }
                (Ctx::Arith, _) => {}
                (Ctx::Test, ']') if at(i + 1) == Some(']') => {
                    self.stack.pop();
                    i += 1;
                }
                (Ctx::Test, _) => {}
                (_, '(') if at(i + 1) == Some('(') => {
                    self.push(Ctx::Arith);
                    i += 1;
                }
                (Ctx::Subst, '(') => self.stack.last_mut().unwrap().depth += 1,
                (Ctx::Subst, ')') => {
                    let f = self.stack.last_mut().unwrap();
                    if f.depth > 0 {
                        f.depth -= 1;
                    } else {
                        self.stack.pop();
                    }
                }
                (_, '[') if at(i + 1) == Some('[') => {
                    self.push(Ctx::Test);
                    i += 1;
                }
                (_, '<') if at(i + 1) == Some('<') => {
                    if at(i + 2) == Some('<') {
                        i += 2;
                    } else {
                        i = self.heredoc_start(&cs, i + 2) - 1;
                    }
                }
                (_, '\n') if !self.pending.is_empty() => {
                    self.body = Some(self.pending.remove(0));
                    self.line.clear();
                }
                _ => {}
            }
            i += 1;
        }
    }

    /// Reads the delimiter after `<<`, returning the index after it.
    fn heredoc_start(&mut self, cs: &[char], mut i: usize) -> usize {
        let strip_tabs = cs.get(i) == Some(&'-');
        if strip_tabs {
            i += 1;
        }
        while matches!(cs.get(i), Some(' ' | '\t')) {
            i += 1;
        }
        let mut delim = String::new();
        let mut quoted = false;
        while let Some(&c) = cs.get(i) {
            if c.is_whitespace() || ";|&<>()".contains(c) {
                break;
            }
            if "'\"\\".contains(c) {
                quoted = true;
            } else {
                delim.push(c);
            }
            i += 1;
        }
        self.pending.push(Heredoc {
            delim,
            strip_tabs,
            quoted,
        });
        i
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(text: &str) -> (Ctx, bool) {
        let mut l = Lexer::default();
        l.feed(text);
        (l.ctx(), l.closed())
    }

    #[test]
    fn contexts() {
        assert_eq!(after("echo "), (Ctx::Command, true));
        assert_eq!(after("echo 'a"), (Ctx::Single, false));
        assert_eq!(after("echo \"a"), (Ctx::Double, false));
        assert_eq!(after("echo \"a\\\""), (Ctx::Double, false));
        assert_eq!(after("echo \"$(ls "), (Ctx::Subst, false));
        assert_eq!(after("echo \"$(ls (x) \"q\" "), (Ctx::Subst, false));
        assert_eq!(after("echo \"$(ls)\" "), (Ctx::Command, true));
        assert_eq!(after("echo $(( 1 + "), (Ctx::Arith, false));
        assert_eq!(after("echo $(( (1) + 2 )) "), (Ctx::Command, true));
        assert_eq!(after("(( i + "), (Ctx::Arith, false));
        assert_eq!(after("[[ -n "), (Ctx::Test, false));
        assert_eq!(after("[[ -n x ]] && echo "), (Ctx::Command, true));
        assert_eq!(after("cat <<< "), (Ctx::Command, true));
        assert_eq!(after("cat <<EOF"), (Ctx::Command, false));
        assert_eq!(after("cat <<EOF\nhi "), (Ctx::Heredoc, false));
        assert_eq!(
            after("cat <<'EOF' | wc\nhi\nEOF"),
            (Ctx::QuotedHeredoc, true)
        );
        assert_eq!(
            after("cat <<-EOF\n\thi\n\tEOF\necho "),
            (Ctx::Command, true)
        );
        assert_eq!(after("cat <<A <<B\na\nA\nb "), (Ctx::Heredoc, false));
        assert_eq!(after("cat <<A <<B\na\nA\nb\nB\n"), (Ctx::Command, true));
    }
}
