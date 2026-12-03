# OakPhotos

A fast desktop viewer for local JPEG and HEIC/HEIF files. It combines
one or more directories into a temporary, EXIF-date-sorted grid without creating
a catalog or persistent thumbnail cache.

libjpeg-turbo, libheif, and libde265 are built from source by Cargo and linked
statically into the executable. Images are loaded only around the visible
viewport and resized with linear-light Lanczos3 filtering.
To bound memory use, the viewer accepts images up to 128 MiB and 64 megapixels.
Unreadable directory entries are skipped and counted in the scan status.

## Run

```sh
cargo run --release -- /path/to/photos /another/path
```

With no directory arguments, drop a directory onto the window. Use the slider to
change grid size. The sort dropdown selects filename, EXIF capture time, file
creation time, or file modified time; the adjacent button switches ascending and
descending order. The default is EXIF time, newest first. Missing EXIF time falls
back to creation time, then modified time. Missing creation time falls back to
modified time. Filename sorting is case-sensitive and uses the name without its
directory; ties use the full path alphabetically.

The arrow, Page Up, Page Down, Home, and End keys navigate;
double-click or Enter opens a photo; and Escape returns to the grid.

Delete moves the selected photo to the system Trash or Recycle Bin. On macOS use
Cmd+Backspace. Ctrl+Z restores the last photo deleted by this app; on macOS use
Cmd+Z. Ctrl+Shift+T opens the system Trash; on macOS use Cmd+Shift+T. Undo history
lasts only for the current app session.

The first build requires internet access to download the pinned codec sources.
See [README.DEVELOPERS.md](README.DEVELOPERS.md) for build prerequisites.

## Settings

Thumbnail size, sort field and direction, and window size are saved automatically
in a small `key=value` text file. No photo catalog or thumbnail cache is stored.

- Linux: `~/.config/oakphotos/settings.conf` (or `$XDG_CONFIG_HOME/oakphotos/settings.conf`)
- macOS: `~/Library/Application Support/oakphotos/settings.conf`
- Windows: `%APPDATA%\oakphotos\settings.conf`

Missing or invalid values use the defaults. You can delete the file while the
app is closed to reset all settings.
