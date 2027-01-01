#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

if ! xcodebuild -sdk iphoneos -version >/dev/null 2>&1; then
  echo "Xcode iOS SDK is unavailable (or Xcode license not accepted)." >&2
  echo "Run: sudo xcode-select -s /Applications/Xcode.app/Contents/Developer && sudo xcodebuild -license accept" >&2
  exit 1
fi
if ! rustup target list --installed | grep -q '^aarch64-apple-ios$'; then
  rustup target add aarch64-apple-ios
fi

exact check ios

APP_JSON_BACKUP="$(mktemp)"
cp app.json "$APP_JSON_BACKUP"
STAGE=""
cleanup() {
  cp "$APP_JSON_BACKUP" app.json
  rm -f "$APP_JSON_BACKUP"
  [ -n "$STAGE" ] && rm -rf "$STAGE"
}
trap cleanup EXIT

export BUILD_COMMIT="$(git rev-parse HEAD 2>/dev/null || echo dev)"
node -e '
  const fs = require("fs");
  const p = "app.json";
  const m = JSON.parse(fs.readFileSync(p, "utf8"));
  m.host.ios.buildNumber = String(Math.floor(Date.now() / 1000));
  m.host.ios.infoPlist = m.host.ios.infoPlist || {};
  m.host.ios.infoPlist.SamAppsCommit = process.env.BUILD_COMMIT || "dev";
  fs.writeFileSync(p, JSON.stringify(m, null, 2) + "\n");
'

OUT_DIR="${1:-$PWD/dist-ios}"
rm -rf "$OUT_DIR"
exact build ios --sdk device --release --unsigned --out "$OUT_DIR"
APP_BUNDLE="$(find "$OUT_DIR" -maxdepth 2 -type d -name '*.app' | head -n 1)"
test -d "$APP_BUNDLE"

STAGE="$(mktemp -d)"
mkdir -p "$STAGE/Payload"
cp -R "$APP_BUNDLE" "$STAGE/Payload/"
(cd "$STAGE" && COPYFILE_DISABLE=1 /usr/bin/zip -qry "$OUT_DIR/SamApps.ipa" Payload)
echo "Built $OUT_DIR/SamApps.ipa"

