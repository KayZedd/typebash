//! Names reserved by bash and typebash, and the names a program uses.

use super::*;

/// Names the TypeScript side reserves for typebash builtins.
pub(super) const BUILTINS: &[&str] = &[
    "$", "ok", "env", "console", "process", "Math", "parseInt", "Number", "String",
];

/// Bash keywords and builtins: user functions with these names are renamed.
pub(super) const BASH_COMMANDS: &[&str] = &[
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
pub(super) const BASH_VARS: &[&str] = &[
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
pub(super) struct Names {
    pub(super) declared: HashSet<String>,
    pub(super) env: HashSet<String>,
    pub(super) command_words: HashSet<String>,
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
