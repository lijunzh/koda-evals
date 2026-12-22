//! The storage backends ferrypost knows.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Backend {
    /// Used when nothing names a backend.
    #[default]
    Harbor,
    Lagoon,
    Granary,
}

impl Backend {
    pub const ALL: [Backend; 3] = [Backend::Harbor, Backend::Lagoon, Backend::Granary];

    pub fn name(self) -> &'static str {
        match self {
            Backend::Harbor => "harbor",
            Backend::Lagoon => "lagoon",
            Backend::Granary => "granary",
        }
    }

    /// The short name the flag and the settings file accept too.
    fn short_name(self) -> &'static str {
        match self {
            Backend::Harbor => "hb",
            Backend::Lagoon => "lg",
            Backend::Granary => "gr",
        }
    }

    /// The backend's built-in address.
    pub fn default_endpoint(self) -> &'static str {
        match self {
            Backend::Harbor => "https://put.harbor.example.org",
            Backend::Lagoon => "https://in.lagoon.example.net",
            Backend::Granary => "https://granary.example.com/v2",
        }
    }

    /// Looks a backend up by its name or short name, in any letter case.
    pub fn from_name(name: &str) -> Option<Backend> {
        Backend::ALL.into_iter().find(|b| {
            name.eq_ignore_ascii_case(b.name()) || name.eq_ignore_ascii_case(b.short_name())
        })
    }
}

impl fmt::Display for Backend {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
