# Photo viewer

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
change grid size, double-click or press Enter to open a photo, Escape to return to
the grid, and the Trash button or Delete key to move the selected file to the
system Trash or Recycle Bin.

The first build requires internet access to download the pinned codec sources.
See [README.DEVELOPERS.md](README.DEVELOPERS.md) for build prerequisites.
