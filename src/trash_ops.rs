use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub enum DeleteOutcome {
    Deleted(UndoItem),
    DeletedWithoutUndo(String),
}

#[derive(Debug, Clone)]
pub struct UndoItem {
    original: PathBuf,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    item: trash::TrashItem,
    #[cfg(target_os = "macos")]
    trashed: PathBuf,
}

pub fn delete(path: &Path) -> Result<DeleteOutcome, String> {
    // Scan paths have canonical parents. Never resolve the final entry for deletion.
    let parent = path.parent().ok_or("Missing photo directory")?;
    if parent.canonicalize().map_err(|error| error.to_string())? != parent
        || !path
            .symlink_metadata()
            .map_err(|error| error.to_string())?
            .is_file()
    {
        return Err(format!("The photo path has changed: {}", path.display()));
    }
    move_to_trash(path)
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
fn move_to_trash(path: &Path) -> Result<DeleteOutcome, String> {
    // The Windows shell can return the same directory without its verbatim path prefix.
    let matches = |item: &trash::TrashItem| {
        Some(item.name.as_os_str()) == path.file_name()
            && (Some(item.original_parent.as_path()) == path.parent()
                || item.original_parent.canonicalize().ok().as_deref() == path.parent())
    };
    let previous: std::collections::HashSet<_> = trash::os_limited::list()
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(&matches)
        .map(|item| item.id)
        .collect();

    trash::delete(path).map_err(|error| error.to_string())?;
    let items = match trash::os_limited::list() {
        Ok(items) => items,
        Err(error) => {
            return Ok(DeleteOutcome::DeletedWithoutUndo(format!(
                "Photo trashed, but undo is unavailable: {error}"
            )));
        }
    };
    let mut added = items
        .into_iter()
        .filter(|item| matches(item) && !previous.contains(&item.id));
    Ok(match (added.next(), added.next()) {
        (Some(item), None) => DeleteOutcome::Deleted(UndoItem {
            original: path.to_owned(),
            item,
        }),
        _ => DeleteOutcome::DeletedWithoutUndo(
            "Photo trashed, but its Trash entry could not be identified.".to_owned(),
        ),
    })
}

#[cfg(target_os = "macos")]
fn move_to_trash(path: &Path) -> Result<DeleteOutcome, String> {
    use objc2_foundation::{NSFileManager, NSURL};

    let url = NSURL::from_file_path(path).ok_or("Invalid photo path")?;
    let mut resulting_url = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut resulting_url))
        .map_err(|error| error.to_string())?;
    Ok(match resulting_url.and_then(|url| url.to_file_path()) {
        Some(trashed) => DeleteOutcome::Deleted(UndoItem {
            original: path.to_owned(),
            trashed,
        }),
        None => DeleteOutcome::DeletedWithoutUndo(
            "Photo trashed, but macOS did not return its Trash location.".to_owned(),
        ),
    })
}

pub fn restore(item: &UndoItem) -> Result<PathBuf, String> {
    if item.original.symlink_metadata().is_ok() {
        return Err(format!(
            "Cannot restore because {} already exists",
            item.original.display()
        ));
    }
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    trash::os_limited::restore_all([item.item.clone()]).map_err(|error| error.to_string())?;

    #[cfg(target_os = "macos")]
    {
        use objc2_foundation::{NSFileManager, NSURL};

        let trashed = NSURL::from_file_path(&item.trashed).ok_or("Invalid Trash path")?;
        let original = NSURL::from_file_path(&item.original).ok_or("Invalid photo path")?;
        NSFileManager::defaultManager()
            .moveItemAtURL_toURL_error(&trashed, &original)
            .map_err(|error| error.to_string())?;
    }
    Ok(item.original.clone())
}

pub fn open_system_trash() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    let status = Command::new("xdg-open")
        .arg("trash:///")
        .status()
        .map_err(|error| error.to_string())?;

    #[cfg(target_os = "macos")]
    let status = Command::new("osascript")
        .args(["-e", "tell application \"Finder\" to open trash"])
        .status()
        .map_err(|error| error.to_string())?;

    #[cfg(target_os = "windows")]
    let status = Command::new("explorer.exe")
        .arg("shell:RecycleBinFolder")
        .status()
        .map_err(|error| error.to_string())?;

    if status.success() {
        Ok(())
    } else {
        Err("Could not open the system Trash".to_owned())
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn refuses_to_trash_a_symlink_in_place_of_a_photo() {
        //
        // Arrange
        //
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let photo = root.join("photo.jpg");
        let target = root.join("original.jpg");
        std::fs::write(&target, b"original").unwrap();
        std::os::unix::fs::symlink(&target, &photo).unwrap();

        //
        // Act
        //
        let result = delete(&photo);

        //
        // Assert
        //
        assert!(result.unwrap_err().contains("photo path has changed"));
        assert!(photo.is_symlink());
        assert_eq!(std::fs::read(target).unwrap(), b"original");
    }
}
