#!/bin/bash
set -uo pipefail

export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"
if [ -d /Library/Developer/CommandLineTools ]; then
  export DEVELOPER_DIR=/Library/Developer/CommandLineTools
fi
GH_BIN="$(command -v gh 2>/dev/null || echo /opt/homebrew/bin/gh)"

REPO="SamChou19815/SamChou19815"
TAG="${SAM_APPS_UPDATE_TAG:-sam-apps-latest}"
ASSET_ZIP="SamApps.zip"
ASSET_COMMIT="commit.txt"
DEST_APP="$HOME/Applications/Sam Apps.app"
STATE_DIR="$HOME/Library/Application Support/sam-apps-updater"
STAMP_FILE="$STATE_DIR/installed-commit"
LSREGISTER="/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister"
mkdir -p "$STATE_DIR" || exit 1
LOCK_DIR="$STATE_DIR/run.lock"
if ! mkdir "$LOCK_DIR" 2>/dev/null; then
  exit 0
fi
TMP_DIR=""
cleanup() {
  [ -n "$TMP_DIR" ] && rm -rf "$TMP_DIR"
  rmdir "$LOCK_DIR" 2>/dev/null || true
}
trap cleanup EXIT

TMP_DIR=$(mktemp -d "$STATE_DIR/dl.XXXXXX") || exit 1
if ! "$GH_BIN" release download "$TAG" --repo "$REPO" --pattern "$ASSET_COMMIT" --dir "$TMP_DIR" --clobber >/dev/null 2>&1; then
  exit 0
fi
if [ ! -f "$TMP_DIR/$ASSET_COMMIT" ]; then
  exit 1
fi
REMOTE_COMMIT=$(tr -d '[:space:]' < "$TMP_DIR/$ASSET_COMMIT")
if [[ ! "$REMOTE_COMMIT" =~ ^[0-9a-f]{40}$ ]]; then
  echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) unexpected remote commit value; skipping" >&2
  exit 1
fi

LOCAL_COMMIT=$(cat "$STAMP_FILE" 2>/dev/null || true)
if [ "$LOCAL_COMMIT" = "$REMOTE_COMMIT" ] && [ -d "$DEST_APP" ] \
  && codesign --verify --deep --strict "$DEST_APP" >/dev/null 2>&1; then
  exit 0
fi

if ! "$GH_BIN" release download "$TAG" --repo "$REPO" --pattern "$ASSET_ZIP" --dir "$TMP_DIR" --clobber; then
  echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) download failed for commit $REMOTE_COMMIT" >&2
  exit 1
fi
if ! ditto -x -k "$TMP_DIR/SamApps.zip" "$TMP_DIR/unpack"; then
  echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) unzip failed for commit $REMOTE_COMMIT" >&2
  exit 1
fi
NEW_APP="$TMP_DIR/unpack/Sam Apps.app"
if [ ! -d "$NEW_APP" ]; then
  NEW_APP="$TMP_DIR/unpack/SamApps.app"
fi
if [ ! -d "$NEW_APP" ] || [ ! -s "$NEW_APP/Contents/Resources/plan.bin" ]; then
  echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) archive missing expected app contents" >&2
  exit 1
fi
xattr -dr com.apple.quarantine "$NEW_APP" 2>/dev/null || true
if ! codesign --verify --deep --strict "$NEW_APP" >/dev/null 2>&1; then
  echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) code signature verification failed" >&2
  exit 1
fi
if ! grep -q '^Identifier=com.developersam.sam-apps$' <<< "$(codesign -dv "$NEW_APP" 2>&1)"; then
  echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) unexpected bundle identifier; refusing to install" >&2
  exit 1
fi

WAS_RUNNING=0
if pgrep -x SamApps >/dev/null 2>&1; then
  WAS_RUNNING=1
  osascript -e 'tell application id "com.developersam.sam-apps" to quit' >/dev/null 2>&1 || true
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    pgrep -x SamApps >/dev/null 2>&1 || break
    sleep 1
  done
  if pgrep -x SamApps >/dev/null 2>&1; then
    pkill -x SamApps || true
    sleep 1
  fi
fi

mkdir -p "$HOME/Applications" || exit 1
if [ -d "$DEST_APP" ]; then
  mv "$DEST_APP" "$TMP_DIR/previous.app" || exit 1
fi
if ! mv "$NEW_APP" "$DEST_APP"; then
  [ -d "$TMP_DIR/previous.app" ] && mv "$TMP_DIR/previous.app" "$DEST_APP" || true
  exit 1
fi
printf '%s\n' "$REMOTE_COMMIT" > "$STAMP_FILE.tmp" && mv "$STAMP_FILE.tmp" "$STAMP_FILE"
"$LSREGISTER" -f "$DEST_APP" >/dev/null 2>&1 || true
if [ "$WAS_RUNNING" -eq 1 ]; then
  open "$DEST_APP" >/dev/null 2>&1 || true
fi
echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) installed Sam Apps commit $REMOTE_COMMIT (was running: $WAS_RUNNING)"
