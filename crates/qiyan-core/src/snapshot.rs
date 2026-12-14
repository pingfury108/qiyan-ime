//! Candidate snapshots: what the interface renders, and the stamp a click
//! carries back so an action can be rejected once it no longer applies.

/// Identifies one activation of an input session.
pub type SessionId = u64;

/// The exact view a candidate row was rendered from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CandidateStamp {
    pub session: SessionId,
    /// The engine's candidate revision at render time.
    pub revision: u64,
    /// The page the row belongs to.
    pub page: u32,
}

/// One rendered candidate row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub text: String,
    /// Secondary text (a helper code, a correction hint); empty when absent.
    pub annotation: String,
}

impl Candidate {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            annotation: String::new(),
        }
    }

    pub fn with_annotation(text: impl Into<String>, annotation: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            annotation: annotation.into(),
        }
    }
}

/// A value the interface can render without touching the engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CandidateSnapshot {
    pub stamp: CandidateStamp,
    pub preedit: String,
    pub page: u32,
    pub page_count: u32,
    pub page_size: u32,
    /// Rows of this page only.
    pub candidates: Vec<Candidate>,
    /// Highlighted row, as an index into `candidates`.
    pub highlighted: Option<usize>,
    /// Rows over every page.
    pub total: usize,
}

impl CandidateSnapshot {
    pub fn is_empty(&self) -> bool {
        self.candidates.is_empty()
    }

    /// Whether more than one page exists.
    pub fn has_pages(&self) -> bool {
        self.page_count > 1
    }
}
