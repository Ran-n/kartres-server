/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:49:21.669787
+ Revised: 	2026/12/23 15:49:21.669787
*/

//! A database of a test's own, and a clock it moves by hand.

use std::sync::Mutex;

use chrono::{DateTime, TimeDelta, Utc};
use kartres_server_accounts::Clock;
use sqlx::{Connection, PgConnection};

const ADMIN_URL: &str = "KARTRES_SERVER_TEST_DATABASE_URL";

/// A database of its own, dropped with the value.
pub struct ScratchDb {
    admin: String,
    name: String,
    pub url: String,
}

impl ScratchDb {
    pub async fn new() -> Self {
        let admin = std::env::var(ADMIN_URL).unwrap_or_else(|_| {
            panic!("set {ADMIN_URL} to a PostgreSQL URL whose user may create databases")
        });
        let name = format!("kartres_test_{}", hex(&random()));
        let mut connection = PgConnection::connect(&admin)
            .await
            .expect("the test server");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&mut connection)
            .await
            .expect("a scratch database");
        connection
            .close()
            .await
            .expect("closing the admin connection");
        let base = admin.rsplit_once('/').expect("a URL with a database").0;
        let url = format!("{base}/{name}");
        Self { admin, name, url }
    }
}

impl Drop for ScratchDb {
    fn drop(&mut self) {
        let (admin, name) = (self.admin.clone(), self.name.clone());
        let dropped = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async {
                let mut connection = PgConnection::connect(&admin).await?;
                let sql = format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)");
                sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
                    .execute(&mut connection)
                    .await?;
                connection.close().await
            })
        });
        if let Err(error) = dropped.join().expect("the drop thread") {
            eprintln!("scratch database {} was not dropped: {error}", self.name);
        }
    }
}

fn random() -> [u8; 8] {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let counter = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    (u64::try_from(nanos % u128::from(u64::MAX)).unwrap() ^ counter.rotate_left(32)).to_le_bytes()
}

static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A clock the test moves by hand.
pub struct FakeClock(pub Mutex<DateTime<Utc>>);

impl FakeClock {
    pub fn advance(&self, by: TimeDelta) {
        *self.0.lock().unwrap() += by;
    }
}

impl Clock for FakeClock {
    fn now(&self) -> DateTime<Utc> {
        *self.0.lock().unwrap()
    }
}
