# OakPhotos plan

## Goal

Build a stateless, native desktop photo viewer for Linux, macOS, and Windows.
It opens one or more directories as one temporary view, sorts their photos by
capture time, and stays responsive while rapidly scrolling through tens of
thousands of JPEG and HEIC files.

## Decisions

- Rust is the top-level language and Cargo is the one top-level build command.
- Iced uses wgpu for GPU composition and gives us a cross-platform window,
  input, drag-and-drop, and a custom virtualized grid without a widget per file.
- libjpeg-turbo remains the JPEG decoder. Its scaled DCT avoids decoding pixels
  that a thumbnail will immediately discard.
- libheif with its built-in libde265 backend decodes HEIC. Dynamic codec plugins
  are disabled.
- Cargo invokes CMake to download pinned upstream codec versions, compile static
  archives, and link them into the executable. No installed JPEG, HEIF, or HEVC
  runtime library is used.
- Resizing is Lanczos3 in linear light on worker threads. The GPU only composites
  already resized images, so renderer texture filtering does not define image
  quality.
- There is no database, persistent catalog, thumbnail cache, settings file, or
  directory watcher. Decoded images exist only in a bounded in-memory viewport
  cache and are discarded while scrolling.

## Behavior

- CLI directory arguments are scanned recursively and combined. With no
  arguments the app opens empty and accepts a dropped directory. A drop replaces
  the current view.
- Supported extensions are `.jpg`, `.jpeg`, `.heic`, and `.heif`, ignoring case.
- The app scans metadata in bounded batches before displaying the sorted grid.
  During this phase the window contains only a centered progress bar.
- Newest photos come first. The sort key is EXIF `DateTimeOriginal`, then file
  creation time, then modification time, with path as a deterministic tie-break.
- A continuous slider changes grid cell size from thumbnails through a layout
  suitable for roughly six photos on a 4K display. The initial cell size is 600
  pixels.
- The grid uses Iced's built-in right-side scrollbar and supports arrow, Page
  Up, Page Down, Home, and End navigation.
- Enter or double-click opens one photo in the same window. Escape returns to the
  grid.
- Delete moves selected photos to the platform Trash or Recycle Bin and removes
  them from the current view only after the operation succeeds.
- The app keeps session-only undo information for its own deletions. A keyboard
  shortcut opens the platform's native Trash viewer; no private trash directory
  or permanent deletion history is created.

## Performance rules

1. Enumerate paths and metadata without decoding image pixels.
2. Never create UI widgets or decoded buffers for the full collection.
3. Decode only the visible range plus a small forward/backward margin.
4. Prioritize visible work, cap concurrent decodes, discard stale results, and
   evict images outside the resident range.
5. Ask libjpeg-turbo for the smallest scaled-DCT result that is still at least as
   large as the display target, then do one exact high-quality resize.
6. Measure scan time, decode latency, frame time, and resident memory before
   considering an on-disk cache or a custom GPU resize pipeline.

## Verification

- Unit-test supported-file filtering, timestamp fallback, deterministic sorting,
  viewport range calculation, and resize sizing.
- Run the viewer against mixed JPEG/HEIC directories and a synthetic 10,000-file
  tree.
- Inspect release binaries with `ldd`, `otool -L`, or Windows dependency tools.
  `libturbojpeg`, `libheif`, and `libde265` must not appear as dynamic dependencies.
