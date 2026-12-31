#!/bin/bash
set -euo pipefail

STATE_DIR="$HOME/Library/Application Support/sam-apps-updater"
LABEL="com.developersam.sam-apps.updater"
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"

mkdir -p "$STATE_DIR" "$HOME/Library/LaunchAgents" "$HOME/Library/Logs"
rm -f "$STATE_DIR/update.sh"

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
    <string>set -o pipefail; curl -fsSL --max-time 30 https://raw.githubusercontent.com/SamChou19815/SamChou19815/main/sam-apps/updater/update.sh | /bin/bash</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>StartInterval</key>
  <integer>1800</integer>
  <key>ProcessType</key>
  <string>Background</string>
  <key>StandardOutPath</key>
  <string>$HOME/Library/Logs/sam-apps-updater.log</string>
  <key>StandardErrorPath</key>
  <string>$HOME/Library/Logs/sam-apps-updater.log</string>
</dict>
</plist>
EOF

plutil -lint "$PLIST" >/dev/null
launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
launchctl bootstrap "gui/$(id -u)" "$PLIST"
echo "Installed and loaded $LABEL (checks every 1800s and at login)."
