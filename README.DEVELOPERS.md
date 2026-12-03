# Building OakPhotos

Install stable Rust with Cargo, Git, CMake 3.21 or newer, and a C and C++
toolchain. On macOS, use the Xcode Command Line Tools. On Windows, use Rust's
MSVC toolchain and the Visual Studio C++ build tools. Install NASM on x86 and
x86-64 for JPEG SIMD acceleration.

```sh
cargo build --release --locked
```

The first build needs internet access. Cargo runs CMake to fetch and statically
link libjpeg-turbo, libheif, and libde265. The executable is
`target/release/oakphotos` (`oakphotos.exe` on Windows).

On macOS, `make package` builds `target/release/OakPhotos.app` for Finder.
On Linux, the [desktop launcher](OakPhotos.desktop) expects `oakphotos` on
the desktop session's `PATH`.

## How the viewer works

A background scan reads metadata in batches with Rayon. Iced draws the grid
and requests images for the viewport plus a small scroll margin. Up to four
decodes run at once. The JPEG decoder uses scaled DCT, and the HEIC decoder
uses an embedded thumbnail when one is large enough. Final resizing uses
Lanczos3 in linear light.

## Settings

To reset preferences, close the app and remove its settings file.

| Platform | File |
| --- | --- |
| Linux | `$XDG_CONFIG_HOME/oakphotos/settings.conf` (defaults to `~/.config/oakphotos/settings.conf`) |
| macOS | `~/Library/Application Support/oakphotos/settings.conf` |
| Windows | `%APPDATA%\oakphotos\settings.conf` |

## Checks

```sh
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

To verify static codec linkage, inspect the executable with `ldd` on Linux,
`otool -L` on macOS, or `dumpbin /DEPENDENTS` on Windows. The three codecs
should be absent from the shared-library list.
