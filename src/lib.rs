//! typebash compiles a typed subset of TypeScript to a standalone bash script.

mod compile;
mod load;
mod runtime;
mod shell;
mod word;

use oxc_allocator::Allocator;
use oxc_ast::ast::Program;
use oxc_parser::Parser;
use oxc_span::SourceType;

pub use load::{FileError, compile_file};

/// A compile error at a byte offset into the source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error {
    pub offset: usize,
    pub message: String,
}

impl Error {
    /// 1-based line and column of the error in `source`.
    pub fn line_col(&self, source: &str) -> (usize, usize) {
        let before = &source[..self.offset.min(source.len())];
        let line = before.matches('\n').count() + 1;
        let col = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
        (line, col)
    }

    /// `path:line:col: error: message`, followed by the source line and a caret.
    pub fn render(&self, path: &str, source: &str) -> String {
        let (line, col) = self.line_col(source);
        let text = source.lines().nth(line - 1).unwrap_or("");
        format!(
            "{path}:{line}:{col}: error: {}\n{text}\n{}^",
            self.message,
            " ".repeat(col - 1)
        )
    }
}

/// Compiles TypeScript source to a bash script. Local imports need the file
/// on disk: use [`compile_file`] for them.
pub fn compile(source: &str) -> Result<String, Error> {
    let allocator = Allocator::default();
    let program = parse(&allocator, source)?;
    compile::Compiler::compile(&[&program], false).map_err(|(_, e)| e)
}

fn parse<'a>(allocator: &'a Allocator, source: &'a str) -> Result<Program<'a>, Error> {
    let parsed = Parser::new(allocator, source, SourceType::ts()).parse();
    if let Some(d) = parsed.diagnostics.errors().next() {
        let offset = d.labels.first().map_or(0, |l| l.offset() as usize);
        return Err(Error {
            offset,
            message: d.message.to_string(),
        });
    }
    Ok(parsed.program)
}
