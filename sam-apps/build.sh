#!/bin/bash
set -euo pipefail
source "$HOME/Developer/exact-clt-env.sh"
export DEVELOPER_DIR="/Users/sam/Developer/CLTXcode/Xcode.app/Contents/Developer"
cd "$(dirname "$0")"

APP_JSON_BACKUP="$(mktemp)"
cp app.json "$APP_JSON_BACKUP"
cleanup() {
  cp "$APP_JSON_BACKUP" app.json
  rm -f "$APP_JSON_BACKUP"
}
trap cleanup EXIT
export BUILD_COMMIT="$(git rev-parse HEAD 2>/dev/null || echo dev)"
node -e '
  const fs = require("fs");
  const p = "app.json";
  const m = JSON.parse(fs.readFileSync(p, "utf8"));
  m.host.macos.infoPlist = m.host.macos.infoPlist || {};
  m.host.macos.infoPlist.SamAppsCommit = process.env.BUILD_COMMIT;
  fs.writeFileSync(p, JSON.stringify(m, null, 2) + "\n");
'
exact build macos --release --version 1.0.0 --build-number "$(date +%s)" --out release-dist
