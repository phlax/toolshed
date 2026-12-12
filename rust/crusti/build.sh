#!/usr/bin/env bash

# Builds the site and its plugins into a directory.
#
#   build.sh <dist> [--for-release]
#
# The default is the quick build, for development and for previews.
#
# `--for-release` makes every wasm file smaller, and takes longer:
#
# - It rebuilds Rust's standard library for size. The prebuilt one is built for speed.
#   Stable Cargo does not offer this, so RUSTC_BOOTSTRAP lets the stable toolchain take the
#   unstable `build-std` settings. It needs the `rust-src` component.
# - It makes a panic stop the wasm at once, without a message. The code that writes panic
#   messages is a large part of the size. The browser's console then says only that the wasm
#   stopped. To find out what went wrong, reproduce the problem with the quick build.
#
# A release build has its own target directory, so the two builds do not rebuild each other's
# dependencies.

set -euo pipefail

usage () {
    echo "usage: build.sh <dist> [--for-release]" >&2
    exit 1
}

if [[ $# -lt 1 || $# -gt 2 || "$1" == -* ]]; then
    usage
fi
if [[ $# -eq 2 && "$2" != "--for-release" ]]; then
    usage
fi

# Cargo takes these over RUSTFLAGS, so the flags below would do nothing.
if [[ -n "${CARGO_ENCODED_RUSTFLAGS+set}" ]]; then
    echo "build.sh: unset CARGO_ENCODED_RUSTFLAGS, and pass flags in RUSTFLAGS" >&2
    exit 1
fi

# The directory is the caller's, so make it absolute before changing directory.
mkdir -p "$1"
dist=$(cd "$1" && pwd)
cd "$(dirname "$0")"

# Leptos erases the types of views with this flag, which makes the core smaller. It is also
# in `.cargo/config.toml`, for `cargo` and `trunk serve`. Cargo ignores that file's flags
# when RUSTFLAGS is set, so the flag is passed here as well, after any flags the caller set.
flags="--cfg erase_components"

if [[ "${2:-}" == "--for-release" ]]; then
    if command -v rustup > /dev/null; then
        rustup component add rust-src
    fi
    export RUSTC_BOOTSTRAP=1
    export CARGO_UNSTABLE_BUILD_STD=std,panic_abort
    export CARGO_UNSTABLE_BUILD_STD_FEATURES=optimize_for_size
    # Beside the quick build's, wherever Cargo is set up to keep that.
    target=$(cargo metadata --format-version=1 --no-deps --locked | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
    export CARGO_TARGET_DIR="${target:?}/for-release"
    flags+=" -Zunstable-options -Cpanic=immediate-abort"
fi

export RUSTFLAGS="${RUSTFLAGS:+${RUSTFLAGS} }${flags}"
exec trunk build --release --locked --public-url ./ --dist "$dist"
