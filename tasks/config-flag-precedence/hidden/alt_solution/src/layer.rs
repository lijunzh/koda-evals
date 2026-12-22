//! The two places settings come from, the settings file and the command
//! line, each read into a [`Layer`].

use std::fmt;

use crate::backend::Backend;

/// An address, and the backend it is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoint {
    pub address: String,
    /// `None`: whichever backend the run uses.
    pub only_for: Option<Backend>,
}

/// The settings one source gives. `None` means it says nothing about it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Layer {
    pub backend: Option<Backend>,
    pub endpoint: Option<Endpoint>,
    pub folder: Option<String>,
    pub retries: Option<u32>,
}

/// The command line: its settings, and what applies to this run alone.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flags {
    pub layer: Layer,
    pub show: bool,
    pub files: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A line of the settings file that isn't `key = value`.
    BadLine {
        line: usize,
    },
    UnknownKey {
        line: usize,
        key: String,
    },
    /// The settings file has an `endpoint` but doesn't say whose it is.
    EndpointWithoutBackend,
    UnknownFlag(String),
    MissingValue(String),
    /// A value its setting doesn't accept.
    BadValue {
        setting: &'static str,
        value: String,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::BadLine { line } => write!(f, "settings line {line}: expected `key = value`"),
            Error::UnknownKey { line, key } => {
                write!(f, "settings line {line}: unknown key `{key}`")
            }
            Error::EndpointWithoutBackend => {
                f.write_str("settings: `endpoint` needs a `backend` line")
            }
            Error::UnknownFlag(flag) => write!(f, "unknown flag `{flag}`"),
            Error::MissingValue(flag) => write!(f, "`{flag}` needs a value"),
            Error::BadValue { setting, value } => write!(f, "bad {setting} `{value}`"),
        }
    }
}

impl std::error::Error for Error {}

impl Layer {
    /// Sets one setting from its text. `Ok(false)` if there is no such setting.
    fn set(&mut self, key: &str, value: &str) -> Result<bool, Error> {
        match key {
            "backend" => self.backend = Some(parse_backend(value)?),
            "endpoint" => {
                self.endpoint = Some(Endpoint {
                    address: parse_endpoint(value)?,
                    only_for: None,
                })
            }
            "folder" => self.folder = Some(value.trim_matches('/').to_string()),
            "retries" => self.retries = Some(parse_retries(value)?),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// This layer's settings, with `lower`'s wherever this one has none.
    pub fn over(self, lower: Layer) -> Layer {
        Layer {
            backend: self.backend.or(lower.backend),
            endpoint: self.endpoint.or(lower.endpoint),
            folder: self.folder.or(lower.folder),
            retries: self.retries.or(lower.retries),
        }
    }
}

/// Reads the settings file's text: `key = value` lines, `#` comments.
pub fn parse_saved(text: &str) -> Result<Layer, Error> {
    let mut layer = Layer::default();
    for (index, raw) in text.lines().enumerate() {
        let line = index + 1;
        let content = raw.trim();
        if content.is_empty() || content.starts_with('#') {
            continue;
        }
        let (key, value) = content.split_once('=').ok_or(Error::BadLine { line })?;
        let key = key.trim();
        if !layer.set(key, unquote(value.trim()))? {
            return Err(Error::UnknownKey {
                line,
                key: key.to_string(),
            });
        }
    }
    if let Some(endpoint) = &mut layer.endpoint {
        endpoint.only_for = Some(layer.backend.ok_or(Error::EndpointWithoutBackend)?);
    }
    Ok(layer)
}

/// Reads the command line, without the program's name.
pub fn parse_flags<S: AsRef<str>>(args: &[S]) -> Result<Flags, Error> {
    let mut flags = Flags::default();
    let mut args = args.iter().map(AsRef::as_ref);
    while let Some(arg) = args.next() {
        let Some(flag) = arg.strip_prefix("--") else {
            flags.files.push(arg.to_string());
            continue;
        };
        if flag.is_empty() {
            // `--` ends the flags: the rest are files.
            flags.files.extend(args.by_ref().map(str::to_string));
            break;
        }
        if flag == "show" {
            flags.show = true;
            continue;
        }
        let (key, inline) = match flag.split_once('=') {
            Some((key, value)) => (key, Some(value)),
            None => (flag, None),
        };
        if !["backend", "endpoint", "folder", "retries"].contains(&key) {
            return Err(Error::UnknownFlag(format!("--{key}")));
        }
        let value = inline
            .or_else(|| args.next())
            .ok_or_else(|| Error::MissingValue(format!("--{key}")))?;
        flags.layer.set(key, value)?;
    }
    Ok(flags)
}

fn unquote(value: &str) -> &str {
    value
        .strip_prefix('"')
        .and_then(|v| v.strip_suffix('"'))
        .unwrap_or(value)
}

fn parse_backend(value: &str) -> Result<Backend, Error> {
    Backend::from_name(value).ok_or_else(|| bad("backend", value))
}

/// An `http://` or `https://` address, kept without its trailing slashes.
fn parse_endpoint(value: &str) -> Result<String, Error> {
    let host = value
        .strip_prefix("https://")
        .or_else(|| value.strip_prefix("http://"))
        .unwrap_or_default();
    if host.is_empty() || host.starts_with('/') || value.contains(char::is_whitespace) {
        return Err(bad("endpoint", value));
    }
    Ok(value.trim_end_matches('/').to_string())
}

fn parse_retries(value: &str) -> Result<u32, Error> {
    match value.parse() {
        Ok(n) if n <= 20 => Ok(n),
        _ => Err(bad("retries", value)),
    }
}

fn bad(setting: &'static str, value: &str) -> Error {
    Error::BadValue {
        setting,
        value: value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_a_settings_file() {
        let layer = parse_saved("# mine\n\nbackend = LG\nfolder = \"/photos/2026/\"\n").unwrap();
        assert_eq!(layer.backend, Some(Backend::Lagoon));
        assert_eq!(layer.folder.as_deref(), Some("photos/2026"));
        assert_eq!(layer.endpoint, None);
        assert_eq!(layer.retries, None);
    }

    #[test]
    fn names_the_bad_line() {
        assert_eq!(
            parse_saved("backend = harbor\nretries 5\n"),
            Err(Error::BadLine { line: 2 })
        );
        assert_eq!(
            parse_saved("colour = blue\n"),
            Err(Error::UnknownKey {
                line: 1,
                key: "colour".to_string()
            })
        );
    }

    #[test]
    fn reads_both_flag_forms_and_files() {
        let flags =
            parse_flags(&["--retries=7", "a.txt", "--folder", "docs", "--", "--b"]).unwrap();
        assert_eq!(flags.layer.retries, Some(7));
        assert_eq!(flags.layer.folder.as_deref(), Some("docs"));
        assert_eq!(flags.files, ["a.txt", "--b"]);
        assert_eq!(
            parse_flags(&["--folder"]),
            Err(Error::MissingValue("--folder".to_string()))
        );
    }
}
