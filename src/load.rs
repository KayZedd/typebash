//! Loads a file and the local files it imports, in the order their top-level
//! code runs: every imported file before the file that imports it, each once.
//!
//! Every file has its own top-level namespace, like a JavaScript module. The
//! programs are then linked into one: a top-level name another file already
//! uses is renamed, an imported name is renamed to what it refers to, and
//! `ns.name` for `import * as ns` becomes that name.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};

use oxc_allocator::{Allocator, Vec as ArenaVec};
use oxc_ast::ast::*;
use oxc_ast::builder::AstBuilder;
use oxc_ast_visit::{Visit, VisitMut, walk_mut};
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_span::{GetSpan, Span};
use oxc_syntax::symbol::SymbolId;

use crate::compile::{Compiler, is_local};
use crate::{Error, parse};

/// Why a file did not compile.
#[derive(Debug)]
pub enum FileError {
    /// The file given to [`compile_file`] could not be read.
    Io {
        path: PathBuf,
        error: std::io::Error,
    },
    /// A compile error in `path`, the entry file or one it imports.
    Compile {
        path: PathBuf,
        source: String,
        error: Error,
    },
}

impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            FileError::Io { path, error } => write!(f, "typebash: {}: {error}", path.display()),
            FileError::Compile {
                path,
                source,
                error,
            } => f.write_str(&error.render(&path.display().to_string(), source)),
        }
    }
}

impl std::error::Error for FileError {}

/// What an exported name refers to.
#[derive(Clone, Debug, PartialEq)]
enum Export {
    /// A function or variable, by its name in the linked program.
    Name(String),
    /// Another file's exports, from `export * as ns` or a re-exported
    /// `import * as ns`.
    Space(usize),
}

struct File<'a> {
    /// The path as the user wrote it, joined to the importing file's folder.
    path: PathBuf,
    source: &'a str,
    program: Program<'a>,
    /// Files named by this file's imports and `export ... from`, by specifier.
    deps: HashMap<String, usize>,
    /// Exported name to what it is in the linked program.
    exports: HashMap<String, Export>,
    /// The name given to an anonymous default export.
    default: Option<String>,
}

struct Loader<'a> {
    allocator: &'a Allocator,
    /// Local imports are allowed: false for a program given as a string.
    files_allowed: bool,
    files: Vec<File<'a>>,
    /// Canonical path to file index; `None` while the file's imports load.
    seen: HashMap<PathBuf, Option<usize>>,
    /// File indexes in the order their code runs.
    order: Vec<usize>,
    /// Every name declared anywhere, so a new name clashes with none.
    used: HashSet<String>,
    /// Top-level names of the linked program.
    top: HashSet<String>,
}

/// Compiles a TypeScript file and the files it imports to one bash script.
pub fn compile_file(path: &Path) -> Result<String, FileError> {
    let source = std::fs::read_to_string(path).map_err(|error| FileError::Io {
        path: path.to_path_buf(),
        error,
    })?;
    let key = std::fs::canonicalize(path).map_err(|error| FileError::Io {
        path: path.to_path_buf(),
        error,
    })?;
    compile_with(path.to_path_buf(), key, source, true)
}

/// Compiles TypeScript read from stdin. Local imports resolve against `dir`.
pub fn compile_stdin(source: String, dir: &Path) -> Result<String, FileError> {
    compile_with(PathBuf::from("-"), dir.join("-"), source, true)
}

/// Compiles one program with no local imports. The error is in `source`.
pub(crate) fn compile_source(source: &str) -> Result<String, Error> {
    match compile_with(
        PathBuf::from("-"),
        PathBuf::from("-"),
        source.to_string(),
        false,
    ) {
        Ok(script) => Ok(script),
        Err(FileError::Compile { error, .. }) => Err(error),
        Err(FileError::Io { error, .. }) => Err(Error {
            offset: 0,
            message: error.to_string(),
        }),
    }
}

fn compile_with(
    path: PathBuf,
    key: PathBuf,
    source: String,
    files_allowed: bool,
) -> Result<String, FileError> {
    let allocator = Allocator::default();
    let mut loader = Loader {
        allocator: &allocator,
        files_allowed,
        files: Vec::new(),
        seen: HashMap::new(),
        order: Vec::new(),
        used: HashSet::new(),
        top: HashSet::new(),
    };
    loader.load(path, key, source)?;
    for i in loader.order.clone() {
        loader.link(i)?;
    }
    let programs: Vec<&Program> = loader
        .order
        .iter()
        .map(|&i| &loader.files[i].program)
        .collect();
    Compiler::compile(&programs).map_err(|(i, error)| loader.error(loader.order[i], error))
}

/// The local file a module request names, with the request's span.
fn requests<'p>(program: &'p Program) -> Vec<(&'p str, Span)> {
    let mut found = Vec::new();
    for stmt in &program.body {
        let source = match stmt {
            Statement::ImportDeclaration(i) => &i.source,
            Statement::ExportFromDeclaration(e) => &e.source,
            Statement::ExportAllDeclaration(e) => &e.source,
            _ => continue,
        };
        if let Some(spec) = source.value.as_str().filter(|s| is_local(s)) {
            found.push((spec, source.span));
        }
    }
    found
}

impl<'a> Loader<'a> {
    fn error(&self, file: usize, error: Error) -> FileError {
        let f = &self.files[file];
        FileError::Compile {
            path: f.path.clone(),
            source: f.source.to_string(),
            error,
        }
    }

    fn fail<T>(&self, file: usize, span: Span, message: impl Into<String>) -> Result<T, FileError> {
        Err(self.error(
            file,
            Error {
                offset: span.start as usize,
                message: message.into(),
            },
        ))
    }

    fn load(&mut self, path: PathBuf, key: PathBuf, source: String) -> Result<usize, FileError> {
        let source: &'a str = self.allocator.alloc_str(&source);
        let index = self.files.len();
        let program = match parse(self.allocator, source) {
            Ok(p) => p,
            Err(error) => {
                return Err(FileError::Compile {
                    path,
                    source: source.to_string(),
                    error,
                });
            }
        };
        let mut names = Declared::default();
        names.visit_program(&program);
        self.used.extend(names.0);
        let requests: Vec<(String, Span)> = requests(&program)
            .into_iter()
            .map(|(s, span)| (s.to_string(), span))
            .collect();
        self.files.push(File {
            path,
            source,
            program,
            deps: HashMap::new(),
            exports: HashMap::new(),
            default: None,
        });
        self.seen.insert(key.clone(), None);
        for (spec, span) in requests {
            if !self.files_allowed {
                return self.fail(
                    index,
                    span,
                    "local imports are resolved from a file; use compile_file",
                );
            }
            let dep = self.import(index, &key, &spec, span)?;
            self.files[index].deps.insert(spec, dep);
        }
        self.seen.insert(key, Some(index));
        self.order.push(index);
        Ok(index)
    }

    /// Loads the file `spec` names, unless it is loaded already.
    fn import(
        &mut self,
        from: usize,
        from_key: &Path,
        spec: &str,
        span: Span,
    ) -> Result<usize, FileError> {
        let rel = if spec.ends_with(".ts") {
            spec.to_string()
        } else if let Some(stem) = spec.strip_suffix(".js") {
            format!("{stem}.ts")
        } else {
            format!("{spec}.ts")
        };
        let dir = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
        let path = clean(&dir(&self.files[from].path).join(&rel));
        let key = dir(from_key).join(&rel);
        let key = match std::fs::canonicalize(&key) {
            Ok(k) => k,
            Err(e) => return self.fail(from, span, format!("cannot read {}: {e}", path.display())),
        };
        match self.seen.get(&key) {
            Some(Some(i)) => Ok(*i),
            Some(None) => self.fail(
                from,
                span,
                format!("circular import: {} imports this file back", path.display()),
            ),
            None => match std::fs::read_to_string(&key) {
                Ok(source) => self.load(path, key, source),
                Err(e) => self.fail(from, span, format!("cannot read {}: {e}", path.display())),
            },
        }
    }

    /// A name no file uses yet, based on `base`.
    fn fresh(&mut self, base: &str) -> String {
        let mut n = 2;
        loop {
            let name = format!("{base}_{n}");
            if !self.used.contains(&name) && !self.top.contains(&name) {
                self.used.insert(name.clone());
                return name;
            }
            n += 1;
        }
    }

    fn arena(&self, s: &str) -> &'a str {
        self.allocator.alloc_str(s)
    }

    /// Gives file `i` its names in the linked program and records its exports.
    /// The files it imports are linked already.
    fn link(&mut self, i: usize) -> Result<(), FileError> {
        self.name_defaults(i);
        let scoping = SemanticBuilder::new()
            .build(&self.files[i].program)
            .semantic
            .into_scoping();
        let root = scoping.root_scope_id();
        let mut rename: HashMap<SymbolId, String> = HashMap::new();
        let mut spaces: HashMap<SymbolId, usize> = HashMap::new();

        // Top-level declarations keep their name unless another file has it.
        for name in top_names(&self.files[i].program) {
            let Some(sym) = scoping.get_root_binding(name.as_str().into()) else {
                continue;
            };
            let new = if self.top.contains(&name) {
                self.fresh(&name)
            } else {
                name.clone()
            };
            self.top.insert(new.clone());
            if new != name {
                rename.insert(sym, new);
            }
        }

        // Imported names take the name of what they refer to.
        for stmt in &self.files[i].program.body {
            let Statement::ImportDeclaration(d) = stmt else {
                continue;
            };
            let Some(spec) = d.source.value.as_str().filter(|s| is_local(s)) else {
                continue;
            };
            if d.import_kind.is_type() {
                continue;
            }
            let dep = self.files[i].deps[spec];
            for s in d.specifiers.iter().flatten() {
                let (local, imported) = match s {
                    ImportDeclarationSpecifier::ImportSpecifier(s) => {
                        if s.import_kind.is_type() {
                            continue;
                        }
                        (&s.local, s.imported.name().as_str())
                    }
                    ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => (&s.local, "default"),
                    ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => {
                        spaces.insert(local_symbol(&s.local), dep);
                        continue;
                    }
                };
                match self.files[dep].exports.get(imported) {
                    Some(Export::Name(target)) => {
                        if target != local.name.as_str() {
                            rename.insert(local_symbol(local), target.clone());
                        }
                    }
                    Some(Export::Space(d)) => {
                        spaces.insert(local_symbol(local), *d);
                    }
                    None => {
                        let from = self.files[dep].path.display().to_string();
                        return self.fail(
                            i,
                            s.span(),
                            format!("`{imported}` is not exported by {from}"),
                        );
                    }
                }
            }
        }

        // A local name that a renamed name now equals is renamed too.
        let taken: HashSet<String> = rename.values().cloned().collect();
        for sym in scoping.symbol_ids() {
            let name = scoping.symbol_name(sym);
            if scoping.symbol_scope_id(sym) != root && taken.contains(name) {
                let new = self.fresh(name);
                rename.insert(sym, new);
            }
        }

        let final_name = |sym: SymbolId| {
            rename
                .get(&sym)
                .cloned()
                .unwrap_or_else(|| scoping.symbol_name(sym).to_string())
        };
        let exports = self.exports(i, &scoping, &spaces, &final_name)?;
        self.files[i].exports = exports;

        let files: Vec<(PathBuf, HashMap<String, Export>)> = self
            .files
            .iter()
            .map(|f| (f.path.clone(), f.exports.clone()))
            .collect();
        let rename: HashMap<SymbolId, &'a str> = rename
            .into_iter()
            .map(|(sym, name)| (sym, self.arena(&name)))
            .collect();
        let mut linker = Linker {
            allocator: self.allocator,
            scoping: &scoping,
            rename,
            spaces,
            files: &files,
            error: None,
        };
        linker.visit_program(&mut self.files[i].program);
        if let Some(e) = linker.error {
            return Err(self.error(i, e));
        }
        self.drop_exports(i);
        Ok(())
    }

    /// Names an anonymous `export default function` and turns
    /// `export default <expression>` into a constant, so both have a name.
    fn name_defaults(&mut self, i: usize) {
        let stem = self.files[i]
            .path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let mut base: String = stem
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        if !base.starts_with(|c: char| c.is_ascii_alphabetic()) {
            base.insert(0, 'm');
        }
        base.push_str("_default");
        let ast = AstBuilder::new(self.allocator);
        for idx in 0..self.files[i].program.body.len() {
            let Statement::ExportDefaultDeclaration(d) = &self.files[i].program.body[idx] else {
                continue;
            };
            let anonymous = match &d.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(f) => f.id.is_none(),
                ExportDefaultDeclarationKind::Identifier(_) => false,
                k => k.is_expression(),
            };
            if !anonymous {
                continue;
            }
            let fresh = self.fresh(&base);
            let name: &'a str = self.allocator.alloc_str(&fresh);
            self.files[i].default = Some(fresh);
            let body = &mut self.files[i].program.body;
            let span = body[idx].span();
            let old = std::mem::replace(&mut body[idx], Statement::new_empty_statement(span, &ast));
            let Statement::ExportDefaultDeclaration(d) = old else {
                unreachable!()
            };
            let d = d.unbox();
            body[idx] = match d.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(mut f) => {
                    f.id = Some(BindingIdentifier::new(f.span, name, &ast));
                    Statement::FunctionDeclaration(f)
                }
                kind => {
                    let init = kind.into_expression();
                    let decl = VariableDeclarator::new(
                        init.span(),
                        BindingPattern::new_binding_identifier(d.span, name, &ast),
                        None,
                        Some(init),
                        false,
                        &ast,
                    );
                    Statement::new_variable_declaration(
                        d.span,
                        VariableDeclarationKind::Const,
                        ArenaVec::from_iter_in([decl], &ast),
                        false,
                        &ast,
                    )
                }
            };
        }
    }

    /// The names file `i` exports, and what each is in the linked program.
    fn exports(
        &self,
        i: usize,
        scoping: &Scoping,
        spaces: &HashMap<SymbolId, usize>,
        final_name: &dyn Fn(SymbolId) -> String,
    ) -> Result<HashMap<String, Export>, FileError> {
        let mut exports = HashMap::new();
        let mut star = Vec::new();
        let resolve = |name: &str, span: Span| -> Result<Export, FileError> {
            let Some(sym) = scoping.get_root_binding(name.into()) else {
                return self.fail(i, span, format!("`{name}` is not declared in this file"));
            };
            Ok(match spaces.get(&sym) {
                Some(&dep) => Export::Space(dep),
                None => Export::Name(final_name(sym)),
            })
        };
        let name = |sym| Export::Name(final_name(sym));
        if let Some(default) = &self.files[i].default {
            let sym = scoping.get_root_binding(default.as_str().into()).unwrap();
            exports.insert("default".to_string(), name(sym));
        }
        for stmt in &self.files[i].program.body {
            match stmt {
                Statement::ExportDeclaration(e) => {
                    let mut names = Vec::new();
                    match &e.declaration {
                        Declaration::FunctionDeclaration(f) => names.extend(f.id.iter()),
                        Declaration::VariableDeclaration(d) => names.extend(
                            d.declarations
                                .iter()
                                .flat_map(|d| d.id.get_binding_identifiers()),
                        ),
                        _ => {}
                    }
                    for id in names {
                        exports.insert(id.name.as_str().to_string(), name(local_symbol(id)));
                    }
                }
                Statement::ExportNamedDeclaration(e) if !e.export_kind.is_type() => {
                    for s in &e.specifiers {
                        if s.export_kind.is_type() {
                            continue;
                        }
                        let target = resolve(s.local.name().as_str(), s.local.span())?;
                        exports.insert(s.exported.name().as_str().to_string(), target);
                    }
                }
                Statement::ExportFromDeclaration(e) if !e.export_kind.is_type() => {
                    let Some(spec) = e.source.value.as_str() else {
                        continue;
                    };
                    let Some(&dep) = self.files[i].deps.get(spec) else {
                        return self.fail(
                            i,
                            e.source.span,
                            "only local files can be exported from, like \"./lib.ts\"",
                        );
                    };
                    for s in &e.specifiers {
                        if s.export_kind.is_type() {
                            continue;
                        }
                        let name = s.local.name().as_str();
                        let Some(target) = self.files[dep].exports.get(name) else {
                            let from = self.files[dep].path.display().to_string();
                            return self.fail(
                                i,
                                s.span,
                                format!("`{name}` is not exported by {from}"),
                            );
                        };
                        exports.insert(s.exported.name().as_str().to_string(), target.clone());
                    }
                }
                Statement::ExportAllDeclaration(e) if !e.export_kind.is_type() => {
                    let Some(&dep) = e
                        .source
                        .value
                        .as_str()
                        .and_then(|s| self.files[i].deps.get(s))
                    else {
                        return self.fail(
                            i,
                            e.source.span,
                            "only local files can be exported from, like \"./lib.ts\"",
                        );
                    };
                    match &e.exported {
                        Some(ns) => {
                            exports.insert(ns.name().as_str().to_string(), Export::Space(dep));
                        }
                        None => star.push(dep),
                    }
                }
                Statement::ExportDefaultDeclaration(d) => match &d.declaration {
                    ExportDefaultDeclarationKind::FunctionDeclaration(f) => {
                        let id = f.id.as_ref().expect("default functions are named");
                        exports.insert("default".to_string(), name(local_symbol(id)));
                    }
                    ExportDefaultDeclarationKind::Identifier(id) => {
                        let target = resolve(id.name.as_str(), id.span)?;
                        exports.insert("default".to_string(), target);
                    }
                    _ => return self.fail(i, d.span, "export a function or a value as default"),
                },
                _ => {}
            }
        }
        // Names the file exports itself win over `export *`.
        for dep in star {
            for (name, target) in &self.files[dep].exports {
                if name != "default" {
                    exports
                        .entry(name.clone())
                        .or_insert_with(|| target.clone());
                }
            }
        }
        Ok(exports)
    }

    /// Takes off what only linking needed: export lists, re-exports and
    /// `export default name`. `export default function` becomes a declaration.
    fn drop_exports(&mut self, i: usize) {
        let ast = AstBuilder::new(self.allocator);
        let body = &mut self.files[i].program.body;
        for stmt in body.iter_mut() {
            let drop = match stmt {
                Statement::ExportNamedDeclaration(_)
                | Statement::ExportFromDeclaration(_)
                | Statement::ExportAllDeclaration(_) => true,
                Statement::ExportDefaultDeclaration(d) => !matches!(
                    d.declaration,
                    ExportDefaultDeclarationKind::FunctionDeclaration(_)
                ),
                _ => false,
            };
            let span = stmt.span();
            if drop {
                *stmt = Statement::new_empty_statement(span, &ast);
            } else if let Statement::ExportDefaultDeclaration(_) = stmt {
                let old = std::mem::replace(stmt, Statement::new_empty_statement(span, &ast));
                if let Statement::ExportDefaultDeclaration(d) = old
                    && let ExportDefaultDeclarationKind::FunctionDeclaration(f) =
                        d.unbox().declaration
                {
                    *stmt = Statement::FunctionDeclaration(f);
                }
            }
        }
    }
}

/// Top-level functions and variables, exported or not.
fn top_names(program: &Program) -> Vec<String> {
    let mut names = Vec::new();
    for stmt in &program.body {
        let decl = match stmt {
            Statement::ExportDeclaration(e) => Some(&e.declaration),
            Statement::ExportDefaultDeclaration(d) => {
                if let ExportDefaultDeclarationKind::FunctionDeclaration(f) = &d.declaration
                    && let Some(id) = &f.id
                {
                    names.push(id.name.as_str().to_string());
                }
                None
            }
            _ => stmt.as_declaration(),
        };
        match decl {
            Some(Declaration::FunctionDeclaration(f)) => {
                if let Some(id) = &f.id {
                    names.push(id.name.as_str().to_string());
                }
            }
            Some(Declaration::VariableDeclaration(d)) => {
                for b in d
                    .declarations
                    .iter()
                    .flat_map(|d| d.id.get_binding_identifiers())
                {
                    names.push(b.name.as_str().to_string());
                }
            }
            _ => {}
        }
    }
    names
}

fn local_symbol(id: &BindingIdentifier) -> SymbolId {
    id.symbol_id
        .get()
        .expect("semantic analysis binds every name")
}

/// Removes `.` components, so `dir/./lib.ts` reads `dir/lib.ts` in messages.
fn clean(path: &Path) -> PathBuf {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect()
}

/// Every name a program declares.
#[derive(Default)]
struct Declared(HashSet<String>);

impl<'a> Visit<'a> for Declared {
    fn visit_binding_identifier(&mut self, it: &BindingIdentifier<'a>) {
        self.0.insert(it.name.as_str().to_string());
    }
}

/// Rewrites names to the ones they have in the linked program.
struct Linker<'s, 'a> {
    allocator: &'a Allocator,
    scoping: &'s Scoping,
    rename: HashMap<SymbolId, &'a str>,
    /// `import * as ns`: the file it names.
    spaces: HashMap<SymbolId, usize>,
    /// Each file's path and exports.
    files: &'s [(PathBuf, HashMap<String, Export>)],
    error: Option<Error>,
}

impl Linker<'_, '_> {
    fn symbol(&self, id: &IdentifierReference) -> Option<SymbolId> {
        let r = id.reference_id.get()?;
        self.scoping.get_reference(r).symbol_id()
    }

    /// The file a namespace expression, `ns` or `ns.inner`, stands for.
    fn space(&self, e: &Expression) -> Option<usize> {
        match e {
            Expression::Identifier(id) => self.spaces.get(&self.symbol(id)?).copied(),
            Expression::StaticMemberExpression(m) => {
                match self.files[self.space(&m.object)?]
                    .1
                    .get(m.property.name.as_str())?
                {
                    Export::Space(d) => Some(*d),
                    Export::Name(_) => None,
                }
            }
            _ => None,
        }
    }

    fn fail(&mut self, span: Span, message: String) {
        if self.error.is_none() {
            self.error = Some(Error {
                offset: span.start as usize,
                message,
            });
        }
    }
}

const NOT_A_VALUE: &str = "the namespace itself is not a value; use its members, like ns.name";

impl<'a> VisitMut<'a> for Linker<'_, 'a> {
    fn visit_expression(&mut self, it: &mut Expression<'a>) {
        if let Expression::StaticMemberExpression(m) = it
            && let Some(file) = self.space(&m.object)
        {
            let (path, exports) = &self.files[file];
            let member = m.property.name.as_str();
            match exports.get(member) {
                Some(Export::Name(target)) => {
                    let name: &'a str = self.allocator.alloc_str(target);
                    *it =
                        Expression::new_identifier(m.span, name, &AstBuilder::new(self.allocator));
                }
                Some(Export::Space(_)) => self.fail(m.span, NOT_A_VALUE.to_string()),
                None => {
                    let message = format!("`{member}` is not exported by {}", path.display());
                    self.fail(m.property.span, message);
                }
            }
            return;
        }
        walk_mut::walk_expression(self, it);
    }

    fn visit_identifier_reference(&mut self, it: &mut IdentifierReference<'a>) {
        let Some(sym) = self.symbol(it) else { return };
        if let Some(name) = self.rename.get(&sym) {
            it.name = (*name).into();
        } else if self.spaces.contains_key(&sym) {
            self.fail(it.span, NOT_A_VALUE.to_string());
        }
    }

    // Export lists name bindings, not values; linking takes them off.
    fn visit_export_named_declaration(&mut self, _: &mut ExportNamedDeclaration<'a>) {}

    fn visit_export_default_declaration(&mut self, it: &mut ExportDefaultDeclaration<'a>) {
        if !matches!(it.declaration, ExportDefaultDeclarationKind::Identifier(_)) {
            walk_mut::walk_export_default_declaration(self, it);
        }
    }

    fn visit_binding_identifier(&mut self, it: &mut BindingIdentifier<'a>) {
        if let Some(sym) = it.symbol_id.get()
            && let Some(name) = self.rename.get(&sym)
        {
            it.name = (*name).into();
        }
    }
}
