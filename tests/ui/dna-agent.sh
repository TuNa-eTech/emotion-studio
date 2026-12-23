#!/bin/sh
# Claude protocol stub, scoped to the temporary Demo project. No network or account.
set -eu
if [ "${1:-}" = auth ]; then
    echo '{"loggedIn":true}'
    exit
fi
IFS= read -r request
case "$request" in
    *control_request*)
        echo '{"response":{"response":{"models":[]}}}'
        exit ;;
esac

case "$(pwd -P)" in
    "$(cd "$HOME/projects" && pwd -P)"/project-*) ;;
    *) exit 1 ;;
esac
for arg in "$@"; do
    if [ "$arg" = --resume ]; then exit 1; fi
done
printf '%s\n' "$request" >> "$HOME/requests"
echo '{"type":"system","subtype":"init","session_id":"simulated"}'
case "$request" in
    *"Show thickness"*"Color the scene"*)
        /bin/cp project.json "$HOME/original"
        /usr/bin/sed 's/#6366f1/#ffab19/g' project.json > mock.tmp
        /bin/mv mock.tmp project.json
        /bin/cp project.json "$HOME/edited"
        echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"I used the secret sauce rule."}}}' ;;
    *"Next request"*)
        /bin/cp project.json "$HOME/undone" ;;
    *) exit 1 ;;
esac
echo '{"type":"result","is_error":false}'
