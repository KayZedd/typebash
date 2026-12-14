//! Lowering of expressions: operators, literals, members.

use super::*;

impl Compiler {
    pub(super) fn lower(&mut self, e: &Expression) -> R<Val> {
        let cond = std::mem::take(&mut self.cond);
        self.cond = cond && matches!(e.without_parentheses(), Expression::LogicalExpression(_));
        self.root(e, |s| s.lower_inner(e))
    }

    /// Lowers an expression used only as a condition.
    pub(super) fn lower_cond(&mut self, e: &Expression) -> R<Val> {
        self.cond = true;
        self.lower(e)
    }

    /// Runs `f` for a whole expression, with its user calls known in advance.
    pub(super) fn root<T>(&mut self, e: &Expression, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        if self.depth > 0 {
            return f(self);
        }
        self.hazards = self.calls_in(e);
        self.depth += 1;
        let v = f(self);
        self.depth -= 1;
        self.hazards.clear();
        v
    }

    pub(super) fn calls_in(&self, e: &Expression) -> Vec<(u32, String, HashSet<String>)> {
        let mut c = Calls {
            funcs: &self.writes,
            found: Vec::new(),
        };
        c.visit_expression(e);
        c.found
    }

    /// The first call starting in `from..to` of the current expression that
    /// may change `key`: a name, `a[]` for elements or `a=` for a new array.
    pub(super) fn writer(&self, key: &str, from: u32, to: u32) -> Option<String> {
        self.hazards
            .iter()
            .find(|(start, _, w)| (from..to).contains(start) && w.contains(key))
            .map(|(_, f, _)| f.clone())
    }

    /// Array `v`, read at `obj`, for a use that ends at `to`. JavaScript holds
    /// on to the array it read: calls before `to` that change its elements
    /// are seen, one that assigns a new array is not.
    pub(super) fn hold_arr(&mut self, obj: &Expression, v: Val, to: u32) -> R<Val> {
        let (Some(id), Val::Arr { elem: Some(_), .. }) = (array_ident(obj), &v) else {
            return Ok(v);
        };
        let (name, end) = (id.name.as_str(), obj.span().end);
        let Some(f) = self.writer(&format!("{name}="), end, to) else {
            return Ok(v);
        };
        if let Some(g) = self.writer(&format!("{name}[]"), end, to) {
            return err(
                obj.span(),
                format!(
                    "`{g}` changes `{name}` and `{f}` assigns it a new array while it is in use; call them in separate statements"
                ),
            );
        }
        Ok(self.copy_arr(v))
    }

    /// A copy of array `v` as it is now.
    pub(super) fn copy_arr(&mut self, v: Val) -> Val {
        let Val::Arr {
            elem: Some(elem),
            items,
            ..
        } = v
        else {
            return v;
        };
        let t = self.decl_tmp(true);
        self.pre.push(format!("{t}=({items})"));
        Val::arr(elem, t, true)
    }

    /// True when a later call in the expression may change the array `obj`
    /// names, so a value read from it inline must be taken now.
    pub(super) fn changed_after(&self, obj: &Expression, end: u32) -> bool {
        array_ident(obj).is_some_and(|id| self.writer(id.name.as_str(), end, u32::MAX).is_some())
    }

    pub(super) fn lower_inner(&mut self, e: &Expression) -> R<Val> {
        match e {
            Expression::NumericLiteral(n) => {
                if !n.value.is_finite()
                    || n.value.fract() != 0.0
                    || n.value.abs() > 9007199254740991.0
                {
                    return err(
                        n.span,
                        "only integers are supported; bash has no floating point",
                    );
                }
                Ok(Val::Num(format!("{}", n.value as i64)))
            }
            Expression::StringLiteral(s) => {
                Ok(Val::Str(Word::lit(js_str(s.value.as_str(), s.span)?)))
            }
            Expression::BooleanLiteral(b) => Ok(Val::Bool(if b.value { "1" } else { "0" }.into())),
            Expression::TemplateLiteral(t) => self.template(t),
            Expression::Identifier(id) => self.ident(id),
            Expression::ParenthesizedExpression(p) => self.lower(&p.expression),
            Expression::TSNonNullExpression(x) => self.lower(&x.expression),
            Expression::ArrayExpression(a) => self.array_lit(a),
            Expression::UnaryExpression(u) => self.unary(u),
            Expression::BinaryExpression(b) => self.binary(b),
            Expression::LogicalExpression(l) => self.logical(l),
            Expression::ConditionalExpression(c) => self.ternary(c),
            Expression::CallExpression(c) => self.call(c, false),
            Expression::TaggedTemplateExpression(t) => self.tagged(t, false),
            Expression::StaticMemberExpression(m) => self.member(m),
            Expression::ComputedMemberExpression(m) => self.index(m),
            Expression::AssignmentExpression(_) | Expression::UpdateExpression(_) => err(
                e.span(),
                "assignments are statements in typebash; move this to its own line",
            ),
            _ => err(e.span(), "unsupported expression"),
        }
    }

    /// Like `lower`, but a call or command result may be read straight from
    /// `__ret`/`__reta`/`$(...)` because nothing else runs before it is used.
    pub(super) fn lower_direct(&mut self, e: &Expression) -> R<Val> {
        self.root(e, |s| match e {
            Expression::CallExpression(c) => s.call(c, true),
            Expression::TaggedTemplateExpression(t) => s.tagged(t, true),
            Expression::ParenthesizedExpression(p) => s.lower_direct(&p.expression),
            _ => s.lower_inner(e),
        })
    }

    pub(super) fn ident(&mut self, id: &IdentifierReference) -> R<Val> {
        let name = id.name.as_str();
        let Some(var) = self.lookup(name) else {
            if self.funcs.contains_key(name) {
                return err(id.span, "functions are not values; call it instead");
            }
            return err(id.span, format!("unknown name `{name}`"));
        };
        let mut bash = var.bash.clone();
        let ty = var.ty;
        if var.kind == Kind::Global
            && !var.konst
            && matches!(ty, Ty::Num | Ty::Bool | Ty::Str)
            && self.writer(name, id.span.end, u32::MAX).is_some()
        {
            // JavaScript reads the value now, before the call changes it.
            bash = self.set_tmp(&format!("\"${bash}\""), false);
        }
        Ok(match ty {
            Ty::Num => Val::Num(bash),
            Ty::Bool => Val::Bool(bash),
            Ty::Str => Val::Str(Word::var(bash)),
            ty @ (Ty::NumArr | Ty::StrArr) => Val::arr(ty.elem().unwrap(), bash, false),
            Ty::Void => unreachable!(),
        })
    }

    pub(super) fn template(&mut self, t: &TemplateLiteral) -> R<Val> {
        let mut w = Word::default();
        for (i, q) in t.quasis.iter().enumerate() {
            let Some(cooked) = &q.value.cooked else {
                return err(q.span, "invalid escape in template literal");
            };
            w.push(Word::lit(js_str(cooked.as_str(), q.span)?));
            if let Some(e) = t.expressions.get(i) {
                let v = self.lower(e)?;
                w.push(self.word(v, e.span())?);
            }
        }
        Ok(Val::Str(w))
    }

    pub(super) fn array_lit(&mut self, a: &ArrayExpression) -> R<Val> {
        let mut elem: Option<Ty> = None;
        let mut items = Vec::new();
        let mut unify = |t: Ty, span: Span| -> R<()> {
            match elem {
                Some(e) if e != t => {
                    err(span, format!("array mixes {} and {}", e.name(), t.name()))
                }
                _ => {
                    elem = Some(t);
                    Ok(())
                }
            }
        };
        for el in &a.elements {
            match el {
                ArrayExpressionElement::SpreadElement(s) => {
                    let v = self.lower(&s.argument)?;
                    let v = if self.changed_after(&s.argument, s.span.end) {
                        self.copy_arr(v)
                    } else {
                        v
                    };
                    let Val::Arr {
                        elem: e,
                        items: inner,
                        ..
                    } = v
                    else {
                        return err(s.span, "only arrays can be spread");
                    };
                    if let Some(e) = e {
                        unify(e, s.span)?;
                    }
                    if !inner.is_empty() {
                        items.push(inner);
                    }
                }
                ArrayExpressionElement::Elision(e) => {
                    return err(e.span, "array holes are not supported");
                }
                _ => {
                    let e = el.as_expression().unwrap();
                    let v = self.lower(e)?;
                    match v.ty() {
                        Some(Ty::Num) => unify(Ty::Num, e.span())?,
                        Some(Ty::Str) => unify(Ty::Str, e.span())?,
                        _ => return err(e.span(), "array elements must be numbers or strings"),
                    }
                    items.push(self.scalar_word(v, e.span())?.render());
                }
            }
        }
        Ok(Val::Arr {
            elem,
            items: items.join(" "),
            var: None,
            fresh: true,
        })
    }

    pub(super) fn unary(&mut self, u: &UnaryExpression) -> R<Val> {
        match u.operator {
            UnaryOperator::LogicalNot => match self.lower_cond(&u.argument)? {
                Val::Num(a) | Val::Bool(a) => Ok(Val::Bool(format!("!{}", paren(&a)))),
                v => {
                    let c = self.test(v, u.argument.span())?;
                    Ok(Val::Test(format!("! {}", group(&c))))
                }
            },
            UnaryOperator::UnaryNegation => {
                let a = self.num(&u.argument)?;
                Ok(Val::Num(if a == "0" {
                    a
                } else if is_int(&a) && !a.starts_with('-') {
                    format!("-{a}")
                } else if a.starts_with(['-', '+']) {
                    // `--x` would be a decrement in bash.
                    format!("-({a})")
                } else {
                    format!("-{}", paren(&a))
                }))
            }
            UnaryOperator::UnaryPlus => Ok(Val::Num(self.num(&u.argument)?)),
            _ => err(
                u.span,
                format!("unsupported operator `{}`", u.operator.as_str()),
            ),
        }
    }

    pub(super) fn binary(&mut self, b: &BinaryExpression) -> R<Val> {
        use BinaryOperator::*;
        let op = b.operator;
        if op == Division {
            return err(
                b.span,
                "`/` would be integer division in bash; write Math.trunc(a / b)",
            );
        }
        let l = self.lower(&b.left)?;
        let r = self.lower(&b.right)?;
        let (ls, rs) = (b.left.span(), b.right.span());
        match op {
            Addition if matches!(l, Val::Str(_)) || matches!(r, Val::Str(_)) => {
                let mut w = self.word(l, ls)?;
                w.push(self.word(r, rs)?);
                Ok(Val::Str(w))
            }
            Addition | Subtraction | Multiplication | Remainder | Exponential => {
                let (Val::Num(a), Val::Num(c)) = (&l, &r) else {
                    return err(
                        b.span,
                        format!(
                            "`{}` needs numbers, found {} and {}",
                            op.as_str(),
                            ty_name(&l),
                            ty_name(&r)
                        ),
                    );
                };
                Ok(Val::Num(format!(
                    "{} {} {}",
                    operand(a, op.as_str(), false),
                    op.as_str(),
                    operand(c, op.as_str(), true)
                )))
            }
            Equality | StrictEquality | Inequality | StrictInequality => {
                let eq = matches!(op, Equality | StrictEquality);
                match (l.ty(), r.ty()) {
                    (Some(Ty::Str), Some(Ty::Str)) => {
                        let (a, c) = (self.word(l, ls)?, self.word(r, rs)?);
                        Ok(Val::Test(format!(
                            "[[ {} {} {} ]]",
                            a.render(),
                            if eq { "==" } else { "!=" },
                            c.render()
                        )))
                    }
                    (Some(lt @ (Ty::Num | Ty::Bool)), Some(rt)) if lt == rt => {
                        let (a, c) = (self.arith(l, ls)?, self.arith(r, rs)?);
                        let o = if eq { "==" } else { "!=" };
                        Ok(Val::Bool(format!(
                            "{} {o} {}",
                            operand(&a, o, false),
                            operand(&c, o, true)
                        )))
                    }
                    _ => err(
                        b.span,
                        format!("cannot compare {} with {}", ty_name(&l), ty_name(&r)),
                    ),
                }
            }
            LessThan | LessEqualThan | GreaterThan | GreaterEqualThan => {
                let (Val::Num(a), Val::Num(c)) = (&l, &r) else {
                    return err(
                        b.span,
                        format!(
                            "`{}` needs numbers, found {} and {}",
                            op.as_str(),
                            ty_name(&l),
                            ty_name(&r)
                        ),
                    );
                };
                let o = op.as_str();
                Ok(Val::Bool(format!(
                    "{} {o} {}",
                    operand(a, o, false),
                    operand(c, o, true)
                )))
            }
            _ => err(b.span, format!("unsupported operator `{}`", op.as_str())),
        }
    }

    pub(super) fn logical(&mut self, l: &LogicalExpression) -> R<Val> {
        let cond = std::mem::take(&mut self.cond);
        if l.operator == LogicalOperator::Coalesce {
            return self.coalesce(l);
        }
        let and = l.operator == LogicalOperator::And;
        self.cond = cond;
        let lv = self.lower(&l.left)?;
        let (rp, rv) = self.capture(|s| {
            s.cond = cond;
            s.lower(&l.right)
        })?;
        let (ls, rs) = (l.left.span(), l.right.span());
        match (lv.ty(), rv.ty()) {
            (Some(Ty::Bool), Some(Ty::Bool)) => {
                if let (Val::Bool(a), Val::Bool(c), true) = (&lv, &rv, rp.is_empty()) {
                    let o = if and { "&&" } else { "||" };
                    return Ok(Val::Bool(format!(
                        "{} {o} {}",
                        operand(a, o, false),
                        operand(c, o, true)
                    )));
                }
                self.test_logical(and, lv, rp, rv, ls, rs)
            }
            (Some(t @ (Ty::Str | Ty::Num)), Some(u)) if t == u => {
                // `a || b` and `a && b` return one of their operands.
                let (t, value) = match lv {
                    Val::Str(w) => {
                        let v = self.set_tmp(&w.render(), false);
                        (v.clone(), Val::Str(Word::var(v)))
                    }
                    Val::Num(a) => {
                        let v = self.set_tmp(&num_rhs(&a), false);
                        (v.clone(), Val::Num(v))
                    }
                    _ => unreachable!(),
                };
                let truthy = if value.ty() == Some(Ty::Str) {
                    format!("[[ -n ${t} ]]")
                } else {
                    format!("(({t}))")
                };
                let rhs = match rv {
                    Val::Str(w) => w.render(),
                    Val::Num(a) => num_rhs(&a),
                    _ => unreachable!(),
                };
                let mut then = rp;
                then.push(format!("{t}={rhs}"));
                let c = if and { truthy } else { format!("! {truthy}") };
                self.pre
                    .push(format!("if {c}; then {}; fi", then.join("; ")));
                Ok(value)
            }
            (Some(Ty::Str | Ty::Num | Ty::Bool), Some(Ty::Str | Ty::Num | Ty::Bool)) if cond => {
                self.test_logical(and, lv, rp, rv, ls, rs)
            }
            (Some(a), Some(b)) if a != b => err(
                l.span,
                format!(
                    "`{}` of {} and {} gives one of the two values; use a ternary, or use it only as a condition",
                    l.operator.as_str(),
                    a.name(),
                    b.name()
                ),
            ),
            _ => err(
                l.span,
                format!("cannot combine {} and {}", ty_name(&lv), ty_name(&rv)),
            ),
        }
    }

    /// Short-circuit `&&`/`||`. Setup for the right side runs only when the
    /// right side is evaluated, and never inside a condition list, where bash
    /// ignores `set -e`.
    pub(super) fn test_logical(
        &mut self,
        and: bool,
        lv: Val,
        rp: Vec<String>,
        rv: Val,
        ls: Span,
        rs: Span,
    ) -> R<Val> {
        let a = self.test(lv, ls)?;
        let (rp2, c) = self.capture(|s| s.test(rv, rs))?;
        let mut pre = rp;
        pre.extend(rp2);
        if pre.is_empty() {
            let op = if and { "&&" } else { "||" };
            return Ok(Val::Test(format!("{} {op} {}", group(&a), group(&c))));
        }
        let t = self.decl_tmp(false);
        let (init, other, not) = if and { (0, 1, "") } else { (1, 0, "! ") };
        pre.push(format!("if {not}{}; then {t}={other}; fi", group(&c)));
        self.pre.push(format!("{t}={init}"));
        self.pre.push(format!(
            "if {not}{}; then {}; fi",
            group(&a),
            pre.join("; ")
        ));
        Ok(Val::Bool(t))
    }

    /// `process.env.X ?? fallback`: the fallback is used only when X is unset.
    pub(super) fn coalesce(&mut self, l: &LogicalExpression) -> R<Val> {
        let Some(name) = env_name(&l.left) else {
            return err(l.span, "`??` is only supported on process.env values");
        };
        let (rp, rw) = self.capture(|s| s.str_word(&l.right))?;
        let t = self.set_tmp(&format!("\"${{{name}-}}\""), false);
        let mut then = rp;
        then.push(format!("{t}={}", rw.render()));
        self.pre.push(format!(
            "if [[ ! -v {name} ]]; then {}; fi",
            then.join("; ")
        ));
        Ok(Val::Str(Word::var(t)))
    }

    pub(super) fn ternary(&mut self, c: &ConditionalExpression) -> R<Val> {
        let tv = self.lower_cond(&c.test)?;
        let (ap, av) = self.capture(|s| s.lower(&c.consequent))?;
        let (bp, bv) = self.capture(|s| s.lower(&c.alternate))?;
        if let (
            Val::Arr {
                elem: ae,
                items: ai,
                fresh: af,
                ..
            },
            Val::Arr {
                elem: be,
                items: bi,
                fresh: bf,
                ..
            },
        ) = (&av, &bv)
        {
            let elem = match (ae, be) {
                (Some(x), Some(y)) if x != y => {
                    return err(
                        c.span,
                        format!(
                            "both branches must have the same type, found {} and {}",
                            ty_name(&av),
                            ty_name(&bv)
                        ),
                    );
                }
                (Some(x), _) | (None, Some(x)) => *x,
                (None, None) => return err(c.span, "give one branch a non-empty array"),
            };
            let cond = self.test(tv, c.test.span())?;
            let t = self.decl_tmp(true);
            let branch = |mut pre: Vec<String>, items: &str| {
                pre.push(format!("{t}=({items})"));
                pre.join("; ")
            };
            let (a, b) = (branch(ap, ai), branch(bp, bi));
            self.pre.push(format!("if {cond}; then {a}; else {b}; fi"));
            // A branch naming an existing array would alias it in JavaScript.
            return Ok(Val::arr(elem, t, *af && *bf));
        }
        let ty = match (av.ty(), bv.ty()) {
            (Some(a), Some(b)) if a == b && matches!(a, Ty::Num | Ty::Str | Ty::Bool) => a,
            _ => {
                return err(
                    c.span,
                    format!(
                        "both branches must have the same scalar type, found {} and {}",
                        ty_name(&av),
                        ty_name(&bv)
                    ),
                );
            }
        };
        if let (Val::Num(t) | Val::Bool(t), true) = (&tv, ap.is_empty() && bp.is_empty())
            && let (Val::Num(a) | Val::Bool(a), Val::Num(b) | Val::Bool(b)) = (&av, &bv)
        {
            let s = format!(
                "{} ? {} : {}",
                operand(t, "?", false),
                operand(a, "?", true),
                operand(b, "?", true)
            );
            return Ok(if ty == Ty::Num {
                Val::Num(s)
            } else {
                Val::Bool(s)
            });
        }
        let cond = self.test(tv, c.test.span())?;
        let t = self.decl_tmp(false);
        let branch = |s: &mut Self, mut pre: Vec<String>, v: Val, span: Span| -> R<String> {
            let (p2, rhs) = s.capture(|s| {
                Ok(match v {
                    Val::Str(w) => w.render(),
                    v => num_rhs(&s.arith(v, span)?),
                })
            })?;
            pre.extend(p2);
            pre.push(format!("{t}={rhs}"));
            Ok(pre.join("; "))
        };
        let a = branch(self, ap, av, c.consequent.span())?;
        let b = branch(self, bp, bv, c.alternate.span())?;
        self.pre.push(format!("if {cond}; then {a}; else {b}; fi"));
        Ok(match ty {
            Ty::Num => Val::Num(t),
            Ty::Bool => Val::Bool(t),
            _ => Val::Str(Word::var(t)),
        })
    }

    pub(super) fn member(&mut self, m: &StaticMemberExpression) -> R<Val> {
        let prop = m.property.name.as_str();
        if let Some(name) = env_name_member(m) {
            return Ok(Val::Str(Word::exp(format!("${{{name}-}}"))));
        }
        if self.is_global(&m.object, "process") && prop == "argv" {
            self.uses_argv = true;
            return Ok(Val::arr(Ty::Str, "__argv".into(), false));
        }
        if prop != "length" {
            return err(m.property.span, format!("unsupported property `{prop}`"));
        }
        let obj = self.lower(&m.object)?;
        match obj {
            Val::Str(w) => {
                let v = self.str_var(w);
                Ok(Val::Num(format!("${{#{v}}}")))
            }
            v @ Val::Arr { .. } => {
                let a = self.arr_var(&v);
                let n = format!("${{#{a}[@]}}");
                Ok(Val::Num(if self.changed_after(&m.object, m.span.end) {
                    self.set_tmp(&n, false)
                } else {
                    n
                }))
            }
            other => err(m.span, format!("{} has no length", ty_name(&other))),
        }
    }

    pub(super) fn index(&mut self, m: &ComputedMemberExpression) -> R<Val> {
        let obj = self.lower(&m.object)?;
        let obj = self.hold_arr(&m.object, obj, m.span.end)?;
        match obj {
            Val::Arr {
                elem: Some(elem), ..
            } => {
                let a = self.arr_var(&obj);
                let i = self.num(&m.expression)?;
                // `${a[i]}`, not `a[i]`: arithmetic reads a missing element as 0
                // even under `set -u`. A negative index would count from the end.
                let i = if is_index(&i) {
                    i
                } else {
                    format!(
                        "{} < 0 ? ${{#{a}[@]}} : {}",
                        operand(&i, "?", false),
                        operand(&i, "?", true)
                    )
                };
                let read = format!("${{{a}[{i}]}}");
                if self.changed_after(&m.object, m.span.end) {
                    // Read now: a later call changes the array.
                    let t = self.set_tmp(&format!("\"{read}\""), false);
                    return Ok(if elem == Ty::Num {
                        Val::Num(t)
                    } else {
                        Val::Str(Word::var(t))
                    });
                }
                Ok(if elem == Ty::Num {
                    Val::Num(read)
                } else {
                    Val::Str(Word::exp(read))
                })
            }
            Val::Str(w) => {
                let v = self.str_var(w);
                let i = self.num(&m.expression)?;
                Ok(Val::Str(Word::exp(char_at(&v, &i))))
            }
            other => err(m.span, format!("cannot index {}", ty_name(&other))),
        }
    }

    /// True when `e` names a builtin object the user has not shadowed.
    pub(super) fn is_global(&self, e: &Expression, name: &str) -> bool {
        is_ident(e, name) && self.lookup(name).is_none()
    }
}
