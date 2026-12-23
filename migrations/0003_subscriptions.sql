/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:02.097793
+ Revised: 	2026/12/23 15:20:02.097793
*/

-- Who is subscribed. BCNF: in each table every determinant is a key (an account has one Stripe
-- customer and at most one live subscription, and each of those belongs to one account).
--
-- `stripe_subscriptions` caches what Stripe last said and holds a row only while the subscription is
-- live there. Whether an account is subscribed now depends on the time, so it is computed, not stored.

CREATE TABLE stripe_customers (
    account_id bigint NOT NULL PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    customer   text   NOT NULL UNIQUE
);

CREATE TABLE stripe_subscriptions (
    account_id   bigint      NOT NULL PRIMARY KEY REFERENCES stripe_customers (account_id) ON DELETE CASCADE,
    subscription text        NOT NULL UNIQUE,
    until        timestamptz NOT NULL,
    renews       boolean     NOT NULL
);

-- Subscriptions the server's owner gave, by command.
CREATE TABLE grants (
    account_id bigint      NOT NULL PRIMARY KEY REFERENCES accounts (id) ON DELETE CASCADE,
    until      timestamptz NOT NULL
);
