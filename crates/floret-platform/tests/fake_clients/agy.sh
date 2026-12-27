# Stands in for `agy`. Uses nothing but the shell: its PATH has only this folder.
here=${0%/*}
state=$here/agy.txt
echo "agy $*" >>"$here/agy-calls.log"
case "$2" in
list)
    if [ ! -s "$state" ]; then
        echo "No MCP servers configured."
        exit 0
    fi
    echo "NAME    TYPE   STATUS   COMMAND/URL"
    while IFS= read -r line; do printf '%s\n' "$line"; done <"$state"
    ;;
# mcp add floret -- <program> mcp
add) printf 'floret  stdio  enabled  %s %s\n' "$5" "$6" >"$state" ;;
remove) : >"$state" ;;
esac
