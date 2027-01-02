#!/bin/sh
# Offline Claude protocol. Proposes a video template of the Demo with the real studio command.
set -eu
if [ "${1:-}" = auth ]; then echo '{"loggedIn":true}'; exit; fi
IFS= read -r request
case "$request" in
    *control_request*) echo '{"response":{"response":{"models":[]}}}'; exit ;;
    *"Save this as a template"*) ;;
    *) exit 1 ;;
esac
case "$(pwd -P)" in
    "$(cd "$HOME/projects" && pwd -P)"/project-*) ;;
    *) exit 1 ;;
esac
echo '{"type":"system","subtype":"init","session_id":"simulated"}'
studio template facts > "$HOME/facts"
# Every part stays, only the title is asked for.
items=$(/usr/bin/awk 'NR > 1 && $1 ~ /^[A-Z]+$/ {
    choice = "{\"role\":\"keep\"}"
    if (!found && /Emotion Studio/) {
        choice = "{\"role\":\"replace\",\"slot\":\"title\",\"name\":\"Channel name\",\"hint\":\"Two words\"}"
        found = 1
    }
    printf "%s\"%s\":%s", (n++ ? "," : ""), $1, choice
}' "$HOME/facts")
printf '{"name":"Weekly intro","about":"A short opening.","length":"fixed","items":{%s}}' "$items" \
    | studio template save --stdin > "$HOME/saved"
/usr/bin/grep -qi 'automatically check and save' "$HOME/saved"
echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Studio will save Weekly intro."}}}'
echo '{"type":"result","is_error":false}'
