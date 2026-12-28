//! The command line of one subcommand: its files and options, checked before any file is opened.
use std::ffi::{OsStr, OsString};
use std::path::Path;

use crate::Failure;

/// What an option takes.
#[derive(Clone, Copy, PartialEq)]
pub enum Takes {
    Nothing,
    /// One value, once.
    Value,
    /// One value each time it is given.
    Values,
}

/// An option a subcommand knows: its name with the dashes, and what it takes.
pub type Spec = (&'static str, Takes);

#[derive(Debug)]
pub struct Opts {
    command: &'static str,
    files: Vec<OsString>,
    options: Vec<(&'static str, OsString)>,
}

impl Opts {
    /// Read `args`: at most `names.len()` files, called `names` in errors, and the options in `specs`
    /// (`--name VALUE` or `--name=VALUE`). An unknown, repeated or incomplete option and a missing or
    /// extra file are usage errors.
    pub fn parse(command: &'static str, args: &[OsString], names: &[&str], specs: &[Spec]) -> Result<Opts, Failure> {
        let usage = |what: String| Failure::Usage(format!("{command}: {what}"));
        let mut opts = Opts { command, files: Vec::new(), options: Vec::new() };
        let mut it = args.iter().peekable();
        let mut only_files = false;
        while let Some(arg) = it.next() {
            let shown = arg.to_string_lossy();
            if only_files || !shown.starts_with("--") {
                opts.files.push(arg.clone());
                continue;
            }
            if shown == "--" {
                only_files = true;
                continue;
            }
            let (name, inline) = match shown.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (&*shown, None),
            };
            let Some((name, takes)) = specs.iter().find(|(n, _)| *n == name).copied() else {
                return Err(usage(format!("unknown option {name}")));
            };
            if takes != Takes::Values && opts.options.iter().any(|(n, _)| *n == name) {
                return Err(usage(format!("{name} is given twice")));
            }
            let value = match (takes, inline) {
                (Takes::Nothing, None) => OsString::new(),
                (Takes::Nothing, Some(_)) => return Err(usage(format!("{name} takes no value"))),
                (_, Some(v)) if arg.to_str().is_some() => v.into(),
                (_, Some(_)) => return Err(usage(format!("{name}: the value is not valid Unicode; give it as `{name} VALUE`"))),
                (_, None) => it.next_if(|v| !v.to_string_lossy().starts_with("--")).cloned().ok_or_else(|| usage(format!("{name} needs a value")))?,
            };
            opts.options.push((name, value));
        }
        if let Some(missing) = names.get(opts.files.len()) {
            return Err(usage(format!("missing argument {missing}")));
        }
        if let Some(extra) = opts.files.get(names.len()) {
            return Err(usage(format!("unexpected argument `{}`", extra.to_string_lossy())));
        }
        Ok(opts)
    }

    pub fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(n, _)| *n == name)
    }

    /// The file at `i`, by the names given to [`Opts::parse`], which made sure it is there.
    pub fn file(&self, i: usize) -> &Path {
        Path::new(self.files.get(i).map_or(OsStr::new(""), |f| f))
    }

    /// An output or a word the engine takes as text: it must be valid Unicode.
    pub fn text(&self, i: usize) -> Result<&str, Failure> {
        let f = self.file(i);
        f.to_str().ok_or_else(|| Failure::Error(format!("{}: the name is not valid Unicode", f.display())))
    }

    pub fn os_value(&self, name: &str) -> Option<&OsStr> {
        self.options.iter().find(|(n, _)| *n == name).map(|(_, v)| v.as_os_str())
    }

    pub fn value(&self, name: &str) -> Result<Option<&str>, Failure> {
        Ok(self.values(name)?.first().copied())
    }

    pub fn values(&self, name: &str) -> Result<Vec<&str>, Failure> {
        self.options
            .iter()
            .filter(|(n, _)| *n == name)
            // Never shows the value: it can be a password.
            .map(|(_, v)| v.to_str().ok_or_else(|| Failure::Usage(format!("{}: {name}: the value is not valid Unicode", self.command))))
            .collect()
    }
}
