#!/bin/sh
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/23 15:20:02.880944
#+ Revised: 	2026/12/23 15:20:02.880944
# ------------------------------------------------------------------------------

# Deploys a release of the service to a Linux server, keeping the previous one to go back to.
#
# From your computer:
#   deploy.sh --host <ssh host> --binary <kartres-server-<version>-linux-<arch>-portable> [--public-key <file>]
# copies the binary, its .b3 and .minisig, this script, the units and backup.sh to the host, then runs
#   deploy.sh --on-server <folder>
# there with sudo. That checks the BLAKE3 sum and the signature, installs the binary beside the old
# one, switches, restarts, waits for /healthz and switches back when it doesn't answer in time.
#
# On the server, these variables change where and how (the tests use them):
#   KARTRES_DEPLOY_ROOT       prefix for every installed path (default: empty, so /opt, /etc)
#   KARTRES_DEPLOY_SYSTEMCTL  the systemctl command (default: systemctl)
#   KARTRES_DEPLOY_HEALTH     the health check (default: curl -fsS -o /dev/null http://127.0.0.1:8092/healthz)
#   KARTRES_DEPLOY_WAIT       seconds to wait for it (default: 30)
set -eu

here=$(cd "$(dirname "$0")" && pwd)
service=kartres-server

fail() {
    echo "deploy.sh: $*" >&2
    exit 1
}

remote() {
    host=$1 binary=$2 key=$3
    for file in "$binary" "$binary.b3" "$binary.minisig" "$key"; do
        [ -f "$file" ] || fail "$file is missing"
    done
    [ "$(grep -vc '^untrusted comment:' "$key")" -eq 1 ] || fail "$key holds no minisign public key"
    folder=$(ssh -o BatchMode=yes "$host" mktemp -d /tmp/kartres-server-deploy.XXXXXX)
    scp -q -o BatchMode=yes "$binary" "$binary.b3" "$binary.minisig" "$here/deploy.sh" "$here/backup.sh" \
        "$here/$service.service" "$here/$service-backup.service" "$here/$service-backup.timer" "$host:$folder/"
    scp -q -o BatchMode=yes "$key" "$host:$folder/release-key.pub"
    status=0
    ssh -o BatchMode=yes "$host" sudo sh "$folder/deploy.sh" --on-server "$folder" || status=$?
    ssh -o BatchMode=yes "$host" rm -rf -- "$folder"
    return "$status"
}

# The one portable binary in <folder>, by its release name.
asset_in() {
    found=""
    for file in "$1"/kartres-server-*-linux-*-portable; do
        [ -f "$file" ] || continue
        [ -z "$found" ] || fail "more than one binary in $1"
        found=$file
    done
    [ -n "$found" ] || fail "no kartres-server-<version>-linux-<arch>-portable in $1"
    echo "$found"
}

verify() {
    asset=$1 folder=$2
    (cd "$folder" && b3sum --check "$(basename "$asset").b3") >/dev/null || fail "the BLAKE3 sum doesn't match"
    minisign -Vqm "$asset" -p "$folder/release-key.pub" || fail "the signature doesn't verify"
}

install_files() {
    asset=$1 folder=$2 release=$3 root=$4
    install -d -m 0755 "$root/opt/$service/releases/$release" "$root/etc/systemd/system"
    install -m 0755 "$asset" "$root/opt/$service/releases/$release/$service"
    install -m 0755 "$folder/backup.sh" "$root/opt/$service/backup.sh"
    for unit in "$service.service" "$service-backup.service" "$service-backup.timer"; do
        install -m 0644 "$folder/$unit" "$root/etc/systemd/system/$unit"
    done
}

# Points `current` at <target>, in one rename. sh functions share the caller's variables, so this
# one keeps its own names: it runs again in on_server's rollback, which still reports `release`.
switch_to() {
    root=$1 target=$2
    ln -sfn "releases/$target" "$root/opt/$service/current.new"
    mv -fT "$root/opt/$service/current.new" "$root/opt/$service/current"
}

healthy() {
    wait=${KARTRES_DEPLOY_WAIT:-30}
    check=${KARTRES_DEPLOY_HEALTH:-curl -fsS -o /dev/null http://127.0.0.1:8092/healthz}
    waited=0
    while [ "$waited" -lt "$wait" ]; do
        if sh -c "$check" >/dev/null 2>&1; then
            return 0
        fi
        sleep 1
        waited=$((waited + 1))
    done
    return 1
}

# Deletes every release but <keep> and <previous>.
prune() {
    root=$1 keep=$2 previous=$3
    for old in "$root/opt/$service/releases"/*; do
        name=$(basename "$old")
        [ "$name" = "$keep" ] || [ "$name" = "$previous" ] || rm -rf -- "$old"
    done
}

on_server() {
    folder=$1
    root=${KARTRES_DEPLOY_ROOT:-}
    systemctl=${KARTRES_DEPLOY_SYSTEMCTL:-systemctl}
    asset=$(asset_in "$folder")
    verify "$asset" "$folder"
    chmod 0755 "$asset"
    release=$("$asset" --version | sed 's/^kartres-server //')
    [ -n "$release" ] || fail "the binary didn't say its version"
    previous=$(readlink "$root/opt/$service/current" 2>/dev/null | sed 's|^releases/||' || true)
    install_files "$asset" "$folder" "$release" "$root"
    switch_to "$root" "$release"
    $systemctl daemon-reload
    $systemctl restart "$service"
    if healthy; then
        prune "$root" "$release" "$previous"
        echo "deploy.sh: $release is running"
        return 0
    fi
    if [ -z "$previous" ] || [ "$previous" = "$release" ]; then
        fail "$release didn't answer and there is no earlier release"
    fi
    switch_to "$root" "$previous"
    $systemctl restart "$service"
    fail "$release didn't answer /healthz in time; rolled back to $previous"
}

case "${1:-}" in
    --on-server)
        on_server "${2:?usage: deploy.sh --on-server <folder>}"
        ;;
    --host)
        host=${2:?usage: deploy.sh --host <host> --binary <file>}
        [ "${3:-}" = "--binary" ] || fail "usage: deploy.sh --host <host> --binary <file> [--public-key <file>]"
        binary=${4:?usage: deploy.sh --host <host> --binary <file>}
        key="$here/release-key.pub"
        [ "${5:-}" != "--public-key" ] || key=${6:?--public-key needs a file}
        remote "$host" "$binary" "$key"
        ;;
    *)
        fail "usage: deploy.sh --host <host> --binary <file> [--public-key <file>]"
        ;;
esac
