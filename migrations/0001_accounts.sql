/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:01.932070
+ Revised: 	2026/12/23 15:20:01.932070
*/

-- Accounts, their sessions and their synced preferences (PostgreSQL 17). BCNF: in every table each
-- determinant is a key.

CREATE TABLE accounts (
    id            bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    username      text        NOT NULL CONSTRAINT accounts_username_key UNIQUE,
    password_hash text        NOT NULL,
    recovery_hash bytea       NOT NULL,
    created_at    timestamptz NOT NULL
);

-- No `expires_at`: it would depend on `last_used_at`, which is not a key, so it is computed.
CREATE TABLE sessions (
    id           bigint      GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    account_id   bigint      NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    token_hash   bytea       NOT NULL UNIQUE,
    device_name  text        NOT NULL,
    created_at   timestamptz NOT NULL,
    last_used_at timestamptz NOT NULL
);

CREATE INDEX sessions_by_account ON sessions (account_id);
CREATE INDEX sessions_by_last_use ON sessions (last_used_at);

-- `document` is one opaque value to the server (ADR-005): `json`, not `jsonb`, which refuses the
-- valid JSON text `\u0000`. Deleted preferences keep their row with a NULL document and a higher
-- revision, so a cached copy is never taken as current.
CREATE TABLE preferences (
    account_id bigint NOT NULL PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    document   json   NULL,
    revision   bigint NOT NULL
);
