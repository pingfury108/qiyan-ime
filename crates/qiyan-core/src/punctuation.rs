//! Punctuation preference is independent of the input language.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PunctuationMode {
    #[default]
    Chinese,
    English,
}
