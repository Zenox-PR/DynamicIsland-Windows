//! References to local files and folders. A reference is only a path: removing it here
//! can never delete or modify the original, and this module performs no I/O.
use crate::launcher::local_path;

pub const MAX_ENTRIES: usize = 32;
pub const MAX_FILE: usize = 96 * 1024;
const MAX_PATH_CHARS: usize = 1024;

/// Only these passive document and media types open directly. Everything else, including
/// programs, scripts, shortcuts, macro documents and unknown types, is only revealed.
const DOCUMENTS: [&str; 40] = [
    "7z", "aac", "avi", "bmp", "csv", "docx", "epub", "flac", "gif", "heic", "ico", "jpeg", "jpg",
    "log", "m4a", "m4v", "md", "mkv", "mov", "mp3", "mp4", "odp", "ods", "odt", "ogg", "pdf",
    "png", "pptx", "rar", "rtf", "srt", "tif", "tiff", "txt", "wav", "webm", "webp", "wmv", "xlsx",
    "zip",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,
    pub path: String,
}
impl Entry {
    pub fn name(&self) -> &str {
        self.path
            .trim_end_matches('\\')
            .rsplit('\\')
            .next()
            .unwrap_or(&self.path)
    }
}
/// True only for a known passive file type. Callers pass the resolved, canonical path.
pub fn opens_directly(path: &str) -> bool {
    // A trailing dot or space would hide the real type from this comparison: refuse it.
    !path.ends_with(['.', ' '])
        && path
            .rsplit('\\')
            .next()
            .and_then(|name| name.rsplit_once('.'))
            .is_some_and(|(stem, extension)| {
                !stem.is_empty() && DOCUMENTS.iter().any(|d| extension.eq_ignore_ascii_case(d))
            })
}
fn acceptable(path: &str) -> bool {
    path.chars().count() <= MAX_PATH_CHARS
        && !path.chars().any(|c| c.is_control() || c == '"')
        && local_path(path)
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shelf {
    pub entries: Vec<Entry>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotLocal,
    Full,
}
impl Shelf {
    /// Newest first; an already listed path moves to the top without duplication.
    pub fn add(&mut self, path: &str) -> Result<(), Refusal> {
        if !acceptable(path) {
            return Err(Refusal::NotLocal);
        }
        if let Some(index) = self
            .entries
            .iter()
            .position(|e| e.path.eq_ignore_ascii_case(path))
        {
            let entry = self.entries.remove(index);
            self.entries.insert(0, entry);
            return Ok(());
        }
        if self.entries.len() >= MAX_ENTRIES {
            return Err(Refusal::Full);
        }
        let id = self.entries.iter().map(|e| e.id).max().unwrap_or(0) + 1;
        self.entries.insert(
            0,
            Entry {
                id,
                path: path.into(),
            },
        );
        Ok(())
    }
    pub fn remove(&mut self, id: u32) -> bool {
        let before = self.entries.len();
        self.entries.retain(|e| e.id != id);
        self.entries.len() != before
    }
    pub fn text(&self) -> String {
        let mut text = String::from("version=1\n");
        for e in &self.entries {
            text.push_str(&format!("{}|{}\n", e.id, e.path));
        }
        text
    }
    /// Strict: one unexpected line refuses the whole file, which is then left untouched.
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > MAX_FILE {
            return Err("Liste de fichiers trop volumineuse.");
        }
        let mut lines = text.lines();
        if lines.next() != Some("version=1") {
            return Err("Format de liste de fichiers inconnu.");
        }
        let mut shelf = Self::default();
        for line in lines.filter(|l| !l.is_empty()) {
            // `|` is not allowed in Windows file names, so the first one separates the ID.
            let (id, path) = line.split_once('|').ok_or("Ligne de fichier invalide.")?;
            let id: u32 = id.parse().map_err(|_| "Identifiant invalide.")?;
            if id == 0
                || id == u32::MAX
                || !acceptable(path)
                || shelf.entries.len() >= MAX_ENTRIES
                || shelf
                    .entries
                    .iter()
                    .any(|e| e.id == id || e.path.eq_ignore_ascii_case(path))
            {
                return Err("Référence de fichier invalide.");
            }
            shelf.entries.push(Entry {
                id,
                path: path.into(),
            });
        }
        Ok(shelf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn references_roundtrip_deduplicate_and_stay_bounded() {
        let mut shelf = Shelf::default();
        for bad in [
            r"\\serveur\partage\a.txt",
            r"relatif\a.txt",
            "C:\\a\nb.txt",
            r"C:\a.txt:flux",
            r#"C:\a".txt"#,
        ] {
            assert_eq!(shelf.add(bad), Err(Refusal::NotLocal), "{bad}");
        }
        for i in 0..MAX_ENTRIES {
            shelf.add(&format!(r"C:\Docs\f{i}.txt")).unwrap();
        }
        assert_eq!(shelf.add(r"C:\Docs\plus.txt"), Err(Refusal::Full));
        shelf.add(r"c:\docs\F0.TXT").unwrap();
        assert_eq!(shelf.entries[0].name(), "f0.txt");
        assert_eq!(shelf.entries.len(), MAX_ENTRIES);
        assert_eq!(Shelf::parse(&shelf.text()).unwrap(), shelf);
        let id = shelf.entries[0].id;
        assert!(shelf.remove(id) && !shelf.remove(id));
        for invalid in [
            "",
            "version=2\n",
            "version=1\n1|C:\\a\n1|C:\\b\n",
            "version=1\n0|C:\\a\n",
            "version=1\nabc\n",
        ] {
            assert!(Shelf::parse(invalid).is_err(), "{invalid}");
        }
    }
    #[test]
    fn only_known_documents_open_directly() {
        for path in [
            r"C:\a\notes.TXT",
            r"C:\a\photo.jpg",
            r"C:\a.exe\rapport.pdf",
        ] {
            assert!(opens_directly(path), "{path}");
        }
        for path in [
            r"C:\a\setup.EXE",
            r"C:\a\x.ps1",
            r"C:\a\x.py",
            r"C:\a\x.ahk",
            r"C:\a\facture.pdf.lnk",
            r"C:\a\x.cmd. . ",
            r"C:\a\x.pdf ",
            r"C:\a\lien.url",
            r"C:\a\macro.docm",
            r"C:\a\page.html",
            r"C:\dossier.pdf\lisez-moi",
            r"C:\a\.txt",
        ] {
            assert!(!opens_directly(path), "{path}");
        }
    }
}
