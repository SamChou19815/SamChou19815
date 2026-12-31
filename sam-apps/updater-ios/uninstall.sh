#!/bin/bash
set -euo pipefail
LABEL="com.developersam.sam-apps.ios-updater"
PLIST="$HOME/Library/LaunchAgents/$LABEL.plist"
launchctl bootout "gui/$(id -u)/$LABEL" 2>/dev/null || true
rm -f "$PLIST"
echo "Unloaded $LABEL and removed $PLIST (state and app data kept)."
