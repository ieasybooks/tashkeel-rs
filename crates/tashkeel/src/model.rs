//! Model identities and graph dimensions shared by tokenization and inference.

use std::{fmt, str::FromStr};

use crate::{Error, Result};

/// Supported model architectures and their embedded vocabularies.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub enum Model {
    /// Shakkelha normalized, big-data, average-of-20 bidirectional LSTM model.
    Shakkelha,
    /// CATT encoder-only transformer and its classification head.
    Catt,
}

impl Model {
    pub(crate) const fn vocabulary(self) -> &'static str {
        match self {
            Self::Shakkelha => include_str!("../data/shakkelha.json"),
            Self::Catt => include_str!("../data/catt.json"),
        }
    }

    pub(crate) const fn position_limit(self) -> usize {
        match self {
            // Shakkelha reserves two additional positions for BOS and EOS.
            Self::Shakkelha => usize::MAX - 2,
            Self::Catt => 1024,
        }
    }

    pub(crate) const fn class_count(self) -> usize {
        match self {
            Self::Shakkelha => 19,
            Self::Catt => 18,
        }
    }

    /// Stable model identifier used in cache directories and configuration.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Shakkelha => "shakkelha",
            Self::Catt => "catt",
        }
    }
}

impl fmt::Display for Model {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Model {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        [Self::Shakkelha, Self::Catt]
            .into_iter()
            .find(|model| model.as_str() == value)
            .ok_or_else(|| {
                Error::InvalidInput(format!(
                    "unknown model {value:?}; expected shakkelha or catt"
                ))
            })
    }
}
