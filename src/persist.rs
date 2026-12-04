//! Project files on disk.
//!
//! Everything here is free of UI and of the native file dialog: the caller
//! passes a path, or a closure that asks the user for one. That keeps saving,
//! loading and the "unsaved work" rules testable with temporary paths and
//! without a GPU.
//!
//! Writes go through a sibling temporary file that is renamed over the target,
//! so a failed or interrupted write never destroys the last good project file.

use crate::program::Project;
use std::path::{Path, PathBuf};

/// The historical fixed file name. It stays a normal project file so an
/// existing `wisp-project.json` opens like any other project.
pub const DEFAULT_PROJECT_FILE: &str = "wisp-project.json";

/// Something the author asked for that may discard unsaved work.
#[derive(Clone, Debug)]
pub enum PendingAction {
    NewProject,
    OpenProject,
    LoadSample(Project),
    Quit,
}

impl PendingAction {
    /// Czech label used in the confirmation dialog.
    pub fn label(&self) -> &'static str {
        match self {
            PendingAction::NewProject => "Nový projekt",
            PendingAction::OpenProject => "Otevřít jiný projekt",
            PendingAction::LoadSample(_) => "Načtení ukázky",
            PendingAction::Quit => "Zavření okna",
        }
    }
}

/// Result of a save attempt. `Cancelled` means the author closed the file
/// dialog; it is not an error and changes nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum SaveOutcome {
    Saved(PathBuf),
    Cancelled,
    Failed(String),
}

pub fn serialize(project: &Project) -> Result<String, String> {
    project.camera.validate()?;
    serde_json::to_string_pretty(project).map_err(|error| error.to_string())
}

/// Reads and parses a project. Nothing is validated beyond JSON shape here:
/// the caller validates the whole project before replacing the open scene.
pub fn read_project(path: &Path) -> Result<Project, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|error| format!("Soubor {} nejde otevřít: {error}", path.display()))?;
    serde_json::from_str::<Project>(&text)
        .map_err(|error| format!("Soubor {} není platný projekt: {error}", path.display()))
}

/// Writes the project through a temporary file and renames it over the target.
pub fn write_project(path: &Path, project: &Project) -> Result<(), String> {
    let json = serialize(project)?;
    let temporary = temporary_path(path);
    let written = (|| -> std::io::Result<()> {
        {
            use std::io::Write;
            let mut file = std::fs::File::create(&temporary)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
        }
        std::fs::rename(&temporary, path)
    })();
    match written {
        Ok(()) => Ok(()),
        Err(error) => {
            // The previous file is still in place; only the temporary is lost.
            let _ = std::fs::remove_file(&temporary);
            Err(format!(
                "Projekt se nepodařilo zapsat do {}: {error}",
                path.display()
            ))
        }
    }
}

/// Czech project titles become plain ASCII file names, so a suggested name is
/// readable rather than a row of dashes.
fn ascii_fold(character: char) -> Option<char> {
    let ascii = character.to_ascii_lowercase();
    if ascii.is_ascii_alphanumeric() {
        return Some(ascii);
    }
    Some(match character.to_lowercase().next()? {
        'á' | 'à' | 'ã' | 'ä' | 'å' => 'a',
        'č' | 'ç' => 'c',
        'ď' => 'd',
        'é' | 'ě' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ľ' | 'ĺ' => 'l',
        'ň' | 'ñ' => 'n',
        'ó' | 'ô' | 'ö' | 'ò' | 'õ' => 'o',
        'ŕ' | 'ř' => 'r',
        'š' | 'ś' => 's',
        'ť' | 'ţ' => 't',
        'ú' | 'ů' | 'ü' | 'ù' | 'û' => 'u',
        'ý' | 'ÿ' => 'y',
        'ž' | 'ź' | 'ż' => 'z',
        _ => return None,
    })
}

fn temporary_path(path: &Path) -> PathBuf {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_else(|| std::ffi::OsString::from("wisp-project"));
    name.push(".tmp");
    path.with_file_name(name)
}

/// Saves to the project's own file, or asks for a path first when the project
/// has never been saved or the author chose "Uložit jako…". A cancelled dialog
/// returns `Cancelled` and writes nothing.
pub fn save_with_path_choice(
    project: &Project,
    current: Option<&Path>,
    save_as: bool,
    suggested_name: &str,
    choose_path: impl FnOnce(&str) -> Option<PathBuf>,
) -> SaveOutcome {
    let target = match (save_as, current) {
        (false, Some(path)) => path.to_path_buf(),
        _ => match choose_path(suggested_name) {
            Some(path) => path,
            None => return SaveOutcome::Cancelled,
        },
    };
    match write_project(&target, project) {
        Ok(()) => SaveOutcome::Saved(target),
        Err(error) => SaveOutcome::Failed(error),
    }
}

/// File name proposed in the save dialog: the project's own file name when it
/// has one, otherwise a name derived from the project title.
pub fn suggested_file_name(project: &Project, current: Option<&Path>) -> String {
    if let Some(path) = current {
        if let Some(name) = path.file_name() {
            return name.to_string_lossy().into_owned();
        }
    }
    let mut name = String::new();
    for character in project.name.chars() {
        match ascii_fold(character) {
            Some(folded) => name.push(folded),
            None if !name.ends_with('-') => name.push('-'),
            None => {}
        }
    }
    let name = name.trim_matches('-').to_string();
    if name.is_empty() {
        DEFAULT_PROJECT_FILE.to_string()
    } else {
        format!("{name}.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::program::Project;
    use std::path::PathBuf;

    fn temporary_directory(tag: &str) -> PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        let directory = std::env::temp_dir().join(format!(
            "wisp-persist-{tag}-{}-{unique}",
            std::process::id()
        ));
        std::fs::create_dir_all(&directory).expect("temporary directory");
        directory
    }

    #[test]
    fn a_saved_project_reads_back_with_the_same_source_and_materials() {
        let directory = temporary_directory("roundtrip");
        let path = directory.join("project.json");
        let project = Project::late_spark();

        write_project(&path, &project).expect("write");
        let loaded = read_project(&path).expect("read");

        assert_eq!(loaded.source, project.source);
        assert_eq!(loaded.materials.len(), project.materials.len());
        assert!(!directory.join("project.json.tmp").exists());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_failed_write_keeps_the_previous_file_and_leaves_no_temporary() {
        let directory = temporary_directory("failure");
        let target = directory.join("occupied.json");
        std::fs::create_dir(&target).expect("directory in place of a file");

        let error = write_project(&target, &Project::empty()).expect_err("write must fail");

        assert!(error.contains("occupied.json"));
        assert!(!directory.join("occupied.json.tmp").exists());
        assert!(target.is_dir(), "the last good entry must stay untouched");
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn a_cancelled_dialog_saves_nothing_and_is_not_an_error() {
        let directory = temporary_directory("cancel");
        let path = directory.join("never.json");

        let outcome = save_with_path_choice(&Project::empty(), None, false, "x.json", |_| None);

        assert_eq!(outcome, SaveOutcome::Cancelled);
        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn an_unsaved_project_asks_for_a_path_and_a_saved_one_writes_in_place() {
        let directory = temporary_directory("targets");
        let chosen = directory.join("variant.json");

        let first = save_with_path_choice(&Project::empty(), None, false, "x.json", |suggested| {
            assert_eq!(suggested, "x.json");
            Some(chosen.clone())
        });
        assert_eq!(first, SaveOutcome::Saved(chosen.clone()));

        let second =
            save_with_path_choice(&Project::empty(), Some(&chosen), false, "x.json", |_| {
                panic!("a saved project must not ask again")
            });
        assert_eq!(second, SaveOutcome::Saved(chosen.clone()));

        let third = save_with_path_choice(&Project::empty(), Some(&chosen), true, "x.json", |_| {
            Some(directory.join("copy.json"))
        });
        assert_eq!(third, SaveOutcome::Saved(directory.join("copy.json")));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn the_suggested_file_name_follows_the_project_title() {
        let mut project = Project::empty();
        project.name = "Spirála a jiskra".to_string();

        assert_eq!(suggested_file_name(&project, None), "spirala-a-jiskra.json");
        assert_eq!(
            suggested_file_name(&project, Some(Path::new("other/variant.json"))),
            "variant.json"
        );
    }
}
