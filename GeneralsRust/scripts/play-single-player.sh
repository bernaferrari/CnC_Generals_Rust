#!/bin/sh
# Run either menu over the same offline engine and the same installed data.
set -eu
cd "$(dirname "$0")/.."

case "${1:-gpui}" in
    gpui) backend=gpui; export GENERALS_GPUI_STYLE=modern ;;
    classic) backend=gpui; export GENERALS_GPUI_STYLE=classic ;;
    wnd) backend=wnd ;;
    -h|--help)
        echo "Usage: $0 [gpui|classic|wnd] [game arguments...]"
        echo "gpui opens the new menu, classic restores the earlier GPUI shell, wnd uses the original WND interface."
        exit 0 ;;
    *) echo "Expected gpui, classic or wnd. See --help." >&2; exit 2 ;;
esac
if [ "$#" -gt 0 ]; then shift; fi
exec cargo run --locked --release -p generals_main --no-default-features \
    --features gpui-menu --bin generals -- -menu_backend "$backend" "$@"
