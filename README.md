# OakPhotos

A fast, stateless desktop viewer for local JPEG and HEIC/HEIF files. It combines
one or more directories into a temporary, EXIF-date-sorted grid without creating
a catalog or persistent thumbnail cache.

libjpeg-turbo, libheif, and libde265 are built from source by Cargo and linked
statically into the executable. Images are loaded only around the visible
viewport and resized with linear-light Lanczos3 filtering.

## Run

```sh
cargo run --release -- /path/to/photos /another/path
```

With no directory arguments, drop a directory onto the window. Use the slider to
change grid size. The arrow, Page Up, Page Down, Home, and End keys navigate;
double-click or Enter opens a photo; and Escape returns to the grid.

Delete moves the selected photo to the system Trash or Recycle Bin. On macOS use
Cmd+Backspace. Ctrl+Z restores the last photo deleted by this app; on macOS use
Cmd+Z. Ctrl+Shift+T opens the system Trash; on macOS use Cmd+Shift+T. Undo history
lasts only for the current app session.

The first build requires internet access to download the pinned codec sources.
See [README.DEVELOPERS.md](README.DEVELOPERS.md) for build prerequisites.
