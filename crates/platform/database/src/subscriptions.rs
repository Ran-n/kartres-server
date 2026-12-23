/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:00.195223
+ Revised: 	2026/12/23 15:20:00.195223
*/

//! [`SubscriptionStore`] on PostgreSQL.

use chrono::{DateTime, Utc};
use kartres_server_accounts::{AccountId, StoreError, StoreFuture};
use kartres_server_subscriptions::{CustomerId, Held, StripeSubscription, SubscriptionStore};
use sqlx::Row;
use sqlx::postgres::PgRow;

use crate::{Database, execute, store_error};

const HELD: &str = "SELECT c.customer, s.subscription, s.until, s.renews, g.until AS granted_until \
    FROM accounts a LEFT JOIN stripe_customers c ON c.account_id = a.id \
    LEFT JOIN stripe_subscriptions s ON s.account_id = a.id \
    LEFT JOIN grants g ON g.account_id = a.id WHERE a.id = $1";

/// Reads the account from `stripe_customers`, so an account deleted meanwhile changes nothing.
const KEEP: &str = "INSERT INTO stripe_subscriptions (account_id, subscription, until, renews) \
    SELECT account_id, $2, $3, $4 FROM stripe_customers WHERE account_id = $1 \
    ON CONFLICT (account_id) DO UPDATE \
    SET subscription = excluded.subscription, until = excluded.until, renews = excluded.renews";

impl SubscriptionStore for Database {
    fn held(&self, account: AccountId) -> StoreFuture<'_, Held> {
        Box::pin(async move {
            let row = sqlx::query(HELD)
                .bind(account.0)
                .fetch_one(self.pool())
                .await
                .map_err(store_error)?;
            held(&row)
        })
    }

    fn account_of<'a>(&'a self, customer: &'a CustomerId) -> StoreFuture<'a, Option<AccountId>> {
        Box::pin(async move {
            let sql = "SELECT account_id FROM stripe_customers WHERE customer = $1";
            let id: Option<i64> = sqlx::query_scalar(sql)
                .bind(&customer.0)
                .fetch_optional(self.pool())
                .await
                .map_err(store_error)?;
            Ok(id.map(AccountId))
        })
    }

    fn set_customer<'a>(
        &'a self,
        account: AccountId,
        customer: &'a CustomerId,
    ) -> StoreFuture<'a, ()> {
        Box::pin(async move {
            let mut transaction = self.pool().begin().await.map_err(store_error)?;
            sqlx::query("DELETE FROM stripe_customers WHERE account_id = $1")
                .bind(account.0)
                .execute(&mut *transaction)
                .await
                .map_err(store_error)?;
            sqlx::query("INSERT INTO stripe_customers (account_id, customer) VALUES ($1, $2)")
                .bind(account.0)
                .bind(&customer.0)
                .execute(&mut *transaction)
                .await
                .map_err(store_error)?;
            transaction.commit().await.map_err(store_error)
        })
    }

    fn forget_customer(&self, account: AccountId) -> StoreFuture<'_, ()> {
        let query =
            sqlx::query("DELETE FROM stripe_customers WHERE account_id = $1").bind(account.0);
        Box::pin(async move { execute(self, query).await.map(|_| ()) })
    }

    fn set_stripe(
        &self,
        account: AccountId,
        subscription: Option<StripeSubscription>,
    ) -> StoreFuture<'_, ()> {
        let query = match subscription {
            Some(live) => sqlx::query(KEEP)
                .bind(account.0)
                .bind(live.id)
                .bind(live.until)
                .bind(live.renews),
            None => sqlx::query("DELETE FROM stripe_subscriptions WHERE account_id = $1")
                .bind(account.0),
        };
        Box::pin(async move { execute(self, query).await.map(|_| ()) })
    }

    fn grant(&self, account: AccountId, until: DateTime<Utc>) -> StoreFuture<'_, ()> {
        let query = sqlx::query(
            "INSERT INTO grants (account_id, until) VALUES ($1, $2) \
             ON CONFLICT (account_id) DO UPDATE SET until = excluded.until",
        )
        .bind(account.0)
        .bind(until);
        Box::pin(async move { execute(self, query).await.map(|_| ()) })
    }

    fn revoke(&self, account: AccountId) -> StoreFuture<'_, bool> {
        let query = sqlx::query("DELETE FROM grants WHERE account_id = $1").bind(account.0);
        Box::pin(async move { Ok(execute(self, query).await? > 0) })
    }
}

fn held(row: &PgRow) -> Result<Held, StoreError> {
    let customer: Option<String> = row.try_get("customer").map_err(store_error)?;
    let id: Option<String> = row.try_get("subscription").map_err(store_error)?;
    let stripe = match id {
        Some(id) => Some(StripeSubscription {
            id,
            until: row.try_get("until").map_err(store_error)?,
            renews: row.try_get("renews").map_err(store_error)?,
        }),
        None => None,
    };
    Ok(Held {
        customer: customer.map(CustomerId),
        stripe,
        granted_until: row.try_get("granted_until").map_err(store_error)?,
    })
}
