# Developer build

## Prerequisites

- A current stable Rust toolchain with Cargo
- Git
- CMake 3.21 or newer
- A C and C++ compiler
- NASM on x86 or x86-64, required for the intended libjpeg-turbo SIMD performance

On Windows, use the Rust MSVC toolchain and the Visual Studio C++ build tools.
On macOS, install the Xcode command-line tools. The first build needs internet
access because CMake downloads the pinned libjpeg-turbo, libheif, and libde265
sources into Cargo's build directory.

## Compile

```sh
cargo build --release
```

The executable is `target/release/oakphotos` on Linux and macOS, or
`target\release\oakphotos.exe` on Windows.

## macOS app bundle

```sh
make package
open target/release/OakPhotos.app
```

This creates a self-contained `target/release/OakPhotos.app` that can also be
opened from Finder or copied to `~/Applications`.

## Check

```sh
cargo test
cargo clippy --all-targets -- -D warnings
```

Confirm that no codec shared libraries are required with `ldd` on Linux,
`otool -L` on macOS, or `dumpbin /DEPENDENTS` on Windows. `libturbojpeg`,
`libheif`, and `libde265` should not appear.
