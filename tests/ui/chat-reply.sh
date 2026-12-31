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
# Record only the launch mode, after excluding sign-in and model probes.
while [ "$#" -gt 0 ]; do
    if [ "$1" = --permission-mode ]; then
        printf '%s\n' "$2" >> "$HOME/permission-modes"
    fi
    shift
done
use() {
    printf '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"%s","name":"Bash","input":{"command":"%s"}}]}}\n' "$1" "$2"
}
echo '{"type":"system","subtype":"init","session_id":"simulated"}'
case "$request" in
    *"Check the workspace"*)
        # Report a pending step before asking. No shell command is executed.
        use cmd1 'studio still 0 && echo permission-sample'
        echo '{"type":"control_request","request_id":"check-command","request":{"subtype":"can_use_tool","tool_use_id":"cmd1","tool_name":"Bash","input":{"command":"studio still 0 && echo permission-sample"}}}'
        IFS= read -r permission
        printf '%s\n' "$permission" > "$HOME/decisions"
        echo '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"cmd1"}]}}'
        echo '{"type":"control_request","request_id":"check-next","request":{"subtype":"can_use_tool","tool_name":"Read","input":{"file_path":"drafts/next/story.txt"}}}'
        IFS= read -r permission
        printf '%s\n' "$permission" >> "$HOME/decisions"
        echo '{"type":"result","is_error":false}'
        exit ;;
    *"Check the opening"*)
        # Two parallel helper requests. No command executes.
        echo '{"type":"control_request","request_id":"check-permission","parent_tool_use_id":"helper-1","request":{"subtype":"can_use_tool","tool_name":"Write","input":{"file_path":"drafts/opening/notes.txt","content":"Opening scene"}}}'
        echo '{"type":"control_request","request_id":"pick-color","parent_tool_use_id":"helper-2","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Which color?","options":[{"label":"Blue"},{"label":"Green"}]}]}}}'
        IFS= read -r permission
        IFS= read -r choice
        printf '%s\n%s\n' "$permission" "$choice" > "$HOME/decisions"
        echo '{"type":"result","is_error":false}'
        exit ;;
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
