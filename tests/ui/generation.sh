#!/bin/sh
# Offline CLI protocol in the isolated Demo library. Exercise the real studio binary.
set -eu
if [ "$#" -gt 0 ] && [ "$1" = auth ]; then
    echo '{"loggedIn":true}'
    exit
fi
IFS= read -r request
case "$request" in
    *control_request*) echo '{"response":{"response":{"models":[]}}}'; exit ;;
    *"Generate and insert at 12s"*) only=no ;;
    *"Generate an image only"*) only=yes ;;
    *) exit 1 ;;
esac
case "$(pwd -P)" in
    "$(cd "$HOME/projects" && pwd -P)"/project-*) ;;
    *) exit 1 ;;
esac
echo '{"type":"system","subtype":"init","session_id":"simulated"}'
if [ ! -f "$HOME/original" ]; then /bin/cp project.json "$HOME/original"; fi
studio ai visual > "$HOME/options"
tool=image
intent='{"capability":"image.generate.v1","prompt":"Waves in the evening"}'
if [ "$only" = no ]; then
    tool=video
    intent='{"capability":"video.generate.v1","prompt":"Waves in the evening","durationMs":5000}'
fi
studio ai "$tool" 1 "$intent" > "$HOME/submitted"
field() { /usr/bin/plutil -extract "$1" raw -o - "$2"; }
op=$(field operation "$HOME/submitted")
if [ "$only" = yes ]; then
    if [ ! -f "$HOME/first" ]; then
        /bin/cp "$HOME/submitted" "$HOME/first"
        echo '{"type":"result","is_error":true,"result":"The connection was lost."}'
        exit
    fi
    test "$op" = "$(field operation "$HOME/first")"
fi
i=0
while [ "$i" -lt 180 ]; do
    studio ai observe "$op" > "$HOME/result"
    case "$(field state "$HOME/result")" in
        Imported) break ;;
        Failed|Review) exit 1 ;;
    esac
    i=$((i+1))
    /bin/sleep 0.1
done
media=$(field outputs.0.media "$HOME/result")
/bin/cp project.json "$HOME/imported"
studio ai "$tool" 1 "$intent" > "$HOME/replay"
test "$op" = "$(field operation "$HOME/replay")"
call=$(printf '{"operation":"%s","media":"%s","action":"insert","frame":360}' "$op" "$media")
if [ "$only" = yes ]; then
    if studio tools place "$call" 2>/dev/null; then exit 1; fi
    /bin/cp project.json "$HOME/denied"
    echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Saved to Media."}}}'
    echo '{"type":"result","is_error":false}'
    exit
fi
studio tools place "$call" > "$HOME/placement"
if studio tools place "$call" 2>/dev/null; then exit 1; fi
/bin/cp project.json "$HOME/inserted"
echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Inserted at 12 seconds."}}}'
echo '{"type":"result","is_error":false}'
