# OakPhotos

OakPhotos is a lightweight, high-performance photo viewer for JPEG and HEIC/HEIF images.
It scans folders and subfolders into one grid sorted by capture time and keeps
thumbnails in memory as you browse.

<img src="docs/oakphotos.jpeg" width="640" alt="OakPhotos showing mountain and forest photos in a two-column grid">

## Open folders

Drag one or more folders onto the window together. Each drop replaces the
current view. From a source checkout, pass the folders as separate arguments.

```sh
cargo run --release --locked -- /photos/family "/photos/road trip"
```

The first build downloads the image codecs. See the [build guide](README.DEVELOPERS.md)
for prerequisites and packaging.

## Browse photos

Use the slider to resize thumbnails. The grid opens newest first by EXIF capture
time, falling back to file creation time and then modification time. The toolbar
also lets you sort by filename or either file timestamp and reverse the order.
Click **Full screen** to hide the toolbar and fill the screen in either view.

| Action | Shortcut |
| --- | --- |
| Navigate | Arrow keys, Page Up/Down, Home, End |
| Open the selected photo | Enter or double-click |
| Toggle fullscreen | F |
| Return to the grid | Esc |
| Leave fullscreen from the grid | Esc |
| Move the selected photo to Trash | Delete (Cmd+Backspace on macOS) |
| Undo the last deletion this session | Ctrl+Z (Cmd+Z on macOS) |
| Open the system Trash | Ctrl+Shift+T (Cmd+Shift+T on macOS) |

OakPhotos remembers thumbnail size, sort order, and window size. It supports
images up to 128 MiB and 64 megapixels.
