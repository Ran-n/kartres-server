#!/bin/sh
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/23 15:20:03.194527
#+ Revised: 	2026/12/23 15:20:03.194527
# ------------------------------------------------------------------------------

# Tests deploy.sh --on-server in a scratch folder: an install, an upgrade, a rollback on a failing
# health check, and a refused signature and checksum. Needs b3sum and minisign. Deletes only the
# scratch folder it made.
set -eu

here=$(cd "$(dirname "$0")" && pwd)
scratch=$(mktemp -d "${TMPDIR:-/tmp}/kartres-server-test-deploy.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT INT TERM
export KARTRES_DEPLOY_ROOT="$scratch/root" KARTRES_DEPLOY_SYSTEMCTL=true KARTRES_DEPLOY_WAIT=2
mkdir -p "$KARTRES_DEPLOY_ROOT"

fail() {
    echo "test-deploy.sh: FAIL: $*" >&2
    exit 1
}

minisign -GW -p "$scratch/key.pub" -s "$scratch/key.sec" >/dev/null
minisign -GW -p "$scratch/other.pub" -s "$scratch/other.sec" >/dev/null

# A release folder as deploy.sh --host leaves it: a stand-in binary that says <version>.
release() {
    version=$1 folder="$scratch/upload-$1" key=${2:-key}
    mkdir -p "$folder"
    asset="$folder/kartres-server-$version-linux-x86_64-portable"
    printf '#!/bin/sh\necho "kartres-server %s"\n' "$version" >"$asset"
    (cd "$folder" && b3sum "$(basename "$asset")" >"$(basename "$asset").b3")
    minisign -Sqm "$asset" -s "$scratch/$key.sec" -x "$asset.minisig"
    cp "$scratch/key.pub" "$folder/release-key.pub"
    cp "$here/backup.sh" "$here/kartres-server.service" "$here/kartres-server-backup.service" \
        "$here/kartres-server-backup.timer" "$folder/"
    echo "$folder"
}

current() {
    readlink "$KARTRES_DEPLOY_ROOT/opt/kartres-server/current"
}

KARTRES_DEPLOY_HEALTH=true sh "$here/deploy.sh" --on-server "$(release 0.1.0)" >/dev/null
[ "$(current)" = "releases/0.1.0" ] || fail "the first install isn't current"
[ -f "$KARTRES_DEPLOY_ROOT/etc/systemd/system/kartres-server.service" ] || fail "the unit isn't installed"

KARTRES_DEPLOY_HEALTH=true sh "$here/deploy.sh" --on-server "$(release 0.2.0)" >/dev/null
[ "$(current)" = "releases/0.2.0" ] || fail "the upgrade isn't current"
[ -d "$KARTRES_DEPLOY_ROOT/opt/kartres-server/releases/0.1.0" ] || fail "the previous release wasn't kept"

if KARTRES_DEPLOY_HEALTH=false sh "$here/deploy.sh" --on-server "$(release 0.3.0)" 2>"$scratch/rollback.err"; then
    fail "a release that never answers was kept"
fi
[ "$(current)" = "releases/0.2.0" ] || fail "a failing release wasn't rolled back"
grep -q "0.3.0 didn't answer /healthz in time; rolled back to 0.2.0" "$scratch/rollback.err" ||
    fail "the rollback message doesn't name both releases: $(cat "$scratch/rollback.err")"

if KARTRES_DEPLOY_HEALTH=true sh "$here/deploy.sh" --on-server "$(release 0.4.0 other)" 2>/dev/null; then
    fail "a release signed with another key was installed"
fi
[ ! -d "$KARTRES_DEPLOY_ROOT/opt/kartres-server/releases/0.4.0" ] || fail "a refused release was unpacked"

tampered=$(release 0.5.0)
echo "# changed" >>"$tampered/kartres-server-0.5.0-linux-x86_64-portable"
if KARTRES_DEPLOY_HEALTH=true sh "$here/deploy.sh" --on-server "$tampered" 2>/dev/null; then
    fail "a changed binary was installed"
fi
[ "$(current)" = "releases/0.2.0" ] || fail "a refused release changed what runs"

unset_key=$(printf 'untrusted comment: not set\n' >"$scratch/unset.pub" && echo "$scratch/unset.pub")
asset="$scratch/upload-0.2.0/kartres-server-0.2.0-linux-x86_64-portable"
if sh "$here/deploy.sh" --host nowhere.invalid --binary "$asset" --public-key "$unset_key" 2>"$scratch/key.err"; then
    fail "a deploy without a public key went ahead"
fi
grep -q "holds no minisign public key" "$scratch/key.err" || fail "the missing key isn't named: $(cat "$scratch/key.err")"

echo "test-deploy.sh: all checks passed"
