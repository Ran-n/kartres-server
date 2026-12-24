<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:48.401068
+ Revised: 	2026/12/24 14:01:10.879300
-->

# Changelog

All notable changes to this project are documented in this file.

This project adheres to [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.2.0] - 2026-12-24

### Added

- Build attestation for every release binary.
- Measured memory in the deployment guide, and why systemd's memory limits do nothing on a Raspberry Pi until its memory controller is turned on.
- The certificate permission (CAA) records an API's name needs when its parent is an alias of another host, in the deployment guide.
- What to expect in the deployment guide when Cloudflare's only free rate-limiting rule is taken.
- The checks fail on a dependency with a known vulnerability (`cargo audit`).
- Limit of 20 refused registrations per address in 15 minutes, answered with 429 `too_many_attempts`.
- Limit of 4 webhook events over 16 KiB read at once; one more answers 503 `busy`, and Stripe sends it again.
- Limits on large bodies of records: 2 uploads and 4 pages over 32 KiB at once, and a time limit for every body, answered with 503 `busy`.
- How long deleted accounts stay in the backups, and how to delete them again after restoring one, in the documentation.
- The rule that a migration stays backward compatible by one release, in the deployment guide.

### Changed

- Recovery codes are read with a 0, 1 or 8 in place of the O, I or B it was copied from: no code has those digits.
- The Rust checks run on the PC before each push, and every check runs on GitHub only for pull requests, releases and by hand.
- Times are handled with the `time` crate in place of `chrono`, which is no longer maintained; answers write them in RFC 3339 as before.
- The license is now PBL v2.1; earlier releases stay under v2.0.
- Limited webhook events to 256 KiB instead of 1 MiB, and refused a call without a signature, or while subscriptions are closed, before reading its body.
- Counted an IPv6 address as its /64 network in the rate limits, and an IPv4 address written as IPv6 as the same IPv4 address.
- Refused a taken username before hashing the password.
- Counted attempts against the rate limits from their start instead of their end, and answered 503 `busy` while those under way could use up a limit.
- Refused to delete an account with a Stripe customer on a server without Stripe settings, also when it had no subscription.

### Fixed

- A sign-in or password change in flight while the password was replaced went through with the old password; it was made to answer 401 `wrong_credentials`.
- `CF-Connecting-IP` was believed from any caller, not only from the tunnel on the same computer.
- Text that can't be a username was kept in memory as a rate-limit key, and expired keys stayed until the limit was full.
- Clients that disconnected during a password check let several hashes run at once, past the memory planned for one.
- An account deleted during its export left a file that looked whole instead of a cut download.
- A release rolled back to after a newer one had migrated the database refused to start.
- `deploy.sh` ignored `KARTRES_DEPLOY_HEALTH` and `KARTRES_DEPLOY_WAIT` set on the deploying computer.
- `deploy.sh` left the newer units and `backup.sh` in place after a rollback, and deleted the previous release when the running one was deployed again.
- `backup.sh` left a half-written `.partial` file after a failed dump.
- An account deletion in flight while the password was replaced went through with the old password.
- Callers that hung up early, and bursts of attempts, got past the rate limits.
- A list in place of a record's time took many times its size in memory.
- Slow webhook callers could hold every place for large events for ever.
- `deploy.sh` stopped without going back to the previous release when systemd couldn't start the new one.
- `deploy.sh` waited for ever on a health check that hung.
- The API reference said the app tests itself against the `contract/` files, which it never did.

## [0.1.0] - 2026-12-23

### Added

- Accounts with a username, a password and a one-time recovery code: sign in on several devices, sign the others out, recover, change the password and delete the account.
- Settings kept per account under a revision, so two devices never overwrite each other.
- Training log: records sent in batches of up to 500, kept once however often they are sent, and read back by a cursor that never misses one.
- Download of everything held about an account as one JSON file.
- Subscription through Stripe: the price, a payment page, a page to manage it, and Stripe's signed news of every change.
- Pages in Galician, English, Spanish, Portuguese, French, German and Esperanto for coming back from Stripe.
- Commands for the server's owner to grant a subscription for some days and to revoke it.
- Cancellation of the paid subscription when its account is deleted; if Stripe can't be reached, nothing is deleted.
- Answers that browsers may read from any origin.
- Golden files for every route and error, for the app to test against.
- Deployment scripts for a small Linux server: a hardened systemd unit, nightly backups, and a deploy that checks the signature and rolls back when the new release doesn't answer.
- Kartres's public release key, which every deploy checks the binary against.
- Release workflow that builds static Linux binaries for x86_64 and aarch64, each on a machine of its kind.

### Fixed

- Deleting an account whose customer Stripe no longer has succeeded whatever parameter Stripe blamed, instead of depending on an undocumented name.
