//! Type checking and lowering of the supported TypeScript subset to bash.
//!
//! Expressions lower to a `Val`. Anything that must run before the value can be
//! read (function calls, command substitutions, temporaries) is pushed to
//! `self.pre` and flushed right before the statement that uses it.

mod call;
mod command;
mod effects;
mod expr;
mod names;
mod stmt;
mod util;

use std::collections::{BTreeSet, HashMap, HashSet};

use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_span::{GetSpan, Span};

use crate::Error;
use crate::runtime;
use crate::shell::{Ctx, Lexer};
use crate::word::{Seg, Word};

type R<T> = Result<T, Error>;

fn err<T>(span: Span, msg: impl Into<String>) -> R<T> {
    Err(Error {
        offset: span.start as usize,
        message: msg.into(),
    })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Ty {
    Num,
    Str,
    Bool,
    Void,
    NumArr,
    StrArr,
}

impl Ty {
    fn name(self) -> &'static str {
        match self {
            Ty::Num => "number",
            Ty::Str => "string",
            Ty::Bool => "boolean",
            Ty::Void => "void",
            Ty::NumArr => "number[]",
            Ty::StrArr => "string[]",
        }
    }
    fn elem(self) -> Option<Ty> {
        match self {
            Ty::NumArr => Some(Ty::Num),
            Ty::StrArr => Some(Ty::Str),
            _ => None,
        }
    }
    fn array_of(elem: Ty) -> Ty {
        if elem == Ty::Num {
            Ty::NumArr
        } else {
            Ty::StrArr
        }
    }
}

#[derive(Clone, Debug)]
enum Val {
    /// Arithmetic expression text.
    Num(String),
    /// Arithmetic expression text evaluating to 0 or 1.
    Bool(String),
    /// A command whose exit status is the boolean value.
    Test(String),
    Str(Word),
    Arr {
        elem: Option<Ty>,
        /// Words for an array literal body, e.g. `"${a[@]}"` or `1 2 3`.
        items: String,
        /// Variable holding the array, if any.
        var: Option<String>,
        /// True when the array is a new value that cannot alias a user variable.
        fresh: bool,
    },
    Void,
}

impl Val {
    fn ty(&self) -> Option<Ty> {
        Some(match self {
            Val::Num(_) => Ty::Num,
            Val::Bool(_) | Val::Test(_) => Ty::Bool,
            Val::Str(_) => Ty::Str,
            Val::Arr { elem, .. } => Ty::array_of((*elem)?),
            Val::Void => Ty::Void,
        })
    }
    fn arr(elem: Ty, var: String, fresh: bool) -> Val {
        Val::Arr {
            elem: Some(elem),
            items: format!("\"${{{var}[@]}}\""),
            var: Some(var),
            fresh,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Global,
    Local,
    Param,
}

#[derive(Clone)]
struct Var {
    bash: String,
    ty: Ty,
    konst: bool,
    kind: Kind,
}

#[derive(Clone)]
struct FnSig {
    bash: String,
    params: Vec<Ty>,
    ret: Ty,
}

use effects::*;
use names::*;
pub(crate) use util::is_local;
use util::*;

/// A top-level statement, with `export` taken off.
enum Top<'p, 'a> {
    Func(&'p Function<'a>),
    Var(&'p VariableDeclaration<'a>),
    Stmt(&'p Statement<'a>),
}

fn top<'p, 'a>(s: &'p Statement<'a>) -> R<Top<'p, 'a>> {
    const EXPORT: &str = "export a function or variable where it is declared: `export function f()` or `export const x`";
    match s {
        Statement::FunctionDeclaration(f) => Ok(Top::Func(f)),
        Statement::VariableDeclaration(d) => Ok(Top::Var(d)),
        Statement::ExportDeclaration(e) => match &e.declaration {
            Declaration::FunctionDeclaration(f) => Ok(Top::Func(f)),
            Declaration::VariableDeclaration(d) => Ok(Top::Var(d)),
            _ => err(e.span, EXPORT),
        },
        // `export {}` only marks the file as a module.
        Statement::ExportNamedDeclaration(e) if e.specifiers.is_empty() => Ok(Top::Stmt(s)),
        Statement::ExportNamedDeclaration(_)
        | Statement::ExportFromDeclaration(_)
        | Statement::ExportDefaultDeclaration(_)
        | Statement::ExportAllDeclaration(_)
        | Statement::TSExportAssignment(_)
        | Statement::TSNamespaceExportDeclaration(_) => err(s.span(), EXPORT),
        _ => Ok(Top::Stmt(s)),
    }
}

pub struct Compiler {
    /// Local imports are allowed: the program came from files on disk.
    files: bool,
    funcs: HashMap<String, FnSig>,
    /// TypeScript names of top-level variables, visible inside functions.
    globals: HashSet<String>,
    /// Names a user variable may not take in bash.
    reserved: HashSet<String>,
    /// Every bash name in use, for generating fresh ones.
    taken: HashSet<String>,
    /// Words used in shell commands: functions with these names are renamed.
    command_words: HashSet<String>,
    scopes: Vec<HashMap<String, Var>>,
    /// Return type of the function being compiled, `None` at top level.
    ret: Option<Ty>,
    /// Index of the first scope that belongs to the current function.
    fn_scope: usize,
    lines: Vec<String>,
    indent: usize,
    pre: Vec<String>,
    tmp: usize,
    helpers: BTreeSet<&'static str>,
    uses_argv: bool,
    uses_bool: bool,
    /// Arrays passed to functions by name look unused to ShellCheck.
    passes_arrays: bool,
    /// Names each user function may change.
    writes: HashMap<String, HashSet<String>>,
    /// Calls in the expression being lowered that may change variables (see
    /// [`Calls`]). They run before the expression itself, so a read earlier in
    /// the source is taken first.
    hazards: Vec<(u32, String, HashSet<String>)>,
    depth: usize,
    /// The logical expression about to be lowered is read only for its
    /// truth, so its operands may have different types.
    cond: bool,
}

impl Compiler {
    /// Compiles the programs in the order their top-level code runs. An
    /// error comes with the index of the program it is in.
    pub fn compile(programs: &[&Program], files: bool) -> Result<String, (usize, Error)> {
        let mut names = Names::default();
        let mut tops = Vec::new();
        for (i, program) in programs.iter().enumerate() {
            names.visit_program(program);
            for s in &program.body {
                tops.push((i, top(s).map_err(|e| (i, e))?));
            }
        }
        let funcs: Vec<&Function> = tops
            .iter()
            .filter_map(|(_, t)| match t {
                Top::Func(f) => Some(*f),
                _ => None,
            })
            .collect();
        let mut reserved: HashSet<String> = BASH_VARS.iter().map(|s| s.to_string()).collect();
        reserved.extend(names.env.iter().cloned());
        let mut taken = names.declared.clone();
        taken.extend(reserved.iter().cloned());
        taken.extend(BASH_COMMANDS.iter().map(|s| s.to_string()));

        let mut c = Compiler {
            files,
            funcs: HashMap::new(),
            globals: HashSet::new(),
            reserved,
            taken,
            command_words: names.command_words,
            scopes: vec![HashMap::new()],
            ret: None,
            fn_scope: 0,
            lines: Vec::new(),
            indent: 0,
            pre: Vec::new(),
            tmp: 0,
            helpers: BTreeSet::new(),
            uses_argv: false,
            uses_bool: false,
            passes_arrays: false,
            writes: function_writes(&funcs),
            hazards: Vec::new(),
            cond: false,
            depth: 0,
        };

        for (i, t) in &tops {
            match t {
                Top::Func(f) => c.signature(f).map_err(|e| (*i, e))?,
                Top::Var(d) => {
                    for decl in &d.declarations {
                        if let BindingPattern::BindingIdentifier(id) = &decl.id {
                            c.globals.insert(id.name.as_str().to_string());
                        }
                    }
                }
                Top::Stmt(_) => {}
            }
        }

        // Top level first, so function bodies can see every global.
        for (i, t) in &tops {
            match t {
                Top::Func(_) => Ok(()),
                Top::Var(d) => c.var_decl(d),
                Top::Stmt(s) => c.stmt(s),
            }
            .map_err(|e| (*i, e))?;
        }
        let main = std::mem::take(&mut c.lines);

        let mut functions = Vec::new();
        for (i, t) in &tops {
            if let Top::Func(f) = t {
                c.function(f).map_err(|e| (*i, e))?;
                functions.push(std::mem::take(&mut c.lines).join("\n"));
            }
        }

        let mut header = "#!/usr/bin/env bash\n# Generated by typebash.\n".to_string();
        if c.passes_arrays {
            header += "# Arrays are passed to functions by name.\n# shellcheck disable=SC2034\n";
        }
        let mut sections = vec![header + "set -euo pipefail\nshopt -s inherit_errexit"];
        if !c.helpers.is_empty() {
            let helpers: Vec<&str> = c.helpers.iter().map(|h| runtime::helper(h)).collect();
            sections.push(helpers.join("\n\n"));
        }
        let mut setup = Vec::new();
        if c.uses_bool {
            setup.push("__tb_bool=(false true)".to_string());
        }
        if c.uses_argv {
            setup.push("__argv=(\"$BASH\" \"$0\" \"$@\")".to_string());
        }
        if !setup.is_empty() {
            sections.push(setup.join("\n"));
        }
        sections.extend(functions);
        if !main.is_empty() {
            sections.push(main.join("\n"));
        }
        Ok(sections.join("\n\n") + "\n")
    }

    // ---- names and scopes ----

    fn fresh(&mut self, base: &str) -> String {
        let base = base.trim_start_matches('_');
        let base = if base.is_empty() { "v" } else { base };
        let mut n = 1;
        loop {
            let name = format!("{base}_{n}");
            if self.taken.insert(name.clone()) {
                return name;
            }
            n += 1;
        }
    }

    fn check_name(&self, name: &str, span: Span) -> R<()> {
        if !valid_ident(name) {
            return err(
                span,
                format!("`{name}` is not a valid bash name; use ASCII letters, digits and _"),
            );
        }
        if name.starts_with("__") {
            return err(span, "names starting with `__` are reserved for typebash");
        }
        if BUILTINS.contains(&name) {
            return err(span, format!("`{name}` shadows a typebash builtin"));
        }
        Ok(())
    }

    fn in_fn(&self) -> bool {
        self.ret.is_some()
    }

    fn lookup(&self, name: &str) -> Option<&Var> {
        self.scopes.iter().rev().find_map(|s| s.get(name))
    }

    fn declare(&mut self, name: &str, ty: Ty, konst: bool, kind: Kind, span: Span) -> R<String> {
        self.check_name(name, span)?;
        if self.funcs.contains_key(name) {
            return err(span, format!("`{name}` is already a function"));
        }
        let floor = if self.in_fn() { self.fn_scope } else { 0 };
        if self.scopes[floor..].iter().any(|s| s.contains_key(name)) {
            return err(
                span,
                format!("`{name}` is already declared; shadowing is not supported"),
            );
        }
        let collides =
            self.reserved.contains(name) || (self.in_fn() && self.globals.contains(name));
        let bash = if collides {
            self.fresh(name)
        } else {
            name.to_string()
        };
        let kind = if self.in_fn() || kind == Kind::Param {
            kind
        } else {
            Kind::Global
        };
        self.scopes.last_mut().unwrap().insert(
            name.to_string(),
            Var {
                bash: bash.clone(),
                ty,
                konst,
                kind,
            },
        );
        Ok(bash)
    }

    fn tmp(&mut self) -> String {
        self.tmp += 1;
        format!("__t{}", self.tmp)
    }

    /// Stores `rhs` in a new temporary and returns its name.
    fn set_tmp(&mut self, rhs: &str, subst: bool) -> String {
        let t = self.tmp();
        if !self.in_fn() {
            self.pre.push(format!("{t}={rhs}"));
        } else if subst {
            self.pre.push(format!("local {t}"));
            self.pre.push(format!("{t}={rhs}"));
        } else {
            self.pre.push(format!("local {t}={rhs}"));
        }
        t
    }

    /// Declares a temporary without a value and returns its name.
    fn decl_tmp(&mut self, array: bool) -> String {
        let t = self.tmp();
        if self.in_fn() {
            self.pre
                .push(format!("local {}{t}", if array { "-a " } else { "" }));
        }
        t
    }

    fn capture<T>(&mut self, f: impl FnOnce(&mut Self) -> R<T>) -> R<(Vec<String>, T)> {
        let saved = std::mem::take(&mut self.pre);
        let result = f(self);
        let inner = std::mem::replace(&mut self.pre, saved);
        Ok((inner, result?))
    }

    // ---- output ----

    fn line(&mut self, s: impl AsRef<str>) {
        self.lines
            .push(format!("{}{}", "    ".repeat(self.indent), s.as_ref()));
    }

    fn flush(&mut self) {
        for p in std::mem::take(&mut self.pre) {
            self.line(p);
        }
    }

    /// Compiles a nested body, emitting `:` if it produced no commands.
    fn body(&mut self, f: impl FnOnce(&mut Self) -> R<()>) -> R<()> {
        self.indent += 1;
        self.scopes.push(HashMap::new());
        let before = self.lines.len();
        f(self)?;
        if self.lines.len() == before {
            self.line(":");
        }
        self.scopes.pop();
        self.indent -= 1;
        Ok(())
    }

    // ---- types ----

    fn ty(&self, t: &TSType) -> R<Ty> {
        Ok(match t {
            TSType::TSNumberKeyword(_) => Ty::Num,
            TSType::TSStringKeyword(_) => Ty::Str,
            TSType::TSBooleanKeyword(_) => Ty::Bool,
            TSType::TSVoidKeyword(_) => Ty::Void,
            TSType::TSArrayType(a) => match self.ty(&a.element_type)? {
                Ty::Num => Ty::NumArr,
                Ty::Str => Ty::StrArr,
                _ => return err(a.span, "only number[] and string[] arrays are supported"),
            },
            _ => {
                return err(
                    t.span(),
                    "unsupported type; use number, string, boolean, number[] or string[]",
                );
            }
        })
    }

    fn expect(&self, v: &Val, want: Ty, span: Span) -> R<()> {
        match (v, want) {
            (Val::Arr { elem: None, .. }, Ty::NumArr | Ty::StrArr) => Ok(()),
            _ if v.ty() == Some(want) => Ok(()),
            _ => err(
                span,
                format!(
                    "expected {}, found {}",
                    want.name(),
                    v.ty().map_or("an empty array", |t| t.name())
                ),
            ),
        }
    }

    // ---- conversions ----

    fn arith(&mut self, v: Val, span: Span) -> R<String> {
        match v {
            Val::Num(s) | Val::Bool(s) => Ok(s),
            Val::Test(c) => Ok(self.test_to_bool(&c)),
            other => err(
                span,
                format!("expected a number or boolean, found {}", ty_name(&other)),
            ),
        }
    }

    fn num(&mut self, e: &Expression) -> R<String> {
        match self.lower(e)? {
            Val::Num(s) => Ok(s),
            other => err(
                e.span(),
                format!("expected number, found {}", ty_name(&other)),
            ),
        }
    }

    fn str_word(&mut self, e: &Expression) -> R<Word> {
        match self.lower(e)? {
            Val::Str(w) => Ok(w),
            other => err(
                e.span(),
                format!("expected string, found {}", ty_name(&other)),
            ),
        }
    }

    fn test(&mut self, v: Val, span: Span) -> R<String> {
        match v {
            Val::Test(c) => Ok(c),
            Val::Num(s) | Val::Bool(s) => Ok(match s.as_str() {
                "1" => "true".into(),
                "0" => "false".into(),
                _ => format!("(({s}))"),
            }),
            Val::Str(w) => Ok(format!("[[ -n {} ]]", w.render())),
            other => err(
                span,
                format!("{} cannot be used as a condition", ty_name(&other)),
            ),
        }
    }

    fn test_to_bool(&mut self, c: &str) -> String {
        let t = self.decl_tmp(false);
        self.pre.push(format!("if {c}; then {t}=1; else {t}=0; fi"));
        t
    }

    fn bool_word(&mut self, a: &str) -> Word {
        match a {
            "1" => Word::lit("true"),
            "0" => Word::lit("false"),
            _ => {
                self.uses_bool = true;
                Word::exp(format!("${{__tb_bool[{a}]}}"))
            }
        }
    }

    /// Converts any scalar to a string word, like JavaScript's `String(x)`.
    fn word(&mut self, v: Val, span: Span) -> R<Word> {
        match v {
            Val::Str(w) => Ok(w),
            Val::Num(a) => Ok(num_word(&a)),
            Val::Bool(a) => Ok(self.bool_word(&a)),
            Val::Test(c) => {
                let t = self.test_to_bool(&c);
                Ok(self.bool_word(&t))
            }
            Val::Arr { .. } => err(span, "arrays cannot be converted to strings; use .join()"),
            Val::Void => err(span, "void has no value"),
        }
    }

    /// Value of a call argument or array element: numbers and booleans stay numeric.
    fn scalar_word(&mut self, v: Val, span: Span) -> R<Word> {
        match v {
            Val::Num(a) | Val::Bool(a) => Ok(num_word(&a)),
            Val::Test(c) => Ok(Word::var(self.test_to_bool(&c))),
            other => self.word(other, span),
        }
    }

    /// Name of a variable holding the string, introducing a temporary if needed.
    fn str_var(&mut self, w: Word) -> String {
        if let [Seg::Var(name)] = w.0.as_slice() {
            return name.clone();
        }
        self.set_tmp(&w.render(), false)
    }

    fn num_var(&mut self, a: String) -> String {
        if valid_ident(&a) {
            return a;
        }
        self.set_tmp(&num_rhs(&a), false)
    }

    /// Name of a variable holding the array, introducing a temporary if needed.
    fn arr_var(&mut self, v: &Val) -> String {
        let Val::Arr { items, var, .. } = v else {
            unreachable!()
        };
        if let Some(var) = var {
            return var.clone();
        }
        let t = self.decl_tmp(true);
        self.pre.push(format!("{t}=({items})"));
        t
    }

    /// Keeps a helper's `__ret`/`__reta` result alive past later calls.
    fn ret_val(&mut self, ty: Ty, direct: bool) -> Val {
        match ty {
            Ty::Void => Val::Void,
            Ty::NumArr | Ty::StrArr => {
                let elem = ty.elem().unwrap();
                if direct {
                    return Val::arr(elem, "__reta".into(), true);
                }
                let t = self.decl_tmp(true);
                self.pre.push(format!("{t}=(\"${{__reta[@]}}\")"));
                Val::arr(elem, t, true)
            }
            _ => {
                let name = if direct {
                    "__ret".to_string()
                } else {
                    self.set_tmp("$__ret", false)
                };
                match ty {
                    Ty::Num => Val::Num(name),
                    Ty::Bool => Val::Bool(name),
                    _ => Val::Str(Word::var(name)),
                }
            }
        }
    }

    fn helper(&mut self, name: &'static str, args: &[String]) {
        self.helpers.insert(name);
        let mut cmd = name.to_string();
        for a in args {
            cmd.push(' ');
            cmd.push_str(a);
        }
        self.pre.push(cmd);
    }
}
