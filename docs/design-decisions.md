<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:01.862293
+ Revised: 	2026/12/24 14:00:50.953711
-->

# Design decisions

[README](../README.md) · [API](api.md) · [Deployment](deployment.md) · **Design decisions**

| # | Decision | Status |
|---|---|---|
| [001](#adr-001-rust-and-axum) | Rust and axum | Accepted |
| [002](#adr-002-username-and-password-without-email) | Username and password, without email | Accepted |
| [003](#adr-003-the-source-tree) | The source tree: the approved Rust + axum skeleton | Accepted |
| [004](#adr-004-secrets-and-hashing) | Argon2id one at a time; BLAKE3 for random secrets | Accepted |
| [005](#adr-005-preferences-are-one-opaque-document) | Preferences are one opaque document | Accepted |
| [006](#adr-006-the-training-log) | The training log is opaque, append-only and numbered under a lock | Accepted |
| [007](#adr-007-subscriptions) | Stripe is asked, never believed from an event | Accepted |
| [008](#adr-008-https-to-stripe) | rustls on aws-lc-rs with built-in roots | Accepted |
| [009](#adr-009-any-origin-may-call) | Any origin may call | Accepted |
| [010](#adr-010-deployment-without-installer-or-updater) | Static binaries and a deploy script | Accepted |
| [011](#adr-011-an-older-release-runs-on-newer-tables) | An older release runs on newer tables | Accepted |
| [012](#adr-012-room-for-large-bodies) | Room for large bodies | Accepted |

## ADR-001: Rust and axum

**Context.** The app is Rust, and the first server is a small one shared with other services.
**Decision.** Rust with axum, tokio (two worker threads), sqlx (two connections) and PostgreSQL 17.
**Consequences.** One static binary per architecture and a few tens of MiB of memory; no interpreter on the server.

## ADR-002: Username and password, without email

**Context.** An account is needed to sync, but as little personal data as possible should be kept.
**Decision.** A username and a password. The way back in after a lost password is a 160-bit recovery code, shown once
at registration and replaced on every use.
**Consequences.** Nothing to send mail with. A person who loses both the password and the code loses the account, and
the app says so when it shows the code. An answer that holds a new code is prepared before the code is stored, so
that nothing can fail between the two.
**An old password gives nothing once replaced.** Checking a password takes a while, and a recovery or a change can finish
meanwhile. So starting a session and changing the password write only while the hash that was checked is still the
account's (and, for a change, while the asking session exists), in the same statement; starting a session waits for a
change in flight. Otherwise the answer is that of a wrong password.

## ADR-003: The source tree

**Decision.** The approved Rust + axum skeleton. `crates/app/kartres-server` wires everything; `crates/model/*` holds
the rules and the traits they need; `crates/api/*` the routes, one crate per domain; `crates/platform/*` PostgreSQL,
Stripe and the password hash.
**Departure.** `platform/*` depends on `model/`, because it implements the model's traits; the base skeleton has
`platform/` depend on the OS only. That keeps `sqlx` and `reqwest` out of the model crates.
`crates/app/kartres-server/tests/it/boundaries.rs` enforces the directions.

## ADR-004: Secrets and hashing

**Decision.** Passwords: Argon2id at OWASP's minimum (19 MiB, 2 iterations, 1 lane), on the blocking pool behind a
semaphore of one, with at most 8 waiting (more answer 503 `busy`), so hashing never holds more than 19 MiB. The turn
belongs to the hash and not to the request, so a client that disconnects doesn't let a second hash start beside its own.
An unknown username is checked against a dummy hash, so it costs the same as a wrong password. Tokens (256 bits) and
recovery codes (160 bits) are random, so they are stored as BLAKE3 hashes: a slow hash adds nothing to a random secret.
**Rate limits** live in memory, at most 10,000 keys per limit; a key leaves when its last event ages out, and a restart
forgets them all. By name, only what can be a username is counted, so nothing unchecked is kept. By address, IPv6 counts
as its /64, because one subscriber holds all of it. `CF-Connecting-IP` is believed only from this computer, where the
tunnel runs. A registration refused for what was sent counts too, and a taken name is refused before the slow hash.
An attempt counts from its start, in the same step as the check, so that neither a burst nor a caller who hangs up gets
more tries; a success, a busy server or a fault takes it back. One that only finds the limit full of attempts still under
way answers `busy` and not `too_many_attempts`, whose wait would be wrong if they succeed.

## ADR-005: Preferences are one opaque document

**Decision.** One JSON object per account, opaque to the server: it checks only that it is an object of at most 32 KiB,
so a new setting in the app needs no server release. The document depends on the key alone, so the table is in BCNF; the
server never queries inside it. A save names the revision it replaces and is one `UPDATE … WHERE revision = $n`, so of
two devices saving the same revision exactly one wins and the other gets the winner's document to merge. Clearing keeps
the row with a `null` document and a higher revision. The column is `json`, not `jsonb`, which refuses the valid text
`\u0000`.

## ADR-006: The training log

**Opaque.** The server checks that an event is a JSON object of at most 64 KiB and gives back the very text it got. A
new kind of event needs no server release. An event that common JSON readers refuse (a lone surrogate, a number out of
range, nesting past 128) is refused at the door: once in the log it would stop every device of the account from reading on.
**Numbered under a lock.** A client reads on from the last number it saw. With a plain sequence, a transaction that took
number 7 can commit after another's number 8 was already read, and 7 is then missed for good. So a write first locks the
account's row, then numbers its records on from the last one. Writes of one account take turns; others don't wait.
**No counter.** Nothing in a log is ever deleted alone and its numbers have no gaps, so the last number is the count that
the limit of 200,000 is checked against. A stored counter would repeat that fact.
**Keys.** `(account_id, seq)` and `(account_id, id)` both determine a row, and nothing else determines anything: BCNF.
**Pages** also end after 2 MiB of events, so 500 large ones never sit in memory at once. The export reads the same pages
as the download goes and holds no connection while the reader is slow. An account deleted meanwhile reads as an empty last
page, so the export asks whether the account is still there before it closes the file, and cuts the download if not.

## ADR-007: Subscriptions

**Stripe is asked.** Events come twice and out of order, so an event is only a reason to ask Stripe for the customer's
subscriptions and keep what is true now. All of them are read, so late news about an ended one never hides its
successor. Reading and storing happen in the account's turn (a lock in memory: there is one server process), so an older
answer can't be stored over a newer one. The signature is checked by hand as Stripe documents it.
**Anyone can call the webhook**, so a call without a signature is refused unread, an event is at most 256 KiB (Stripe's
are a few), and only 4 over 16 KiB are held at once, for 10 seconds at most. One more is refused, not kept waiting:
Stripe sends its own again.
**What is kept.** The customer, and the live subscription's id, end and whether it renews. Whether it is active now
depends on the time, so it is computed on reading. `active`, `trialing` and `past_due` count as live: Stripe retries a
failed card and ends the subscription itself when it gives up. A renewing one counts for 3 more days after its period,
the time Stripe repeats news the server missed.
**Nobody pays twice.** Before a payment page is made, the account's earlier ones are closed and Stripe is asked whether
one was paid.
**At most one.** Paid and granted subscriptions exclude each other: a grant is refused while a paid one is live, and
checkout while either is. If both exist all the same (a page paid just after a grant), the paid one is shown and the
grant counts again after it. An expired grant shows as no subscription.
**Deleting an account** cancels at Stripe first and deletes the customer there, which also ends any open payment page.
Only then are the rows deleted. If Stripe fails nothing is deleted here, and what Stripe no longer has counts as done,
so a deletion that stopped half way can be repeated. The password's hash is compared once more in the account's turn,
before Stripe is told, and again by the statement that deletes: a password replaced meanwhile deletes nothing here. One
replaced while Stripe is answering keeps the account, but its subscription has already ended. A server without the Stripe
settings refuses to delete an account with a customer there, paying or not, rather than leave them
behind.
**BCNF.** An account has one customer and at most one live subscription, and each belongs to one account, so every
determinant is a key.
**Not covered.** News lost for longer than Stripe repeats it (3 days) is only noticed at the next event or checkout.

## ADR-008: HTTPS to Stripe

**Decision.** reqwest with rustls, aws-lc-rs for the cryptography and Mozilla's root certificates built in. rustls marks
its other provider, ring, as deprecated for lacking post-quantum key exchange.
**Consequences.** The static binary needs no OpenSSL and no certificates from the server; new roots come with a new
release. aws-lc is C and assembly, so binaries are built on a machine of their own architecture with musl's compiler
instead of cross-built with rust-lld.

## ADR-009: Any origin may call

**Context.** The app also runs in browsers and web views, from addresses the server can't list.
**Decision.** `Access-Control-Allow-Origin: *` on every answer. Requests are let in by a bearer token that only the app
holds, never by a cookie, so a foreign page has nothing to abuse.

## ADR-010: Deployment without installer or updater

**Context.** Every app ships a portable build and an installer for each platform, and updates itself.
**Decision.** This is a server process with no window and no user to click an update. It ships static musl binaries for
`aarch64` and `x86_64` Linux only, signed with Kartres's release key, and `packaging/linux/deploy.sh` replaces both the
installer and the updater: it checks the BLAKE3 sum and the signature, installs beside the previous release, switches,
and switches back when `/healthz` doesn't answer within 30 s. Each release keeps its units and `backup.sh`, so going back
restores those too. `test-deploy.sh` proves each path.

## ADR-011: An older release runs on newer tables

**Context.** Migrations run when the service starts, and a deploy that fails goes back to the release before. sqlx refuses
by default to start on a database with migrations the binary doesn't know, so going back would have failed too.
**Decision.** Migrations the binary doesn't know are ignored, and every migration stays backward compatible by one release
([how](deployment.md#migrations)). There are no down migrations: undoing one could lose what was written since.
**Consequences.** Removing or renaming a column takes two releases. Going back more than one release isn't covered.
Release 0.1.0 came before this decision and still refuses newer migrations, so the release right after it carries none.

## ADR-012: Room for large bodies

**Context.** The service may use 96 MiB, and a request of records or a page of them is up to 2 MiB, several times that
while it is read, checked and stored. Many callers at once, or a few that stop halfway, could use it all up.
**Decision.** Large bodies take one of a few places: 2 uploads over 32 KiB, from reading the body to the answer, and 4
pages over 32 KiB, until they are sent. Pages are read from the database two at a time; one that finds no place for
sending is dropped, waits, and is read again, so readers who stop never hold up small pages. Who finds no place waits 5
seconds and then gets 503 `busy`, which the app takes as "later". An export has
already begun its answer: it waits up to 3 minutes and is then cut off. Bodies have a deadline of 30 seconds and one more for
every 16 KiB, so a slow phone passes and nobody keeps a place for ever. A task of its own sends each large page in small
copies, so that its memory comes back at the deadline even while the connection hangs.
**Consequences.** At worst about 60 MiB: some 12 for two uploads, 12 for two pages being read, 8 for four being sent, and
the 23 the service peaked at before. A sent batch is read without building what it can't hold: a list where a time
belongs, or records past the 500. A connection that hangs keeps up to 128 KiB until it closes.
