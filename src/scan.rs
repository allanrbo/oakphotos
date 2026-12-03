use nom_exif::{ExifDateTime, ExifTag};
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone)]
pub struct Photo {
    pub path: PathBuf,
    pub timestamp: i64,
    pub created: SystemTime,
    pub modified: SystemTime,
    pub orientation: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortBy {
    Filename,
    ExifTime,
    Created,
    Modified,
}

impl std::fmt::Display for SortBy {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Filename => "Filename",
            Self::ExifTime => "EXIF time",
            Self::Created => "File created",
            Self::Modified => "File modified",
        })
    }
}

#[derive(Debug, Clone, Default)]
pub struct Collection {
    pub roots: Vec<PathBuf>,
    pub photos: Vec<Photo>,
    pub skipped: usize,
}

pub fn collect(roots: Vec<PathBuf>, mut progress: impl FnMut(f32) -> bool) -> Collection {
    let mut collection = Collection::default();
    let mut paths = HashSet::new();
    for root in roots {
        let Ok(root) = root.canonicalize() else {
            collection.skipped += 1;
            continue;
        };
        if !root.is_dir() || collection.roots.contains(&root) {
            continue;
        }
        for entry in walkdir::WalkDir::new(&root) {
            match entry {
                Ok(entry) if entry.file_type().is_file() && is_supported(entry.path()) => {
                    paths.insert(entry.into_path());
                }
                Err(_) => collection.skipped += 1,
                _ => {}
            }
        }
        collection.roots.push(root);
    }

    // Read metadata in parallel and stop between batches if the view has been replaced.
    let paths: Vec<_> = paths.into_iter().collect();
    for (index, batch) in paths.chunks(64).enumerate() {
        if !progress((index * 64) as f32 / paths.len() as f32) {
            return Collection::default();
        }
        collection
            .photos
            .par_extend(batch.par_iter().filter_map(|path| read_photo(path)));
    }
    collection.skipped += paths.len() - collection.photos.len();
    collection
}

pub fn sort(photos: &mut [Photo], sort_by: SortBy, descending: bool) {
    photos.sort_unstable_by(|left, right| {
        let order = match sort_by {
            SortBy::Filename => left.path.file_name().cmp(&right.path.file_name()),
            SortBy::ExifTime => left.timestamp.cmp(&right.timestamp),
            SortBy::Created => left.created.cmp(&right.created),
            SortBy::Modified => left.modified.cmp(&right.modified),
        };
        let order = if descending { order.reverse() } else { order };
        order.then_with(|| left.path.cmp(&right.path))
    });
}

pub fn is_supported(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
        return false;
    };
    extension.eq_ignore_ascii_case("jpg")
        || extension.eq_ignore_ascii_case("jpeg")
        || extension.eq_ignore_ascii_case("heic")
        || extension.eq_ignore_ascii_case("heif")
}

pub fn read_photo(path: &Path) -> Option<Photo> {
    let metadata = path.symlink_metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
    let created = metadata.created().unwrap_or(modified);
    let mut timestamp = system_timestamp(created);
    let mut orientation = 1;

    if metadata.len() <= crate::decode::MAX_INPUT_BYTES
        && let Ok(exif) = nom_exif::read_exif(path)
    {
        if let Some(date) = exif
            .get(ExifTag::DateTimeOriginal)
            .and_then(|value| value.as_datetime())
        {
            timestamp = exif_timestamp(date);
        }
        if let Some(value) = exif
            .get(ExifTag::Orientation)
            .and_then(|value| value.as_u16())
        {
            orientation = value.clamp(1, 8) as u8;
        }
    }

    Some(Photo {
        path: path.to_owned(),
        timestamp,
        created,
        modified,
        orientation,
    })
}

fn exif_timestamp(value: ExifDateTime) -> i64 {
    match value {
        ExifDateTime::Aware(date) => date.timestamp(),
        ExifDateTime::Naive(date) => date.and_utc().timestamp(),
    }
}

fn system_timestamp(value: SystemTime) -> i64 {
    match value.duration_since(UNIX_EPOCH) {
        Ok(duration) => duration.as_secs() as i64,
        Err(error) => -(error.duration().as_secs() as i64),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_readable_photos_when_a_root_is_missing() {
        //
        // Arrange
        //
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::write(root.join("photo.jpg"), []).unwrap();

        //
        // Act
        //
        let result = collect(vec![root.join("missing"), root.clone()], |_| true);

        //
        // Assert
        //
        assert_eq!(result.skipped, 1);
        assert_eq!(result.photos.len(), 1);
        assert_eq!(result.photos[0].path, root.join("photo.jpg"));
    }

    #[test]
    fn sorts_each_field_in_both_directions() {
        //
        // Arrange
        //
        let photos = vec![
            Photo {
                path: PathBuf::from("z/a.jpg"),
                timestamp: 30,
                created: UNIX_EPOCH + std::time::Duration::from_nanos(2),
                modified: UNIX_EPOCH + std::time::Duration::from_nanos(1),
                orientation: 1,
            },
            Photo {
                path: PathBuf::from("a/c.jpg"),
                timestamp: 10,
                created: UNIX_EPOCH + std::time::Duration::from_nanos(3),
                modified: UNIX_EPOCH + std::time::Duration::from_nanos(2),
                orientation: 1,
            },
            Photo {
                path: PathBuf::from("m/b.jpg"),
                timestamp: 20,
                created: UNIX_EPOCH + std::time::Duration::from_nanos(1),
                modified: UNIX_EPOCH + std::time::Duration::from_nanos(3),
                orientation: 1,
            },
        ];
        for (sort_by, descending, expected) in [
            (SortBy::Filename, false, ["z/a.jpg", "m/b.jpg", "a/c.jpg"]),
            (SortBy::Filename, true, ["a/c.jpg", "m/b.jpg", "z/a.jpg"]),
            (SortBy::ExifTime, false, ["a/c.jpg", "m/b.jpg", "z/a.jpg"]),
            (SortBy::ExifTime, true, ["z/a.jpg", "m/b.jpg", "a/c.jpg"]),
            (SortBy::Created, false, ["m/b.jpg", "z/a.jpg", "a/c.jpg"]),
            (SortBy::Created, true, ["a/c.jpg", "z/a.jpg", "m/b.jpg"]),
            (SortBy::Modified, false, ["z/a.jpg", "a/c.jpg", "m/b.jpg"]),
            (SortBy::Modified, true, ["m/b.jpg", "a/c.jpg", "z/a.jpg"]),
        ] {
            let mut sorted = photos.clone();

            //
            // Act
            //
            sort(&mut sorted, sort_by, descending);

            //
            // Assert
            //
            let paths: Vec<_> = sorted
                .iter()
                .map(|photo| photo.path.to_str().unwrap())
                .collect();
            assert_eq!(paths, expected, "{sort_by:?}, descending={descending}");
        }
    }

    #[test]
    fn breaks_sort_ties_by_full_path() {
        //
        // Arrange
        //
        let photo = Photo {
            path: PathBuf::from("z/a.jpg"),
            timestamp: 0,
            created: UNIX_EPOCH,
            modified: UNIX_EPOCH,
            orientation: 1,
        };
        let photos = vec![
            photo.clone(),
            Photo {
                path: PathBuf::from("a/a.jpg"),
                ..photo
            },
        ];
        for sort_by in [
            SortBy::Filename,
            SortBy::ExifTime,
            SortBy::Created,
            SortBy::Modified,
        ] {
            for descending in [false, true] {
                let mut sorted = photos.clone();

                //
                // Act
                //
                sort(&mut sorted, sort_by, descending);

                //
                // Assert
                //
                assert_eq!(sorted[0].path, Path::new("a/a.jpg"));
                assert_eq!(sorted[1].path, Path::new("z/a.jpg"));
            }
        }
    }

    #[test]
    fn recognizes_supported_extensions_without_case_sensitivity() {
        //
        // Arrange
        //
        let paths = ["a.jpg", "b.JPEG", "c.heic", "d.HEIF"];

        //
        // Act
        //
        let supported: Vec<_> = paths
            .iter()
            .map(|path| is_supported(Path::new(path)))
            .collect();

        //
        // Assert
        //
        assert_eq!(supported, [true, true, true, true]);
        assert!(!is_supported(Path::new("a.png")));
    }

    #[test]
    fn converts_times_before_the_unix_epoch() {
        //
        // Arrange
        //
        let time = UNIX_EPOCH - std::time::Duration::from_secs(12);

        //
        // Act
        //
        let timestamp = system_timestamp(time);

        //
        // Assert
        //
        assert_eq!(timestamp, -12);
    }
}
