//! Calls: user functions, builtins, string and array methods.

use super::*;

impl Compiler {
    pub(super) fn call(&mut self, c: &CallExpression, direct: bool) -> R<Val> {
        if c.optional {
            return err(c.span, "optional calls are not supported");
        }
        let mut args = Vec::new();
        for a in &c.arguments {
            match a.as_expression() {
                Some(e) => args.push(e),
                None => return err(a.span(), "spread arguments are not supported"),
            }
        }
        match &c.callee {
            Expression::Identifier(id) => {
                let name = id.name.as_str();
                if let Some(sig) = self.funcs.get(name).cloned() {
                    return self.user_call(name, &sig, &args, c.span, direct);
                }
                match name {
                    "parseInt" | "Number" => {
                        let n = if name == "parseInt" { 1..=2 } else { 1..=1 };
                        self.arity(&args, n, c.span)?;
                        // 0 picks 16 for a `0x` prefix and 10 otherwise.
                        let radix = match args.get(1) {
                            None => "0".to_string(),
                            Some(Expression::NumericLiteral(r))
                                if !(r.value == 0.0
                                    || (2.0..=36.0).contains(&r.value)
                                        && r.value.fract() == 0.0) =>
                            {
                                return err(r.span(), "the radix must be 0 or from 2 to 36");
                            }
                            Some(r) => num_word(&self.num(r)?).render(),
                        };
                        let w = self.str_word(args[0])?.render();
                        if name == "parseInt" {
                            self.helper("__tb_parse_int", &[w, radix]);
                        } else {
                            self.helpers.insert("__tb_trim");
                            self.helper("__tb_number", &[w]);
                        }
                        Ok(self.ret_val(Ty::Num, direct))
                    }
                    "String" => {
                        self.arity(&args, 1..=1, c.span)?;
                        let v = self.lower(args[0])?;
                        Ok(Val::Str(self.word(v, args[0].span())?))
                    }
                    _ => err(id.span, format!("unknown function `{name}`")),
                }
            }
            Expression::StaticMemberExpression(m) => self.method(m, &args, c.span, direct),
            _ => err(c.callee.span(), "unsupported call"),
        }
    }

    pub(super) fn arity(
        &self,
        args: &[&Expression],
        n: std::ops::RangeInclusive<usize>,
        span: Span,
    ) -> R<()> {
        if n.contains(&args.len()) {
            return Ok(());
        }
        let want = if n.start() == n.end() {
            n.start().to_string()
        } else {
            format!("{} to {}", n.start(), n.end())
        };
        err(
            span,
            format!("expected {want} arguments, found {}", args.len()),
        )
    }

    pub(super) fn user_call(
        &mut self,
        name: &str,
        sig: &FnSig,
        args: &[&Expression],
        span: Span,
        direct: bool,
    ) -> R<Val> {
        self.arity(args, sig.params.len()..=sig.params.len(), span)?;
        let mut cmd = sig.bash.clone();
        // Arrays are passed by reference: the name of the variable that holds
        // the array (see `arr_arg`).
        let mut slots: Vec<(String, String, String)> = Vec::new();
        for (i, (arg, &ty)) in args.iter().zip(&sig.params).enumerate() {
            let v = self.lower(arg)?;
            self.expect(&v, ty, arg.span())?;
            cmd.push(' ');
            match v {
                Val::Arr { .. } => {
                    let v = self.hold_arr(arg, v, span.end)?;
                    self.passes_arrays = true;
                    let word = self.arr_arg(name, i, arg, v, &mut slots)?;
                    cmd.push_str(&word);
                }
                v => cmd.push_str(&self.scalar_word(v, arg.span())?.render()),
            }
        }
        for (slot, local, _) in &slots {
            let decl = self.slot_decl(slot);
            self.pre.extend(decl);
            self.pre.push(format!("{slot}=(\"${{{local}[@]}}\")"));
        }
        self.pre.push(cmd);
        for (slot, local, _) in slots {
            self.pre.push(format!("{local}=(\"${{{slot}[@]}}\")"));
        }
        Ok(self.ret_val(sig.ret, direct))
    }

    /// The word that passes array `v`, argument `i` of a call to `f`, by
    /// reference. A nameref resolves to the innermost variable of its name,
    /// so only names no function declares are passed: a global, the array a
    /// parameter refers to, or storage keyed by the call depth. A local array
    /// is copied into such storage just before the call and back after it, in
    /// `slots`; nothing else can see a local while the call runs.
    fn arr_arg(
        &mut self,
        f: &str,
        i: usize,
        arg: &Expression,
        v: Val,
        slots: &mut Vec<(String, String, String)>,
    ) -> R<String> {
        let Val::Arr {
            items, var, fresh, ..
        } = v
        else {
            unreachable!()
        };
        if !fresh {
            if let Some(id) = array_ident(arg)
                && let Some(var) = self.lookup(id.name.as_str()).cloned()
            {
                let name = id.name.as_str();
                let writes = self.writes.get(f);
                let does = |key: String| writes.is_some_and(|w| w.contains(&key));
                let rebinds = var.kind == Kind::Global && does(format!("{name}="));
                if rebinds && (does(format!("#{i}")) || does(format!("{name}[]"))) {
                    return err(
                        arg.span(),
                        format!(
                            "`{f}()` both changes `{name}` and assigns it a new array, so the array it was given cannot be followed; pass a copy: [...{name}]"
                        ),
                    );
                }
                return Ok(match var.kind {
                    // A new array for the global leaves the one passed in
                    // alone, and nothing changes that one: pass a copy.
                    Kind::Global if rebinds => self.fill_slot(&items),
                    Kind::Global if self.globals.contains(name) => var.bash,
                    Kind::Param => format!("\"${{!{}}}\"", var.bash),
                    _ => {
                        if let Some((_, _, word)) = slots.iter().find(|(_, l, _)| *l == var.bash) {
                            return Ok(word.clone());
                        }
                        let slot = self.slot();
                        let word = self.slot_word(&slot);
                        slots.push((slot, var.bash, word.clone()));
                        word
                    }
                });
            }
            if var.as_deref() == Some("__argv") {
                return Ok("__argv".into());
            }
            if self
                .writes
                .get(f)
                .is_some_and(|w| w.contains(&format!("#{i}")))
            {
                return err(
                    arg.span(),
                    format!(
                        "`{f}()` changes this array, so pass an array variable, not a choice between arrays"
                    ),
                );
            }
        }
        Ok(self.fill_slot(&items))
    }

    /// New storage holding `items`, as the word that passes it.
    fn fill_slot(&mut self, items: &str) -> String {
        let slot = self.slot();
        let decl = self.slot_decl(&slot);
        self.pre.extend(decl);
        self.pre.push(format!("{slot}=({items})"));
        self.slot_word(&slot)
    }

    /// A new name for storage of an array passed by reference. Top-level
    /// names get a suffix no function's temporary has.
    pub(super) fn slot(&mut self) -> String {
        self.tmp += 1;
        let r = format!("__r{}", self.tmp);
        if self.in_fn() { r } else { format!("{r}_0") }
    }

    /// Storage for an array passed by reference, unique to this call site and
    /// call depth so a recursive call cannot shadow it. In a function it is
    /// reached through a nameref named `slot`.
    fn slot_decl(&self, slot: &str) -> Option<String> {
        self.in_fn()
            .then(|| format!("local -n {slot}=\"{slot}_${{#FUNCNAME[@]}}\""))
    }

    fn slot_word(&self, slot: &str) -> String {
        if self.in_fn() {
            format!("\"${{!{slot}}}\"")
        } else {
            slot.to_string()
        }
    }

    pub(super) fn method(
        &mut self,
        m: &StaticMemberExpression,
        args: &[&Expression],
        span: Span,
        direct: bool,
    ) -> R<Val> {
        let name = m.property.name.as_str();
        let obj = &m.object;

        if self.is_global(obj, "console") {
            let stderr = match name {
                "log" | "info" => false,
                "error" | "warn" => true,
                _ => return err(m.property.span, format!("unsupported console.{name}")),
            };
            let mut w = Word::default();
            for (i, a) in args.iter().enumerate() {
                if i > 0 {
                    w.push(Word::lit(" "));
                }
                let v = self.lower(a)?;
                w.push(self.word(v, a.span())?);
            }
            let redirect = if stderr { " >&2" } else { "" };
            let line = if args.is_empty() {
                format!("echo{redirect}")
            } else {
                format!("printf '%s\\n' {}{redirect}", w.render())
            };
            self.pre.push(line);
            return Ok(Val::Void);
        }
        if self.is_global(obj, "process") && name == "exit" {
            self.arity(args, 0..=1, span)?;
            let code = match args.first() {
                Some(a) => format!("exit {}", num_rhs(&self.num(a)?)),
                None => "exit".into(),
            };
            self.pre.push(code);
            return Ok(Val::Void);
        }
        if self.is_global(obj, "env") {
            let var = match args.first() {
                Some(Expression::StringLiteral(s)) => js_str(s.value.as_str(), s.span)?,
                _ => return err(span, format!("env.{name} takes a string literal name")),
            };
            if !valid_ident(&var) {
                return err(
                    args[0].span(),
                    format!("`{var}` is not a valid environment variable name"),
                );
            }
            return match name {
                "require" => {
                    self.arity(args, 1..=1, span)?;
                    Ok(Val::Str(Word::exp(format!(
                        "${{{var}:?{var} is required}}"
                    ))))
                }
                "get" => {
                    self.arity(args, 1..=2, span)?;
                    match args.get(1) {
                        None => Ok(Val::Str(Word::exp(format!("${{{var}-}}")))),
                        Some(d) => {
                            let w = self.str_word(d)?;
                            let fallback = match w.0.as_slice() {
                                [Seg::Lit(t)]
                                    if !t.is_empty()
                                        && t.chars().all(|c| {
                                            c.is_ascii_alphanumeric() || "_./:@%+,=-".contains(c)
                                        }) =>
                                {
                                    t.clone()
                                }
                                _ => format!("${}", self.str_var(w)),
                            };
                            Ok(Val::Str(Word::exp(format!("${{{var}-{fallback}}}"))))
                        }
                    }
                }
                _ => err(m.property.span, format!("unsupported env.{name}")),
            };
        }
        if self.is_global(obj, "Math") {
            return self.math(name, args, span, direct);
        }

        let recv = self.lower(obj)?;
        match recv {
            Val::Str(w) => self.str_method(name, w, args, span, direct),
            Val::Arr { .. } if name == "push" => {
                if let Some(id) = array_ident(obj)
                    && let Some(f) = self.writer(&format!("{}=", id.name), obj.span().end, span.end)
                {
                    return err(
                        span,
                        format!(
                            "`{f}` assigns `{0}` a new array before this push; call it in a separate statement first",
                            id.name
                        ),
                    );
                }
                self.arr_method(name, recv, obj, args, span, direct)
            }
            Val::Arr { .. } => {
                let recv = self.hold_arr(obj, recv, span.end)?;
                self.arr_method(name, recv, obj, args, span, direct)
            }
            other => err(
                m.property.span,
                format!("{} has no method `{name}`", ty_name(&other)),
            ),
        }
    }

    pub(super) fn math(
        &mut self,
        name: &str,
        args: &[&Expression],
        span: Span,
        direct: bool,
    ) -> R<Val> {
        match name {
            "trunc" => {
                self.arity(args, 1..=1, span)?;
                let mut e = args[0];
                while let Expression::ParenthesizedExpression(p) = e {
                    e = &p.expression;
                }
                if let Expression::BinaryExpression(b) = e
                    && b.operator == BinaryOperator::Division
                {
                    let (l, r) = (self.num(&b.left)?, self.num(&b.right)?);
                    return Ok(Val::Num(format!(
                        "{} / {}",
                        operand(&l, "/", false),
                        operand(&r, "/", true)
                    )));
                }
                Ok(Val::Num(self.num(e)?))
            }
            "abs" => {
                self.arity(args, 1..=1, span)?;
                let a = self.num(args[0])?;
                let v = self.num_var(a);
                Ok(Val::Num(format!("{v} < 0 ? -{v} : {v}")))
            }
            "min" | "max" => {
                if args.is_empty() {
                    return err(span, format!("Math.{name} needs at least one argument"));
                }
                let mut words = Vec::new();
                for a in args {
                    let n = self.num(a)?;
                    words.push(num_word(&n).render());
                }
                self.helper(
                    if name == "min" {
                        "__tb_min"
                    } else {
                        "__tb_max"
                    },
                    &words,
                );
                Ok(self.ret_val(Ty::Num, direct))
            }
            _ => err(span, format!("unsupported Math.{name}")),
        }
    }

    pub(super) fn str_method(
        &mut self,
        name: &str,
        w: Word,
        args: &[&Expression],
        span: Span,
        direct: bool,
    ) -> R<Val> {
        let v = self.str_var(w);
        let mut words = Vec::new();
        let (min, max, types): (usize, usize, &[Ty]) = match name {
            "toUpperCase" | "toLowerCase" | "trim" => (0, 0, &[]),
            "includes" | "startsWith" | "endsWith" | "indexOf" | "split" => (1, 1, &[Ty::Str]),
            "replace" | "replaceAll" => (2, 2, &[Ty::Str, Ty::Str]),
            "slice" => (1, 2, &[Ty::Num, Ty::Num]),
            "repeat" | "charAt" => (1, 1, &[Ty::Num]),
            _ => return err(span, format!("unsupported string method `{name}`")),
        };
        self.arity(args, min..=max, span)?;
        for (a, &ty) in args.iter().zip(types) {
            let val = self.lower(a)?;
            self.expect(&val, ty, a.span())?;
            words.push(val);
        }
        let word_of =
            |s: &mut Self, i: usize| -> R<Word> { s.scalar_word(words[i].clone(), args[i].span()) };
        Ok(match name {
            "toUpperCase" | "toLowerCase" | "trim" => {
                let f = match name {
                    "toUpperCase" => "__tb_upper",
                    "toLowerCase" => "__tb_lower",
                    _ => "__tb_trim",
                };
                self.helper(f, &[format!("\"${v}\"")]);
                self.ret_val(Ty::Str, direct)
            }
            "includes" => Val::Test(format!("[[ ${v} == *{}* ]]", word_of(self, 0)?.render())),
            "startsWith" => Val::Test(format!("[[ ${v} == {}* ]]", word_of(self, 0)?.render())),
            "endsWith" => Val::Test(format!("[[ ${v} == *{} ]]", word_of(self, 0)?.render())),
            "indexOf" => {
                let w = word_of(self, 0)?.render();
                self.helper("__tb_index_of", &[format!("\"${v}\""), w]);
                self.ret_val(Ty::Num, direct)
            }
            "split" => {
                let w = word_of(self, 0)?.render();
                self.helper("__tb_split", &[format!("\"${v}\""), w]);
                self.ret_val(Ty::StrArr, direct)
            }
            "replace" | "replaceAll" => {
                let p = word_of(self, 0)?;
                let r = word_of(self, 1)?;
                let plain = |w: &Word| match w.0.as_slice() {
                    [Seg::Lit(t)] => Some(t.clone()),
                    _ => None,
                };
                // A known, non-empty pattern and a replacement without `$`
                // patterns can use bash's own substitution.
                if plain(&p).is_some_and(|t| !t.is_empty())
                    && plain(&r).is_some_and(|t| !t.contains('$'))
                {
                    let p = self.str_var(p);
                    let r = self.str_var(r);
                    let op = if name == "replace" { "/" } else { "//" };
                    Val::Str(Word::exp(format!("${{{v}{op}\"${p}\"/\"${r}\"}}")))
                } else {
                    let all = if name == "replace" { "0" } else { "1" };
                    self.helper(
                        "__tb_replace",
                        &[format!("\"${v}\""), p.render(), r.render(), all.into()],
                    );
                    self.ret_val(Ty::Str, direct)
                }
            }
            "slice" => {
                let mut a = vec![format!("\"${v}\"")];
                for i in 0..args.len() {
                    a.push(word_of(self, i)?.render());
                }
                self.helper("__tb_slice", &a);
                self.ret_val(Ty::Str, direct)
            }
            "repeat" => {
                let n = word_of(self, 0)?.render();
                self.helper("__tb_repeat", &[format!("\"${v}\""), n]);
                self.ret_val(Ty::Str, direct)
            }
            "charAt" => {
                let Val::Num(i) = &words[0] else {
                    unreachable!()
                };
                Val::Str(Word::exp(char_at(&v, i)))
            }
            _ => unreachable!(),
        })
    }

    pub(super) fn arr_method(
        &mut self,
        name: &str,
        recv: Val,
        obj: &Expression,
        args: &[&Expression],
        span: Span,
        direct: bool,
    ) -> R<Val> {
        let Val::Arr { elem, .. } = &recv else {
            unreachable!()
        };
        let elem = elem.unwrap_or(Ty::Str);
        match name {
            "push" | "pop" => {
                let var = self.mutable_array(obj)?;
                if name == "pop" {
                    self.arity(args, 0..=0, span)?;
                    // JavaScript gives undefined, which has no place in a
                    // number or string.
                    self.pre.push(format!(
                        "if ((${{#{var}[@]}} == 0)); then echo 'typebash: pop() of an empty array' >&2; exit 1; fi"
                    ));
                    let t = self.set_tmp(&format!("\"${{{var}[-1]}}\""), false);
                    self.pre.push(format!("unset '{var}[-1]'"));
                    return Ok(if elem == Ty::Num {
                        Val::Num(t)
                    } else {
                        Val::Str(Word::var(t))
                    });
                }
                let mut words = Vec::new();
                for a in args {
                    let v = self.lower(a)?;
                    self.expect(&v, elem, a.span())?;
                    words.push(self.scalar_word(v, a.span())?.render());
                }
                self.pre.push(format!("{var}+=({})", words.join(" ")));
                Ok(Val::Void)
            }
            "join" => {
                self.arity(args, 0..=1, span)?;
                let sep = match args.first() {
                    Some(a) => self.str_word(a)?.render(),
                    None => "\",\"".into(),
                };
                let a = self.arr_var(&recv);
                self.helper("__tb_join", &[sep, format!("\"${{{a}[@]}}\"")]);
                Ok(self.ret_val(Ty::Str, direct))
            }
            "includes" | "indexOf" => {
                self.arity(args, 1..=1, span)?;
                let v = self.lower(args[0])?;
                self.expect(&v, elem, args[0].span())?;
                let w = self.scalar_word(v, args[0].span())?.render();
                let a = self.arr_var(&recv);
                if name == "includes" {
                    self.helpers.insert("__tb_has");
                    let test = format!("__tb_has {w} \"${{{a}[@]}}\"");
                    if self.changed_after(obj, span.end) {
                        return Ok(Val::Bool(self.test_to_bool(&test)));
                    }
                    return Ok(Val::Test(test));
                }
                self.helper("__tb_index_of_arr", &[w, format!("\"${{{a}[@]}}\"")]);
                Ok(self.ret_val(Ty::Num, direct))
            }
            "slice" => {
                self.arity(args, 0..=2, span)?;
                let mut words = Vec::new();
                for a in args {
                    words.push(num_word(&self.num(a)?).render());
                }
                while words.len() < 2 {
                    words.push(if words.is_empty() {
                        "0".into()
                    } else {
                        "\"\"".into()
                    });
                }
                let a = self.arr_var(&recv);
                words.push(format!("\"${{{a}[@]}}\""));
                self.helper("__tb_slice_arr", &words);
                Ok(self.ret_val(Ty::array_of(elem), direct))
            }
            _ => err(span, format!("unsupported array method `{name}`")),
        }
    }

    /// The bash name of an array variable that may be changed in place.
    pub(super) fn mutable_array(&self, e: &Expression) -> R<String> {
        let Expression::Identifier(id) = e else {
            return err(e.span(), "only array variables can be changed in place");
        };
        Ok(self.lookup(id.name.as_str()).unwrap().bash.clone())
    }
}
