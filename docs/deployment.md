<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:01.633408
+ Revised: 	2026/12/24 14:00:50.898929
-->

# Deploying the server

[README](../README.md) · [API](api.md) · **Deployment** · [Design decisions](design-decisions.md)

The service runs as a systemd unit on a small Linux server, behind a tunnel, beside PostgreSQL 17. This guide holds
no host names or addresses: the deploying person knows their own, and `deploy.sh --host` takes any server set up as below.

## Releases

A `v<version>` tag runs `.github/workflows/release.yml`: the checks, then a static binary for `x86_64` and one for
`aarch64` (musl, so they don't depend on the server's C library), named `kartres-server-<version>-linux-<arch>-portable`,
each with a BLAKE3 `.b3`, in a draft release. The maintainer signs each binary with Kartres's release key (minisign),
checks it with `minisign -Vm <binary> -p packaging/linux/release-key.pub`, and publishes the draft with the `.minisig`
files.

`packaging/linux/release-key.pub` holds that key's public half, the same one the app's releases are signed with
(`kartres-sign keys` in the app's repository prints it).

`bash packaging/ci.sh build` makes the same binary on a Linux machine with `musl-tools` and `b3sum`.

## First set-up on the server

As root, once:

```sh
apt-get install --yes minisign b3sum curl
useradd --system --home-dir /nonexistent --shell /usr/sbin/nologin kartres_server
install -d -o kartres_server -g kartres_server -m 0700 /var/backups/kartres-server
install -d -m 0750 -g kartres_server /etc/kartres-server
sudo -u postgres createuser kartres_server
sudo -u postgres createdb --owner kartres_server kartres_server
cat > /etc/kartres-server/env <<'END'
KARTRES_SERVER_DATABASE_URL=postgres:///kartres_server?host=/var/run/postgresql
KARTRES_SERVER_LISTEN=127.0.0.1:8092
END
chmod 0640 /etc/kartres-server/env && chgrp kartres_server /etc/kartres-server/env
```

The service and its backups connect over the local socket with peer authentication, as the `kartres_server` system user,
so no password is stored. Pick a free loopback port (`ss -ltnp`) if 8092 is taken, and check the same port when
deploying: `KARTRES_DEPLOY_HEALTH='curl -fsS --max-time 3 -o /dev/null http://127.0.0.1:<port>/healthz'`. Keep it a
loopback address: the client's address is taken from `CF-Connecting-IP` only when the tunnel calls from the same
computer.

## Deploying a release

From your computer, with the binary, its `.b3` and `.minisig` side by side:

```sh
packaging/linux/deploy.sh --host <ssh host> --binary kartres-server-<version>-linux-<arch>-portable
```

On the server it checks the BLAKE3 sum and the signature, installs the binary as
`/opt/kartres-server/releases/<version>/kartres-server`, installs the units and `backup.sh`, points
`/opt/kartres-server/current` at the new release, restarts the service and waits up to 30 s for `/healthz`. If the
service can't be started or that doesn't answer, it puts back the previous release with its own units and `backup.sh`,
which each release keeps beside its binary, and restarts it. (A release deployed before that was so has none there; the
newer ones then stay.) The previous release is kept, also when the running one is deployed again; older ones are
deleted.

`KARTRES_DEPLOY_HEALTH` (the health check, a shell command) and `KARTRES_DEPLOY_WAIT` (the seconds until it must have
succeeded) can be set on your computer; `deploy.sh` hands them to the server. One run of the check gets 10 s at most.

Then enable the units the first time:

```sh
systemctl enable --now kartres-server kartres-server-backup.timer
```

## Migrations

The service brings its tables up to date when it starts, and going back to the previous release doesn't undo that: the
older binary starts on the newer tables and leaves the migrations it doesn't know alone. So **a migration must stay
backward compatible by one release**: the release before it has to work on the tables it leaves.

- Add tables, and columns that are nullable or have a default.
- Remove or rename in two releases: the first stops using the old name, the next drops it.
- Release 0.1.0 doesn't ignore newer migrations yet, so the release right after it must carry none: going back to 0.1.0
  would fail.
- Never change a migration that was released: its checksum is stored, and the service then refuses to start.

## Stripe

Without these settings the server runs and subscribing is closed. To open it, in Stripe's dashboard:

1. Create a product with a recurring monthly price; note the price's id (`price_…`).
2. Create an API key. A restricted key needs write access to Customers, Checkout Sessions, Subscriptions and the
   Customer portal, and read access to Prices.
3. Save the Customer portal's settings once: allow cancelling and changing the card, and leave changing plans off.
4. Create a webhook endpoint at `https://<public name>/v1/stripe/webhook` with exactly these events:
   `checkout.session.completed`, `customer.subscription.created`, `customer.subscription.updated`,
   `customer.subscription.deleted`. Note its signing secret.
5. Under Billing, choose what happens when every retry of a card fails: cancel the subscription.

Then add all four to `/etc/kartres-server/env` and restart the service:

```sh
KARTRES_SERVER_STRIPE_KEY=<the API key>
KARTRES_SERVER_STRIPE_WEBHOOK_SECRET=<the endpoint's signing secret>
KARTRES_SERVER_STRIPE_PRICE=<the price's id>
KARTRES_SERVER_PUBLIC_URL=https://<public name>
```

With only some of them the service refuses to start and names the missing one. Try it all in a Stripe sandbox first.
Customers made with a sandbox's key are replaced at the next checkout once the key changes. The requests name the API
version they were written for, so upgrading the account's version changes nothing here.

## The owner's commands

`grant` and `revoke` need the service's settings and its database user:

```sh
systemd-run --quiet --pipe --wait --uid kartres_server --property EnvironmentFile=/etc/kartres-server/env \
    /opt/kartres-server/current/kartres-server grant <username> <days>
```

## Limits

`MemoryHigh=64M` and `MemoryMax=96M`: a leak ends this service, never its neighbours. The service has peaked at 23 MB with
six sign-ins at once on a Raspberry Pi 3. The limits hold only where the kernel's memory controller is on: Raspberry Pi
OS leaves it off, and `systemctl show kartres-server -p MemoryCurrent` then says `[not set]`; adding
`cgroup_enable=memory` to `/boot/firmware/cmdline.txt` and rebooting turns it on. The unit also runs with
`ProtectSystem=strict`, `ProtectHome`, `PrivateTmp`, no capabilities and only IP and Unix sockets. It needs to reach
`api.stripe.com` on port 443 once subscriptions are on.

## Backups

`kartres-server-backup.timer` runs `backup.sh` nightly: a `pg_dump -Fc` of the service's own database into
`/var/backups/kartres-server`, mode 0600, the newest 14 kept. A failed dump is deleted and fails the unit, so
`systemctl --failed` shows it. To restore into a scratch database:

```sh
sudo -u postgres createdb kartres_server_restore
sudo -u postgres pg_restore --dbname kartres_server_restore /var/backups/kartres-server/kartres-server-<stamp>.dump
```

An account deleted since is still in the dumps made before, for up to 14 nights: say so to anyone who asks, and after
restoring over the real database delete again whoever left since the dump, before the service starts. The log names them
by number; the restored database takes them out like this:

```sh
systemctl stop kartres-server     # before restoring
journalctl -u kartres-server --since "<the dump's time>" -o cat | grep '"account deleted"'
sudo -u postgres psql kartres_server -c 'DELETE FROM accounts WHERE id IN (<the numbers>)'
systemctl start kartres-server
```

Do it before the service starts, because new accounts may get the same numbers again. If the journal no longer reaches
back to the dump, those accounts can't be told apart: use a newer dump.

After restoring over the real one, devices that synced since the dump hold cursors past the log's end and miss what is
sent next, so they must read their account's log again from 0.

## Public name

The tunnel publishes the service under a one-level name, which Cloudflare's free certificate covers. A two-level name
(`api.<app>.<domain>`) isn't covered by it, so that is a Workers custom domain: Cloudflare issues a certificate for it at
no charge, and the Worker in `packaging/cloudflare/worker.js` forwards every request to the tunnel's name, given in its
variable `TUNNEL_HOST`. The client's address still reaches the service in `CF-Connecting-IP`, so the rate limits stay
per client.

To publish it: add an ingress rule for the tunnel name, above the tunnel's catch-all, pointing at
`http://127.0.0.1:<port>`; validate and restart the tunnel; check that the other services still answer. Deploy the
Worker and attach the custom domain. Everything goes through, `/subscription/*` and `/v1/stripe/webhook` included. At
the edge, rate-limit `/v1/sessions` and `/v1/accounts*`, never the webhook, and turn off caching for `/v1/*`, on both names.
Cloudflare's free plan has one rate-limiting rule for the whole domain: where another service uses it, the server's own
limits stand alone.

If `<app>.<domain>` is a CNAME to another host, such as GitHub Pages, that host's CAA records count for `api.<app>.<domain>`
too, and Cloudflare's certificate stays at `pending_validation` with "CAA records block issuance". Give the API's name CAA
records of its own, which end the search there: `0 issue "pki.goog"`, `0 issue "letsencrypt.org"` and `0 issue "ssl.com"`.

## Checking a server

Run these after setting up a server, and again after changing its database, tunnel or edge rules:

- **Rollback:** deploy a signed release whose binary prints a version (`kartres-server <version>-rollback-check` for
  `--version`) and exits otherwise. `deploy.sh` exits 1, says that release didn't answer and names the one it went
  back to, and `/healthz` keeps answering. Then delete `releases/<version>-rollback-check` on the server.
- **Database down:** stop PostgreSQL. `/healthz` answers 503 locally and through the public name. Start it again:
  `/healthz` answers 200 within a few seconds, and the service doesn't restart.
- **Reboot:** after `systemctl reboot`, `kartres-server`, its backup timer, PostgreSQL and the tunnel are all active, and
  `systemctl --failed` lists nothing.
- **Edge rules:** quick `POST /v1/sessions` calls through the public name get 429 once past the edge's limit, and are
  answered again after it. A `/v1/` answer carries `CF-Cache-Status: DYNAMIC` (not cached).
- **Stripe:** in a sandbox, subscribe with a test card and see `GET /v1/account` turn active; the dashboard lists the
  webhook's deliveries as delivered. Cancel in the portal and see `renews` turn false.
