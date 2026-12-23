/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:02.023341
+ Revised: 	2026/12/23 15:20:02.023341
*/

-- The training log: append-only, numbered 1, 2, 3… per account in the order it was received. BCNF:
-- both determinants, (account_id, seq) and (account_id, id), are keys.
--
-- `event` is `json`, not `jsonb`: the text comes back as it was sent, `\u0000` included.

CREATE TABLE records (
    account_id bigint NOT NULL REFERENCES accounts (id) ON DELETE CASCADE,
    seq        bigint NOT NULL,
    id         uuid   NOT NULL,
    at         bigint NOT NULL,
    event      json   NOT NULL,
    PRIMARY KEY (account_id, seq),
    UNIQUE (account_id, id)
);
