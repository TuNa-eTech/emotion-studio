#!/bin/sh
# Offline Claude protocol. Makes the choices of a good editor with the real studio command.
set -eu
if [ "${1:-}" = auth ]; then echo '{"loggedIn":true}'; exit; fi
IFS= read -r request
case "$request" in
    *control_request*) echo '{"response":{"response":{"models":[]}}}'; exit ;;
esac
echo '{"type":"system","subtype":"init","session_id":"simulated"}'
step() {
    printf '{"type":"assistant","message":{"id":"m%s","content":[{"type":"tool_use","id":"t%s","name":"Bash","input":{"command":"%s"}}]}}\n' "$1" "$1" "$2"
}
part() { /usr/bin/awk -v words="$1" 'index($0, words) { print $1; exit }' "$HOME/facts"; }
case "$request" in
    *"tuần sau quay sản phẩm khác"*)
        step 1 "studio template facts"
        studio template facts > "$HOME/facts"
        shot=$(part IMG_2231)
        name=$(part "Áo khoác Mây")
        items=$(/usr/bin/awk -v shot="$shot" -v name="$name" 'NR > 1 && $1 ~ /^[A-Z]+$/ {
            choice = "{\"role\":\"keep\"}"
            if ($1 == shot) choice = "{\"role\":\"replace\",\"slot\":\"shot\",\"name\":\"Product shot\"}"
            if ($1 == name) choice = "{\"role\":\"replace\",\"slot\":\"name\",\"name\":\"Product name\"}"
            printf "%s\"%s\":%s", (n++ ? "," : ""), $1, choice
        }' "$HOME/facts")
        step 2 "studio template save --stdin"
        printf '{"name":"Ad","about":"One product.","length":"fixed","items":{%s}}' "$items" \
            | studio template save --stdin > "$HOME/saved" ;;
    *"bag.mp4"*)
        step 1 "studio template list"
        id=$(studio template list | /usr/bin/awk 'NR == 1 { print $1 }')
        asset=$(/usr/bin/plutil -extract assets.0.id raw -o - project.json)
        step 2 "studio template fill --stdin"
        printf '{"template":"%s","slots":{"footage":{"asset":"%s"},"name":{"text":"Túi Mây"}}}' "$id" "$asset" \
            | studio template fill --stdin > "$HOME/filled" ;;
    *)
        step 1 "studio template facts"
        studio template facts > "$HOME/facts" ;;
esac
echo '{"type":"stream_event","event":{"type":"content_block_delta","delta":{"type":"text_delta","text":"Done."}}}'
echo '{"type":"result","is_error":false}'
