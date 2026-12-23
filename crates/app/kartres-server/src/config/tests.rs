/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:52.443073
+ Revised: 	2026/12/23 16:22:29.555222
*/

use super::*;
use std::collections::HashMap;

const DATABASE: (&str, &str) = (DATABASE_URL, "postgres://x");
const STRIPE: [(&str, &str); 4] = [
    (STRIPE_KEY, "the key"),
    (STRIPE_WEBHOOK_SECRET, "the webhook secret"),
    (STRIPE_PRICE, "price_1"),
    (PUBLIC_URL, "https://api.example.org/"),
];

fn read(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let map: HashMap<String, String> = pairs
        .iter()
        .map(|(k, v)| ((*k).into(), (*v).into()))
        .collect();
    Config::read(|name| map.get(name).cloned())
}

#[test]
fn unit_defaults_fill_everything_but_the_database() {
    let config = read(&[DATABASE, (LISTEN, ""), (STRIPE_KEY, " ")]).unwrap();
    assert_eq!(config.listen, "127.0.0.1:8092".parse().unwrap());
    assert_eq!(config.max_accounts, 1_000);
    assert_eq!(config.log, "info");
    assert!(config.billing.is_none());
}

#[test]
fn unit_each_bad_variable_stops_the_start_with_its_name() {
    assert_eq!(read(&[]).unwrap_err(), ConfigError::MissingDatabase);
    let cases = [
        (LISTEN, "here"),
        (MAX_ACCOUNTS, "-1"),
        (MAX_ACCOUNTS, "many"),
    ];
    for (name, value) in cases {
        let said = read(&[DATABASE, (name, value)]).unwrap_err().to_string();
        assert!(said.contains(name), "{said}");
    }
}

#[test]
fn unit_all_the_stripe_settings_open_subscribing() {
    let config = read(&[&[DATABASE][..], &STRIPE].concat()).unwrap();
    let stripe = config.billing.unwrap().stripe;
    assert_eq!(stripe.public_url, "https://api.example.org");
    assert_eq!(stripe.api, "https://api.stripe.com");
}

#[test]
fn unit_a_missing_stripe_setting_is_named() {
    for (missing, _) in STRIPE {
        let mut pairs = vec![DATABASE];
        pairs.extend(STRIPE.into_iter().filter(|(name, _)| *name != missing));
        let error = read(&pairs).unwrap_err();
        assert_eq!(error, ConfigError::MissingStripe(missing));
        assert!(error.to_string().starts_with(missing));
    }
}

#[test]
fn unit_addresses_are_https_except_on_this_computer() {
    let with = |url| {
        let mut pairs = vec![DATABASE];
        pairs.extend(STRIPE);
        pairs.push((STRIPE_API, url));
        read(&pairs).is_ok()
    };
    for good in [
        "https://a.example",
        "https://a.example:8443/",
        "http://127.0.0.1:9",
        "http://localhost",
    ] {
        assert!(with(good), "{good}");
    }
    for bad in [
        "a.example",
        "http://a.example",
        "http://127.0.0.1.example",
        "https://",
        "https://a.example/path",
        "https://a.example?x",
    ] {
        assert!(!with(bad), "{bad}");
    }
}

#[test]
fn unit_debug_shows_no_secret() {
    let secret = (DATABASE_URL, "postgres://hidden");
    let shown = format!("{:?}", read(&[&[secret][..], &STRIPE].concat()).unwrap());
    for hidden in ["the key", "the webhook secret", "hidden"] {
        assert!(!shown.contains(hidden), "{shown}");
    }
}
