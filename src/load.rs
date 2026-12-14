//! Loads a file and the local files it imports, in the order their top-level
//! code runs: every imported file before the file that imports it, each once.

use std::collections::HashMap;
use std::fmt;
use std::path::{Component, Path, PathBuf};

use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_span::{GetSpan, Span};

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

struct File<'a> {
    /// The path as the user wrote it, joined to the importing file's folder.
    path: PathBuf,
    source: &'a str,
    program: Program<'a>,
    /// Top-level names, exported or not, with where they are declared.
    names: Vec<(String, Span, bool)>,
}

/// An import of a local file: its path, its span, and the imported names.
struct Import {
    spec: String,
    span: Span,
    names: Vec<(String, Span)>,
}

struct Loader<'a> {
    allocator: &'a Allocator,
    files: Vec<File<'a>>,
    /// Canonical path to file index; `None` while the file's imports load.
    seen: HashMap<PathBuf, Option<usize>>,
    /// File indexes in the order their code runs.
    order: Vec<usize>,
}

/// Compiles a TypeScript file and the files it imports to one bash script.
pub fn compile_file(path: &Path) -> Result<String, FileError> {
    let allocator = Allocator::default();
    let mut loader = Loader {
        allocator: &allocator,
        files: Vec::new(),
        seen: HashMap::new(),
        order: Vec::new(),
    };
    let source = std::fs::read_to_string(path).map_err(|error| FileError::Io {
        path: path.to_path_buf(),
        error,
    })?;
    let key = std::fs::canonicalize(path).map_err(|error| FileError::Io {
        path: path.to_path_buf(),
        error,
    })?;
    loader.load(path.to_path_buf(), key, source)?;
    loader.unique_names()?;
    let programs: Vec<&Program> = loader
        .order
        .iter()
        .map(|&i| &loader.files[i].program)
        .collect();
    Compiler::compile(&programs, true).map_err(|(i, error)| loader.error(loader.order[i], error))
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
        let parsed = parse(self.allocator, source);
        let program = match parsed {
            Ok(p) => p,
            Err(error) => {
                return Err(FileError::Compile {
                    path,
                    source: source.to_string(),
                    error,
                });
            }
        };
        let imports = imports(&program);
        let names = top_names(&program);
        self.files.push(File {
            path,
            source,
            program,
            names,
        });
        self.seen.insert(key.clone(), None);

        for import in imports.map_err(|e| self.error(index, e))? {
            let dep = self.import(index, &key, &import)?;
            for (name, span) in &import.names {
                let exported = self.files[dep]
                    .names
                    .iter()
                    .any(|(n, _, export)| n == name && *export);
                if !exported {
                    let from = self.files[dep].path.display().to_string();
                    return self.fail(index, *span, format!("`{name}` is not exported by {from}"));
                }
            }
        }
        self.seen.insert(key, Some(index));
        self.order.push(index);
        Ok(index)
    }

    /// Loads the file `import` names, unless it is loaded already.
    fn import(
        &mut self,
        from: usize,
        from_key: &Path,
        import: &Import,
    ) -> Result<usize, FileError> {
        let rel = if import.spec.ends_with(".ts") {
            import.spec.clone()
        } else if let Some(stem) = import.spec.strip_suffix(".js") {
            format!("{stem}.ts")
        } else {
            format!("{}.ts", import.spec)
        };
        let dir = |p: &Path| p.parent().map(Path::to_path_buf).unwrap_or_default();
        let path = clean(&dir(&self.files[from].path).join(&rel));
        let key = dir(from_key).join(&rel);
        let key = match std::fs::canonicalize(&key) {
            Ok(k) => k,
            Err(e) => {
                return self.fail(
                    from,
                    import.span,
                    format!("cannot read {}: {e}", path.display()),
                );
            }
        };
        match self.seen.get(&key) {
            Some(Some(i)) => Ok(*i),
            Some(None) => self.fail(
                from,
                import.span,
                format!("circular import: {} imports this file back", path.display()),
            ),
            None => match std::fs::read_to_string(&key) {
                Ok(source) => self.load(path, key, source),
                Err(e) => self.fail(
                    from,
                    import.span,
                    format!("cannot read {}: {e}", path.display()),
                ),
            },
        }
    }

    /// Every file shares one bash namespace, so a top-level name may be
    /// declared in one file only.
    fn unique_names(&self) -> Result<(), FileError> {
        let mut owner: HashMap<&str, usize> = HashMap::new();
        for &i in &self.order {
            for (name, span, _) in &self.files[i].names {
                match owner.get(name.as_str()) {
                    Some(&j) if j != i => {
                        let other = self.files[j].path.display().to_string();
                        return self.fail(
                            i,
                            *span,
                            format!("`{name}` is also declared at the top of {other}; top-level names must differ across files"),
                        );
                    }
                    _ => {
                        owner.insert(name, i);
                    }
                }
            }
        }
        Ok(())
    }
}

/// Removes `.` components, so `dir/./lib.ts` reads `dir/lib.ts` in messages.
fn clean(path: &Path) -> PathBuf {
    path.components()
        .filter(|c| !matches!(c, Component::CurDir))
        .collect()
}

/// The local imports of a program, checked for forms typebash supports.
fn imports(program: &Program) -> Result<Vec<Import>, Error> {
    let fail = |span: Span, message: &str| {
        Err(Error {
            offset: span.start as usize,
            message: message.to_string(),
        })
    };
    let mut found = Vec::new();
    for stmt in &program.body {
        let Statement::ImportDeclaration(i) = stmt else {
            continue;
        };
        let Some(spec) = i.source.value.as_str().filter(|s| is_local(s)) else {
            continue;
        };
        if i.import_kind.is_type() {
            return fail(
                i.span,
                "type imports are not supported; import functions and values",
            );
        }
        let mut names = Vec::new();
        for s in i.specifiers.iter().flatten() {
            let ImportDeclarationSpecifier::ImportSpecifier(s) = s else {
                return fail(
                    s.span(),
                    "use named imports: import { name } from \"./file.ts\"",
                );
            };
            if s.import_kind.is_type() {
                return fail(
                    s.span,
                    "type imports are not supported; import functions and values",
                );
            }
            if s.imported.name() != s.local.name {
                return fail(s.span, "renaming imports is not supported");
            }
            names.push((s.local.name.to_string(), s.span));
        }
        found.push(Import {
            spec: spec.to_string(),
            span: i.source.span,
            names,
        });
    }
    Ok(found)
}

/// Top-level functions and variables: name, span, exported.
fn top_names(program: &Program) -> Vec<(String, Span, bool)> {
    let mut names = Vec::new();
    for stmt in &program.body {
        let (decl, exported) = match stmt {
            Statement::ExportDeclaration(e) => (&e.declaration, true),
            _ => match stmt.as_declaration() {
                Some(d) => (d, false),
                None => continue,
            },
        };
        match decl {
            Declaration::FunctionDeclaration(f) => {
                if let Some(id) = &f.id {
                    names.push((id.name.to_string(), id.span, exported));
                }
            }
            Declaration::VariableDeclaration(d) => {
                for b in d
                    .declarations
                    .iter()
                    .flat_map(|d| d.id.get_binding_identifiers())
                {
                    names.push((b.name.to_string(), b.span, exported));
                }
            }
            _ => {}
        }
    }
    names
}
