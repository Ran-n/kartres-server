#!/bin/sh
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/23 15:20:02.750957
#+ Revised: 	2026/12/24 12:40:19.771197
# ------------------------------------------------------------------------------

# Dumps the service's database into <folder> (custom format, mode 0600) and keeps the newest 14.
# Usage: backup.sh <folder> [database]
set -eu

folder=${1:?usage: backup.sh <folder> [database]}
database=${2:-kartres_server}
keep=14

umask 077
stamp=$(date -u +%Y%m%d-%H%M%S)
target="$folder/kartres-server-$stamp.dump"
partial="$target.partial"

# However this ends, no half dump stays. After the rename below there is none to delete.
trap 'rm -f -- "$partial"' EXIT
trap 'exit 1' HUP INT TERM
pg_dump --format=custom --file="$partial" "$database"
mv "$partial" "$target"
echo "backup.sh: wrote $target"

# The newest $keep dumps stay; older ones go. The names sort by time and hold no spaces.
find "$folder" -maxdepth 1 -name 'kartres-server-*.dump' | sort -r | tail -n +"$((keep + 1))" |
    while read -r dump; do
        rm -f -- "$dump"
        echo "backup.sh: removed $dump"
    done
