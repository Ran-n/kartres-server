/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:52.811824
+ Revised: 	2026/12/24 03:25:05.917068
*/

//! `kartres-server`: reads its settings and runs the service, or does one of the owner's commands
//! (`command`). `--version` prints the version and exits.

use std::process::ExitCode;

use kartres_server::command::Command;
use kartres_server::config::Config;
use kartres_server::{logging, owner};
use kartres_server_database::Database;
use time::OffsetDateTime;

const WORKER_THREADS: usize = 2;
const BLOCKING_THREADS: usize = 4;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match Command::parse(&arguments).and_then(start) {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => {
            eprintln!("kartres-server: {reason}");
            ExitCode::FAILURE
        }
    }
}

fn start(command: Command) -> Result<(), String> {
    if command == Command::Version {
        println!("kartres-server {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let config =
        Config::read(|name| std::env::var(name).ok()).map_err(|error| error.to_string())?;
    logging::start(&config.log)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(WORKER_THREADS)
        .max_blocking_threads(BLOCKING_THREADS)
        .enable_all()
        .build()
        .map_err(|error| format!("The runtime didn't start: {error}"))?;
    match command {
        Command::Serve => {
            let result = runtime.block_on(kartres_server::run(config));
            if let Err(reason) = &result {
                tracing::error!(target: "kartres_server", %reason, "start failed");
            }
            result
        }
        command => runtime.block_on(manage(&config, command)),
    }
}

/// Does one of the owner's commands and prints what it did.
async fn manage(config: &Config, command: Command) -> Result<(), String> {
    let database = Database::connect(&config.database_url.0).map_err(|error| error.to_string())?;
    let done = match &command {
        Command::Grant { username, days } => {
            owner::grant(&database, username, *days, OffsetDateTime::now_utc()).await
        }
        Command::Revoke { username } => {
            owner::revoke(&database, username, OffsetDateTime::now_utc()).await
        }
        Command::Serve | Command::Version => Ok(String::new()),
    };
    database.close().await;
    println!("{}", done?);
    Ok(())
}
