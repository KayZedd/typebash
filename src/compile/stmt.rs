//! Functions and statements.

use super::*;

impl Compiler {
    pub(super) fn signature(&mut self, f: &Function) -> R<()> {
        let Some(id) = &f.id else {
            return err(f.span, "function needs a name");
        };
        let name = id.name.as_str();
        self.check_name(name, id.span)?;
        if f.r#async || f.generator {
            return err(f.span, "async and generator functions are not supported");
        }
        if f.params.rest.is_some() {
            return err(f.params.span, "rest parameters are not supported");
        }
        let mut params = Vec::new();
        for p in &f.params.items {
            let Some(t) = &p.type_annotation else {
                return err(p.span, "parameters need a type annotation");
            };
            if p.initializer.is_some() || p.optional {
                return err(p.span, "optional and default parameters are not supported");
            }
            params.push(self.ty(&t.type_annotation)?);
        }
        let ret = match &f.return_type {
            Some(t) => self.ty(&t.type_annotation)?,
            None => Ty::Void,
        };
        if self.funcs.contains_key(name) {
            return err(id.span, format!("function `{name}` is declared twice"));
        }
        // A function named like a command the script runs would replace that command.
        let shadows = BASH_COMMANDS.contains(&name) || self.command_words.contains(name);
        let bash = if shadows {
            self.fresh(name)
        } else {
            name.to_string()
        };
        self.taken.insert(bash.clone());
        self.funcs
            .insert(name.to_string(), FnSig { bash, params, ret });
        Ok(())
    }

    pub(super) fn function(&mut self, f: &Function) -> R<()> {
        let id = f.id.as_ref().unwrap();
        let sig = self.funcs[id.name.as_str()].clone();
        self.ret = Some(sig.ret);
        self.tmp = 0;
        self.fn_scope = self.scopes.len();
        self.line(format!("{}() {{", sig.bash));
        self.indent += 1;
        self.scopes.push(HashMap::new());

        let mut scalars = Vec::new();
        let mut arrays = Vec::new();
        for (i, (p, &ty)) in f.params.items.iter().zip(&sig.params).enumerate() {
            let BindingPattern::BindingIdentifier(b) = &p.pattern else {
                return err(p.span, "destructuring parameters are not supported");
            };
            let bash = self.declare(b.name.as_str(), ty, false, Kind::Param, b.span)?;
            if ty.elem().is_some() {
                arrays.push((bash, positional(i + 1)));
            } else {
                scalars.push(format!("{bash}=\"{}\"", positional(i + 1)));
            }
        }
        // An array parameter refers to the caller's array (see `arr_arg`).
        for (bash, pos) in arrays {
            self.passes_arrays = true;
            self.line(format!("local -n {bash}=\"{pos}\""));
        }
        if !scalars.is_empty() {
            self.line(format!("local {}", scalars.join(" ")));
        }

        let before = self.lines.len();
        if let Some(body) = &f.body {
            for s in &body.statements {
                self.stmt(s)?;
            }
        }
        if self.lines.len() == before {
            self.line(":");
        }
        self.scopes.pop();
        self.indent -= 1;
        self.line("}");
        self.ret = None;
        self.fn_scope = 0;
        Ok(())
    }

    pub(super) fn stmt(&mut self, s: &Statement) -> R<()> {
        match s {
            Statement::VariableDeclaration(d) => self.var_decl(d),
            Statement::ExpressionStatement(e) => self.expr_stmt(&e.expression),
            Statement::IfStatement(i) => self.if_stmt(i, false),
            Statement::WhileStatement(w) => {
                let v = self.lower_cond(&w.test)?;
                let c = self.test(v, w.test.span())?;
                let head = std::mem::take(&mut self.pre);
                if head.is_empty() {
                    self.line(format!("while {c}; do"));
                } else {
                    // The setup must rerun every iteration, outside the condition list.
                    self.line("while true; do");
                    self.indent += 1;
                    for p in head {
                        self.line(p);
                    }
                    self.line(format!("{} || break", group(&c)));
                    self.indent -= 1;
                }
                self.body(|s| s.stmt(&w.body))?;
                self.line("done");
                Ok(())
            }
            Statement::ForStatement(f) => self.for_stmt(f),
            Statement::ForOfStatement(f) => self.for_of(f),
            Statement::BlockStatement(b) => {
                self.scopes.push(HashMap::new());
                for s in &b.body {
                    self.stmt(s)?;
                }
                self.scopes.pop();
                Ok(())
            }
            Statement::BreakStatement(b) if b.label.is_none() => {
                self.line("break");
                Ok(())
            }
            Statement::ContinueStatement(c) if c.label.is_none() => {
                self.line("continue");
                Ok(())
            }
            Statement::ReturnStatement(r) => self.return_stmt(r),
            Statement::ThrowStatement(t) => self.throw(t),
            Statement::EmptyStatement(_) => Ok(()),
            Statement::FunctionDeclaration(f) => {
                err(f.span, "functions must be declared at the top level")
            }
            Statement::ImportDeclaration(i) => match i.source.value.as_str() {
                Some("typebash") => Ok(()),
                // The loader has linked local imports.
                Some(p) if is_local(p) => Ok(()),
                _ => err(
                    i.span,
                    "only imports from \"typebash\" and from relative paths like \"./lib.ts\" are supported",
                ),
            },
            _ => err(s.span(), "unsupported statement"),
        }
    }

    pub(super) fn var_decl(&mut self, d: &VariableDeclaration) -> R<()> {
        if matches!(
            d.kind,
            VariableDeclarationKind::Using | VariableDeclarationKind::AwaitUsing
        ) || d.declare
        {
            return err(d.span, "unsupported declaration");
        }
        let konst = d.kind == VariableDeclarationKind::Const;
        for decl in &d.declarations {
            let BindingPattern::BindingIdentifier(id) = &decl.id else {
                return err(decl.span, "destructuring is not supported");
            };
            let annotated = match &decl.type_annotation {
                Some(t) => Some(self.ty(&t.type_annotation)?),
                None => None,
            };
            let Some(init) = &decl.init else {
                return err(
                    decl.span,
                    format!("give `{}` an initial value", id.name.as_str()),
                );
            };
            let val = self.lower_direct(init)?;
            let subst = matches!(init, Expression::TaggedTemplateExpression(_));
            let ty = match annotated {
                Some(t) => {
                    self.expect(&val, t, init.span())?;
                    t
                }
                None => match val.ty() {
                    Some(Ty::Void) => return err(init.span(), "void has no value"),
                    Some(t) => t,
                    None => {
                        return err(
                            decl.span,
                            "annotate the type of an empty array, e.g. `let a: string[] = []`",
                        );
                    }
                },
            };
            let span = decl.span;
            let bash = self.declare(id.name.as_str(), ty, konst, Kind::Local, id.span)?;
            self.store(&bash, val, true, subst, span)?;
        }
        Ok(())
    }

    /// Emits `name=value`, declaring it `local` when `declare` is set inside a function.
    pub(super) fn store(
        &mut self,
        name: &str,
        v: Val,
        declare: bool,
        subst: bool,
        span: Span,
    ) -> R<()> {
        let local = declare && self.in_fn();
        match v {
            Val::Arr { items, fresh, .. } => {
                if !fresh {
                    return err(
                        span,
                        "arrays are copied in bash; write [...name] to copy explicitly",
                    );
                }
                self.flush();
                let kw = if local { "local -a " } else { "" };
                self.line(format!("{kw}{name}=({items})"));
            }
            Val::Test(c) => {
                if local {
                    self.pre.push(format!("local {name}"));
                }
                self.flush();
                self.line(format!("if {c}; then {name}=1; else {name}=0; fi"));
            }
            Val::Void => return err(span, "void has no value"),
            v => {
                let rhs = match v {
                    Val::Num(a) | Val::Bool(a) => num_rhs(&a),
                    Val::Str(w) => w.render(),
                    _ => unreachable!(),
                };
                if local && subst {
                    self.pre.push(format!("local {name}"));
                }
                self.flush();
                let kw = if local && !subst { "local " } else { "" };
                self.line(format!("{kw}{name}={rhs}"));
            }
        }
        Ok(())
    }

    pub(super) fn expr_stmt(&mut self, e: &Expression) -> R<()> {
        match e {
            Expression::AssignmentExpression(a) => self.assign(a),
            Expression::UpdateExpression(u) => {
                let (target, cur) = self.update_target(&u.argument)?;
                let op = if u.operator == UpdateOperator::Increment {
                    "+"
                } else {
                    "-"
                };
                self.flush();
                self.line(format!("{target}=$(({cur} {op} 1))"));
                Ok(())
            }
            Expression::TaggedTemplateExpression(t) if is_ident(&t.tag, "$") => {
                let cmd = self.root(e, |s| s.command(&t.quasi))?;
                self.flush();
                self.line(cmd);
                Ok(())
            }
            Expression::ParenthesizedExpression(p) => self.expr_stmt(&p.expression),
            // Popping an empty array does nothing when the value is unused.
            Expression::CallExpression(c)
                if c.arguments.is_empty()
                    && let Expression::StaticMemberExpression(m) = &c.callee
                    && m.property.name == "pop" =>
            {
                let var = self.mutable_array(&m.object)?;
                self.flush();
                self.line(format!("if ((${{#{var}[@]}})); then unset '{var}[-1]'; fi"));
                Ok(())
            }
            _ => {
                let v = self.lower_direct(e)?;
                self.flush();
                if let Val::Test(c) = v {
                    // Keep side effects of the test command, ignore its status.
                    if !c.starts_with("[[") && !c.starts_with("((") {
                        self.line(format!("{} || true", group(&c)));
                    }
                }
                Ok(())
            }
        }
    }

    /// Bash assignment target and current value of a number variable or element.
    pub(super) fn update_target(&mut self, t: &SimpleAssignmentTarget) -> R<(String, String)> {
        match t {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                let var = self.assignable(id)?;
                if var.ty != Ty::Num {
                    return err(id.span, format!("cannot increment {}", var.ty.name()));
                }
                Ok((var.bash.clone(), var.bash))
            }
            SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                let (a, i, elem) = self.element_target(m, false, false)?;
                if elem != Ty::Num {
                    return err(m.span, "cannot increment a string");
                }
                Ok((format!("{a}[{i}]"), format!("{a}[{i}]")))
            }
            _ => err(t.span(), "unsupported assignment target"),
        }
    }

    pub(super) fn assignable(&self, id: &IdentifierReference) -> R<Var> {
        let Some(var) = self.lookup(id.name.as_str()) else {
            return err(id.span, format!("unknown name `{}`", id.name.as_str()));
        };
        if var.konst {
            return err(
                id.span,
                format!("cannot assign to const `{}`", id.name.as_str()),
            );
        }
        Ok(var.clone())
    }

    /// Array name, index (safe inside an assignment word) and element type.
    /// The index is checked at run time: an existing element, or with
    /// `append` the next one. JavaScript would leave a gap or, for a
    /// negative index, set a property; bash arrays cannot follow either.
    /// With `hold`, calls run after the target is read, so the index is
    /// taken first, as JavaScript does.
    pub(super) fn element_target(
        &mut self,
        m: &ComputedMemberExpression,
        append: bool,
        hold: bool,
    ) -> R<(String, String, Ty)> {
        let a = self.mutable_array(&m.object)?;
        let Expression::Identifier(id) = &m.object else {
            unreachable!()
        };
        let elem = self
            .lookup(id.name.as_str())
            .unwrap()
            .ty
            .elem()
            .unwrap_or(Ty::Str);
        let i = self.num(&m.expression)?;
        let i = if i.contains(' ') || hold && !is_int(&i) {
            self.set_tmp(&num_rhs(&i), false)
        } else {
            i
        };
        let max = if append {
            format!("\"${{#{a}[@]}}\"")
        } else {
            format!("$((${{#{a}[@]}} - 1))")
        };
        let at = if is_int(&i) {
            i.clone()
        } else {
            format!("$(({i}))")
        };
        self.helper("__tb_slot", &[max, at]);
        Ok((a, i, elem))
    }

    pub(super) fn assign(&mut self, a: &AssignmentExpression) -> R<()> {
        use AssignmentOperator as Op;
        let op = match a.operator {
            Op::Assign => None,
            Op::Addition => Some("+"),
            Op::Subtraction => Some("-"),
            Op::Multiplication => Some("*"),
            Op::Remainder => Some("%"),
            Op::Exponential => Some("**"),
            Op::Division => {
                return err(
                    a.span,
                    "`/=` would be integer division in bash; write x = Math.trunc(x / y)",
                );
            }
            _ => {
                return err(
                    a.span,
                    format!("unsupported operator `{}`", a.operator.as_str()),
                );
            }
        };
        let writers = self.calls_in(&a.right);
        let changes = |name: &str| writers.iter().any(|(_, _, w)| w.contains(name));
        let mut cur = String::new();
        let mut late = None;
        let (target, at, ty) = match &a.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                let var = self.assignable(id)?;
                (var.bash.clone(), var.bash, var.ty)
            }
            AssignmentTarget::ComputedMemberExpression(m) => {
                let name = match &m.object {
                    Expression::Identifier(id) => id.name.as_str(),
                    _ => "",
                };
                // JavaScript writes to the array it read before the right
                // side ran; whether that is still the variable's array is
                // known only at run time.
                if changes(&format!("{name}=")) {
                    return err(
                        a.span,
                        "the right side may assign this array a new value; compute it in a separate statement first",
                    );
                }
                let (arr, i, elem) = self.element_target(m, op.is_none(), !writers.is_empty())?;
                let at = format!("{arr}[{i}]");
                if changes(name) {
                    if op.is_none() {
                        // The right side may grow the array: check the index
                        // against its length after it.
                        late = self.pre.pop();
                        debug_assert!(late.as_ref().is_some_and(|l| l.starts_with("__tb_slot")));
                    } else {
                        // JavaScript reads the element before the right side.
                        cur = self.set_tmp(&format!("\"${{{at}}}\""), false);
                    }
                }
                (at.clone(), at, elem)
            }
            _ => return err(a.left.span(), "unsupported assignment target"),
        };
        if cur.is_empty() {
            cur = at;
        }
        if op.is_some()
            && let AssignmentTarget::AssignmentTargetIdentifier(id) = &a.left
            && changes(id.name.as_str())
        {
            // JavaScript reads the target before running the right side.
            cur = self.set_tmp(&format!("\"${cur}\""), false);
        }
        let subst = matches!(a.right, Expression::TaggedTemplateExpression(_));
        let v = self.lower_direct(&a.right)?;
        self.expect(&v, ty, a.right.span())?;
        self.pre.extend(late);
        match (op, v) {
            (None, v @ Val::Arr { .. })
                if let AssignmentTarget::AssignmentTargetIdentifier(id) = &a.left
                    && self
                        .lookup(id.name.as_str())
                        .is_some_and(|v| v.kind == Kind::Param) =>
            {
                // A new array for a parameter leaves the caller's array alone:
                // the parameter is pointed at new storage, filled first since
                // the value may read the parameter.
                let slot = self.slot();
                self.flush();
                self.line(format!("local -n {slot}=\"{slot}_${{#FUNCNAME[@]}}\""));
                self.store(&slot, v, false, subst, a.span)?;
                self.line(format!("local -n {target}=\"${{!{slot}}}\""));
                Ok(())
            }
            (None, v) => self.store(&target, v, false, subst, a.span),
            (Some("+"), Val::Str(w)) if cur == target => {
                self.flush();
                self.line(format!("{target}+={}", w.render()));
                Ok(())
            }
            (Some("+"), Val::Str(w)) => {
                let mut joined = Word::var(cur);
                joined.push(w);
                self.flush();
                self.line(format!("{target}={}", joined.render()));
                Ok(())
            }
            (Some(op), Val::Num(r)) => {
                self.flush();
                self.line(format!(
                    "{target}=$(({cur} {op} {}))",
                    operand(&r, op, true)
                ));
                Ok(())
            }
            (Some(op), v) => err(
                a.span,
                format!("`{op}=` is not supported on {}", ty_name(&v)),
            ),
        }
    }

    pub(super) fn if_stmt(&mut self, i: &IfStatement, elif: bool) -> R<()> {
        let v = self.lower_cond(&i.test)?;
        let c = self.test(v, i.test.span())?;
        // An `else if` whose condition needs setup becomes `else` + `if`, so the
        // setup does not run inside the condition list, where `set -e` is off.
        let nested = elif && !self.pre.is_empty();
        if nested {
            self.line("else");
            self.indent += 1;
        }
        if elif && !nested {
            self.line(format!("elif {c}; then"));
        } else {
            self.flush();
            self.line(format!("if {c}; then"));
        }
        self.body(|s| s.stmt(&i.consequent))?;
        match &i.alternate {
            Some(Statement::IfStatement(next)) => self.if_stmt(next, true)?,
            Some(alt) => {
                self.line("else");
                self.body(|s| s.stmt(alt))?;
                self.line("fi");
            }
            None => self.line("fi"),
        }
        if nested {
            self.indent -= 1;
            self.line("fi");
        }
        Ok(())
    }

    pub(super) fn for_stmt(&mut self, f: &ForStatement) -> R<()> {
        self.scopes.push(HashMap::new());
        let mut locals = Vec::new();
        let (pre, (init, test, update)) = self.capture(|s| {
            let init = match &f.init {
                None => String::new(),
                Some(ForStatementInit::VariableDeclaration(d)) => {
                    let mut parts = Vec::new();
                    for decl in &d.declarations {
                        let BindingPattern::BindingIdentifier(id) = &decl.id else {
                            return err(decl.span, "destructuring is not supported");
                        };
                        let Some(init) = &decl.init else {
                            return err(decl.span, "loop variables need an initial value");
                        };
                        let a = s.num(init)?;
                        let bash = s.declare(
                            id.name.as_str(),
                            Ty::Num,
                            d.kind == VariableDeclarationKind::Const,
                            Kind::Local,
                            id.span,
                        )?;
                        locals.push(bash.clone());
                        parts.push(format!("{bash} = {a}"));
                    }
                    parts.join(", ")
                }
                Some(init) => s.arith_update(init.as_expression().unwrap())?,
            };
            let test = match &f.test {
                None => String::new(),
                Some(t) => {
                    let v = s.lower_cond(t)?;
                    match v {
                        Val::Num(a) | Val::Bool(a) => a,
                        _ => {
                            return err(
                                t.span(),
                                "for loop conditions must be numeric; use a while loop",
                            );
                        }
                    }
                }
            };
            let update = match &f.update {
                None => String::new(),
                Some(u) => s.arith_update(u)?,
            };
            Ok((init, test, update))
        })?;
        if !pre.is_empty() {
            return err(
                f.span,
                "for loop headers must be plain arithmetic; use a while loop",
            );
        }
        if self.in_fn() && !locals.is_empty() {
            self.line(format!("local {}", locals.join(" ")));
        }
        self.line(format!("for (({init}; {test}; {update})); do"));
        self.body(|s| s.stmt(&f.body))?;
        self.line("done");
        self.scopes.pop();
        Ok(())
    }

    /// Arithmetic text for a for-loop update: `i++`, `i += 2`, `i = i * 2`.
    pub(super) fn arith_update(&mut self, e: &Expression) -> R<String> {
        match e {
            Expression::UpdateExpression(u) => {
                let (target, _) = self.update_target(&u.argument)?;
                Ok(format!(
                    "{target}{}",
                    if u.operator == UpdateOperator::Increment {
                        "++"
                    } else {
                        "--"
                    }
                ))
            }
            Expression::AssignmentExpression(a) => {
                let AssignmentTarget::AssignmentTargetIdentifier(id) = &a.left else {
                    return err(a.span, "unsupported assignment target");
                };
                use AssignmentOperator as Op;
                let var = self.assignable(id)?;
                if var.ty != Ty::Num {
                    return err(a.span, "for loop updates must be integer arithmetic");
                }
                let r = self.num(&a.right)?;
                let x = &var.bash;
                Ok(match a.operator {
                    Op::Assign
                    | Op::Addition
                    | Op::Subtraction
                    | Op::Multiplication
                    | Op::Remainder => {
                        format!("{x} {} {r}", a.operator.as_str())
                    }
                    Op::Exponential => format!("{x} = {x} ** {}", operand(&r, "**", true)),
                    Op::Division => {
                        return err(
                            a.span,
                            "`/=` would be integer division in bash; write x = Math.trunc(x / y)",
                        );
                    }
                    _ => {
                        return err(
                            a.span,
                            format!(
                                "`{}` is not supported in a for loop update; use +=, -=, *=, %=, **= or =",
                                a.operator.as_str()
                            ),
                        );
                    }
                })
            }
            Expression::SequenceExpression(s) => {
                let parts: R<Vec<String>> =
                    s.expressions.iter().map(|e| self.arith_update(e)).collect();
                Ok(parts?.join(", "))
            }
            _ => err(e.span(), "unsupported for loop expression"),
        }
    }

    pub(super) fn for_of(&mut self, f: &ForOfStatement) -> R<()> {
        if f.r#await {
            return err(f.span, "for await is not supported");
        }
        let ForStatementLeft::VariableDeclaration(d) = &f.left else {
            return err(
                f.left.span(),
                "declare the loop variable: for (const x of xs)",
            );
        };
        let [decl] = d.declarations.as_slice() else {
            return err(d.span, "declare exactly one loop variable");
        };
        let BindingPattern::BindingIdentifier(id) = &decl.id else {
            return err(decl.span, "destructuring is not supported");
        };
        // JavaScript reads the array element by element, so changes made by
        // the body are seen: such a loop walks the array by index.
        let mut live = false;
        let mut fx = Effects::default();
        fx.visit_statement(&f.body);
        let does = |key: String| fx.may_write(&self.writes, &key);
        for a in array_sources(&f.right) {
            if !does(format!("{a}[]")) {
                continue;
            }
            if array_ident(&f.right).is_none() {
                return err(
                    f.right.span(),
                    format!("the loop changes `{a}`; loop over it by name: for (... of {a})"),
                );
            }
            if does(format!("{a}=")) {
                return err(
                    f.right.span(),
                    format!(
                        "the loop both changes and reassigns `{a}`; iterate over a copy: for (... of [...{a}])"
                    ),
                );
            }
            live = true;
        }
        let v = self.lower(&f.right)?;
        let Val::Arr {
            elem, items, var, ..
        } = v
        else {
            return err(f.right.span(), "for...of needs an array");
        };
        let elem = elem.unwrap_or(Ty::Str);
        self.flush();
        self.scopes.push(HashMap::new());
        let konst = d.kind == VariableDeclarationKind::Const;
        let bash = self.declare(id.name.as_str(), elem, konst, Kind::Local, id.span)?;
        if live && let Some(a) = var {
            let i = self.decl_tmp(false);
            self.flush();
            if self.in_fn() {
                self.line(format!("local {bash}"));
            }
            self.line(format!("for (({i} = 0; {i} < ${{#{a}[@]}}; {i}++)); do"));
            self.indent += 1;
            self.line(format!("{bash}=\"${{{a}[{i}]}}\""));
            self.indent -= 1;
        } else {
            if self.in_fn() {
                self.line(format!("local {bash}"));
            }
            self.line(format!("for {bash} in {items}; do"));
        }
        self.body(|s| s.stmt(&f.body))?;
        self.line("done");
        self.scopes.pop();
        Ok(())
    }

    pub(super) fn return_stmt(&mut self, r: &ReturnStatement) -> R<()> {
        let Some(ret) = self.ret else {
            return err(r.span, "return outside of a function");
        };
        match (&r.argument, ret) {
            (None, Ty::Void) => {}
            (None, _) => return err(r.span, format!("this function must return {}", ret.name())),
            (Some(e), Ty::Void) => {
                return err(
                    e.span(),
                    "annotate the function's return type to return a value",
                );
            }
            (Some(e), ty) => {
                let v = self.lower_direct(e)?;
                self.expect(&v, ty, e.span())?;
                if let Val::Arr {
                    fresh: false,
                    var: Some(_),
                    ..
                } = &v
                    && array_sources(e)
                        .iter()
                        .any(|name| self.lookup(name).is_some_and(|v| v.kind != Kind::Local))
                {
                    return err(
                        e.span(),
                        "returning this array would copy it in bash; return [...name] instead",
                    );
                }
                match v {
                    Val::Num(a) | Val::Bool(a) if a == "__ret" => {}
                    Val::Str(Word(ref segs)) if matches!(segs.as_slice(), [Seg::Var(n)] if n == "__ret") =>
                        {}
                    Val::Arr {
                        var: Some(ref n), ..
                    } if n == "__reta" => {}
                    Val::Arr { items, .. } => {
                        self.flush();
                        self.line(format!("__reta=({items})"));
                    }
                    v => self.store("__ret", v, false, false, r.span)?,
                }
            }
        }
        self.flush();
        self.line("return 0");
        Ok(())
    }

    pub(super) fn throw(&mut self, t: &ThrowStatement) -> R<()> {
        let msg = match &t.argument {
            Expression::NewExpression(n) if is_ident(&n.callee, "Error") => {
                match n.arguments.first().and_then(|a| a.as_expression()) {
                    Some(e) => self.str_word(e)?,
                    None => Word::lit(""),
                }
            }
            e => return err(e.span(), "only `throw new Error(message)` is supported"),
        };
        self.flush();
        self.line(format!("printf 'Error: %s\\n' {} >&2", msg.render()));
        self.line("exit 1");
        Ok(())
    }
}
