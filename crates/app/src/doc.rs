//! An open folder of translation files: its project with the edit history, the view the editor reads,
//! and saving back into the folder.

use crate::history::History;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use translationcraft_core::project::{Output, Project, ProjectError, Skipped, View, open_project, output_of, view_of};

/// Folders a project never keeps its translation files in.
fn skipped_dir(name: &str) -> bool {
    name == "node_modules" || name == "target" || name.starts_with('.')
}

/// Every JSON file under `folder`, each with its path starting at the folder's name
/// (`locales/tr/common.json`), as the core reads a project.
pub fn read_folder(folder: &Path) -> std::io::Result<Vec<(String, String)>> {
    let root = folder.file_name().map_or_else(|| "translations".into(), |n| n.to_string_lossy().into_owned());
    let mut out = Vec::new();
    let mut stack = vec![(folder.to_path_buf(), root)];
    while let Some((dir, prefix)) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let path = format!("{prefix}/{name}");
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if !skipped_dir(&name) {
                    stack.push((entry.path(), path));
                }
            } else if kind.is_file() && name.to_ascii_lowercase().ends_with(".json") {
                out.push((path, std::fs::read_to_string(entry.path())?));
            }
        }
    }
    out.sort();
    Ok(out)
}

#[derive(Debug)]
pub enum DocError {
    Io(std::io::Error),
    Project(ProjectError),
    Empty,
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Project(e) => e.fmt(f),
            Self::Empty => f.write_str("no translation files in this folder"),
        }
    }
}

impl std::error::Error for DocError {}

impl From<std::io::Error> for DocError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<ProjectError> for DocError {
    fn from(e: ProjectError) -> Self {
        Self::Project(e)
    }
}

pub struct Doc {
    pub folder: PathBuf,
    pub skipped: Vec<Skipped>,
    history: History<Project>,
    view: View,
    /// Each file's text on disk: what a snapshot's output is held to, whichever step it is.
    disk: HashMap<String, String>,
    unsaved: Vec<String>,
    revision: u64,
}

impl Doc {
    pub fn open(folder: &Path) -> Result<Self, DocError> {
        let files = read_folder(folder)?;
        let fallback = folder.file_name().map_or_else(|| "translations".into(), |n| n.to_string_lossy().into_owned());
        let (project, skipped) = open_project(&files, &fallback);
        if project.files.is_empty() {
            return Err(DocError::Empty);
        }
        let view = view_of(&project, None)?;
        let disk = files.into_iter().collect();
        Ok(Self { folder: folder.to_path_buf(), skipped, history: History::new(project, "open"), view, disk, unsaved: Vec::new(), revision: 0 })
    }

    pub fn project(&self) -> &Project {
        self.history.value()
    }

    pub fn view(&self) -> &View {
        &self.view
    }

    pub fn history(&self) -> &History<Project> {
        &self.history
    }

    /// Counts every change of the project, saves included: what a cache of the view keys on.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The files an edit changed since the last save.
    pub fn unsaved(&self) -> &[String] {
        &self.unsaved
    }

    /// The files whose text differs from the disk's.
    fn changed(&self) -> Vec<Output> {
        output_of(self.history.value()).into_iter().filter(|o| self.disk.get(&o.path) != Some(&o.text)).collect()
    }

    fn refresh(&mut self) -> Result<(), ProjectError> {
        self.revision += 1;
        self.view = view_of(self.history.value(), Some(Arc::clone(&self.view.checker)))?;
        self.unsaved = self.changed().into_iter().map(|o| o.path).collect();
        Ok(())
    }

    /// One edit, as one step of the history (a burst with the same label merges).
    pub fn edit(&mut self, label: &str, f: impl FnOnce(&Project) -> Result<Project, ProjectError>) -> Result<(), ProjectError> {
        let next = f(self.history.value())?;
        let view = view_of(&next, Some(Arc::clone(&self.view.checker)))?;
        self.history.set(next, label);
        self.revision += 1;
        self.view = view;
        self.unsaved = self.changed().into_iter().map(|o| o.path).collect();
        Ok(())
    }

    pub fn undo(&mut self) -> Result<(), ProjectError> {
        self.history.undo();
        self.refresh()
    }

    pub fn redo(&mut self) -> Result<(), ProjectError> {
        self.history.redo();
        self.refresh()
    }

    fn disk_path(&self, output: &Output) -> PathBuf {
        let rel = output.path.split_once('/').map_or(output.path.as_str(), |(_, rest)| rest);
        rel.split('/').fold(self.folder.clone(), |p, part| p.join(part))
    }

    /// Writes every changed file into the folder; returns how many.
    pub fn save(&mut self) -> std::io::Result<usize> {
        let written = self.changed();
        for o in &written {
            let path = self.disk_path(o);
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&path, &o.text)?;
        }
        let count = written.len();
        self.disk.extend(written.into_iter().map(|o| (o.path, o.text)));
        self.unsaved.clear();
        self.revision += 1;
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_edits_and_saves_a_folder() {
        let dir = std::env::temp_dir().join(format!("tc-doc-{}", std::process::id()));
        let root = dir.join("locales");
        std::fs::create_dir_all(root.join("en")).unwrap();
        std::fs::create_dir_all(root.join("tr")).unwrap();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::write(root.join("en/common.json"), "{\n  \"hi\": \"Hello\",\n  \"bye\": \"Bye\"\n}\n").unwrap();
        std::fs::write(root.join("tr/common.json"), "{\n  \"hi\": \"Merhaba\"\n}\n").unwrap();
        std::fs::write(root.join("node_modules/x/en.json"), "{}").unwrap();
        let mut doc = Doc::open(&root).unwrap();
        assert_eq!(doc.project().files.len(), 2);
        doc.edit("text", |p| translationcraft_core::project::set_text(p, "tr", "common:bye", Some("Hoşça kal"))).unwrap();
        assert_eq!(doc.unsaved(), ["locales/tr/common.json"]);
        assert_eq!(doc.save().unwrap(), 1);
        assert!(doc.unsaved().is_empty());
        assert_eq!(std::fs::read_to_string(root.join("tr/common.json")).unwrap(), "{\n  \"hi\": \"Merhaba\",\n  \"bye\": \"Hoşça kal\"\n}\n");
        doc.undo().unwrap();
        assert_eq!(doc.unsaved(), ["locales/tr/common.json"]);
        doc.redo().unwrap();
        assert!(doc.unsaved().is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
