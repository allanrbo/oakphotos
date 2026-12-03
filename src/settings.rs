use crate::scan::SortBy;
use iced::Size;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Settings {
    pub cell_width: f32,
    pub sort_by: SortBy,
    pub descending: bool,
    pub window_size: Size,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            cell_width: 600.0,
            sort_by: SortBy::ExifTime,
            descending: true,
            window_size: Size::new(1600.0, 1000.0),
        }
    }
}

pub fn path() -> Option<PathBuf> {
    #[cfg(target_os = "linux")]
    let directory = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));
    #[cfg(target_os = "macos")]
    let directory = std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support"));
    #[cfg(target_os = "windows")]
    let directory = std::env::var_os("APPDATA").map(PathBuf::from);

    directory.map(|directory| directory.join("oakphotos/settings.conf"))
}

impl Settings {
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let contents = match std::fs::read_to_string(path) {
            Ok(contents) => contents,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => return Err(error),
        };
        let mut settings = Self::default();

        // Unknown keys and malformed values leave their defaults intact.
        for line in contents.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "thumbnail_size" => {
                    settings.cell_width = value.parse().unwrap_or(settings.cell_width)
                }
                "sort_by" => {
                    settings.sort_by = match value {
                        "filename" => SortBy::Filename,
                        "exif" => SortBy::ExifTime,
                        "created" => SortBy::Created,
                        "modified" => SortBy::Modified,
                        _ => settings.sort_by,
                    }
                }
                "descending" => settings.descending = value.parse().unwrap_or(settings.descending),
                "window_width" => {
                    settings.window_size.width = value.parse().unwrap_or(settings.window_size.width)
                }
                "window_height" => {
                    settings.window_size.height =
                        value.parse().unwrap_or(settings.window_size.height)
                }
                _ => {}
            }
        }

        // Keep manually edited dimensions within the values the UI can use.
        let defaults = Self::default();
        if !(120.0..=1200.0).contains(&settings.cell_width) {
            settings.cell_width = defaults.cell_width;
        }
        if !settings.window_size.width.is_finite() || settings.window_size.width <= 0.0 {
            settings.window_size.width = defaults.window_size.width;
        }
        if !settings.window_size.height.is_finite() || settings.window_size.height <= 0.0 {
            settings.window_size.height = defaults.window_size.height;
        }
        Ok(settings)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let sort_by = match self.sort_by {
            SortBy::Filename => "filename",
            SortBy::ExifTime => "exif",
            SortBy::Created => "created",
            SortBy::Modified => "modified",
        };
        let contents = format!(
            "thumbnail_size={}\nsort_by={}\ndescending={}\nwindow_width={}\nwindow_height={}\n",
            self.cell_width,
            sort_by,
            self.descending,
            self.window_size.width,
            self.window_size.height,
        );

        // Replace the complete file so an interrupted write cannot truncate the settings.
        std::fs::create_dir_all(path.parent().unwrap())?;
        let temporary = path.with_extension(format!("{}.tmp", std::process::id()));
        std::fs::write(&temporary, contents)?;
        std::fs::rename(temporary, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_reloads_settings() {
        //
        // Arrange
        //
        let directory = std::env::temp_dir().join(format!(
            "oakphotos-settings-roundtrip-{}",
            std::process::id()
        ));
        let path = directory.join("settings.conf");
        let settings = Settings {
            cell_width: 320.0,
            sort_by: SortBy::Filename,
            descending: false,
            window_size: Size::new(1200.0, 800.0),
        };

        //
        // Act
        //
        Settings::default().save(&path).unwrap();
        settings.save(&path).unwrap();
        let loaded = Settings::load(&path).unwrap();
        let contents = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_dir_all(directory).unwrap();

        //
        // Assert
        //
        assert_eq!(loaded, settings);
        assert_eq!(
            contents,
            "thumbnail_size=320\nsort_by=filename\ndescending=false\nwindow_width=1200\nwindow_height=800\n"
        );
    }

    #[test]
    fn missing_file_uses_defaults() {
        //
        // Arrange
        //
        let path = std::env::temp_dir()
            .join(format!("oakphotos-settings-missing-{}", std::process::id()))
            .join("settings.conf");

        //
        // Act
        //
        let loaded = Settings::load(&path).unwrap();

        //
        // Assert
        //
        assert_eq!(loaded, Settings::default());
        assert!(!path.exists());
    }

    #[test]
    fn invalid_values_use_defaults_without_discarding_valid_settings() {
        //
        // Arrange
        //
        let directory =
            std::env::temp_dir().join(format!("oakphotos-settings-invalid-{}", std::process::id()));
        let path = directory.join("settings.conf");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(&path, "thumbnail_size=NaN\nsort_by=modified\ndescending=invalid\nwindow_width=-20\nwindow_height=inf\nunknown=value\nbroken line\n").unwrap();

        //
        // Act
        //
        let loaded = Settings::load(&path).unwrap();
        std::fs::remove_dir_all(directory).unwrap();

        //
        // Assert
        //
        assert_eq!(loaded.cell_width, 600.0);
        assert_eq!(loaded.sort_by, SortBy::Modified);
        assert!(loaded.descending);
        assert_eq!(loaded.window_size, Size::new(1600.0, 1000.0));
    }
}
