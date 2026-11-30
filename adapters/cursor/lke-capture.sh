#!/usr/bin/env bash
# Opt-in Cursor → LKE capture bridge (POSIX). Credentials via env only.
set -euo pipefail
EVENT="${1:-}"
case "$EVENT" in
  sessionStart|preCompact|stop|sessionEnd) ;;
  *) echo "usage: lke-capture.sh <sessionStart|preCompact|stop|sessionEnd>" >&2; exit 2 ;;
esac
: "${LKE_BIN:?set LKE_BIN to the lke executable}"
: "${LKE_CAPTURE_SCOPE:?set LKE_CAPTURE_SCOPE to the granted project scope UUID}"
: "${LKE_CURSOR_TOKEN:?set LKE_CURSOR_TOKEN before launching Cursor}"
export LKE_CAPTURE_TOKEN_ENV="${LKE_CAPTURE_TOKEN_ENV:-LKE_CURSOR_TOKEN}"
export LKE_CAPTURE_SUMMARY="${LKE_CAPTURE_SUMMARY:-./lke-session-summary.json}"

INPUT="$(cat || true)"
if [[ -z "${INPUT//[[:space:]]/}" ]]; then
  INPUT="$(printf '{"hook_event_name":"%s"}' "$EVENT")"
else
  # Ensure hook_event_name is present without parsing transcripts.
  if ! printf '%s' "$INPUT" | grep -q '"hook_event_name"'; then
    INPUT="$(printf '%s' "$INPUT" | sed 's/^{/{"hook_event_name":"'"$EVENT"'",/')"
  fi
fi
printf '%s' "$INPUT" | "$LKE_BIN" capture hook cursor
