#!/bin/sh
# Builds desktop/out/Snowbeat.exe: the same egui UI as the phone, as one Windows program. The C runtime is linked in
# (no Visual C++ redistributable needed) and local paths are remapped, as for the APK. Run in Git Bash.
set -e
cd "$(dirname "$0")/.."
US=$(printf '\037')
export CARGO_ENCODED_RUSTFLAGS="-Ctarget-feature=+crt-static${US}--remap-path-prefix=$(cygpath -w "$HOME/.cargo")=/cargo${US}--remap-path-prefix=$(cygpath -w "$(pwd)")=/src${US}--remap-path-prefix=$(cygpath -w "$HOME/.rustup")=/rustup"
export CARGO_TARGET_DIR=targets/desktop-release
cargo build --release -p player-ui --bin carplayer
mkdir -p desktop/out
cp "$CARGO_TARGET_DIR/release/carplayer.exe" desktop/out/Snowbeat.exe
echo "desktop/out/Snowbeat.exe"
