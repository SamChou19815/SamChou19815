#!/bin/bash
set -uo pipefail

export PATH="/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin:$PATH"
export DEVELOPER_DIR="${SAM_APPS_DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}"
XCODEBUILD="${SAM_APPS_XCODEBUILD:-/usr/bin/xcodebuild}"
XCRUN="${SAM_APPS_XCRUN:-/usr/bin/xcrun}"
CURL="${SAM_APPS_CURL:-/usr/bin/curl}"
CODESIGN="${SAM_APPS_CODESIGN:-/usr/bin/codesign}"
SECURITY_BIN="${SAM_APPS_SECURITY:-/usr/bin/security}"

REPO="${SAM_APPS_REPO:-SamChou19815/SamChou19815}"
TAG="${SAM_APPS_RELEASE_TAG:-sam-apps-ios-latest}"
TEAM_ID="${SAM_APPS_TEAM_ID:-}"
DEVICE_ID="${SAM_APPS_DEVICE_ID:-}"
REINSTALL_SECONDS="${SAM_APPS_REINSTALL_SECONDS:-172800}"
STATE_DIR="$HOME/Library/Application Support/sam-apps-ios-updater"

if [ -f "$HOME/.config/sam-apps-ios-updater/env" ]; then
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
  ( exec "$@" ) &
  local pid=$!
  local waited=0
  while kill -0 "$pid" 2>/dev/null; do
    if [ "$waited" -ge "$secs" ]; then
      kill -TERM "$pid" 2>/dev/null || true
      sleep 1
      kill -KILL "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
      return 124
    fi
    sleep 1
    waited=$((waited + 1))
  done
  local rc=0
  wait "$pid" || rc=$?
  return "$rc"
}

log() { echo "$(date -u +%Y-%m-%dT%H:%M:%SZ) $*"; }
die() { log "ERROR: $*" >&2; exit 1; }

TMP_DIR=""
LOCK_DIR=""
LOCK_HELD=0
cleanup() {
  [ "$LOCK_HELD" = "1" ] && rmdir "$LOCK_DIR" 2>/dev/null || true
  [ -n "$TMP_DIR" ] && [ -d "$TMP_DIR" ] && rm -rf "$TMP_DIR"
}
trap cleanup EXIT

usage() {
  cat <<EOF
Usage: update.sh [--local-ipa PATH] [--force] [--check]

  (no args)       Check GitHub release $REPO ($TAG), sign with free Personal Team, install to iPhone.
  --local-ipa P   Sign and install a local unsigned .ipa now (updates renewal timer, not remote stamp).
  --force         Re-sign and reinstall even if commit and renewal timer are unchanged.
  --check         Print environment/preflight diagnostics and exit.

Default renewal interval is 172800s (2 days) so the 7-day free provisioning profile is refreshed before expiry.
Overrides via env or ~/.config/sam-apps-ios-updater/env: SAM_APPS_TEAM_ID, SAM_APPS_DEVICE_ID, SAM_APPS_REINSTALL_SECONDS.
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

[ -n "$PY_BIN" ] || die "python3 not found (needed for plist/JSON parsing)."

mkdir -p "$STATE_DIR" || die "Cannot create state dir $STATE_DIR"
TMP_DIR=$(mktemp -d "$STATE_DIR/tmp.XXXXXX") || die "mktemp failed"

extract_profile_plist() {
  "$PY_BIN" - "$1" "$2" <<'PY'
import plistlib, sys
data = open(sys.argv[1], 'rb').read()
start = data.index(b'<?xml')
end = data.index(b'</plist>') + len(b'</plist>')
obj = plistlib.loads(data[start:end])
with open(sys.argv[2], 'wb') as f:
    plistlib.dump(obj, f, fmt=plistlib.FMT_XML)
PY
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
      extract_profile_plist "$f" "$xml" >/dev/null 2>&1 || continue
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
  local subj ou
  subj=$("$SECURITY_BIN" find-certificate -c "Apple Development" -p 2>/dev/null | /usr/bin/openssl x509 -noout -subject 2>/dev/null || true)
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
    udid = hw_p.get("udid") or hw.get("udid") or ident
    name = dprops.get("name") or st_p.get("name") or ident
    if platform != "iOS":
        continue
    pairing = conn_p.get("pairingState") or conn.get("pairingState") or "paired"
    if pairing != "paired":
        continue
    if want and want not in (ident, udid):
        continue
    state = conn_p.get("state") or conn.get("tunnelState") or "paired"
    print(f"{ident}\t{name}\t{state}\t{udid}")
    break
PY
}

if [ "$CHECK_ONLY" = "1" ]; then
  echo "DEVELOPER_DIR=$DEVELOPER_DIR"
  if "$XCODEBUILD" -version >/dev/null 2>&1; then
    echo "Xcode license/toolchain: OK"
  else
    echo "Xcode license/toolchain: FAIL -> run: sudo xcodebuild -license accept"
  fi
  if "$XCODEBUILD" -sdk iphoneos -version >/dev/null 2>&1; then
    echo "iPhoneOS SDK: OK"
  else
    echo "iPhoneOS SDK: FAIL"
  fi
  echo "Apple Development valid signing identities:"
  "$SECURITY_BIN" find-identity -v -p codesigning | grep "Apple Development" || echo "  (none — trust cert chain / add cert in Xcode Accounts)"
  if TEAM_DETECTED=$(detect_team_id); then
    echo "Resolved TEAM_ID: $TEAM_DETECTED"
  else
    echo "Resolved TEAM_ID: none (set SAM_APPS_TEAM_ID in ~/.config/sam-apps-ios-updater/env)"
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
LOCK_HELD=1

if ! "$XCODEBUILD" -version >/dev/null 2>&1 || ! "$XCODEBUILD" -sdk iphoneos -version >/dev/null 2>&1; then
  die "Xcode license/SDK unavailable. Run once: sudo xcodebuild -license accept (and open Xcode once if it prompts)."
fi

TEAM_ID=$(detect_team_id) || die "No Apple Development team found. Add Apple ID in Xcode > Settings > Accounts and create an Apple Development cert."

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

DEV_LINE=$(pick_device || true)
[ -n "$DEV_LINE" ] || die "No paired iPhone found by devicectl. Pair over USB or Wi-Fi in Xcode > Window > Devices and Simulators."
DEV_ID=$(printf '%s\n' "$DEV_LINE" | cut -f1)
DEV_NAME=$(printf '%s\n' "$DEV_LINE" | cut -f2)
HW_UDID=$(printf '%s\n' "$DEV_LINE" | cut -f4)
[ -n "$HW_UDID" ] || HW_UDID="$DEV_ID"

mkdir -p "$TMP_DIR/unpack" || die "mkdir unpack failed"
/usr/bin/unzip -q -o "$IPA_PATH" -d "$TMP_DIR/unpack" || die "unzip failed on IPA"
APP_DIR="$TMP_DIR/unpack/Payload"
APP_SRC=$(find "$APP_DIR" -maxdepth 1 -type d -name '*.app' 2>/dev/null | head -n 1)
[ -d "$APP_SRC" ] || die "IPA has no Payload/<App>.app"
BUNDLE_ID=$(/usr/bin/plutil -extract CFBundleIdentifier raw -o - "$APP_SRC/Info.plist" 2>/dev/null || true)
[ -n "$BUNDLE_ID" ] || die "Could not read CFBundleIdentifier"
APP_FILE=$(basename "$APP_SRC")

write_dummy_project() {
  local root="$1"
  mkdir -p "$root/Prov.xcodeproj"
  printf 'import Foundation\nprint("prov")\n' > "$root/main.swift"
  cat > "$root/Prov.xcodeproj/project.pbxproj" <<'EOF'
// !$*UTF8*$!
{
	archiveVersion = 1;
	classes = { };
	objectVersion = 56;
	objects = {
		CC000001 = { isa = PBXFrameworksBuildPhase; buildActionMask = 2147483647; files = ( ); runOnlyForDeploymentPostprocessing = 0; };
		CC000002 = { isa = PBXSourcesBuildPhase; buildActionMask = 2147483647; files = ( AA000001 ); runOnlyForDeploymentPostprocessing = 0; };
		AA000001 = { isa = PBXBuildFile; fileRef = BB000001; };
		BB000001 = { isa = PBXFileReference; lastKnownFileType = sourcecode.swift; path = main.swift; sourceTree = "<group>"; };
		DD000001 = { isa = PBXGroup; children = ( BB000001, DD000002 ); sourceTree = "<group>"; };
		DD000002 = { isa = PBXGroup; children = ( BB000003 ); name = Products; sourceTree = "<group>"; };
		BB000003 = { isa = PBXFileReference; explicitFileType = wrapper.application; includeInIndex = 0; path = Prov.app; sourceTree = BUILT_PRODUCTS_DIR; };
		EE000001 = { isa = PBXNativeTarget; buildConfigurationList = EE000002; buildPhases = ( CC000002, CC000001 ); buildRules = ( ); dependencies = ( ); name = Prov; productName = Prov; productReference = BB000003; productType = "com.apple.product-type.application"; };
		FF000001 = { isa = PBXProject; attributes = { LastUpgradeCheck = 2700; }; buildConfigurationList = FF000002; compatibilityVersion = "Xcode 14.0"; developmentRegion = en; hasScannedForEncodings = 0; knownRegions = ( en ); mainGroup = DD000001; productRefGroup = DD000002; projectDirPath = ""; projectRoot = ""; targets = ( EE000001 ); };
		11A00001 = { isa = XCBuildConfiguration; buildSettings = { SDKROOT = iphoneos; CODE_SIGN_STYLE = Automatic; IPHONEOS_DEPLOYMENT_TARGET = 16.0; GENERATE_INFOPLIST_FILE = YES; TARGETED_DEVICE_FAMILY = 1; PRODUCT_NAME = "$(TARGET_NAME)"; SWIFT_VERSION = 5.0; }; name = Debug; };
		EE000002 = { isa = XCConfigurationList; buildConfigurations = ( 11A00001 ); defaultConfigurationIsVisible = 0; defaultConfigurationName = Debug; };
		FF000002 = { isa = XCConfigurationList; buildConfigurations = ( 11A00001 ); defaultConfigurationIsVisible = 0; defaultConfigurationName = Debug; };
	};
	rootObject = FF000001;
}
EOF
  mkdir -p "$root/Prov.xcodeproj/xcshareddata/xcschemes"
  cat > "$root/Prov.xcodeproj/xcshareddata/xcschemes/Prov.xcscheme" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<Scheme LastUpgradeVersion="2700" version="1.3">
  <BuildAction parallelizeBuildables="YES" buildImplicitDependencies="YES">
    <BuildActionEntries>
      <BuildActionEntry buildForTesting="YES" buildForRunning="YES" buildForProfiling="YES" buildForArchiving="YES" buildForAnalyzing="YES">
        <BuildableReference BuildableIdentifier="primary" BlueprintIdentifier="EE000001" BuildableName="Prov.app" BlueprintName="Prov" ReferencedContainer="container:Prov.xcodeproj"/>
      </BuildActionEntry>
    </BuildActionEntries>
  </BuildAction>
</Scheme>
EOF
}

write_dummy_project "$TMP_DIR/prov-proj"
PROV_LOG="$TMP_DIR/prov.log"
log "Obtaining/refreshing provisioning profile for $BUNDLE_ID on $DEV_NAME ($HW_UDID)..."
if ! with_timeout 180 "$XCODEBUILD" \
  -project "$TMP_DIR/prov-proj/Prov.xcodeproj" \
  -scheme Prov \
  -configuration Debug \
  -destination "platform=iOS,id=$HW_UDID" \
  -derivedDataPath "$TMP_DIR/prov-dd" \
  DEVELOPMENT_TEAM="$TEAM_ID" \
  PRODUCT_BUNDLE_IDENTIFIER="$BUNDLE_ID" \
  CODE_SIGN_STYLE=Automatic \
  CODE_SIGN_IDENTITY="Apple Development" \
  -allowProvisioningUpdates \
  -allowProvisioningDeviceRegistration \
  build > "$PROV_LOG" 2>&1; then
  tail -n 25 "$PROV_LOG" >&2
  die "Provisioning xcodebuild failed (check phone is unlocked/connected and Apple ID session is valid in Xcode Accounts)."
fi

PROFILE="$TMP_DIR/prov-dd/Build/Products/Debug-iphoneos/Prov.app/embedded.mobileprovision"
[ -f "$PROFILE" ] || die "Provisioning build did not produce embedded.mobileprovision"
extract_profile_plist "$PROFILE" "$TMP_DIR/profile.plist" || die "Could not decode provisioning profile"

SIGN_SHA1=$("$PY_BIN" - "$TMP_DIR/profile.plist" "$TMP_DIR/entitlements.json" "$HW_UDID" <<'PY'
import hashlib, json, plistlib, sys
p = plistlib.load(open(sys.argv[1], 'rb'))
ents = p.get('Entitlements') or {}
with open(sys.argv[2], 'w') as f:
    json.dump(ents, f)
prov = p.get('ProvisionedDevices') or []
hw_udid = sys.argv[3]
if prov and hw_udid not in prov:
    print("UDID_NOT_IN_PROFILE", file=sys.stderr)
    sys.exit(1)
certs = p.get('DeveloperCertificates') or []
if not certs:
    sys.exit(2)
print(hashlib.sha1(certs[0]).hexdigest().upper())
PY
) || die "Provisioning profile missing device UDID $HW_UDID or certs; re-open phone in Xcode Devices window to register."

/usr/bin/plutil -convert xml1 "$TMP_DIR/entitlements.json" -o "$TMP_DIR/entitlements.plist" || die "write entitlements plist failed"
cp "$PROFILE" "$APP_SRC/embedded.mobileprovision" || die "copy embedded.mobileprovision failed"

log "Signing $BUNDLE_ID with identity $SIGN_SHA1..."
while IFS= read -r nested; do
  [ -n "$nested" ] || continue
  with_timeout 60 "$CODESIGN" --force --sign "$SIGN_SHA1" --timestamp=none "$nested" || die "codesign failed on nested code $nested"
done < <(find "$APP_SRC" \( -name "*.framework" -o -name "*.dylib" \) -print)

with_timeout 120 "$CODESIGN" --force --sign "$SIGN_SHA1" \
  --entitlements "$TMP_DIR/entitlements.plist" \
  --timestamp=none \
  --generate-entitlement-der \
  "$APP_SRC" || die "codesign failed on $APP_SRC"
"$CODESIGN" --verify --deep --strict "$APP_SRC" || die "codesign verification failed"

log "Installing $BUNDLE_ID to iPhone '$DEV_NAME' via devicectl..."
if ! with_timeout 180 "$XCRUN" devicectl device install app --device "$DEV_ID" "$APP_SRC" > "$TMP_DIR/install.log" 2>&1; then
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
