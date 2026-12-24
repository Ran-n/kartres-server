#!/bin/sh
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/23 15:20:02.880944
#+ Revised: 	2026/12/24 14:00:51.003872
# ------------------------------------------------------------------------------

# Deploys a release of the service to a Linux server, keeping the previous one to go back to.
#
# From your computer:
#   deploy.sh --host <ssh host> --binary <kartres-server-<version>-linux-<arch>-portable> [--public-key <file>]
# copies the binary, its .b3 and .minisig, this script, the units and backup.sh to the host, then runs
#   deploy.sh --on-server <folder>
# there with sudo. That checks the BLAKE3 sum and the signature, installs the binary beside the old
# one, switches, restarts, waits for /healthz and switches back when it doesn't start or answer in time. Each
# release keeps its units and backup.sh beside its binary, so going back brings those back too.
#
# Set on your computer or on the server, these change how the new release is checked:
#   KARTRES_DEPLOY_HEALTH     the health check (default: curl -fsS --max-time 3 -o /dev/null
#                             http://127.0.0.1:8092/healthz); one that takes over 10 s counts as failed
#   KARTRES_DEPLOY_WAIT       seconds until the release must have answered (default: 30)
# On the server only, these change where and how (the tests use them):
#   KARTRES_DEPLOY_ROOT       prefix for every installed path (default: empty, so /opt, /etc)
#   KARTRES_DEPLOY_SYSTEMCTL  the systemctl command (default: systemctl)
set -eu

here=$(cd "$(dirname "$0")" && pwd)
service=kartres-server
units="$service.service $service-backup.service $service-backup.timer"

fail() {
    echo "deploy.sh: $*" >&2
    exit 1
}

# <text> as one word for the server's shell.
quoted() {
    printf "'%s'" "$(printf '%s' "$1" | sed "s/'/'\\\\''/g")"
}

# The settings made on this computer, as `NAME='value'` words. sudo clears the environment, so they
# travel as arguments of env.
settings() {
    [ -z "${KARTRES_DEPLOY_HEALTH:-}" ] || printf 'KARTRES_DEPLOY_HEALTH=%s ' "$(quoted "$KARTRES_DEPLOY_HEALTH")"
    [ -z "${KARTRES_DEPLOY_WAIT:-}" ] || printf 'KARTRES_DEPLOY_WAIT=%s ' "$(quoted "$KARTRES_DEPLOY_WAIT")"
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
    ssh -o BatchMode=yes "$host" "sudo env $(settings)sh" "$folder/deploy.sh" --on-server "$folder" || status=$?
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

# Puts the release's binary, units and backup.sh in its own folder.
install_release() {
    asset=$1 folder=$2 release=$3 root=$4
    install -d -m 0755 "$root/opt/$service/releases/$release"
    install -m 0755 "$asset" "$root/opt/$service/releases/$release/$service"
    install -m 0755 "$folder/backup.sh" "$root/opt/$service/releases/$release/backup.sh"
    for unit in $units; do
        install -m 0644 "$folder/$unit" "$root/opt/$service/releases/$release/$unit"
    done
}

# Puts the units and backup.sh kept with <kept> in use. A release from before they were kept has none:
# then those in use stay.
use_support_files() {
    root=$1 kept="$1/opt/$service/releases/$2"
    for file in $units backup.sh; do
        if [ ! -f "$kept/$file" ]; then
            echo "deploy.sh: $2 kept no $file; the units and backup.sh in use stay" >&2
            return 0
        fi
    done
    install -d -m 0755 "$root/etc/systemd/system"
    install -m 0755 "$kept/backup.sh" "$root/opt/$service/backup.sh"
    for unit in $units; do
        install -m 0644 "$kept/$unit" "$root/etc/systemd/system/$unit"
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
    check=${KARTRES_DEPLOY_HEALTH:-curl -fsS --max-time 3 -o /dev/null http://127.0.0.1:8092/healthz}
    deadline=$(($(date +%s) + wait))
    while :; do
        if timeout -k 1 "$(seconds_until "$deadline")" sh -c "$check" >/dev/null 2>&1; then
            return 0
        fi
        [ "$(date +%s)" -lt "$deadline" ] || return 1
        sleep 1
    done
}

# How long one check may take: until <deadline>, but from 1 to 10 seconds.
seconds_until() {
    left=$(($1 - $(date +%s)))
    [ "$left" -ge 1 ] || left=1
    [ "$left" -le 10 ] || left=10
    echo "$left"
}

# Has systemd read the units and start the service. Fails when either fails.
restart() {
    $systemctl daemon-reload && $systemctl restart "$service"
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
    install_release "$asset" "$folder" "$release" "$root"
    use_support_files "$root" "$release"
    switch_to "$root" "$release"
    if ! restart; then
        problem="couldn't be started"
    elif ! healthy; then
        problem="didn't answer /healthz in time"
    else
        # Deployed again, the running release isn't its own predecessor: the real one stays.
        [ "$previous" = "$release" ] || prune "$root" "$release" "$previous"
        echo "deploy.sh: $release is running"
        return 0
    fi
    [ -n "$previous" ] || fail "$release $problem and there is no earlier release"
    [ "$previous" != "$release" ] || fail "$release $problem; it was the current release already, so nothing was rolled back"
    use_support_files "$root" "$previous"
    switch_to "$root" "$previous"
    restart || fail "$release $problem; $previous is current again, but couldn't be started either"
    fail "$release $problem; rolled back to $previous"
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
