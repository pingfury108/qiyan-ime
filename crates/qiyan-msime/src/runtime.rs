use msime_engine::{
    prepare_runtime_paths, DictionaryAccess, RuntimePaths, SessionOptions, ShuangpinProfileKind,
};

use crate::config::{MsimeConfig, Scheme};
use crate::engine::MsimeSession;

#[derive(Debug, thiserror::Error)]
pub enum MsimeError {
    #[error("engine: {0}")]
    Engine(#[from] msime_engine::EngineError),
    #[error("storage: {0}")]
    Storage(#[from] std::io::Error),
    #[error("dictionaries are being maintained")]
    Busy,
    #[error("resources are not an absolute path: {0}")]
    RelativeResources(String),
}

/// The prepared dictionary generation, plus the session lease over it.
///
/// Hold one for the life of the input method process. Sessions are created from
/// it; dropping it releases the lease, so drop every session first.
pub struct MsimeRuntime {
    paths: RuntimePaths,
    access: DictionaryAccess,
    base: SessionOptions,
}

impl MsimeRuntime {
    pub fn prepare(config: &MsimeConfig) -> Result<Self, MsimeError> {
        if !config.resources.is_absolute() {
            return Err(MsimeError::RelativeResources(
                config.resources.display().to_string(),
            ));
        }
        let paths = prepare_runtime_paths(
            &config.resources,
            &config.user_data,
            &config.cache,
            &config.content_id,
        )?;
        let access = DictionaryAccess::try_session(&paths.user_data, &paths.dictionaries)?
            .ok_or(MsimeError::Busy)?;
        let mut options = SessionOptions::new(paths.clone());
        options.scheme = config.scheme.engine_type();
        options.learning = config.learning;
        options.chinese_punctuation = config.punctuation == qiyan_core::PunctuationMode::Chinese;
        options.expressive.emoji_candidates = config.emoji_candidates;
        options.shuangpin_profile = match config.scheme {
            Scheme::Shuangpin { profile } => profile,
            Scheme::Quanpin => ShuangpinProfileKind::Xiaohe,
        };
        Ok(Self {
            paths,
            access,
            base: options,
        })
    }

    pub fn paths(&self) -> &RuntimePaths {
        &self.paths
    }

    /// A fresh composition session.
    pub fn session(&self) -> Result<MsimeSession, MsimeError> {
        let session = msime_engine::Session::new(self.base.clone())?;
        let mut engine = MsimeSession::new(session);
        qiyan_core::Engine::set_punctuation_mode(
            &mut engine,
            if self.base.chinese_punctuation {
                qiyan_core::PunctuationMode::Chinese
            } else {
                qiyan_core::PunctuationMode::English
            },
        );
        Ok(engine)
    }

    /// Release the dictionary lease explicitly, after every session is dropped.
    pub fn release(self) {
        drop(self.access);
    }
}
