//! What each function changes, for evaluation order and live loops.

use super::*;

/// What a function body changes directly: names it assigns, updates or
/// pushes to, and the functions it calls. A change to the elements of array
/// `a` is also recorded as `a[]`, and a new value for the variable as `a=`.
/// In what a function changes, `#i` means the elements of the array passed
/// as its parameter `i`: arrays are passed by reference.
#[derive(Default)]
pub(super) struct Effects {
    pub(super) writes: HashSet<String>,
    /// Each call to a function, with the arrays each argument may name.
    pub(super) calls: Vec<(String, Vec<Vec<String>>)>,
}

impl Effects {
    /// True when the body may change `key`, through the functions it calls too.
    pub(super) fn may_write(&self, funcs: &HashMap<String, HashSet<String>>, key: &str) -> bool {
        self.writes.contains(key)
            || self
                .calls
                .iter()
                .any(|(f, args)| call_writes(funcs, f, args).is_some_and(|w| w.contains(key)))
    }
}

/// The arrays each argument of a call may name.
fn call_args(it: &CallExpression) -> Vec<Vec<String>> {
    it.arguments
        .iter()
        .map(|a| match a.as_expression() {
            Some(e) => array_sources(e).into_iter().map(String::from).collect(),
            None => Vec::new(),
        })
        .collect()
}

/// What a call to user function `f` may change, or `None` for any other
/// function: what `f` changes, with each array it changes through a
/// parameter replaced by the arrays passed there.
pub(super) fn call_writes(
    funcs: &HashMap<String, HashSet<String>>,
    f: &str,
    args: &[Vec<String>],
) -> Option<HashSet<String>> {
    let w = funcs.get(f)?;
    let mut out = HashSet::new();
    for key in w {
        match key.strip_prefix('#').and_then(|i| i.parse::<usize>().ok()) {
            Some(i) => {
                for a in args.get(i).into_iter().flatten() {
                    out.insert(a.clone());
                    out.insert(format!("{a}[]"));
                }
            }
            None => {
                out.insert(key.clone());
            }
        }
    }
    Some(out)
}

impl<'a> Visit<'a> for Effects {
    fn visit_assignment_expression(&mut self, it: &AssignmentExpression<'a>) {
        match &it.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                self.writes.insert(id.name.to_string());
                self.writes.insert(format!("{}=", id.name));
            }
            AssignmentTarget::ComputedMemberExpression(m) => {
                if let Expression::Identifier(id) = &m.object {
                    self.writes.insert(id.name.to_string());
                    self.writes.insert(format!("{}[]", id.name));
                }
            }
            _ => {}
        }
        walk::walk_assignment_expression(self, it);
    }
    fn visit_update_expression(&mut self, it: &UpdateExpression<'a>) {
        match &it.argument {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                self.writes.insert(id.name.to_string());
                self.writes.insert(format!("{}=", id.name));
            }
            SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                if let Expression::Identifier(id) = &m.object {
                    self.writes.insert(id.name.to_string());
                    self.writes.insert(format!("{}[]", id.name));
                }
            }
            _ => {}
        }
        walk::walk_update_expression(self, it);
    }
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        match &it.callee {
            Expression::Identifier(id) => {
                self.calls.push((id.name.to_string(), call_args(it)));
            }
            Expression::StaticMemberExpression(m) => {
                if let Expression::Identifier(id) = &m.object
                    && matches!(m.property.name.as_str(), "push" | "pop")
                {
                    self.writes.insert(id.name.to_string());
                    self.writes.insert(format!("{}[]", id.name));
                }
            }
            _ => {}
        }
        walk::walk_call_expression(self, it);
    }
}

/// Every name each function may change, through the functions it calls too.
/// A parameter is reported as `#i` for its elements, never by name.
pub(super) fn function_writes(funcs: &[&Function]) -> HashMap<String, HashSet<String>> {
    let mut direct: Vec<(String, Vec<String>, Effects)> = Vec::new();
    for f in funcs {
        if let (Some(id), Some(body)) = (&f.id, &f.body) {
            let mut e = Effects::default();
            e.visit_function_body(body);
            let params = f
                .params
                .items
                .iter()
                .map(|p| match &p.pattern {
                    BindingPattern::BindingIdentifier(b) => b.name.to_string(),
                    _ => String::new(),
                })
                .collect();
            direct.push((id.name.to_string(), params, e));
        }
    }
    let mut writes: HashMap<String, HashSet<String>> = HashMap::new();
    loop {
        let mut changed = false;
        for (name, params, e) in &direct {
            let mut all = e.writes.clone();
            for (callee, args) in &e.calls {
                if let Some(w) = call_writes(&writes, callee, args) {
                    all.extend(w);
                }
            }
            let mut mine = HashSet::new();
            for key in all {
                let base = key.trim_end_matches("[]").trim_end_matches('=');
                match params.iter().position(|p| p == base) {
                    Some(i) if key.ends_with("[]") => {
                        mine.insert(format!("#{i}"));
                    }
                    Some(_) => {}
                    None => {
                        mine.insert(key);
                    }
                }
            }
            let before = writes.get(name).map_or(0, HashSet::len);
            let entry = writes.entry(name.clone()).or_default();
            entry.extend(mine);
            changed |= entry.len() != before;
        }
        if !changed {
            return writes;
        }
    }
}

/// The calls in an expression that may change variables: user functions and
/// `push`/`pop` on an array variable. Each is its start offset, a name for
/// messages and what it may change, keyed as in [`Effects`].
pub(super) struct Calls<'f> {
    pub(super) funcs: &'f HashMap<String, HashSet<String>>,
    pub(super) found: Vec<(u32, String, HashSet<String>)>,
}

impl<'a> Visit<'a> for Calls<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        match &it.callee {
            Expression::Identifier(id) => {
                if let Some(w) = call_writes(self.funcs, id.name.as_str(), &call_args(it)) {
                    self.found
                        .push((it.span.start, format!("{}()", id.name), w));
                }
            }
            Expression::StaticMemberExpression(m) => {
                if let Expression::Identifier(id) = &m.object
                    && matches!(m.property.name.as_str(), "push" | "pop")
                {
                    let w = [id.name.to_string(), format!("{}[]", id.name)];
                    self.found.push((
                        it.span.start,
                        format!("{}.{}()", id.name, m.property.name),
                        w.into_iter().collect(),
                    ));
                }
            }
            _ => {}
        }
        walk::walk_call_expression(self, it);
    }
}
