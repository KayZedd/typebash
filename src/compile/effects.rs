//! What each function changes, for evaluation order and live loops.

use super::*;

/// What a function body changes directly: names it assigns, updates or
/// pushes to, and the functions it calls. A change to the elements of array
/// `a` is also recorded as `a[]`, and a new value for the variable as `a=`.
#[derive(Default)]
pub(super) struct Effects {
    pub(super) writes: HashSet<String>,
    pub(super) calls: HashSet<String>,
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
                self.calls.insert(id.name.to_string());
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
pub(super) fn function_writes(funcs: &[&Function]) -> HashMap<String, HashSet<String>> {
    let mut direct: HashMap<String, Effects> = HashMap::new();
    for f in funcs {
        if let (Some(id), Some(body)) = (&f.id, &f.body) {
            let mut e = Effects::default();
            e.visit_function_body(body);
            direct.insert(id.name.to_string(), e);
        }
    }
    let mut writes: HashMap<String, HashSet<String>> = direct
        .iter()
        .map(|(k, e)| (k.clone(), e.writes.clone()))
        .collect();
    loop {
        let mut changed = false;
        for (name, e) in &direct {
            let mut add = HashSet::new();
            for callee in &e.calls {
                if let Some(w) = writes.get(callee) {
                    add.extend(w.iter().cloned());
                }
            }
            let mine = writes.get_mut(name).unwrap();
            let before = mine.len();
            mine.extend(add);
            changed |= mine.len() != before;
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
                if let Some(w) = self.funcs.get(id.name.as_str()) {
                    self.found
                        .push((it.span.start, format!("{}()", id.name), w.clone()));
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
