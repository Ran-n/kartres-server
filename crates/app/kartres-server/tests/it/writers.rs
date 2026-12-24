/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:49:21.919492
+ Revised: 	2026/12/24 12:40:17.812529
*/

//! Several devices sending records at once, and one reading meanwhile.

use std::collections::HashSet;

use kartres_server_accounts::AccountId;
use kartres_server_database::Database;
use kartres_server_records::{Appended, Record, RecordStore, Uuid};

use crate::records::{id, read_all, records, send};
use crate::support::{Answer, Service};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn integration_two_devices_sending_the_same_records_at_once_keep_each_once() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let (left, right) = tokio::join!(
        send(&service, &token, records(0..300)),
        send(&service, &token, records(100..400))
    );
    let kept = |answer: &Answer| answer.body["kept"].as_u64().unwrap();
    assert_eq!(kept(&left) + kept(&right), 400);
    let ids = read_all(&service, &token, 500).await;
    assert_eq!(ids.len(), 400);
    assert_eq!(ids.iter().collect::<HashSet<_>>().len(), 400);
}

const WRITERS: u32 = 6;
const BATCHES: u32 = 40;
const EACH: u32 = 3;

/// Many writers, each with connections of its own, while a reader keeps only `next`. With numbers
/// from a plain sequence, a batch that commits late would be behind the reader's cursor for good.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn integration_a_reader_following_the_cursor_misses_nothing_while_others_write() {
    let service = Service::start().await;
    let (token, _) = service.register("someone").await;
    let account = service.account_id().await;
    let writers: Vec<_> = (0..WRITERS)
        .map(|writer| tokio::spawn(write(service.db.url.clone(), account, writer)))
        .collect();
    let (mut seen, mut after) = (Vec::new(), 0);
    let total = (WRITERS * BATCHES * EACH) as usize;
    let mut finished = false;
    loop {
        let page = service
            .get(&format!("/v1/records?after={after}&limit=7"), &token)
            .await;
        for each in page.body["records"].as_array().unwrap() {
            seen.push(each["id"].as_str().unwrap().to_owned());
        }
        after = page.body["next"].as_i64().unwrap();
        assert_eq!(
            after,
            i64::try_from(seen.len()).unwrap(),
            "a number was skipped"
        );
        if page.body["more"] == false && finished {
            break;
        }
        finished = writers.iter().all(tokio::task::JoinHandle::is_finished);
    }
    for writer in writers {
        writer.await.unwrap();
    }
    assert_eq!(seen.len(), total);
    assert_eq!(seen.iter().collect::<HashSet<_>>().len(), total);
}

async fn write(url: String, account: AccountId, writer: u32) {
    let database = Database::connect(&url).unwrap();
    for batch in 0..BATCHES {
        let start = (writer * BATCHES + batch) * EACH;
        let records = (start..start + EACH).map(|number| Record {
            id: Uuid::parse_str(&id(number)).unwrap(),
            at: 1,
            event: "{}".into(),
        });
        let kept = database.append(account, records.collect()).await.unwrap();
        assert_eq!(kept, Appended::Kept(u64::from(EACH)));
    }
    database.close().await;
}
