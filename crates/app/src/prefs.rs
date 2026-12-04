use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const RECENT: usize = 10;

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Prefs {
    /// The interface language's code; empty follows the system.
    pub language: String,
    /// The folders opened, the last first.
    pub recent: Vec<PathBuf>,
    /// The AI provider; its key is in the keychain.
    pub ai: crate::ai::Setup,
    /// The translation guide picked for a project folder, by the folder's path.
    pub guides: std::collections::BTreeMap<String, PathBuf>,
}

impl craft::settings::Settings for Prefs {
    const APP_ID: &'static str = "translationcraft";
    const SCHEMA_VERSION: u32 = 1;
}

impl Prefs {
    pub fn opened(&mut self, folder: &Path) {
        self.recent.retain(|f| f != folder);
        self.recent.insert(0, folder.to_path_buf());
        self.recent.truncate(RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::Prefs;
    use std::path::Path;

    #[test]
    fn an_opened_folder_moves_to_the_front_once() {
        let mut p = Prefs::default();
        for f in ["a", "b", "a"] {
            p.opened(Path::new(f));
        }
        assert_eq!(p.recent, [Path::new("a"), Path::new("b")]);
        for i in 0..20 {
            p.opened(Path::new(&i.to_string()));
        }
        assert_eq!(p.recent.len(), 10);
    }
}
