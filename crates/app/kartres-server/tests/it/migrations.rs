/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:54.145599
+ Revised: 	2026/12/24 12:40:16.166238
*/

//! The migrations: up on an empty database, again on a full one without a change, and an
//! older binary on a newer schema.

use axum::http::StatusCode;
use sqlx::Connection;

use crate::support::Service;

#[tokio::test]
async fn integration_migrating_a_full_database_again_changes_nothing() {
    let service = Service::start().await;
    service.register("someone").await;
    let before = (
        service.rows("accounts").await,
        service.rows("sessions").await,
    );
    service.database.migrate().await.unwrap();
    assert_eq!(
        (
            service.rows("accounts").await,
            service.rows("sessions").await
        ),
        before
    );
    assert_eq!(
        service
            .sign_in("someone", crate::support::PASSWORD)
            .await
            .status,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn integration_every_later_migration_leaves_existing_accounts_untouched() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations");
    let all = sqlx::migrate::Migrator::new(folder).await.unwrap();
    for applied in 1..=all.migrations.len() {
        let db = crate::support::ScratchDb::new().await;
        let mut first =
            sqlx::migrate::Migrator::with_migrations(all.migrations[..applied].to_vec());
        first.set_ignore_missing(true);
        let mut connection = sqlx::PgConnection::connect(&db.url).await.unwrap();
        first.run(&mut connection).await.unwrap();
        let insert = "INSERT INTO accounts (username, password_hash, recovery_hash, created_at) \
                      VALUES ('someone', 'hash', $1, now()) RETURNING id";
        let id: i64 = sqlx::query_scalar(insert)
            .bind(&[0u8][..])
            .fetch_one(&mut connection)
            .await
            .unwrap();
        let database = kartres_server_database::Database::connect(&db.url).unwrap();
        database.migrate().await.unwrap();
        let row: (i64, String) = sqlx::query_as("SELECT id, username FROM accounts")
            .fetch_one(&mut connection)
            .await
            .unwrap();
        assert_eq!(row, (id, "someone".to_owned()));
        connection.close().await.unwrap();
        database.close().await;
    }
}

#[tokio::test]
async fn integration_an_older_binary_starts_on_a_database_with_newer_migrations() {
    let service = Service::start().await;
    let mut connection = sqlx::PgConnection::connect(&service.db.url).await.unwrap();
    let newer = "INSERT INTO _sqlx_migrations (version, description, success, checksum, execution_time) \
                 VALUES (9999, 'from the next release', true, $1, 1)";
    sqlx::query(newer)
        .bind(&[0u8][..])
        .execute(&mut connection)
        .await
        .unwrap();
    connection.close().await.unwrap();
    service.database.migrate().await.unwrap();
    service.register("someone").await;
}
