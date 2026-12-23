#!/bin/sh
# Offline text-only Claude response in Studio's temporary Brand Kit workspace.
set -eu
if [ "${1:-}" = auth ]; then echo '{"loggedIn":true}'; exit; fi
IFS= read -r request
case "$request" in
    *control_request*) echo '{"response":{"response":{"models":[]}}}'; exit ;;
    *"Suggest coffee captions"*) ;;
    *) exit 1 ;;
esac
test ! -e project.json
printf '%s\n' "$PWD" >> "$HOME/brand-cwd"
printf '%s\n' "$request" >> "$HOME/brand-request"
/bin/sleep 0.5
printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Two caption options.\n```brand\n{\"changes\":[{\"name\":\"Sunset\",\"group\":\"Coffee\",\"role\":\"Caption\",\"color\":\"#FDE123\",\"size\":0.055},{\"name\":\"Sky\",\"color\":\"#abcdef\"}]}\n```"}}}'
echo '{"type":"result","is_error":false}'
