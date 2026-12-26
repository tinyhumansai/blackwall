//! The `security.txt` in the built program: where to report a problem.
//!
//! Explorers show it, and it can be read from the program on chain. It says nothing about
//! an audit, because there has been none.

use solana_security_txt::security_txt;

security_txt! {
    name: "Blackwall",
    project_url: "https://blackwall.fund",
    contacts: "email:security@tinyhumans.ai",
    policy: "https://blackwall.fund/docs/security"
}
