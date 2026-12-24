<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:48.678325
+ Revised: 	2026/12/24 14:00:49.009491
-->

<div align="center">

# Kartres server

**Accounts, sync and subscriptions for [Kartres](https://github.com/Ran-n/kartres-app), the gym app that adapts as you do.**

One static binary and PostgreSQL, small enough for a home server.

[What it does](#what-it-does) · [Run it](#run-it) · [Privacy](#privacy) · [Documentation](#documentation) · [License](#license)

</div>

---

## What it does

Kartres works out your next set on your own device, with or without a connection. This server keeps your training safe
and on all your devices:

- **An account without an email.** A username and a password; a **recovery code**, shown once, is the way back in.
- **Several devices.** See where you are signed in, and sign the others out.
- **Your training, synced.** The app sends what you did and gets what your other devices did. Nothing is lost or doubled
  when the connection drops half way.
- **Your settings, synced.** Two devices never overwrite each other.
- **The subscription.** Paid on Stripe's own pages, and cancelled there whenever you like.
- **Your data is yours.** Download everything as one file, or delete the account and all of it.

Every route, body and error code is in the [API reference](docs/api.md).

---

## Run it

You need Rust (the version in `rust-toolchain.toml`), a C compiler for the TLS library, and PostgreSQL 17.

```sh
cp .env.example .env            # then set KARTRES_SERVER_DATABASE_URL
set -a; . ./.env; set +a
cargo run --bin kartres-server
curl -s localhost:8092/healthz -o /dev/null -w '%{http_code}\n'   # 200
```

It runs its migrations at start-up, listens on loopback (`127.0.0.1:8092` by default) and stops cleanly on Ctrl+C or
SIGTERM, letting requests in flight finish for up to 10 seconds.

| Variable | Default | Meaning |
|---|---|---|
| `KARTRES_SERVER_DATABASE_URL` | (required) | PostgreSQL URL |
| `KARTRES_SERVER_LISTEN` | `127.0.0.1:8092` | Address and port |
| `KARTRES_SERVER_MAX_ACCOUNTS` | `1000` | Registration closes past this many accounts |
| `KARTRES_SERVER_LOG` | `info` | Log filter; logs are JSON lines on standard error |
| `KARTRES_SERVER_STRIPE_KEY` | (none) | Stripe's API key |
| `KARTRES_SERVER_STRIPE_WEBHOOK_SECRET` | (none) | The webhook endpoint's signing secret |
| `KARTRES_SERVER_STRIPE_PRICE` | (none) | The id of the monthly price |
| `KARTRES_SERVER_PUBLIC_URL` | (none) | The service's public address, for the pages after paying |

The last four go together: with none of them the server runs and subscribing is closed; with only some it refuses to
start and names the missing one.

**The owner's commands** use the same variables, beside the running service:

```sh
kartres-server grant <username> <days>    # give a subscription, from now, in place of an earlier grant
kartres-server revoke <username>          # end a granted one
kartres-server --version
```

An account that pays through Stripe is left alone by both.

---

## Privacy

- **No email, no real name.** An account is a username, a password hash and what the app sends.
- **Training is kept as sent and never read** by the server.
- **Stripe gets the account's number and nothing else** from here; what you type on its pages stays with Stripe.
- **Deleting an account** deletes every row of it at once; the nightly backups made before keep it for up to 14 nights.
- **Logs** hold account numbers, never usernames, addresses or secrets.

---

## Documentation

| Document | What it covers |
|---|---|
| [API](docs/api.md) | Every route, body, answer and error code |
| [Deployment](docs/deployment.md) | Releases, the server set-up, Stripe, deploying, backups |
| [Design decisions](docs/design-decisions.md) | Why it is built this way |
| [Contributing](CONTRIBUTING.md) | Changes, tests, code and commit style |
| [Changelog](CHANGELOG.md) | What changed |
| [Contributors](CONTRIBUTORS) | The ownership and revenue-share record |

**Built with** Rust, [axum](https://github.com/tokio-rs/axum), [sqlx](https://github.com/launchbadge/sqlx),
[rustls](https://github.com/rustls/rustls) and PostgreSQL.

---

## License

[PayBack License (PBL) v2.1](LICENSE): free for personal and non-commercial use; commercial use is subject to the
license's revenue-sharing terms.

---

<div align="center">

<a href="https://breren.com"><img src="assets/branding/breren-logo.svg" alt="Breren logo: a hillfort seen from above" width="56" /></a>

Made by **[Breren](https://breren.com)**

</div>
