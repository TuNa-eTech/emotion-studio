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
printf '%s\n' "$request" >> "$HOME/requests"
use() {
    printf '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"%s","name":"Bash","input":{"command":"%s"}}]}}\n' "$1" "$2"
}
echo '{"type":"system","subtype":"init","session_id":"simulated"}'
case "$request" in
    *"Make a sound"*)
        # Nothing is generated. The app only sees that the command was used.
        use s1 "studio ai generate []"
        echo '{"type":"result","is_error":true,"result":"The connection was lost."}'
        exit ;;
esac
use s1 "studio check"
use s2 "ls -la"
echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"s1"},{"type":"tool_result","tool_use_id":"s2","is_error":true,"content":"ls: no such file"}]}}'
/usr/bin/sed 's/"text": "Rune + fframes"/"text": "Trà đá"/' project.json > mock.tmp
/bin/mv mock.tmp project.json
# Not echo, which would turn \n into line breaks.
printf '%s\n' '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"The **subtitle** at 0:05.3 says Trà đá.\n\n```json\n{\"id\": \"subtitle\"}\n```\n\n```text\nMát lạnh mỗi ngày\n```"}}}'
echo '{"type":"result","is_error":false}'
