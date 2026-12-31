use font_kit::error::{FontLoadingError, SelectionError};
use std::error::Error;
use std::fmt::{self, Display};
use std::num::ParseIntError;

#[derive(Debug)]
pub enum FontError {
    InvalidSize(f32),
    NoFonts,
    SelectionError(SelectionError),
    FontLoadingError(FontLoadingError),
}

impl Error for FontError {}

impl Display for FontError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            FontError::InvalidSize(size) => {
                write!(f, "Expected a positive finite font size, got {}", size)
            }
            FontError::NoFonts => write!(f, "No usable fonts could be loaded"),
            FontError::SelectionError(e) => write!(f, "Font error: {}", e),
            FontError::FontLoadingError(e) => write!(f, "Font error: {}", e),
        }
    }
}

impl From<SelectionError> for FontError {
    fn from(e: SelectionError) -> Self {
        FontError::SelectionError(e)
    }
}

impl From<FontLoadingError> for FontError {
    fn from(e: FontLoadingError) -> Self {
        FontError::FontLoadingError(e)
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
