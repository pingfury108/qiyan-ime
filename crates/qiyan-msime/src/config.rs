use std::path::{Path, PathBuf};

use msime_engine::{SchemeType, ShuangpinProfileKind};

/// Input scheme the user picked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    #[default]
    Quanpin,
    Shuangpin {
        profile: ShuangpinProfileKind,
    },
}

impl Scheme {
    pub fn engine_type(self) -> SchemeType {
        match self {
            Self::Quanpin => SchemeType::Quanpin,
            Self::Shuangpin { .. } => SchemeType::Shuangpin,
        }
    }
}

impl From<Scheme> for SchemeType {
    fn from(scheme: Scheme) -> Self {
        scheme.engine_type()
    }
}

/// Everything a runtime needs to build sessions.
#[derive(Clone, Debug)]
pub struct MsimeConfig {
    /// The packaged dictionary directory. Immutable.
    pub resources: PathBuf,
    /// The user data directory: journal and learned entries.
    pub user_data: PathBuf,
    /// Rebuildable cache.
    pub cache: PathBuf,
    /// Identifies the dictionary generation; a new value re-prepares it.
    pub content_id: String,
    pub scheme: Scheme,
    pub learning: bool,
    /// Emoji rows mixed into ordinary candidates; no picker or new shortcut.
    pub emoji_candidates: bool,
    /// Marks used while Chinese input is active. English input still passes through.
    pub punctuation: qiyan_core::PunctuationMode,
}

impl MsimeConfig {
    /// A configuration under `root`, with `resources` pointing at the packaged
    /// dictionaries.
    pub fn new(root: impl AsRef<Path>, resources: impl AsRef<Path>) -> Self {
        let root = root.as_ref();
        Self {
            resources: resources.as_ref().to_path_buf(),
            user_data: root.join("user"),
            cache: root.join("cache"),
            content_id: "bundled-0".to_owned(),
            scheme: Scheme::default(),
            learning: true,
            emoji_candidates: true,
            punctuation: qiyan_core::PunctuationMode::Chinese,
        }
    }

    pub fn with_content_id(mut self, content_id: impl Into<String>) -> Self {
        self.content_id = content_id.into();
        self
    }

    pub fn with_scheme(mut self, scheme: Scheme) -> Self {
        self.scheme = scheme;
        self
    }

    pub fn with_emoji_candidates(mut self, enabled: bool) -> Self {
        self.emoji_candidates = enabled;
        self
    }

    pub fn with_punctuation(mut self, mode: qiyan_core::PunctuationMode) -> Self {
        self.punctuation = mode;
        self
    }

    pub fn with_learning(mut self, learning: bool) -> Self {
        self.learning = learning;
        self
    }
}
