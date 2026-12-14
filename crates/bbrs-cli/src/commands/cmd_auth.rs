use std::io::{self, Read};

use bbrs_config::auth::{AuthConfig, OAuthManager};
use bbrs_config::credentials;

use crate::cli::AuthAction;

pub(crate) async fn run(action: AuthAction) -> anyhow::Result<()> {
    let oauth = OAuthManager::new(AuthConfig::default());
    match action {
        AuthAction::Login => {
            oauth.login().await?;
            eprintln!("Login successful! You can now use bbrs without --api-key.");
            Ok(())
        }
        AuthAction::Logout => oauth.logout(),
        AuthAction::SetApiKey { profile } => {
            let mut secret = String::new();
            io::stdin().read_to_string(&mut secret)?;
            let secret = secret.trim_end_matches(['\r', '\n']);
            credentials::set_api_key(&profile, secret)?;
            eprintln!("API key stored in the OS credential manager for profile '{profile}'.");
            Ok(())
        }
        AuthAction::RemoveApiKey { profile } => {
            if credentials::remove_api_key(&profile)? {
                eprintln!("API key removed for profile '{profile}'.");
            } else {
                eprintln!("No stored API key found for profile '{profile}'.");
            }
            Ok(())
        }
        AuthAction::Status { profile } => {
            let configured = credentials::get_api_key(&profile)?.is_some();
            println!(
                "{}",
                serde_json::json!({
                    "profile": profile,
                    "api_key_configured": configured,
                })
            );
            Ok(())
        }
    }
}
