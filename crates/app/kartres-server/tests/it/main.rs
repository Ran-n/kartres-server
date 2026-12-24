/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.077021
+ Revised: 	2026/12/24 12:40:16.101575
*/

//! The service end to end: the real router on a real PostgreSQL, one scratch database per test.
//! Set `KARTRES_SERVER_TEST_DATABASE_URL` to a server where the user may create databases (CI's
//! PostgreSQL 17 service, or a local scratch cluster; see CONTRIBUTING.md).

mod accounts;
mod boundaries;
mod browsers;
mod contract;
mod deletion;
mod export;
mod failures;
mod grants;
mod lifecycle;
mod limits;
mod migrations;
mod preferences;
mod races;
mod records;
mod recovery;
mod sessions;
mod stripe;
mod subscriptions;
mod support;
mod webhook;
mod writers;
