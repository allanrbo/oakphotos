use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone)]
pub enum DeleteOutcome {
    Deleted(UndoItem),
    DeletedWithoutUndo(String),
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
#[derive(Debug, Clone)]
pub struct UndoItem {
    item: trash::TrashItem,
}

#[cfg(target_os = "macos")]
#[derive(Debug, Clone)]
pub struct UndoItem {
    original: PathBuf,
    trashed: PathBuf,
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub fn delete(path: &Path) -> Result<DeleteOutcome, String> {
    let original = path.canonicalize().map_err(|error| error.to_string())?;
    let previous: std::collections::HashSet<_> = trash::os_limited::list()
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|item| item.original_path() == original)
        .map(|item| item.id)
        .collect();

    trash::delete(&original).map_err(|error| error.to_string())?;
    let item = trash::os_limited::list()
        .map_err(|error| error.to_string())?
        .into_iter()
        .filter(|item| item.original_path() == original && !previous.contains(&item.id))
        .max_by_key(|item| item.time_deleted);
    Ok(match item {
        Some(item) => DeleteOutcome::Deleted(UndoItem { item }),
        None => DeleteOutcome::DeletedWithoutUndo(
            "The photo was trashed, but it could not be added to the undo history.".to_owned(),
        ),
    })
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub fn restore(item: &UndoItem) -> Result<PathBuf, String> {
    let original = item.item.original_path();
    if original.exists() {
        return Err(format!(
            "Cannot restore because {} already exists",
            original.display()
        ));
    }
    trash::os_limited::restore_all([item.item.clone()]).map_err(|error| error.to_string())?;
    Ok(original)
}

#[cfg(target_os = "macos")]
pub fn delete(path: &Path) -> Result<DeleteOutcome, String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    let original = path.canonicalize().map_err(|error| error.to_string())?;
    let original_string = NSString::from_str(&original.to_string_lossy());
    let original_url = NSURL::fileURLWithPath(&original_string);
    let mut resulting_url = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&original_url, Some(&mut resulting_url))
        .map_err(|error| error.to_string())?;
    let trashed = resulting_url
        .and_then(|url| url.path())
        .map(|path| PathBuf::from(path.to_string()))
        .ok_or_else(|| "macOS did not return the photo's Trash location".to_owned())?;
    Ok(DeleteOutcome::Deleted(UndoItem { original, trashed }))
}

#[cfg(target_os = "macos")]
pub fn restore(item: &UndoItem) -> Result<PathBuf, String> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};

    if item.original.exists() {
        return Err(format!(
            "Cannot restore because {} already exists",
            item.original.display()
        ));
    }
    let trashed = NSURL::fileURLWithPath(&NSString::from_str(&item.trashed.to_string_lossy()));
    let original = NSURL::fileURLWithPath(&NSString::from_str(&item.original.to_string_lossy()));
    NSFileManager::defaultManager()
        .moveItemAtURL_toURL_error(&trashed, &original)
        .map_err(|error| error.to_string())?;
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
