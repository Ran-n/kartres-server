<!--
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:01.512181
+ Revised: 	2026/12/24 14:00:50.829328
-->

# Kartres server API

[README](../README.md) · **API** · [Deployment](deployment.md) · [Design decisions](design-decisions.md)

JSON over HTTP. Request bodies are JSON (`Content-Type: application/json`) of at most 16 KiB, except records (2 MiB),
preferences (32 KiB) and webhook events (256 KiB). Times are RFC 3339 in UTC, except a record's `at`, which is Unix
seconds.

**Browsers.** Every answer carries `Access-Control-Allow-Origin: *` and exposes `Retry-After`; preflights are answered
on every route and allow `Authorization`, `Content-Type` and `If-Match`. Requests are let in by the bearer token, never
by a cookie.

**Large and slow bodies.** A body has 30 seconds to come or go, and one more for every 16 KiB. The server holds few large
bodies at once: 2 uploads and 4 pages of records over 32 KiB. One more waits up to 5 seconds and then gets 503 `busy`:
send it again later. Smaller ones never wait for that. An export waits up to 3 minutes for each
page instead, and is then cut off. A page not taken in time is cut off, so it isn't valid JSON.

## Errors

Every error has the same shape, with a `snake_case` code to act on and a sentence to show:

```json
{"error": {"code": "wrong_credentials", "message": "The username or password is wrong."}}
```

| Status | Code | When |
|---|---|---|
| 400 | `bad_request` | The body or the query isn't what the route expects |
| 400 | `bad_signature` | A webhook call that isn't signed by Stripe, or signed over 5 minutes ago |
| 401 | `missing_token` | The route needs `Authorization: Bearer <token>` and has none |
| 401 | `invalid_token` | The token is unknown, malformed or past its 180 days |
| 401 | `wrong_credentials` | Wrong username, password or recovery code (never says which) |
| 403 | `registration_closed` | The server holds its maximum of accounts |
| 403 | `account_full` | The records would take the account past 200,000 |
| 404 | `not_found` | No such route |
| 405 | `method_not_allowed` | The route exists, the method doesn't |
| 409 | `username_taken` | Registering a name that exists |
| 409 | `already_subscribed` | Checkout for an account whose subscription is active, paid or granted |
| 409 | `not_subscribed` | The portal for an account that never went to checkout |
| 412 | `preferences_changed` | `If-Match` names an old revision; the answer carries `current` |
| 413 | `too_large` | The body is over the route's limit |
| 415 | `not_json` | The body isn't `application/json` |
| 422 | `bad_username` | Not 3 to 32 of `a-z 0-9 _ -` starting with a letter (after lower-casing) |
| 422 | `weak_password` | Not 10 to 128 characters, or equal to the username |
| 422 | `bad_device_name` | Not 1 to 64 characters after trimming, or holding control characters |
| 422 | `not_an_object` | Preferences that aren't a JSON object |
| 422 | `bad_record` | A record that can't be kept; the message names its id and why |
| 422 | `too_many_records` | More than 500 records in one request |
| 428 | `revision_required` | Saving preferences without `If-Match` |
| 429 | `too_many_attempts` | A rate limit; `Retry-After` says how many seconds to wait |
| 500 | `internal` | A fault on the server (logged) |
| 503 | `busy` | Too many password checks waiting, or too many large bodies at once, or one that came too slowly; try again in a moment |
| 503 | `unavailable` | The database doesn't answer |
| 503 | `subscriptions_closed` | This server has no Stripe settings |
| 503 | `payments_unavailable` | Stripe doesn't answer; nothing was changed |

## Objects

**Account**

```json
{"username": "someone", "created_at": "2027-01-15T10:00:00Z",
 "subscription": {"active": true, "until": "2027-02-15T10:00:00Z", "renews": true, "source": "stripe"}}
```

`source` is `stripe` (paid) or `granted` (given by the server's owner). Without an active subscription it is
`{"active": false, "until": null, "renews": false, "source": null}`.

- `until` is the end of the paid period, or of the grant. With `renews` the subscription goes on after it; without,
  it ends then.
- A renewing subscription stays active for up to 3 days past `until`, because the news of the renewal arrives a little
  later. Go by `active`, not by comparing `until`.
- While Stripe retries a failed card the subscription stays active; when Stripe gives up, it ends.

**Session**

```json
{"device_name": "Laptop", "created_at": "…", "last_used_at": "…", "current": true}
```

`last_used_at` is written at most once a day. A session ends 180 days after its last use.

**Record**

```json
{"id": "0193f0a0-7c4e-7000-8000-000000000001", "at": 1800000000, "event": {"kind": "set", "reps": 8}}
```

One entry of the training log, made on a device. `id` is a UUID with dashes, `at` Unix seconds by the device's clock,
`event` a JSON object of at most 64 KiB as text. The server never interprets an event and gives back the text it got.

## Routes

### `GET /healthz`

200 with an empty body while the database answers; 503 `unavailable` otherwise.

### `POST /v1/accounts`

Register: `{"username", "password", "device_name"}` → 201 `{"token", "recovery_code", "account"}`.

The username is lower-cased. The recovery code is 8 groups of 4 characters (`ABCD-EFGH-…`), shown once: without
email it is the only way back in. Errors: `bad_username`, `weak_password`, `bad_device_name`, `username_taken`,
`registration_closed`, 429 after 5 new accounts from one address in a day, or after 20 registrations refused for their
name, password or device name in 15 minutes.

### `POST /v1/sessions`

Sign in: `{"username", "password", "device_name"}` → 201 `{"token", "account"}`.

A wrong password and an unknown username both give 401 `wrong_credentials` after the same work. After 5 failures for
a name, or 20 from an address, in 15 minutes: 429 with `Retry-After`. A success clears the name's failures.
What can't be a username counts for the address only. In every limit, an IPv6 address counts as its /64 network.
An attempt counts from its start, so one given up halfway counts as a failure; a success, a 503 or a fault takes it back.
While attempts still under way could use up the limit, one more answers 503 `busy`. If the
password is changed while it is being checked, the answer is that of a wrong one.

### `DELETE /v1/sessions/current`

Sign out: bearer → 204. The token stops working.

### `GET /v1/sessions`

The signed-in devices: bearer → 200 `{"sessions": [Session, …]}`, oldest first; `current` marks the one asking.

### `DELETE /v1/sessions`

Sign out the other devices: bearer → 204. Every session of the account but this one ends.

### `POST /v1/accounts/recover`

`{"username", "recovery_code", "new_password", "device_name"}` → 200 `{"token", "recovery_code", "account"}`.

The code is read in any case, with or without dashes or spaces, and a 0, 1 or 8 counts as O, I or B. The answer's code
replaces the old one, which stops working; every other session ends. A wrong code, an unknown name or a code that
isn't one: 401 `wrong_credentials`, counted like a failed sign-in. `weak_password` for the new password.

### `GET /v1/account`

Bearer → 200 Account.

### `PUT /v1/account/password`

Bearer, `{"current_password", "new_password"}` → 204; every other session ends. A wrong current password: 401
`wrong_credentials`, counted like a failed sign-in; so is one that another change or a recovery replaced meanwhile, or a
session that ended meanwhile, and nothing is changed then.

### `DELETE /v1/account`

Bearer, `{"password"}` → 204. The account and every row of it are deleted. The server's nightly backups keep what they
held until they are replaced, up to 14 nights later. A wrong password, or one replaced meanwhile: 401
`wrong_credentials`, counted like a failed sign-in.

A paid subscription is cancelled at Stripe first, at once and without a refund, and the customer is deleted there. If
Stripe can't be reached: 503 `payments_unavailable`, and nothing is deleted here. Ask again later. If the password is
replaced while Stripe is answering, the call gets 401 and the account stays, but its subscription has ended. The same 503
holds on a server that has lost its Stripe settings, for any account that ever opened a payment page: its customer
at Stripe couldn't be deleted.

### `GET /v1/account/export`

Bearer → 200, everything held about the account as one JSON download (`kartres-export.json`):

```json
{"account": Account, "sessions": [Session, …], "preferences": {"revision": 3, "document": {…}},
 "subscription": {"stripe_customer": "cus_…", "stripe_subscription": {"id": "sub_…", "until": "…", "renews": true},
                  "granted_until": null},
 "records": [Record, …]}
```

Secrets (the password, the recovery code and tokens, kept only as hashes) are left out. If something fails halfway, or the
account is deleted meanwhile, the connection is cut, so what arrived isn't valid JSON.

### `POST /v1/records`

Bearer, `{"records": [Record, …]}`, 1 to 500 of them and at most 2 MiB → 200 `{"kept": 2}`, how many were new.

All are kept or none. Sending a record again changes nothing: the first version with that id stays. Errors: 422
`bad_record`, naming the id (a bad id, `at` or event, or an event over 64 KiB or that JSON readers can't take back);
422 `too_many_records`; 413 `too_large` (send fewer at a time); 403 `account_full`, for new records only.

### `GET /v1/records`

Bearer, `?after=<cursor>&limit=<1 to 500>` (0 and 500 when left out) → 200
`{"records": [Record, …], "next": 2, "more": false}`, in the order the server received them.

Ask again with `after` = `next` until `more` is `false`, and keep `next` for the next sync: records that arrive later
always come after it, so none is ever missed. A page can hold fewer than `limit` when the records are large, so go by
`more`, not by the count. A cursor belongs to its account.

### `GET /v1/preferences`

Bearer → 200 `{"revision": 3, "document": {…}}`; `{"revision": 0, "document": null}` before anything was saved.

### `PUT /v1/preferences`

Bearer, `If-Match: <revision>` (quoted or not), a JSON object of at most 32 KiB → 200 `{"revision": 4}`, one higher.
The server checks only the size and that it is an object, so a new setting in the app needs no server release.

When another device saved first, 412 with what it saved, so the app can merge without asking again:

```json
{"error": {"code": "preferences_changed", "message": "…"}, "current": {"revision": 4, "document": {…}}}
```

No `If-Match` → 428 `revision_required`; not an object → 422 `not_an_object`; too large → 413 `too_large`.

### `DELETE /v1/preferences`

Bearer → 204. The document becomes `null` and the revision rises.

### `GET /v1/subscription/offer`

For anyone → 200 `{"available": true, "amount": 299, "currency": "eur", "interval": "month"}`, the amount in the
currency's smallest unit. It is Stripe's price, asked at most once an hour. `{"available": false}` when this server has
no Stripe settings or the price isn't on sale. 503 `payments_unavailable` if Stripe never answered.

### `POST /v1/subscription/checkout`

Bearer, `{"lang": "gl"}` → 200 `{"url": "https://…"}`, a page of Stripe's to subscribe on, for a day. `lang` is one of
`gl en es pt fr de eo` (anything else is English); Stripe has no Galician or Esperanto, so there it follows the browser.

Open the address in a browser. A page opened earlier for the account stops working. Afterwards, ask `GET /v1/account`
until `subscription.active`: Stripe's news usually takes a few seconds. Errors: 409 `already_subscribed`, 503
`subscriptions_closed`, 503 `payments_unavailable`, 429 after 20 checkout and portal pages in an hour.

### `POST /v1/subscription/portal`

Bearer, no body → 200 `{"url": "https://…"}`, a page of Stripe's to change the card, see the receipts or cancel. 409
`not_subscribed` for an account that never went to checkout; the others as for checkout.

### `POST /v1/stripe/webhook`

For Stripe only: `checkout.session.completed` and `customer.subscription.created`, `.updated` and `.deleted`, signed in
`Stripe-Signature`. Each makes the server ask Stripe for the customer's subscriptions and keep what is true now, so
events may come twice or out of order. 200 also for events about nothing here; 503 makes Stripe send it again.

A call that takes over 10 seconds to send its body answers 503 `busy`. A call without a signature, or while
subscriptions are closed, is refused before its body is read. An event is at most 256 KiB; 4 of more than 16 KiB are
read at once, and one more answers 503 `busy`.

### `GET /subscription/done`

`?lang=gl` → an HTML page saying the payment went through and to go back to Kartres.

### `GET /subscription/cancelled`

`?lang=gl` → an HTML page saying nothing was charged and to go back to Kartres.

## Contract files

`contract/*.json` holds one golden request and answer per case: at least one for every route and every error code
above. The service's tests replay them all; a client can copy the folder and check itself against it.

- `given` is the state before the request (`tests/it/contract/given.rs`); without it, an account `someone` and
  nothing else.
- In a request, `<token>` and `<recovery_code>` stand for that account's, and `if_match` is the `If-Match` header.
  `send` describes a body instead of writing it: `{"records": 501}`, `{"bytes": 2097152}`, or `signed` for one signed
  as Stripe does.
- In an answer, `<token>`, `<recovery_code>`, `<timestamp>`, `<url>` and `<integer>` match any value of that shape.
  `headers` are checked when given. A `null` body is an empty one, or a page.
