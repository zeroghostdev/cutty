#!/usr/bin/env bash
# Fetches the ffmpeg binary that Cutty ships with and puts it where Tauri expects a sidecar:
#   src-tauri/binaries/cutty-ffmpeg-<target-triple>[.exe]
# Usage: scripts/fetch-ffmpeg.sh [target-triple]   (default: the triple of your machine)
set -euo pipefail

TAG="b6.1.1"   # release of https://github.com/eugeneware/ffmpeg-static
cd "$(dirname "$0")/.."

TRIPLE="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
case "$TRIPLE" in
  x86_64-unknown-linux-gnu) ASSET="linux-x64";    EXT="" ;;
  x86_64-pc-windows-msvc)   ASSET="win32-x64";    EXT=".exe" ;;
  aarch64-apple-darwin)     ASSET="darwin-arm64"; EXT="" ;;
  x86_64-apple-darwin)      ASSET="darwin-x64";   EXT="" ;;
  *)
    echo "No download for $TRIPLE. Put an ffmpeg binary at src-tauri/binaries/cutty-ffmpeg-$TRIPLE yourself."
    exit 1
    ;;
esac

OUT="src-tauri/binaries/cutty-ffmpeg-$TRIPLE$EXT"
mkdir -p src-tauri/binaries
if [ -f "$OUT" ]; then
  echo "Already there: $OUT"
  exit 0
fi

curl -fL "https://github.com/eugeneware/ffmpeg-static/releases/download/$TAG/ffmpeg-$ASSET.gz" | gunzip > "$OUT"
chmod +x "$OUT"
echo "Saved $OUT"
