#!/bin/bash
set -eu
source "$HOME/Developer/exact-clt-env.sh"
cd "$(dirname "$0")"
SAM_APPS_TEST_MODE=1 exact check macos --strict
SAM_APPS_TEST_MODE=1 exact check ios
SAM_APPS_TEST_MODE=1 exact test
SAM_APPS_TEST_MODE=1 exact test ios.test.contract --target ios
SAM_APPS_TEST_MODE=1 exact test mac.test.contract --target macos
SAM_APPS_TEST_MODE=1 exact test build.test.contract --target ios --target macos
