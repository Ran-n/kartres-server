<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:48.401068
+ Revised: 	2026/12/24 03:25:05.399462
-->

# Changelog

All notable changes to this project are documented in this file.

This project adheres to [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Build attestation for every release binary.
- Measured memory in the deployment guide, and why systemd's memory limits do nothing on a Raspberry Pi until its memory controller is turned on.
- The certificate permission (CAA) records an API's name needs when its parent is an alias of another host, in the deployment guide.
- What to expect in the deployment guide when Cloudflare's only free rate-limiting rule is taken.
- The checks fail on a dependency with a known vulnerability (`cargo audit`).

### Changed

- The license is now PBL v2.1; earlier releases stay under v2.0.
- Recovery codes are read with a 0, 1 or 8 in place of the O, I or B it was copied from: no code has those digits.
- The Rust checks run on the PC before each push, and every check runs on GitHub only for pull requests, releases and by hand.
- Times are handled with the `time` crate in place of `chrono`, which is no longer maintained; answers write them in RFC 3339 as before.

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
