#!/bin/sh
set -eu
cd -P "$(dirname "$0")"
server=
if [ -x ./vantage ]; then
    server=./vantage
else
    for file in ./vantage-*-Linux ./vantage-*-macOS ./vantage-*-aarch64-android; do
        [ -f "$file" ] || continue
        if [ -n "$server" ]; then
            echo 'Multiple Vantage builds found. Rename the desired binary to vantage.' >&2
            exit 1
        fi
        server=$file
    done
fi
server=${server:-./pumpkin}
if [ ! -x "$server" ]; then
    echo 'Place a Vantage binary beside start.sh and grant it execute permission.' >&2
    exit 1
fi
exec "$server" "$@"
