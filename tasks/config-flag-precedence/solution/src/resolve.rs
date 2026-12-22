//! The settings of one run, worked out from both layers.

use std::fmt;

use crate::backend::Backend;
use crate::layer::{Error, parse_flags, parse_saved};

const DEFAULT_RETRIES: u32 = 3;

/// The settings in effect for one run, every default filled in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    pub backend: Backend,
    /// The address files are sent to, without a trailing slash.
    pub endpoint: String,
    /// The folder on the backend, without outer slashes; empty for the top.
    pub folder: String,
    /// Attempts per file.
    pub retries: u32,
    /// `--show`: print the settings and stop.
    pub show: bool,
    /// The files to upload, as given.
    pub files: Vec<String>,
}

/// Works out one run's settings from the settings file's text (`saved_text`,
/// empty when there is no file) and the command line without the program's
/// name (`args`). The README says what each setting means.
pub fn resolve<S: AsRef<str>>(saved_text: &str, args: &[S]) -> Result<Resolved, Error> {
    let mut saved = parse_saved(saved_text)?;
    let flags = parse_flags(args)?;

    // The saved endpoint is the saved backend's address, no other's.
    if flags
        .layer
        .backend
        .is_some_and(|b| saved.backend != Some(b))
    {
        saved.endpoint = None;
    }

    let settings = flags.layer.over(saved);
    let backend = settings.backend.unwrap_or_default();
    let endpoint = settings
        .endpoint
        .unwrap_or_else(|| backend.default_endpoint().to_string());

    Ok(Resolved {
        backend,
        endpoint,
        folder: settings.folder.unwrap_or_default(),
        retries: settings.retries.unwrap_or(DEFAULT_RETRIES),
        show: flags.show,
        files: flags.files,
    })
}

impl Resolved {
    /// The address one file is uploaded to.
    pub fn target(&self, file: &str) -> String {
        let name = file.rsplit('/').next().unwrap_or(file);
        if self.folder.is_empty() {
            format!("{}/{name}", self.endpoint)
        } else {
            format!("{}/{}/{name}", self.endpoint, self.folder)
        }
    }
}

/// What `--show` prints.
impl fmt::Display for Resolved {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "backend  = {}", self.backend)?;
        writeln!(f, "endpoint = {}", self.endpoint)?;
        writeln!(f, "folder   = {}", self.folder)?;
        writeln!(f, "retries  = {}", self.retries)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO_ARGS: [&str; 0] = [];

    #[test]
    fn defaults_with_nothing_set() {
        let run = resolve("", &NO_ARGS).unwrap();
        assert_eq!(run.backend, Backend::Harbor);
        assert_eq!(run.endpoint, "https://put.harbor.example.org");
        assert_eq!(run.folder, "");
        assert_eq!(run.retries, 3);
    }

    #[test]
    fn saved_settings_are_used() {
        let saved = "backend = granary\nfolder = logs\nretries = 9\n";
        let run = resolve(saved, &NO_ARGS).unwrap();
        assert_eq!(run.backend, Backend::Granary);
        assert_eq!(run.endpoint, "https://granary.example.com/v2");
        assert_eq!(run.folder, "logs");
        assert_eq!(run.retries, 9);
    }

    #[test]
    fn flags_beat_saved_settings() {
        let saved = "folder = logs\nretries = 9\n";
        let run = resolve(saved, &["--retries", "1", "--folder=tmp"]).unwrap();
        assert_eq!(run.folder, "tmp");
        assert_eq!(run.retries, 1);
    }

    #[test]
    fn target_joins_endpoint_folder_and_name() {
        let run = resolve("", &["--folder", "docs", "out/report.pdf"]).unwrap();
        assert_eq!(
            run.target(&run.files[0]),
            "https://put.harbor.example.org/docs/report.pdf"
        );
    }
}
