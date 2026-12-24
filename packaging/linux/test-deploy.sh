#!/bin/sh
# ------------------------------------------------------------------------------
#+ Authors: 	Ran# <ran.hash@proton.me>
#+ Created: 	2026/12/23 15:20:03.194527
#+ Revised: 	2026/12/24 14:00:51.062251
# ------------------------------------------------------------------------------

# Tests deploy.sh in a scratch folder: an install, an upgrade, the same release again, a rollback on a
# failing or hanging health check and on a systemctl that fails, a refused signature and checksum, and --host with stand-ins for ssh, scp and
# sudo. Then backup.sh with a stand-in for pg_dump. Needs b3sum and minisign. Deletes only the scratch
# folder it made.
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
    for file in backup.sh kartres-server.service kartres-server-backup.service kartres-server-backup.timer; do
        echo "# from $version" >>"$folder/$file"
    done
    echo "$folder"
}

current() {
    readlink "$KARTRES_DEPLOY_ROOT/opt/kartres-server/current"
}

installed="$KARTRES_DEPLOY_ROOT/opt/kartres-server"

# Fails unless the units and backup.sh in use are those of <version>.
in_use() {
    for file in "$installed/backup.sh" "$KARTRES_DEPLOY_ROOT/etc/systemd/system/kartres-server.service" \
        "$KARTRES_DEPLOY_ROOT/etc/systemd/system/kartres-server-backup.service" \
        "$KARTRES_DEPLOY_ROOT/etc/systemd/system/kartres-server-backup.timer"; do
        grep -qx "# from $1" "$file" || fail "$file isn't the one of $1"
    done
}

KARTRES_DEPLOY_HEALTH=true sh "$here/deploy.sh" --on-server "$(release 0.1.0)" >/dev/null
[ "$(current)" = "releases/0.1.0" ] || fail "the first install isn't current"
in_use 0.1.0

KARTRES_DEPLOY_HEALTH=true sh "$here/deploy.sh" --on-server "$(release 0.2.0)" >/dev/null
[ "$(current)" = "releases/0.2.0" ] || fail "the upgrade isn't current"
[ -d "$KARTRES_DEPLOY_ROOT/opt/kartres-server/releases/0.1.0" ] || fail "the previous release wasn't kept"
in_use 0.2.0

KARTRES_DEPLOY_HEALTH=true sh "$here/deploy.sh" --on-server "$scratch/upload-0.2.0" >/dev/null
[ "$(current)" = "releases/0.2.0" ] || fail "the release deployed again isn't current"
[ -d "$installed/releases/0.1.0" ] || fail "deploying the running release again deleted the previous one"
if KARTRES_DEPLOY_HEALTH=false sh "$here/deploy.sh" --on-server "$scratch/upload-0.2.0" 2>"$scratch/again.err"; then
    fail "the running release deployed again and never answering counted as done"
fi
grep -q "nothing was rolled back" "$scratch/again.err" || fail "it isn't said that nothing was rolled back"
[ "$(current)" = "releases/0.2.0" ] || fail "the running release deployed again changed what runs"

if KARTRES_DEPLOY_HEALTH=false sh "$here/deploy.sh" --on-server "$(release 0.3.0)" 2>"$scratch/rollback.err"; then
    fail "a release that never answers was kept"
fi
[ "$(current)" = "releases/0.2.0" ] || fail "a failing release wasn't rolled back"
grep -q "0.3.0 didn't answer /healthz in time; rolled back to 0.2.0" "$scratch/rollback.err" ||
    fail "the rollback message doesn't name both releases: $(cat "$scratch/rollback.err")"
in_use 0.2.0

# A systemctl that fails at <word> while 0.3.0 is current, as with a unit systemd can't use.
cat >"$scratch/systemctl" <<'END'
#!/bin/sh
echo "$*" >>"$0.log"
case $(readlink "$KARTRES_DEPLOY_ROOT/opt/kartres-server/current") in
    releases/0.3.0) [ "$1" != "$FAILS_AT" ] ;;
esac
END
chmod 0755 "$scratch/systemctl"
for word in daemon-reload restart; do
    rm -f "$scratch/systemctl.log"
    if FAILS_AT=$word KARTRES_DEPLOY_SYSTEMCTL="$scratch/systemctl" KARTRES_DEPLOY_HEALTH=true \
        sh "$here/deploy.sh" --on-server "$scratch/upload-0.3.0" 2>"$scratch/start.err"; then
        fail "a release whose $word failed was kept"
    fi
    grep -q "0.3.0 couldn't be started; rolled back to 0.2.0" "$scratch/start.err" ||
        fail "a failed $word isn't reported: $(cat "$scratch/start.err")"
    [ "$(current)" = "releases/0.2.0" ] || fail "a failed $word wasn't rolled back"
    [ "$(tail -n 1 "$scratch/systemctl.log")" = "restart kartres-server" ] ||
        fail "the release gone back to wasn't started after a failed $word"
    in_use 0.2.0
done

# A check that hangs ends with the wait, not with the check.
began=$(date +%s)
if KARTRES_DEPLOY_HEALTH="sleep 60" sh "$here/deploy.sh" --on-server "$scratch/upload-0.3.0" 2>/dev/null; then
    fail "a check that hangs counted as an answer"
fi
[ "$(($(date +%s) - began))" -lt 15 ] || fail "a check that hangs outlasted the wait"
[ "$(current)" = "releases/0.2.0" ] || fail "a hanging check wasn't rolled back"

# As a release from before its units were kept: going back to it leaves the newer ones.
rm "$installed/releases/0.2.0/backup.sh" "$installed/releases/0.2.0"/*.service "$installed/releases/0.2.0"/*.timer
if KARTRES_DEPLOY_HEALTH=false sh "$here/deploy.sh" --on-server "$scratch/upload-0.3.0" 2>/dev/null; then
    fail "a release that never answers was kept"
fi
[ "$(current)" = "releases/0.2.0" ] || fail "a failing release wasn't rolled back to one without units"
in_use 0.3.0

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

# --host: ssh hands its words to a shell as the real one does, and sudo starts from an empty environment.
bin="$scratch/bin"
mkdir "$bin"
cat >"$bin/ssh" <<'END'
#!/bin/sh
while [ "$1" = -o ]; do shift 2; done
shift
unset KARTRES_DEPLOY_HEALTH KARTRES_DEPLOY_WAIT
exec sh -c "$*"
END
cat >"$bin/scp" <<'END'
#!/bin/sh
while [ "$1" = -q ] || [ "$1" = -o ]; do
    [ "$1" = -q ] || shift
    shift
done
for target in "$@"; do :; done
while [ "$#" -gt 1 ]; do
    cp "$1" "${target#*:}"
    shift
done
END
cat >"$bin/sudo" <<'END'
#!/bin/sh
exec env -i PATH="$PATH" KARTRES_DEPLOY_ROOT="$KARTRES_DEPLOY_ROOT" KARTRES_DEPLOY_SYSTEMCTL=true "$@"
END
chmod 0755 "$bin"/*

# A check that only holds if every character of it arrives.
odd="it's \"here\" \$HOME; *"
printf '%s' "$odd" >"$scratch/odd"
check="[ \"\$(cat '$scratch/odd')\" = 'it'\\''s \"here\" \$HOME; *' ]"
asset="$(release 0.6.0)/kartres-server-0.6.0-linux-x86_64-portable"
PATH="$bin:$PATH" KARTRES_DEPLOY_HEALTH="$check" KARTRES_DEPLOY_WAIT=1 \
    sh "$here/deploy.sh" --host server --binary "$asset" --public-key "$scratch/key.pub" >/dev/null ||
    fail "the health check set here didn't reach the server whole"
[ "$(current)" = "releases/0.6.0" ] || fail "a deploy with --host isn't current"

asset="$(release 0.7.0)/kartres-server-0.7.0-linux-x86_64-portable"
began=$(date +%s)
if PATH="$bin:$PATH" KARTRES_DEPLOY_HEALTH=false KARTRES_DEPLOY_WAIT=1 \
    sh "$here/deploy.sh" --host server --binary "$asset" --public-key "$scratch/key.pub" 2>/dev/null; then
    fail "a failing health check set here was ignored on the server"
fi
[ "$(($(date +%s) - began))" -lt 20 ] || fail "the wait set here was ignored on the server"
[ "$(current)" = "releases/0.6.0" ] || fail "a failing deploy with --host wasn't rolled back"

# backup.sh: a dump that fails half way leaves nothing, a good one leaves only itself.
mkdir "$scratch/backups"
cat >"$bin/pg_dump" <<'END'
#!/bin/sh
for word in "$@"; do
    case $word in --file=*) echo half >"${word#--file=}" ;; esac
done
exit "$PG_DUMP_STATUS"
END
chmod 0755 "$bin/pg_dump"
if PATH="$bin:$PATH" PG_DUMP_STATUS=1 sh "$here/backup.sh" "$scratch/backups" >/dev/null; then
    fail "a failed dump counted as a backup"
fi
[ -z "$(ls "$scratch/backups")" ] || fail "a failed dump left $(ls "$scratch/backups")"
PATH="$bin:$PATH" PG_DUMP_STATUS=0 sh "$here/backup.sh" "$scratch/backups" >/dev/null || fail "a good dump failed"
case $(ls "$scratch/backups") in
    kartres-server-*.dump) ;;
    *) fail "a good dump left $(ls "$scratch/backups")" ;;
esac

echo "test-deploy.sh: all checks passed"
