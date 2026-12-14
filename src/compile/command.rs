//! `$` and `ok` command templates.

use super::*;

impl Compiler {
    pub(super) fn tagged(&mut self, t: &TaggedTemplateExpression, direct: bool) -> R<Val> {
        let tag = match &t.tag {
            Expression::Identifier(id) if matches!(id.name.as_str(), "$" | "ok") => {
                id.name.as_str()
            }
            _ => {
                return err(
                    t.tag.span(),
                    "only $`...` and ok`...` tagged templates are supported",
                );
            }
        };
        let cmd = self.command(&t.quasi)?;
        if tag == "ok" {
            return Ok(Val::Test(cmd));
        }
        let subst = format!("$({cmd})");
        if direct {
            return Ok(Val::Str(Word::exp(subst)));
        }
        Ok(Val::Str(Word::var(self.set_tmp(&subst, true))))
    }

    /// Shell text of a `$` template: literal parts are shell syntax, every
    /// interpolation is one quoted word (an array becomes one word per element).
    /// Plain characters touching an interpolation join its quotes, so
    /// `./${dir}/bin` becomes `"./$dir/bin"`. Inside quotes the template
    /// already has, an interpolation becomes part of that quoted string.
    pub(super) fn command(&mut self, q: &TemplateLiteral) -> R<String> {
        // Characters that mean the same inside and outside double quotes.
        let plain = |c: char| c.is_ascii_alphanumeric() || "_./:@%+,-".contains(c);
        let mut cmd = String::new();
        let mut lexer = Lexer::default();
        let mut open: Option<Word> = None;
        for (i, part) in q.quasis.iter().enumerate() {
            let mut raw = part.value.raw.as_str();
            let next = q.expressions.get(i);
            lexer.feed(raw);
            let ctx = lexer.ctx();
            let word_level = matches!(ctx, Ctx::Command | Ctx::Subst);
            if let Some(w) = open.as_mut() {
                let n = raw.find(|c| !plain(c)).unwrap_or(raw.len());
                w.push(Word::lit(&raw[..n]));
                raw = &raw[n..];
                if !raw.is_empty() || next.is_none() {
                    cmd.push_str(&open.take().unwrap().render());
                }
            }
            // A plain prefix of the next interpolation joins it only after a
            // word break: `~/${x}` and `a=${x}` keep their unquoted meaning.
            let mut lead = "";
            if next.is_some() && open.is_none() && word_level {
                let n = raw.rfind(|c| !plain(c)).map_or(0, |k| k + 1);
                if n == 0 && cmd.is_empty() || raw[..n].ends_with(char::is_whitespace) {
                    lead = &raw[n..];
                    raw = &raw[..n];
                }
            }
            cmd.push_str(raw);
            let Some(e) = next else { continue };
            let v = self.lower(e)?;
            if !word_level {
                cmd.push_str(&self.embed(ctx, v, e.span())?);
                continue;
            }
            match v {
                Val::Arr { items, .. } => {
                    let breaks = |c: char| c.is_whitespace() || "|&;()".contains(c);
                    let after = q.quasis[i + 1].value.raw.as_str();
                    let alone = open.is_none()
                        && lead.is_empty()
                        && cmd.chars().last().is_none_or(breaks)
                        && after.chars().next().is_none_or(breaks);
                    if !alone {
                        return err(
                            e.span(),
                            "an array must be a separate argument; use .join() to build one string",
                        );
                    }
                    cmd.push_str(&items);
                }
                v => {
                    let mut w = Word::lit(lead);
                    w.push(self.word(v, e.span())?);
                    match open.as_mut() {
                        Some(o) => o.push(w),
                        None => open = Some(w),
                    }
                }
            }
        }
        if let Some(w) = open {
            cmd.push_str(&w.render());
        }
        if !lexer.closed() {
            return err(
                q.span,
                "unterminated quote, substitution, test or heredoc in command",
            );
        }
        let cmd = cmd.trim().to_string();
        if cmd.is_empty() {
            return err(q.span, "empty command");
        }
        Ok(cmd)
    }

    /// An interpolation inside quotes, arithmetic or a test, as shell text.
    pub(super) fn embed(&mut self, ctx: Ctx, v: Val, span: Span) -> R<String> {
        if let Val::Arr { .. } = v {
            return err(
                span,
                "arrays can only be separate command arguments; use .join()",
            );
        }
        let numeric = matches!(v, Val::Num(_) | Val::Bool(_) | Val::Test(_));
        match ctx {
            Ctx::Double => Ok(self.word(v, span)?.render_inner()),
            Ctx::Single => Ok(format!("'{}'", self.word(v, span)?.render())),
            Ctx::Arith if numeric => Ok(self.word(v, span)?.render_inner()),
            Ctx::Arith => err(
                span,
                "only numbers can be interpolated into shell arithmetic, where a string would run as code",
            ),
            Ctx::Test if numeric => Ok(self.word(v, span)?.render()),
            Ctx::Test => err(
                span,
                "strings cannot be interpolated into [[ ]], where they can run as code; use ok`test ...` or compare in TypeScript",
            ),
            // Bash expands `${t}` in the body once; the value is not parsed again.
            Ctx::Heredoc => {
                let w = self.word(v, span)?;
                Ok(format!("${{{}}}", self.str_var(w)))
            }
            Ctx::QuotedHeredoc => err(
                span,
                "a heredoc with a quoted delimiter does not expand values; leave the delimiter unquoted: <<EOF",
            ),
            Ctx::Command | Ctx::Subst => unreachable!(),
        }
    }
}
