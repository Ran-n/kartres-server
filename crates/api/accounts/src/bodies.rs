/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:48.957749
+ Revised: 	2026/12/23 15:19:48.957749
*/

//! The JSON the account routes read and write.

use kartres_server_api_shared::{AccountBody, SessionBody};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct Credentials {
    pub username: String,
    pub password: String,
    pub device_name: String,
}

#[derive(Deserialize)]
pub struct RecoverBody {
    pub username: String,
    pub recovery_code: String,
    pub new_password: String,
    pub device_name: String,
}

#[derive(Deserialize)]
pub struct PasswordChange {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Deserialize)]
pub struct PasswordOnly {
    pub password: String,
}

/// A new session: its token, and the recovery code when one was just made.
#[derive(Serialize)]
pub struct Signed {
    pub token: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recovery_code: Option<String>,
    pub account: AccountBody,
}

#[derive(Serialize)]
pub struct SessionList {
    pub sessions: Vec<SessionBody>,
}
