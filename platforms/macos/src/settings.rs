//! Product-owned settings only; never writes system input-source preferences.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use qiyan_core::PunctuationMode;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub chinese_punctuation: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            chinese_punctuation: true,
        }
    }
}

impl Settings {
    pub fn punctuation_mode(self) -> PunctuationMode {
        if self.chinese_punctuation {
            PunctuationMode::Chinese
        } else {
            PunctuationMode::English
        }
    }
    pub fn with_punctuation(mut self, mode: PunctuationMode) -> Self {
        self.chinese_punctuation = mode == PunctuationMode::Chinese;
        self
    }
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(root: &Path) -> Self {
        Self {
            path: root.join("settings.json"),
        }
    }

    pub fn load(&self) -> io::Result<Settings> {
        match fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid Qiyan settings")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(error) => Err(error),
        }
    }

    pub fn save(&self, settings: Settings) -> io::Result<()> {
        let root = self
            .path
            .parent()
            .expect("settings have a parent directory");
        fs::create_dir_all(root)?;
        let temporary = root.join(format!(".settings-{}.tmp", std::process::id()));
        // Refuse a preexisting file or symlink; never truncate an unrelated file.
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let bytes = serde_json::to_vec_pretty(&settings).expect("settings serialize");
        let written = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = written.and_then(|()| fs::rename(&temporary, &self.path));
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absent_settings_default_to_chinese_without_creating_files() {
        let root = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(&root.path().join("uncreated"));
        assert_eq!(
            store.load().unwrap().punctuation_mode(),
            PunctuationMode::Chinese
        );
        assert!(!store.path.exists());
        assert!(!store.path.parent().unwrap().exists());
    }

    #[test]
    fn settings_survive_a_new_store_and_leave_learning_data_alone() {
        let root = tempfile::tempdir().unwrap();
        let learning = root.path().join("user");
        fs::create_dir(&learning).unwrap();
        fs::write(learning.join("learning-sentinel"), b"unchanged").unwrap();
        let store = SettingsStore::new(root.path());
        for mode in [PunctuationMode::English, PunctuationMode::Chinese] {
            store
                .save(Settings::default().with_punctuation(mode))
                .unwrap();
            assert_eq!(
                SettingsStore::new(root.path())
                    .load()
                    .unwrap()
                    .punctuation_mode(),
                mode
            );
        }
        assert_eq!(
            fs::read(learning.join("learning-sentinel")).unwrap(),
            b"unchanged"
        );
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 2);
    }

    #[test]
    fn corrupt_or_unknown_values_are_reported_without_overwriting_the_file() {
        let root = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(root.path());
        for bytes in [
            b"{broken".as_slice(),
            br#"{"chinese_punctuation":"english"}"#,
        ] {
            fs::write(&store.path, bytes).unwrap();
            assert_eq!(store.load().unwrap_err().kind(), io::ErrorKind::InvalidData);
            assert_eq!(fs::read(&store.path).unwrap(), bytes);
        }
        fs::write(&store.path, b"{}").unwrap();
        assert_eq!(store.load().unwrap(), Settings::default());
    }

    #[test]
    fn failed_atomic_replacement_preserves_the_target_and_removes_its_temporary_file() {
        let root = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(root.path());
        fs::create_dir(&store.path).unwrap();
        fs::write(store.path.join("sentinel"), b"unchanged").unwrap();
        assert!(store.save(Settings::default()).is_err());
        assert_eq!(fs::read(store.path.join("sentinel")).unwrap(), b"unchanged");
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
    }

    #[test]
    fn failed_save_preserves_previous_settings_and_a_conflicting_temporary_file() {
        let root = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(root.path());
        let previous = Settings::default().with_punctuation(PunctuationMode::English);
        store.save(previous).unwrap();
        let temporary = root
            .path()
            .join(format!(".settings-{}.tmp", std::process::id()));
        fs::write(&temporary, b"do not touch").unwrap();
        assert!(store.save(Settings::default()).is_err());
        assert_eq!(store.load().unwrap(), previous);
        assert_eq!(fs::read(&temporary).unwrap(), b"do not touch");
    }
}
