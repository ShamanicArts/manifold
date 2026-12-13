#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
node scripts/generate-rack-oscillator-source.mjs --check
node scripts/generate-main-wave-creator-source.mjs --check
node scripts/generate-live-primitive-sources.mjs --check
