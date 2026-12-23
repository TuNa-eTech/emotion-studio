#!/bin/sh
# Offline Creative DNA response. The process has no editor tools.
set -eu
if [ "$1" = auth ]; then echo '{"loggedIn":true}'; exit; fi
IFS= read -r request
case "$request" in
    *control_request*) echo '{"response":{"response":{"models":[]}}}'; exit ;;
esac
test ! -e project.json
# Keep the response asynchronous even on a fast machine.
/bin/sleep 0.5
printf '%s\n' "$PWD" >> "$HOME/dna-requests"
printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Proposing one cooking rule.\n```dna\n{\"proposals\":[{\"changes\":[{\"op\":\"put\",\"group\":\"Cooking cues\",\"instruction\":\"Show the thickness.\",\"when\":[{\"key\":\"dish\",\"op\":\"eq\",\"value\":\"sauce\"}]}]}]}\n```"}}}'
echo '{"type":"result","is_error":false}'
