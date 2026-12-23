/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:20:00.859662
+ Revised: 	2026/12/23 15:20:00.859662
*/

use super::*;
use kartres_server_accounts::Username;

fn password(text: &str) -> Password {
    Password::new(text, &Username::parse("someone").unwrap()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn integration_a_hashed_password_verifies_and_a_wrong_one_does_not() {
    let crypto = Argon2Crypto::new().unwrap();
    let hash = crypto
        .hash_password(password("correct horse"))
        .await
        .unwrap();
    assert!(hash.starts_with("$argon2id$v=19$m=19456,t=2,p=1$"));
    let right = crypto.verify_password("correct horse".into(), Some(hash.clone()));
    assert!(right.await.unwrap());
    let wrong = crypto.verify_password("wrong horse!".into(), Some(hash));
    assert!(!wrong.await.unwrap());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn integration_an_unknown_user_is_checked_against_the_dummy_hash() {
    let crypto = Argon2Crypto::new().unwrap();
    assert!(
        !crypto
            .verify_password("anything at all".into(), None)
            .await
            .unwrap()
    );
}

#[test]
fn unit_a_tenth_caller_is_told_the_server_is_busy() {
    let queued = Arc::new(AtomicUsize::new(0));
    let places: Vec<_> = (0..=MAX_WAITING)
        .map(|_| Place::take(&queued).unwrap())
        .collect();
    assert!(matches!(Place::take(&queued), Err(CryptoError::Busy)));
    drop(places);
    assert_eq!(queued.load(Ordering::SeqCst), 0);
    assert!(Place::take(&queued).is_ok());
}

#[test]
fn unit_secrets_are_random() {
    let crypto = Argon2Crypto::new().unwrap();
    assert_ne!(crypto.new_token().unwrap(), crypto.new_token().unwrap());
    assert_ne!(
        crypto.new_recovery_code().unwrap(),
        crypto.new_recovery_code().unwrap()
    );
}
