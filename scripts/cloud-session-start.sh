#!/usr/bin/env bash
# SessionStart hook: repo setup for cloud sessions. No-op in local sessions.
set -euo pipefail
[ "${CLAUDE_CODE_REMOTE:-}" = "true" ] || exit 0
cd "${CLAUDE_PROJECT_DIR:-$(dirname "$0")/..}"

# Make cargo available to the session's shell commands.
if [ -f "$HOME/.cargo/env" ] && [ -n "${CLAUDE_ENV_FILE:-}" ]; then
  echo '. "$HOME/.cargo/env"' >> "$CLAUDE_ENV_FILE"
fi

# Rust embeds these at compile time; placeholders are enough for builds and tests.
[ -f .env ] || cp .env.example .env

[ -d node_modules ] || npm ci
