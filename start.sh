#!/bin/sh
set -eu
cd -P "$(dirname "$0")"
if [ ! -x ./pumpkin ]; then
    echo 'Place the Vantage binary beside start.sh as "pumpkin" and run chmod +x pumpkin.' >&2
    exit 1
fi
exec ./pumpkin "$@"
