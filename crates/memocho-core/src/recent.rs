//! The files that were open lately.

use std::path::{Path, PathBuf};
use std::{fs, io};

use crate::{Format, SaveError, save};

const MAX: usize = 10;

/// The latest one first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Recent(Vec<PathBuf>);

impl Recent {
    pub fn paths(&self) -> &[PathBuf] {
        &self.0
    }

    pub fn add(&mut self, path: PathBuf) {
        self.remove(&path);
        self.0.insert(0, path);
        self.0.truncate(MAX);
    }

    pub fn remove(&mut self, path: &Path) {
        self.0.retain(|other| other != path);
    }

    /// A list that cannot be understood counts as empty: it is only a help.
    pub fn load(file: &Path) -> io::Result<Self> {
        let contents = match fs::read(file) {
            Ok(contents) => contents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        };
        let mut paths: Vec<PathBuf> = serde_json::from_slice(&contents).unwrap_or_default();
        paths.truncate(MAX);
        Ok(Self(paths))
    }

    pub fn save(&self, file: &Path) -> io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        // JSON has no way to write the few names that are not Unicode.
        let paths: Vec<_> = self.0.iter().filter_map(|path| path.to_str()).collect();
        let text = serde_json::to_string_pretty(&paths)? + "\n";
        match save(file, &text, Format::default()) {
            Ok(_) => Ok(()),
            Err(SaveError::Io { source, .. }) => Err(source),
            Err(SaveError::Unencodable(_)) => unreachable!("UTF-8 has every character"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_ones_once() {
        let mut recent = Recent::default();
        for n in 0..12 {
            recent.add(format!("/{n}").into());
        }
        recent.add("/5".into());
        let names: Vec<_> = recent.paths().iter().map(|p| p.to_str().unwrap()).collect();
        assert_eq!(
            names,
            ["/5", "/11", "/10", "/9", "/8", "/7", "/6", "/4", "/3", "/2"]
        );
    }

    #[test]
    fn comes_back_the_same() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a/recent.json");
        assert_eq!(Recent::load(&file).unwrap(), Recent::default());
        let recent = Recent(vec!["/ñ/日本.txt".into(), "/b".into()]);
        recent.save(&file).unwrap();
        assert_eq!(Recent::load(&file).unwrap(), recent);
        fs::write(&file, "{ no").unwrap();
        assert_eq!(Recent::load(&file).unwrap(), Recent::default());
    }
}
