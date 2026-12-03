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

pub fn enumerate(roots: Vec<PathBuf>) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    let mut seen = HashSet::new();

    // Enumerate first so no pixel data or persistent index is created.
    for root in roots {
        if !root.is_dir() {
            continue;
        }
        for entry in walkdir::WalkDir::new(root).follow_links(false) {
            let entry = entry.map_err(|error| error.to_string())?;
            if entry.file_type().is_file()
                && is_supported(entry.path())
                && seen.insert(entry.path().to_owned())
            {
                paths.push(entry.into_path());
            }
        }
    }

    Ok(paths)
}

pub fn read_photos(paths: Vec<PathBuf>) -> Vec<Photo> {
    // EXIF readers seek directly to metadata; file timestamps are cheap fallbacks.
    paths.par_iter().filter_map(read_photo).collect()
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

fn read_photo(path: &PathBuf) -> Option<Photo> {
    let metadata = path.metadata().ok()?;
    let modified = metadata.modified().unwrap_or(UNIX_EPOCH);
    let created = metadata.created().unwrap_or(modified);
    let mut timestamp = system_timestamp(created);
    let mut orientation = 1;

    if let Ok(exif) = nom_exif::read_exif(path) {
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
        path: path.clone(),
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
