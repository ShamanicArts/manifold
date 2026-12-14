#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
node scripts/generate-live-primitive-sources.mjs --check
node scripts/generate-confined-bundle.mjs --check
