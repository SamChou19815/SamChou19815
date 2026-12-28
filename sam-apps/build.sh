#!/bin/bash
set -euo pipefail
source "$HOME/Developer/exact-clt-env.sh"
export DEVELOPER_DIR="/Users/sam/Developer/CLTXcode/Xcode.app/Contents/Developer"
cd "$(dirname "$0")"
exact build macos --release --out release-dist
