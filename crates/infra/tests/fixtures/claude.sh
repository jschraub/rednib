#!/bin/sh
test "$#" = 1 && test "$PWD" = / && test -z "$ANTHROPIC_API_KEY" || exit 1
case "$1" in
    --version) exec /bin/cat "${0%/*}/version" ;;
    --help) exec /bin/cat "${0%/*}/help" ;;
    *) exit 1 ;;
esac
