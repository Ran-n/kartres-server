/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:52.882672
+ Revised: 	2026/12/24 03:25:05.956530
*/

//! The owner's commands: giving a subscription and taking a given one back. They work on the
//! database beside the running service, which reads it on every request.

use kartres_server_accounts::{AccountId, AccountStore, Username};
use kartres_server_database::Database;
use kartres_server_subscriptions::{Source, SubscriptionStore};
use time::macros::format_description;
use time::{Duration, OffsetDateTime};

/// Gives the account a subscription for `days` from `now`, in place of an earlier grant. Refused while
/// a paid one is live, since an account has one subscription at most. Returns what to say.
pub async fn grant(
    database: &Database,
    username: &Username,
    days: i64,
    now: OffsetDateTime,
) -> Result<String, String> {
    let account = find(database, username).await?;
    if is_paid(database, account, now).await? {
        return Err(
            "That account pays for a subscription through Stripe; nothing was changed.".into(),
        );
    }
    let until = now + Duration::days(days);
    let shown = until
        .format(format_description!(
            "[year]-[month]-[day] [hour]:[minute] UTC"
        ))
        .map_err(|error| error.to_string())?;
    database.grant(account, until).await.map_err(said)?;
    Ok(format!("Granted until {shown}."))
}

/// Ends the account's grant. A paid subscription is only ended in Stripe.
pub async fn revoke(
    database: &Database,
    username: &Username,
    now: OffsetDateTime,
) -> Result<String, String> {
    let account = find(database, username).await?;
    if database.revoke(account).await.map_err(said)? {
        return Ok("The granted subscription has ended.".into());
    }
    if is_paid(database, account, now).await? {
        return Err("That account pays through Stripe; cancel it in Stripe's dashboard.".into());
    }
    Err("That account has no granted subscription.".into())
}

async fn find(database: &Database, username: &Username) -> Result<AccountId, String> {
    let found = database.credentials(username).await.map_err(said)?;
    found
        .map(|found| found.account)
        .ok_or_else(|| "There is no account with that username.".into())
}

async fn is_paid(
    database: &Database,
    account: AccountId,
    now: OffsetDateTime,
) -> Result<bool, String> {
    let held = database.held(account).await.map_err(said)?;
    Ok(held.subscription(now).source == Some(Source::Stripe))
}

fn said(error: impl std::fmt::Display) -> String {
    format!("The database didn't do it: {error}")
}
