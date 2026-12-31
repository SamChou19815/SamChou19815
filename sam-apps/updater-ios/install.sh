#!/bin/bash
set -euo pipefail

STATE_DIR="$HOME/Library/Application Support/sam-apps-ios-updater"
LABEL="com.developersam.sam-apps.ios-updater"
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
DEFAULT_URL="https://raw.githubusercontent.com/SamChou19815/SamChou19815/main/sam-apps/updater-ios/update.sh"
SCRIPT_URL="${SAM_APPS_UPDATER_SCRIPT_URL:-$DEFAULT_URL}"

mkdir -p "$STATE_DIR" "$HOME/Library/LaunchAgents" "$HOME/Library/Logs"
chmod 700 "$STATE_DIR"

plutil -lint "$PLIST" >/dev/null 2>&1 || true
cat > "$PLIST" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>$LABEL</string>
  <key>ProgramArguments</key>
  <array>
    <string>/bin/bash</string>
    <string>-c</string>
    <string>set -o pipefail; curl -fsSL --max-time 30 $SCRIPT_URL | /bin/bash</string>
  </array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>PATH</key>
    <string>/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin</string>
  </dict>
  <key>RunAtLoad</key>
  <true/>
  <key>StartInterval</key>
  <integer>900</integer>
  <key>ProcessType</key>
  <string>Background</string>
  <key>StandardOutPath</key>
  <string>$HOME/Library/Logs/sam-apps-ios-updater.log</string>
  <key>StandardErrorPath</key>
  <string>$HOME/Library/Logs/sam-apps-ios-updater.log</string>
</dict>
</plist>
EOF

plutil -lint "$PLIST" >/dev/null
launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
launchctl bootstrap "gui/$(id -u)" "$PLIST"

echo "Installed and loaded $LABEL (checks every 900s and at login)."
echo "Logs: $HOME/Library/Logs/sam-apps-ios-updater.log"
echo
echo "Run preflight check now:"
echo "  bash $SCRIPT_DIR/update.sh --check"
