use std::error::Error;
use std::fmt::{self, Display};
use std::num::ParseIntError;

/// An invalid or unusable font list.
#[derive(Debug, PartialEq)]
pub enum FontError {
    EmptyList,
    NoUsableFonts,
    InvalidSize { family: String, size: f32 },
}

impl Error for FontError {}

impl Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::EmptyList => write!(f, "Specify at least one font family"),
            Self::NoUsableFonts => write!(f, "None of the requested fonts could be loaded"),
            Self::InvalidSize { family, size } => {
                write!(
                    f,
                    "Expected a positive finite size for '{family}', got {size}"
                )
            }
        }
    }
}

#[derive(Debug, Eq, PartialEq)]
pub enum ParseColorError {
    InvalidLength,
    InvalidDigit,
}

impl Error for ParseColorError {}

impl Display for ParseColorError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ParseColorError::InvalidDigit => write!(f, "Invalid digit"),
            ParseColorError::InvalidLength => write!(f, "Invalid length"),
        }
    }
}

impl From<ParseIntError> for ParseColorError {
    fn from(_e: ParseIntError) -> Self {
        ParseColorError::InvalidDigit
    }
}
