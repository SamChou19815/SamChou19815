#!/bin/bash
set -uo pipefail

export PATH="/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export DEVELOPER_DIR="${SAM_APPS_DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
XCODEBUILD="${SAM_APPS_XCODEBUILD:-/usr/bin/xcodebuild}"
XCRUN="${SAM_APPS_XCRUN:-/usr/bin/xcrun}"
CURL="${SAM_APPS_CURL:-/usr/bin/curl}"

REPO="${SAM_APPS_REPO:-SamChou19815/SamChou19815}"
TAG="${SAM_APPS_RELEASE_TAG:-sam-apps-ios-latest}"
TEAM_ID="${SAM_APPS_TEAM_ID:-}"
DEVICE_ID="${SAM_APPS_DEVICE_ID:-}"
REINSTALL_SECONDS="${SAM_APPS_REINSTALL_SECONDS:-259200}"
STATE_DIR="$HOME/Library/Application Support/sam-apps-ios-updater"

if [ -f "$HOME/.config/sam-apps-ios-updater/env" ]; then
  # Optional local overrides: SAM_APPS_TEAM_ID, SAM_APPS_DEVICE_ID, REPO, TAG, etc.
  . "$HOME/.config/sam-apps-ios-updater/env"
fi

PY_BIN=""
for candidate in /Library/Developer/CommandLineTools/usr/bin/python3 /usr/bin/python3 python3; do
  if [ -x "$candidate" ] || command -v "$candidate" >/dev/null 2>&1; then
    PY_BIN="$candidate"
    break
  fi
done

with_timeout() {
  local secs="$1"
  shift
  "$@" &
  local pid=$!
  ( sleep "$secs"; kill -TERM "$pid" 2>/dev/null; sleep 3; kill -KILL "$pid" 2>/dev/null ) &
  local killer=$!
  wait "$pid" 2>/dev/null
  local rc=$?
  kill -TERM "$killer" 2>/dev/null || true
  wait "$killer" 2>/dev/null || true
  return $rc
}
log() { echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) $*"; }
die() { log "ERROR: $*" >&2; exit 1; }

TMP_DIR=""
cleanup() {
  [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ] && rm -rf "$TMP_DIR"
}
trap cleanup EXIT

usage() {
  cat <<EOF
Usage: update.sh [--local-ipa PATH] [--force] [--check]

  (no args)       Check GitHub release $REPO ($TAG), sign with free Personal Team, install to iPhone.
  --local-ipa P   Sign and install a local unsigned .ipa now (updates 3-day refresh timer, not remote stamp).
  --force         Re-sign and reinstall even if commit and 3-day timer are unchanged.
  --check         Print environment/preflight diagnostics and exit.
EOF
}

LOCAL_IPA=""
FORCE=0
CHECK_ONLY=0
while [ $# -gt 0 ]; do
  case "$1" in
    --local-ipa) LOCAL_IPA="${2:-}"; shift 2 ;;
    --force) FORCE=1; shift ;;
    --check) CHECK_ONLY=1; shift ;;
    --help|-h) usage; exit 0 ;;
    *) die "Unknown argument: $1 (use --help)" ;;
  esac
done

[ -n "$PY_BIN" ] || die "python3 not found (needed to read devicectl JSON)."

mkdir -p "$STATE_DIR" || die "Cannot create state dir $STATE_DIR"
TMP_DIR=$(mktemp -d "$STATE_DIR/tmp.XXXXXX") || die "mktemp failed"

write_export_options() {
  local out="$1"
  cat > "$TMP_DIR/export-options.json" <<EOF
{"method":"development","teamID":"$TEAM_ID","signingStyle":"automatic","provisioningStyle":"automatic","uploadSymbols":false}
EOF
  /usr/bin/plutil -convert xml1 "$TMP_DIR/export-options.json" -o "$out" || return 1
}

detect_team_id() {
  if [ -n "$TEAM_ID" ]; then
    printf '%s\n' "$TEAM_ID"
    return 0
  fi
  local profiles_dir="$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"
  if [ -d "$profiles_dir" ]; then
    local f xml tid tname best=""
    for f in "$profiles_dir"/*.mobileprovision; do
      [ -e "$f" ] || continue
      xml="$TMP_DIR/prof-$(basename "$f" .mobileprovision).plist"
      /usr/bin/security cms -D -i "$f" -o "$xml" >/dev/null 2>&1 || continue
      /usr/bin/plutil -extract Entitlements.get-task-allow raw -o - "$xml" 2>/dev/null | grep -q '^true$' || continue
      tid=$(/usr/bin/plutil -extract TeamIdentifier.0 raw -o - "$xml" 2>/dev/null || true)
      tname=$(/usr/bin/plutil -extract TeamName raw -o - "$xml" 2>/dev/null || true)
      if [ -n "$tid" ]; then
        case "$tname" in
          *"Personal Team"*) printf '%s\n' "$tid"; return 0 ;;
        esac
        [ -z "$best" ] && best="$tid"
      fi
    done
    if [ -n "$best" ]; then
      printf '%s\n' "$best"
      return 0
    fi
  fi
  local subj
  subj=$(/usr/bin/security find-certificate -c "Apple Development" -p 2>/dev/null | /usr/bin/openssl x509 -noout -subject 2>/dev/null || true)
  local ou
  ou=$(printf '%s\n' "$subj" | /usr/bin/grep -o 'OU=[A-Za-z0-9]\{10\}' | head -n 1 | cut -d= -f2)
  [ -n "$ou" ] && { printf '%s\n' "$ou"; return 0; }
  return 1
}

list_devices_json() {
  with_timeout 45 "$XCRUN" devicectl list devices --json-output "$TMP_DIR/devices.json" >/dev/null 2>&1 || return 1
  cat "$TMP_DIR/devices.json"
}

pick_device() {
  list_devices_json >/dev/null || return 1
  "$PY_BIN" - "$TMP_DIR/devices.json" "$DEVICE_ID" <<'PY'
import json, sys
data = json.load(open(sys.argv[1]))
want = sys.argv[2]
devs = (data.get("result") or {}).get("devices") or []
out = []
for d in devs:
    props = d.get("properties") or {}
    hw_p = props.get("hardware") or {}
    conn_p = props.get("connection") or {}
    st_p = props.get("state") or {}
    hw = d.get("hardwareProperties") or {}
    conn = d.get("connectionProperties") or {}
    dprops = d.get("deviceProperties") or {}
    platform = hw_p.get("platform") or hw.get("platform") or ""
    ident = d.get("identifier") or hw_p.get("udid") or hw.get("udid") or ""
    udid = hw_p.get("udid") or hw.get("udid") or ""
    name = dprops.get("name") or st_p.get("name") or ident
    if platform != "iOS":
        continue
    pairing = conn_p.get("pairingState") or conn.get("pairingState") or "paired"
    if pairing != "paired":
        continue
    if want and want not in (ident, udid):
        continue
    state = conn_p.get("state") or conn.get("tunnelState") or "paired"
    out.append((ident, name, state, udid))
for ident, name, state, udid in out:
    print(f"{ident}\t{name}\t{state}\t{udid}")
PY
}

if [ "$CHECK_ONLY" = "1" ]; then
  echo "DEVELOPER_DIR=$DEVELOPER_DIR"
  if "$XCODEBUILD" -version; then
    echo "Xcode license/toolchain: OK"
  else
    echo "Xcode license/toolchain: FAIL -> run: sudo xcodebuild -license accept"
  fi
  if "$XCODEBUILD" -sdk iphoneos -version 2>&1 | head -n 3; then
    echo "iPhoneOS SDK: OK"
  else
    echo "iPhoneOS SDK: FAIL"
  fi
  echo "Apple Development identities:"
  /usr/bin/security find-identity -v -p codesigning | /usr/bin/grep "Apple Development" || echo "  (none found — add Apple ID in Xcode > Settings > Accounts)"
  if TEAM_DETECTED=$(detect_team_id); then
    echo "Resolved TEAM_ID: $TEAM_DETECTED"
  else
    echo "Resolved TEAM_ID: none (set SAM_APPS_TEAM_ID in ~/.config/sam-apps-ios-updater/env if needed)"
  fi
  echo "Paired iPhones (id / name / state / udid):"
  DEV_LIST=$(pick_device || true)
  [ -n "$DEV_LIST" ] && printf '%s\n' "$DEV_LIST" || echo "  (no paired iPhone found)"
  echo "Checking GitHub release $REPO tag $TAG..."
  if "$CURL" -fsSL --max-time 20 "https://github.com/$REPO/releases/download/$TAG/commit.txt" 2>/dev/null; then
    echo "Release reachable: OK"
  else
    echo "Release reachable: NOT YET (workflow must publish sam-apps-ios-latest on main first)"
  fi
  exit 0
fi

LOCK_DIR="$STATE_DIR/run.lock"
if ! mkdir "$LOCK_DIR" 2>/dev/null; then
  if [ -n "$(find "$LOCK_DIR" -maxdepth 0 -mmin +180 2>/dev/null)" ]; then
    rmdir "$LOCK_DIR" 2>/dev/null || true
    mkdir "$LOCK_DIR" 2>/dev/null || exit 0
  else
    exit 0
  fi
fi
trap 'rmdir "$LOCK_DIR" 2>/dev/null || true; [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ] && rm -rf "$TMP_DIR"' EXIT

if ! "$XCODEBUILD" -version >/dev/null 2>&1 || ! "$XCODEBUILD" -sdk iphoneos -version >/dev/null 2>&1; then
  die "Xcode license/SDK unavailable. Run once: sudo xcodebuild -license accept (and open Xcode once if it prompts)."
fi

TEAM_ID=$(detect_team_id) || die "No Apple Development team found. Add your Apple ID in Xcode > Settings > Accounts, then run update.sh --check."

if [ -z "$LOCAL_IPA" ]; then
  BASE_URL="https://github.com/$REPO/releases/download/$TAG"
  if ! "$CURL" -fsSL --max-time 30 "$BASE_URL/commit.txt" -o "$TMP_DIR/commit.txt" 2>/dev/null; then
    exit 0
  fi
  REMOTE_COMMIT=$(tr -d '[:space:]' < "$TMP_DIR/commit.txt")
  if [[ ! "$REMOTE_COMMIT" =~ ^[0-9a-f]{40}$ ]]; then
    log "Unexpected commit stamp '$REMOTE_COMMIT'; skipping."
    exit 1
  fi
  LAST_REMOTE=$(cat "$STATE_DIR/remote-commit" 2>/dev/null || true)
  LAST_EPOCH=$(cat "$STATE_DIR/last-install-epoch" 2>/dev/null || echo 0)
  NOW_EPOCH=$(date +%s)
  AGE=$((NOW_EPOCH - LAST_EPOCH))
  if [ "$FORCE" != "1" ] && [ "$LAST_REMOTE" = "$REMOTE_COMMIT" ] && [ "$AGE" -lt "$REINSTALL_SECONDS" ]; then
    exit 0
  fi
  IPA_PATH="$TMP_DIR/SamApps.ipa"
  if ! "$CURL" -fL --retry 2 --max-time 900 -o "$IPA_PATH" "$BASE_URL/SamApps.ipa"; then
    die "IPA download failed for commit $REMOTE_COMMIT"
  fi
else
  IPA_PATH="$LOCAL_IPA"
  [ -f "$IPA_PATH" ] || die "Local IPA not found: $LOCAL_IPA"
fi

DEV_LIST=$(pick_device || true)
[ -n "$DEV_LIST" ] || die "No paired iPhone reachable by devicectl. Pair once over USB and enable Developer Mode."
DEV_ID=$(printf '%s\n' "$DEV_LIST" | head -n 1 | cut -f1)
DEV_NAME=$(printf '%s\n' "$DEV_LIST" | head -n 1 | cut -f2)

mkdir -p "$TMP_DIR/unpack" || die "mkdir unpack failed"
/usr/bin/unzip -q -o "$IPA_PATH" -d "$TMP_DIR/unpack" || die "unzip failed on IPA"
APP_SRC=$(find "$TMP_DIR/unpack/Payload" -maxdepth 1 -type d -name '*.app' 2>/dev/null | head -n 1)
[ -d "$APP_SRC" ] || die "IPA has no Payload/<App>.app"
BUNDLE_ID=$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$APP_SRC/Info.plist" 2>/dev/null || true)
[ -n "$BUNDLE_ID" ] || die "Could not read CFBundleIdentifier"
APP_FILE=$(basename "$APP_SRC")

ARCHIVE_ROOT="$TMP_DIR/SamApps.xcarchive"
mkdir -p "$ARCHIVE_ROOT/Products/Applications" || die "mkdir archive failed"
cp -R "$APP_SRC" "$ARCHIVE_ROOT/Products/Applications/$APP_FILE" || die "copy app into archive failed"

SHORT_VER=$(/usr/bin/plutil -extract CFBundleShortVersionString raw -o - "$APP_SRC/Info.plist" 2>/dev/null || echo "1.0.0")
BUILD_VER=$(/usr/bin/plutil -extract CFBundleVersion raw -o - "$APP_SRC/Info.plist" 2>/dev/null || echo "1")
CREATION_DATE=$(date -u +%Y-%m-%dT%H:%M:%SZ)
cat > "$TMP_DIR/archive-info.json" <<EOF
{
  "ArchiveVersion": 1,
  "CreationDate": "$CREATION_DATE",
  "Name": "Sam Apps",
  "SchemeName": "Sam Apps",
  "ApplicationProperties": {
    "ApplicationPath": "Applications/$APP_FILE",
    "CFBundleIdentifier": "$BUNDLE_ID",
    "CFBundleShortVersionString": "$SHORT_VER",
    "CFBundleVersion": "$BUILD_VER",
    "CFBundleInfoDictionaryVersion": "6.0"
  }
}
EOF
/usr/bin/plutil -convert xml1 "$TMP_DIR/archive-info.json" -o "$ARCHIVE_ROOT/Info.plist" || die "write archive Info.plist failed"

write_export_options "$TMP_DIR/ExportOptions.plist" || die "write ExportOptions.plist failed"

log "Signing $BUNDLE_ID ($BUILD_VER) for team $TEAM_ID via development export..."
if ! with_timeout 600 "$XCODEBUILD" -exportArchive \
  -archivePath "$ARCHIVE_ROOT" \
  -exportPath "$TMP_DIR/export" \
  -exportOptionsPlist "$TMP_DIR/ExportOptions.plist" \
  -allowProvisioningUpdates \
  -allowProvisioningDeviceRegistration > "$TMP_DIR/export.log" 2>&1; then
  tail -n 25 "$TMP_DIR/export.log" >&2
  die "xcodebuild -exportArchive failed. If this is the first run, pair/register the iPhone in Xcode (Window > Devices and Simulators) so it is in the free team profile."
fi

EXPORT_IPA=$(find "$TMP_DIR/export" -maxdepth 1 -name '*.ipa' | head -n 1)
[ -f "$EXPORT_IPA" ] || die "exportArchive produced no .ipa"
mkdir -p "$TMP_DIR/signed" || die "mkdir signed failed"
/usr/bin/unzip -q -o "$EXPORT_IPA" -d "$TMP_DIR/signed" || die "unzip signed IPA failed"
SIGNED_APP="$TMP_DIR/signed/Payload/$APP_FILE"
[ -d "$SIGNED_APP" ] || die "Signed IPA missing $APP_FILE"
[ -f "$SIGNED_APP/embedded.mobileprovision" ] || die "Signed IPA has no embedded.mobileprovision"

log "Installing to iPhone '$DEV_NAME' ($DEV_ID) via devicectl..."
if ! with_timeout 180 "$XCRUN" devicectl device install app --device "$DEV_ID" "$SIGNED_APP" > "$TMP_DIR/install.log" 2>&1; then
  tail -n 25 "$TMP_DIR/install.log" >&2
  die "devicectl install failed (is iPhone unlocked / on same Wi-Fi or USB?)."
fi

NOW_STAMP=$(date +%s)
printf '%s\n' "$NOW_STAMP" > "$STATE_DIR/last-install-epoch.tmp" && mv "$STATE_DIR/last-install-epoch.tmp" "$STATE_DIR/last-install-epoch"
if [ -z "$LOCAL_IPA" ]; then
  printf '%s\n' "$REMOTE_COMMIT" > "$STATE_DIR/remote-commit.tmp" && mv "$STATE_DIR/remote-commit.tmp" "$STATE_DIR/remote-commit"
  log "Installed commit $REMOTE_COMMIT to $DEV_NAME."
else
  log "Installed local IPA to $DEV_NAME (remote commit stamp unchanged)."
fi
