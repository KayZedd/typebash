//! Type checking and lowering of the supported TypeScript subset to bash.
//!
//! Expressions lower to a `Val`. Anything that must run before the value can be
//! read (function calls, command substitutions, temporaries) is pushed to
//! `self.pre` and flushed right before the statement that uses it.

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

/// Names the TypeScript side reserves for typebash builtins.
const BUILTINS: &[&str] = &[
    "$", "ok", "env", "console", "process", "Math", "parseInt", "Number", "String",
];

/// Bash keywords and builtins: user functions with these names are renamed.
const BASH_COMMANDS: &[&str] = &[
    "alias",
    "bg",
    "bind",
    "break",
    "builtin",
    "caller",
    "case",
    "cd",
    "command",
    "compgen",
    "complete",
    "compopt",
    "continue",
    "coproc",
    "declare",
    "dirs",
    "disown",
    "do",
    "done",
    "echo",
    "elif",
    "else",
    "enable",
    "esac",
    "eval",
    "exec",
    "exit",
    "export",
    "false",
    "fc",
    "fg",
    "fi",
    "for",
    "function",
    "getopts",
    "hash",
    "help",
    "history",
    "if",
    "in",
    "jobs",
    "kill",
    "let",
    "local",
    "logout",
    "mapfile",
    "popd",
    "printf",
    "pushd",
    "pwd",
    "read",
    "readarray",
    "readonly",
    "return",
    "select",
    "set",
    "shift",
    "shopt",
    "source",
    "suspend",
    "test",
    "then",
    "time",
    "times",
    "trap",
    "true",
    "type",
    "typeset",
    "ulimit",
    "umask",
    "unalias",
    "unset",
    "until",
    "wait",
    "while",
];

/// Variables bash or the environment give meaning to: user variables with
/// these names are renamed.
const BASH_VARS: &[&str] = &[
    "BASH",
    "BASHOPTS",
    "BASHPID",
    "BASH_ALIASES",
    "BASH_ARGC",
    "BASH_ARGV",
    "BASH_ARGV0",
    "BASH_CMDS",
    "BASH_COMMAND",
    "BASH_ENV",
    "BASH_LINENO",
    "BASH_REMATCH",
    "BASH_SOURCE",
    "BASH_SUBSHELL",
    "BASH_VERSINFO",
    "BASH_VERSION",
    "CDPATH",
    "COLUMNS",
    "DIRSTACK",
    "EPOCHREALTIME",
    "EPOCHSECONDS",
    "EUID",
    "FUNCNAME",
    "GLOBIGNORE",
    "GROUPS",
    "HISTCMD",
    "HOME",
    "HOSTNAME",
    "HOSTTYPE",
    "IFS",
    "LANG",
    "LC_ALL",
    "LC_COLLATE",
    "LC_CTYPE",
    "LINENO",
    "LINES",
    "MACHTYPE",
    "OLDPWD",
    "OPTARG",
    "OPTERR",
    "OPTIND",
    "OSTYPE",
    "PATH",
    "PIPESTATUS",
    "PPID",
    "PS1",
    "PS2",
    "PS3",
    "PS4",
    "PWD",
    "RANDOM",
    "REPLY",
    "SECONDS",
    "SHELL",
    "SHELLOPTS",
    "SHLVL",
    "SRANDOM",
    "TERM",
    "TMPDIR",
    "UID",
    "USER",
];

/// Collects every declared name, every environment variable the program
/// reads and every word of the shell commands it runs, so user names never
/// collide with any of them.
#[derive(Default)]
struct Names {
    declared: HashSet<String>,
    env: HashSet<String>,
    command_words: HashSet<String>,
}

impl<'a> Visit<'a> for Names {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.declared.insert(it.name.as_str().to_string());
    }
    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if let Expression::StaticMemberExpression(obj) = &it.object
            && is_ident(&obj.object, "process")
            && obj.property.name.as_str() == "env"
        {
            self.env.insert(it.property.name.as_str().to_string());
        }
        walk::walk_static_member_expression(self, it);
    }
    fn visit_tagged_template_expression(&mut self, it: &TaggedTemplateExpression<'a>) {
        if is_ident(&it.tag, "$") || is_ident(&it.tag, "ok") {
            for q in &it.quasi.quasis {
                let words = q
                    .value
                    .raw
                    .as_str()
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-'));
                self.command_words
                    .extend(words.filter(|w| !w.is_empty()).map(String::from));
            }
        }
        walk::walk_tagged_template_expression(self, it);
    }
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Expression::StaticMemberExpression(m) = &it.callee
            && is_ident(&m.object, "env")
            && let Some(Argument::StringLiteral(s)) = it.arguments.first()
            && let Some(name) = s.value.as_str()
        {
            self.env.insert(name.to_string());
        }
        walk::walk_call_expression(self, it);
    }
}

/// What a function body changes directly: names it assigns, updates or
/// pushes to, and the functions it calls. A change to the elements of array
/// `a` is also recorded as `a[]`, and a new value for the variable as `a=`.
#[derive(Default)]
struct Effects {
    writes: HashSet<String>,
    calls: HashSet<String>,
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
fn function_writes(program: &Program) -> HashMap<String, HashSet<String>> {
    let mut direct: HashMap<String, Effects> = HashMap::new();
    for stmt in &program.body {
        if let Statement::FunctionDeclaration(f) = stmt
            && let (Some(id), Some(body)) = (&f.id, &f.body)
        {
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

/// Start offsets and names of the calls to user functions in an expression.
struct Calls<'f> {
    funcs: &'f HashMap<String, HashSet<String>>,
    found: Vec<(u32, String)>,
}

impl<'a> Visit<'a> for Calls<'_> {
    fn visit_call_expression(&mut self, it: &CallExpression<'a>) {
        if let Expression::Identifier(id) = &it.callee
            && self.funcs.contains_key(id.name.as_str())
        {
            self.found.push((it.span.start, id.name.to_string()));
        }
        walk::walk_call_expression(self, it);
    }
}

fn is_ident(e: &Expression, name: &str) -> bool {
    matches!(e, Expression::Identifier(id) if id.name.as_str() == name)
}

fn valid_ident(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_int(s: &str) -> bool {
    let digits = s.strip_prefix('-').unwrap_or(s);
    !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit())
}

/// Precedence of a bash arithmetic binary operator (C rules, which agree
/// with JavaScript for every operator typebash emits).
fn prec(op: &str) -> Option<u8> {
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
fn top_prec(s: &str) -> Option<u8> {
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

/// Variables an array expression may evaluate to without copying.
fn array_sources<'a>(e: &'a Expression) -> Vec<&'a str> {
    match e {
        Expression::Identifier(id) => vec![id.name.as_str()],
        Expression::ParenthesizedExpression(p) => array_sources(&p.expression),
        Expression::ConditionalExpression(c) => {
            let mut v = array_sources(&c.consequent);
            v.extend(array_sources(&c.alternate));
            v
        }
        _ => Vec::new(),
    }
}

/// The bash reference to positional parameter `n`: `$10` would be `${1}0`.
fn positional(n: usize) -> String {
    if n < 10 {
        format!("${n}")
    } else {
        format!("${{{n}}}")
    }
}

/// Parenthesizes `s` for use as the operand of a unary operator.
fn paren(s: &str) -> String {
    if top_prec(s).is_some() {
        format!("({s})")
    } else {
        s.to_string()
    }
}

/// Parenthesizes `s` for use as the left or right operand of `op`.
fn operand(s: &str, op: &str, right: bool) -> String {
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
fn is_expansion(s: &str) -> bool {
    s.starts_with("${") && s[2..].find('}') == Some(s.len() - 3)
}

/// True when arithmetic text is an array element read such as `a[i + 1]`.
fn is_element(s: &str) -> bool {
    s.find('[')
        .is_some_and(|open| valid_ident(&s[..open]) && s.ends_with(']') && top_prec(s).is_none())
}

/// A non-negative integer literal.
fn is_index(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit())
}

/// `${v:i:1}`, empty for a negative `i` as in JavaScript (bash counts from the end).
fn char_at(v: &str, i: &str) -> String {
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
fn group(c: &str) -> String {
    if ["&&", "||", ";", "|", "\n"].iter().any(|t| c.contains(t)) {
        format!("{{ {c}; }}")
    } else {
        c.to_string()
    }
}

/// `$((a))` simplified for an assignment right-hand side.
fn num_rhs(a: &str) -> String {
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

fn num_word(a: &str) -> Word {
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

fn js_str(s: Option<&str>, span: Span) -> R<String> {
    match s {
        Some(s) => Ok(s.to_string()),
        None => err(span, "strings with lone surrogates are not supported"),
    }
}

pub struct Compiler {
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
    /// User calls in the expression being lowered, which run before the
    /// expression itself: reads written earlier in the source are copied first.
    hazards: Vec<(u32, String)>,
    depth: usize,
    /// The logical expression about to be lowered is read only for its
    /// truth, so its operands may have different types.
    cond: bool,
}

impl Compiler {
    pub fn compile(program: &Program) -> R<String> {
        let mut names = Names::default();
        names.visit_program(program);
        let mut reserved: HashSet<String> = BASH_VARS.iter().map(|s| s.to_string()).collect();
        reserved.extend(names.env.iter().cloned());
        let mut taken = names.declared.clone();
        taken.extend(reserved.iter().cloned());
        taken.extend(BASH_COMMANDS.iter().map(|s| s.to_string()));

        let mut c = Compiler {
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
            writes: function_writes(program),
            hazards: Vec::new(),
            cond: false,
            depth: 0,
        };

        for stmt in &program.body {
            match stmt {
                Statement::FunctionDeclaration(f) => c.signature(f)?,
                Statement::VariableDeclaration(d) => {
                    for decl in &d.declarations {
                        if let BindingPattern::BindingIdentifier(id) = &decl.id {
                            c.globals.insert(id.name.as_str().to_string());
                        }
                    }
                }
                _ => {}
            }
        }

        // Top level first, so function bodies can see every global.
        for stmt in &program.body {
            if !matches!(stmt, Statement::FunctionDeclaration(_)) {
                c.stmt(stmt)?;
            }
        }
        let main = std::mem::take(&mut c.lines);

        let mut functions = Vec::new();
        for stmt in &program.body {
            if let Statement::FunctionDeclaration(f) = stmt {
                c.function(f)?;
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

    // ---- expressions ----

    fn lower(&mut self, e: &Expression) -> R<Val> {
        let cond = std::mem::take(&mut self.cond);
        self.cond = cond && matches!(e.without_parentheses(), Expression::LogicalExpression(_));
        self.root(e, |s| s.lower_inner(e))
    }

    /// Lowers an expression used only as a condition.
    fn lower_cond(&mut self, e: &Expression) -> R<Val> {
        self.cond = true;
        self.lower(e)
    }

    /// Runs `f` for a whole expression, with its user calls known in advance.
    fn root<T>(&mut self, e: &Expression, f: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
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

    fn calls_in(&self, e: &Expression) -> Vec<(u32, String)> {
        let mut c = Calls {
            funcs: &self.writes,
            found: Vec::new(),
        };
        c.visit_expression(e);
        c.found
    }

    /// A user call after `end` in the current expression that may change `name`.
    fn later_writer(&self, name: &str, end: u32) -> Option<&str> {
        self.hazards
            .iter()
            .find(|(start, f)| *start >= end && self.writes[f].contains(name))
            .map(|(_, f)| f.as_str())
    }

    /// Copies a global array read inline, when a later call may change it.
    fn pin_arr(&mut self, obj: &Expression, v: Val) -> Val {
        if let Expression::Identifier(id) = obj
            && let Some(var) = self.lookup(id.name.as_str())
            && var.kind == Kind::Global
            && self.later_writer(id.name.as_str(), id.span.end).is_some()
            && let Val::Arr {
                elem: Some(elem),
                items,
                ..
            } = &v
        {
            let (elem, items) = (*elem, items.clone());
            let t = self.decl_tmp(true);
            self.pre.push(format!("{t}=({items})"));
            return Val::arr(elem, t, true);
        }
        v
    }

    fn lower_inner(&mut self, e: &Expression) -> R<Val> {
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
    fn lower_direct(&mut self, e: &Expression) -> R<Val> {
        self.root(e, |s| match e {
            Expression::CallExpression(c) => s.call(c, true),
            Expression::TaggedTemplateExpression(t) => s.tagged(t, true),
            Expression::ParenthesizedExpression(p) => s.lower_direct(&p.expression),
            _ => s.lower_inner(e),
        })
    }

    fn ident(&mut self, id: &IdentifierReference) -> R<Val> {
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
            && self.later_writer(name, id.span.end).is_some()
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

    fn template(&mut self, t: &TemplateLiteral) -> R<Val> {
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

    fn array_lit(&mut self, a: &ArrayExpression) -> R<Val> {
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
                    let v = self.pin_arr(&s.argument, v);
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

    fn unary(&mut self, u: &UnaryExpression) -> R<Val> {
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

    fn binary(&mut self, b: &BinaryExpression) -> R<Val> {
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

    fn logical(&mut self, l: &LogicalExpression) -> R<Val> {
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
    fn test_logical(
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
    fn coalesce(&mut self, l: &LogicalExpression) -> R<Val> {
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

    fn ternary(&mut self, c: &ConditionalExpression) -> R<Val> {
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

    fn member(&mut self, m: &StaticMemberExpression) -> R<Val> {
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
        match self.pin_arr(&m.object, obj) {
            Val::Str(w) => {
                let v = self.str_var(w);
                Ok(Val::Num(format!("${{#{v}}}")))
            }
            v @ Val::Arr { .. } => {
                let a = self.arr_var(&v);
                Ok(Val::Num(format!("${{#{a}[@]}}")))
            }
            other => err(m.span, format!("{} has no length", ty_name(&other))),
        }
    }

    fn index(&mut self, m: &ComputedMemberExpression) -> R<Val> {
        let obj = self.lower(&m.object)?;
        let obj = self.pin_arr(&m.object, obj);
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
    fn is_global(&self, e: &Expression, name: &str) -> bool {
        is_ident(e, name) && self.lookup(name).is_none()
    }

    fn tagged(&mut self, t: &TaggedTemplateExpression, direct: bool) -> R<Val> {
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
    fn command(&mut self, q: &TemplateLiteral) -> R<String> {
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
    fn embed(&mut self, ctx: Ctx, v: Val, span: Span) -> R<String> {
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
            Ctx::Heredoc => err(
                span,
                "interpolation in a heredoc body is not supported; pass the text as a here-string: cat <<< ${text}",
            ),
            Ctx::Command | Ctx::Subst => unreachable!(),
        }
    }

    fn call(&mut self, c: &CallExpression, direct: bool) -> R<Val> {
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
                    return self.user_call(&sig, &args, c.span, direct);
                }
                match name {
                    "parseInt" | "Number" => {
                        let n = if name == "parseInt" { 1..=2 } else { 1..=1 };
                        self.arity(&args, n, c.span)?;
                        // 0 picks 16 for a `0x` prefix and 10 otherwise.
                        let radix = match args.get(1) {
                            None => 0,
                            Some(Expression::NumericLiteral(r))
                                if r.value == 0.0
                                    || (2.0..=36.0).contains(&r.value)
                                        && r.value.fract() == 0.0 =>
                            {
                                r.value as u32
                            }
                            Some(r) => {
                                return err(
                                    r.span(),
                                    "the radix must be a number literal from 2 to 36",
                                );
                            }
                        };
                        let w = self.str_word(args[0])?.render();
                        if name == "parseInt" {
                            self.helper("__tb_parse_int", &[w, radix.to_string()]);
                        } else {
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

    fn arity(&self, args: &[&Expression], n: std::ops::RangeInclusive<usize>, span: Span) -> R<()> {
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

    fn user_call(&mut self, sig: &FnSig, args: &[&Expression], span: Span, direct: bool) -> R<Val> {
        self.arity(args, sig.params.len()..=sig.params.len(), span)?;
        let mut cmd = sig.bash.clone();
        for (arg, &ty) in args.iter().zip(&sig.params) {
            let v = self.lower(arg)?;
            self.expect(&v, ty, arg.span())?;
            cmd.push(' ');
            match v {
                Val::Arr { .. } => {
                    self.passes_arrays = true;
                    cmd.push_str(&self.arr_var(&v));
                }
                v => cmd.push_str(&self.scalar_word(v, arg.span())?.render()),
            }
        }
        self.pre.push(cmd);
        Ok(self.ret_val(sig.ret, direct))
    }

    fn method(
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
            Val::Arr { .. } => self.arr_method(name, recv, obj, args, span, direct),
            other => err(
                m.property.span,
                format!("{} has no method `{name}`", ty_name(&other)),
            ),
        }
    }

    fn math(&mut self, name: &str, args: &[&Expression], span: Span, direct: bool) -> R<Val> {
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

    fn str_method(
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
            "toUpperCase" => Val::Str(Word::exp(format!("${{{v}^^}}"))),
            "toLowerCase" => Val::Str(Word::exp(format!("${{{v},,}}"))),
            "trim" => {
                self.helper("__tb_trim", &[format!("\"${v}\"")]);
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

    fn arr_method(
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
                    return Ok(Val::Test(format!("__tb_has {w} \"${{{a}[@]}}\"")));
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
    fn mutable_array(&self, e: &Expression) -> R<String> {
        let Expression::Identifier(id) = e else {
            return err(e.span(), "only array variables can be changed in place");
        };
        let var = self.lookup(id.name.as_str()).unwrap();
        if var.kind == Kind::Param {
            return err(
                e.span(),
                "array parameters are copies in bash and cannot be changed; copy it with [...name] first",
            );
        }
        Ok(var.bash.clone())
    }

    // ---- statements ----

    fn signature(&mut self, f: &Function) -> R<()> {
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

    fn function(&mut self, f: &Function) -> R<()> {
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
        // Arrays are passed by name and copied, so the caller's array never
        // changes. The copies are read before any parameter is declared, since
        // a nameref resolves to the innermost variable of that name.
        if let [(bash, pos)] = arrays.as_slice() {
            self.line(format!("local -n __r_{bash}={pos}"));
            self.line(format!("local -a {bash}=(\"${{__r_{bash}[@]}}\")"));
            self.line(format!("unset -n __r_{bash}"));
        } else {
            for (k, (_, pos)) in arrays.iter().enumerate() {
                self.line(format!("local -n __r={pos}"));
                self.line(format!("local -a __a{k}=(\"${{__r[@]}}\")"));
                self.line("unset -n __r");
            }
            for (k, (bash, _)) in arrays.iter().enumerate() {
                self.line(format!("local -a {bash}=(\"${{__a{k}[@]}}\")"));
            }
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

    fn stmt(&mut self, s: &Statement) -> R<()> {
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
            Statement::ImportDeclaration(i) => {
                if i.source.value.as_str() == Some("typebash") {
                    Ok(())
                } else {
                    err(i.span, "only imports from \"typebash\" are supported")
                }
            }
            Statement::ExportNamedDeclaration(e) if e.specifiers.is_empty() => Ok(()),
            _ => err(s.span(), "unsupported statement"),
        }
    }

    fn var_decl(&mut self, d: &VariableDeclaration) -> R<()> {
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
    fn store(&mut self, name: &str, v: Val, declare: bool, subst: bool, span: Span) -> R<()> {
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

    fn expr_stmt(&mut self, e: &Expression) -> R<()> {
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
    fn update_target(&mut self, t: &SimpleAssignmentTarget) -> R<(String, String)> {
        match t {
            SimpleAssignmentTarget::AssignmentTargetIdentifier(id) => {
                let var = self.assignable(id)?;
                if var.ty != Ty::Num {
                    return err(id.span, format!("cannot increment {}", var.ty.name()));
                }
                Ok((var.bash.clone(), var.bash))
            }
            SimpleAssignmentTarget::ComputedMemberExpression(m) => {
                let (a, i, elem) = self.element_target(m, false)?;
                if elem != Ty::Num {
                    return err(m.span, "cannot increment a string");
                }
                Ok((format!("{a}[{i}]"), format!("{a}[{i}]")))
            }
            _ => err(t.span(), "unsupported assignment target"),
        }
    }

    fn assignable(&self, id: &IdentifierReference) -> R<Var> {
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
    fn element_target(
        &mut self,
        m: &ComputedMemberExpression,
        append: bool,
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
        let i = if i.contains(' ') {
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

    fn assign(&mut self, a: &AssignmentExpression) -> R<()> {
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
        let changes =
            |c: &Self, name: &str| writers.iter().any(|(_, f)| c.writes[f].contains(name));
        let (target, mut cur, ty) = match &a.left {
            AssignmentTarget::AssignmentTargetIdentifier(id) => {
                let var = self.assignable(id)?;
                (var.bash.clone(), var.bash, var.ty)
            }
            AssignmentTarget::ComputedMemberExpression(m) => {
                if op.is_some()
                    && let Expression::Identifier(id) = &m.object
                    && changes(self, id.name.as_str())
                {
                    return err(
                        a.span,
                        "the right side calls a function that changes this array; compute it in a separate statement first",
                    );
                }
                let (arr, i, elem) = self.element_target(m, op.is_none())?;
                (format!("{arr}[{i}]"), format!("{arr}[{i}]"), elem)
            }
            _ => return err(a.left.span(), "unsupported assignment target"),
        };
        if op.is_some()
            && let AssignmentTarget::AssignmentTargetIdentifier(id) = &a.left
            && changes(self, id.name.as_str())
        {
            // JavaScript reads the target before running the right side.
            cur = self.set_tmp(&format!("\"${cur}\""), false);
        }
        let subst = matches!(a.right, Expression::TaggedTemplateExpression(_));
        let v = self.lower_direct(&a.right)?;
        self.expect(&v, ty, a.right.span())?;
        match (op, v) {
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

    fn if_stmt(&mut self, i: &IfStatement, elif: bool) -> R<()> {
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

    fn for_stmt(&mut self, f: &ForStatement) -> R<()> {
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
    fn arith_update(&mut self, e: &Expression) -> R<String> {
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

    fn for_of(&mut self, f: &ForOfStatement) -> R<()> {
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
        if let Expression::Identifier(a) = f.right.without_parentheses() {
            let mut fx = Effects::default();
            fx.visit_statement(&f.body);
            let does = |key: String| {
                fx.writes.contains(&key)
                    || fx
                        .calls
                        .iter()
                        .any(|c| self.writes.get(c).is_some_and(|w| w.contains(&key)))
            };
            live = does(format!("{}[]", a.name));
            if live && does(format!("{}=", a.name)) {
                return err(
                    f.right.span(),
                    format!(
                        "the loop both changes and reassigns `{0}`; iterate over a copy: for (... of [...{0}])",
                        a.name
                    ),
                );
            }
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

    fn return_stmt(&mut self, r: &ReturnStatement) -> R<()> {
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

    fn throw(&mut self, t: &ThrowStatement) -> R<()> {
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

fn ty_name(v: &Val) -> &'static str {
    v.ty().map_or("an empty array", |t| t.name())
}

fn env_name_member(m: &StaticMemberExpression) -> Option<String> {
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

fn env_name(e: &Expression) -> Option<String> {
    match e {
        Expression::StaticMemberExpression(m) => env_name_member(m),
        Expression::ParenthesizedExpression(p) => env_name(&p.expression),
        _ => None,
    }
}
