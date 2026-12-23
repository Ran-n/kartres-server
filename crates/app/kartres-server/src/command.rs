/*
+ Authors: 	Ran# <ran.hash@proton.me>
+ Created: 	2026/12/23 15:19:52.220208
+ Revised: 	2026/12/23 15:19:52.220208
*/

//! What the program was asked to do.

use kartres_server_accounts::Username;

/// The longest grant, in days: a hundred years.
const MOST_DAYS: i64 = 36_525;

pub const USAGE: &str = "usage: kartres-server                          run the service
       kartres-server grant <username> <days>  give a subscription, from now
       kartres-server revoke <username>        end a given subscription
       kartres-server --version";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Serve,
    Version,
    Grant { username: Username, days: i64 },
    Revoke { username: Username },
}

impl Command {
    /// Reads the arguments after the program's name.
    pub fn parse(arguments: &[String]) -> Result<Self, String> {
        let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
        match words[..] {
            [] => Ok(Self::Serve),
            ["--version"] => Ok(Self::Version),
            ["grant", name, days] => Ok(Self::Grant {
                username: username(name)?,
                days: whole_days(days)?,
            }),
            ["revoke", name] => Ok(Self::Revoke {
                username: username(name)?,
            }),
            _ => Err(USAGE.into()),
        }
    }
}

fn username(name: &str) -> Result<Username, String> {
    Username::parse(name).map_err(|error| error.to_string())
}

fn whole_days(text: &str) -> Result<i64, String> {
    text.parse()
        .ok()
        .filter(|days| (1..=MOST_DAYS).contains(days))
        .ok_or_else(|| format!("Days are a whole number from 1 to {MOST_DAYS}, not {text:?}."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Command, String> {
        let words: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        Command::parse(&words)
    }

    #[test]
    fn unit_each_command_is_read() {
        let someone = || Username::parse("someone").unwrap();
        assert_eq!(parse(""), Ok(Command::Serve));
        assert_eq!(parse("--version"), Ok(Command::Version));
        let grant = Command::Grant {
            username: someone(),
            days: 30,
        };
        assert_eq!(parse("grant Someone 30"), Ok(grant));
        let revoke = Command::Revoke {
            username: someone(),
        };
        assert_eq!(parse("revoke someone"), Ok(revoke));
    }

    #[test]
    fn unit_anything_else_says_how() {
        for line in ["serve", "grant someone", "revoke", "grant a b c d"] {
            assert_eq!(parse(line), Err(USAGE.to_owned()), "{line}");
        }
        for days in ["0", "-3", "many", "36526"] {
            let said = parse(&format!("grant someone {days}")).unwrap_err();
            assert!(said.contains("whole number"), "{said}");
        }
        assert!(parse("grant 1x 30").is_err());
    }
}
