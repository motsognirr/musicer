//! Project folders (spec §8.12).
//!
//! ```text
//! MySong.musicer/
//! ├── project.json    manifest: format version, app version, title
//! └── document.ron    the Document
//! ```
//!
//! Saves are atomic: each file is written to a temporary name, synced, then
//! renamed over the old one, so a crash never leaves a half-written project.
//! History, media and caches join the folder in later milestones.

use musicer_model::Document;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

/// Current project format version. Bump it with a migration in [`migrate`].
pub const FORMAT_VERSION: u32 = 1;
pub const EXTENSION: &str = "musicer";

const MANIFEST: &str = "project.json";
const DOCUMENT: &str = "document.ron";

#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub format_version: u32,
    pub app_version: String,
    pub title: String,
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{0} is not a Musicer project (no {MANIFEST})")]
    NotAProject(PathBuf),
    #[error("project manifest is unreadable: {0}")]
    Manifest(#[from] serde_json::Error),
    #[error("project document is unreadable: {0}")]
    Document(#[from] ron::error::SpannedError),
    #[error("project could not be serialized: {0}")]
    Serialize(#[from] ron::Error),
    #[error(
        "this project was saved by a newer Musicer (format {found}, this version reads up to {FORMAT_VERSION})"
    )]
    TooNew { found: u32 },
    #[error("project is inconsistent: {0}")]
    Invalid(#[from] musicer_model::ValidationError),
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> ProjectError + '_ {
    move |source| ProjectError::Io {
        path: path.to_owned(),
        source,
    }
}

/// Ensures `path` ends in `.musicer`.
pub fn with_extension(path: &Path) -> PathBuf {
    if path.extension().is_some_and(|e| e == EXTENSION) {
        path.to_owned()
    } else {
        let mut s = path.as_os_str().to_owned();
        s.push(".");
        s.push(EXTENSION);
        PathBuf::from(s)
    }
}

/// Writes `doc` into the project folder `dir`, creating it if needed.
pub fn save(doc: &Document, dir: &Path) -> Result<(), ProjectError> {
    doc.validate()?;
    fs::create_dir_all(dir).map_err(io_err(dir))?;
    let pretty = ron::ser::PrettyConfig::new()
        .struct_names(false)
        .depth_limit(8);
    let text = ron::ser::to_string_pretty(doc, pretty)?;
    write_atomic(&dir.join(DOCUMENT), text.as_bytes())?;
    let manifest = Manifest {
        format_version: FORMAT_VERSION,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        title: doc.meta.title.clone(),
    };
    let json = serde_json::to_vec_pretty(&manifest)?;
    write_atomic(&dir.join(MANIFEST), &json)?;
    sync_dir(dir);
    Ok(())
}

/// Reads the project folder `dir`.
pub fn load(dir: &Path) -> Result<Document, ProjectError> {
    let manifest_path = dir.join(MANIFEST);
    if !manifest_path.exists() {
        return Err(ProjectError::NotAProject(dir.to_owned()));
    }
    let manifest: Manifest =
        serde_json::from_slice(&fs::read(&manifest_path).map_err(io_err(&manifest_path))?)?;
    if manifest.format_version > FORMAT_VERSION {
        return Err(ProjectError::TooNew {
            found: manifest.format_version,
        });
    }
    let doc_path = dir.join(DOCUMENT);
    let text = fs::read_to_string(&doc_path).map_err(io_err(&doc_path))?;
    let text = migrate(manifest.format_version, text)?;
    let doc: Document = ron::from_str(&text)?;
    doc.validate()?;
    Ok(doc)
}

/// Upgrades a document written in format `from` to [`FORMAT_VERSION`].
/// Each future version adds one step operating on the text or a value tree.
fn migrate(from: u32, text: String) -> Result<String, ProjectError> {
    match from {
        FORMAT_VERSION => Ok(text),
        // Format 0 never existed in a release; treat it as current.
        _ => Ok(text),
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), ProjectError> {
    let tmp = path.with_extension("tmp");
    let mut f = File::create(&tmp).map_err(io_err(&tmp))?;
    f.write_all(bytes).map_err(io_err(&tmp))?;
    f.sync_all().map_err(io_err(&tmp))?;
    drop(f);
    fs::rename(&tmp, path).map_err(io_err(path))
}

/// Makes the renames durable. Best effort: not every filesystem supports it.
fn sync_dir(dir: &Path) {
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use musicer_model::template::default_project;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("musicer-test-{}-{}", std::process::id(), name))
            .join("Song.musicer");
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn save_then_load_round_trips() {
        let dir = temp_dir("roundtrip");
        let doc = default_project();
        save(&doc, &dir).unwrap();
        assert_eq!(load(&dir).unwrap(), doc);
        // Saving again over an existing project works and leaves no temp files.
        save(&doc, &dir).unwrap();
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.path().extension().is_some_and(|x| x == "tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn newer_format_is_refused() {
        let dir = temp_dir("too-new");
        save(&default_project(), &dir).unwrap();
        let manifest = r#"{"format_version": 999, "app_version": "9", "title": "x"}"#;
        fs::write(dir.join(MANIFEST), manifest).unwrap();
        assert!(matches!(
            load(&dir),
            Err(ProjectError::TooNew { found: 999 })
        ));
    }

    #[test]
    fn missing_or_corrupt_projects_give_errors() {
        let dir = temp_dir("corrupt");
        assert!(matches!(load(&dir), Err(ProjectError::NotAProject(_))));
        save(&default_project(), &dir).unwrap();
        fs::write(dir.join(DOCUMENT), "(this is not a document").unwrap();
        assert!(matches!(load(&dir), Err(ProjectError::Document(_))));
    }

    #[test]
    fn extension_is_added_once() {
        assert_eq!(
            with_extension(Path::new("/a/Song")),
            PathBuf::from("/a/Song.musicer")
        );
        assert_eq!(
            with_extension(Path::new("/a/Song.musicer")),
            PathBuf::from("/a/Song.musicer")
        );
    }
}
