//! Configured device authorization and terminal presentation.

use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use crate::toolkit::auth::{
    DeviceAuthClient, DeviceAuthConfig, DeviceAuthError, FileTokenStore, LoginCallbacks,
    ReqwestTransport, TokenSet, TokenStore, TokenStoreError, UserCodeEvent,
};
use async_trait::async_trait;
use reqwest::Url;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::sync::Notify;

use crate::cli::config::ConfigResolver;

const KEYRING_SERVICE: &str = "apcore-cli-device-auth";

#[derive(Debug, thiserror::Error)]
pub(crate) enum DeviceLoginError {
    #[error("{0}")]
    Configuration(&'static str),
    #[error("Device login failed. Check the provider and credential store.")]
    Authorization,
}

impl From<DeviceAuthError> for DeviceLoginError {
    fn from(error: DeviceAuthError) -> Self {
        match error {
            DeviceAuthError::Config(_) => {
                Self::Configuration("Check the issuer and endpoints configured under auth.device.")
            }
            _ => Self::Authorization,
        }
    }
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "lowercase")]
enum TokenStorage {
    #[default]
    Keyring,
    File,
}

#[derive(Deserialize)]
struct DeviceSettings {
    client_id: String,
    issuer: Option<String>,
    device_authorization_endpoint: Option<String>,
    token_endpoint: Option<String>,
    #[serde(default)]
    scope: Vec<String>,
    #[serde(default)]
    token_storage: TokenStorage,
}

pub(crate) async fn create_client(
    resolver: &ConfigResolver,
) -> Result<Option<DeviceAuthClient>, DeviceLoginError> {
    let Some(value) = resolver
        .resolve_object("auth.device")
        .filter(|value| !value.is_null())
    else {
        return Ok(None);
    };
    let settings: DeviceSettings = serde_yaml_ng::from_value(value).map_err(|_| {
        DeviceLoginError::Configuration(
            "auth.device requires a client_id, optional scope list, and token_storage keyring or file.",
        )
    })?;
    if settings.client_id.trim().is_empty() {
        return Err(DeviceLoginError::Configuration(
            "auth.device.client_id is required.",
        ));
    }
    validate_url(settings.issuer.as_deref())?;
    let mut config = DeviceAuthConfig {
        client_id: settings.client_id,
        issuer: settings.issuer,
        device_authorization_endpoint: settings.device_authorization_endpoint,
        token_endpoint: settings.token_endpoint,
        scope: settings.scope,
        http_timeout_seconds: Some(30.0),
        ..DeviceAuthConfig::default()
    };
    validate_url(config.device_authorization_endpoint.as_deref())?;
    validate_url(config.token_endpoint.as_deref())?;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| {
            DeviceLoginError::Configuration("Could not configure device authorization HTTP.")
        })?;
    config.hooks.http_client = Some(Arc::new(ReqwestTransport::new(http)));
    if config.device_authorization_endpoint.is_none() || config.token_endpoint.is_none() {
        config = config.discover().await?;
        validate_url(config.device_authorization_endpoint.as_deref())?;
        validate_url(config.token_endpoint.as_deref())?;
    }
    let store: Arc<dyn TokenStore> = match settings.token_storage {
        TokenStorage::Keyring => Arc::new(KeyringTokenStore),
        TokenStorage::File => Arc::new(FileTokenStore::default()),
    };
    Ok(Some(DeviceAuthClient::new(config, store)?))
}

fn safe_url(value: &str) -> Option<Url> {
    static UNSAFE_TEXT: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\p{C}").expect("valid regex"));
    if UNSAFE_TEXT.is_match(value) || value.chars().any(|c| c.is_whitespace() || c == '\\') {
        return None;
    }
    let url = Url::parse(value).ok()?;
    let host = url.host_str()?;
    if !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    match url.scheme() {
        "https" => Some(url),
        "http" if matches!(host, "localhost" | "127.0.0.1" | "[::1]") => Some(url),
        _ => None,
    }
}

fn validate_url(value: Option<&str>) -> Result<(), DeviceLoginError> {
    if value.is_some_and(|url| safe_url(url).is_none()) {
        return Err(DeviceLoginError::Configuration(
            "auth.device issuer and endpoints must use HTTPS or HTTP on loopback.",
        ));
    }
    Ok(())
}

struct KeyringTokenStore;

impl KeyringTokenStore {
    fn entry(key: &str) -> Result<keyring::Entry, TokenStoreError> {
        let account = format!("{:x}", Sha256::digest(key.as_bytes()));
        keyring::Entry::new(KEYRING_SERVICE, &account)
            .map_err(|_| Self::error("Could not open the OS keyring."))
    }

    fn error(message: &'static str) -> TokenStoreError {
        TokenStoreError::Io {
            path: "OS keyring".to_owned(),
            source: std::io::Error::other(message),
        }
    }
}

#[async_trait]
impl TokenStore for KeyringTokenStore {
    async fn load(&self, key: &str) -> Result<Option<TokenSet>, TokenStoreError> {
        match Self::entry(key)?.get_password() {
            Ok(record) => serde_json::from_str(&record)
                .map(Some)
                .map_err(|_| Self::error("Could not decode the stored credential.")),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(Self::error("Could not read the stored credential.")),
        }
    }

    async fn save(&self, key: &str, tokens: &TokenSet) -> Result<(), TokenStoreError> {
        let record = serde_json::to_string(tokens)
            .map_err(|_| Self::error("Could not encode the credential."))?;
        Self::entry(key)?
            .set_password(&record)
            .map_err(|_| Self::error("Could not save the credential."))
    }

    async fn clear(&self, key: &str) -> Result<(), TokenStoreError> {
        match Self::entry(key)?.delete_password() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(Self::error("Could not remove the stored credential.")),
        }
    }
}

/// Add the device login command when enabled by apcli visibility.
pub(crate) fn register_login_command(group: clap::Command) -> clap::Command {
    group.subcommand(
        clap::Command::new("login")
            .about("Sign in using the configured device authorization provider.")
            .arg(
                clap::Arg::new("no-browser")
                    .long("no-browser")
                    .action(clap::ArgAction::SetTrue)
                    .help("Print the verification address without opening a browser."),
            ),
    )
}

fn browser_url(event: &UserCodeEvent, verification: &Url) -> Url {
    event
        .verification_uri_complete
        .as_deref()
        .and_then(safe_url)
        .filter(|complete| complete.origin() == verification.origin())
        .unwrap_or_else(|| verification.clone())
}

fn open_browser(url: &str) {
    #[cfg(target_os = "macos")]
    let (program, args) = ("open", vec![url]);
    #[cfg(target_os = "windows")]
    let (program, args) = ("rundll32.exe", vec!["url.dll,FileProtocolHandler", url]);
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let (program, args) = ("xdg-open", vec![url]);
    if let Ok(mut browser) = tokio::process::Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        tokio::spawn(async move {
            let _ = browser.wait().await;
        });
    }
}

async fn run_login(client: &DeviceAuthClient, no_browser: bool) -> Result<(), DeviceLoginError> {
    static UNSAFE_CODE: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\p{C}").expect("valid regex"));
    let rejected = Arc::new(Notify::new());
    let rejected_instructions = Arc::clone(&rejected);
    let callbacks = LoginCallbacks {
        on_user_code: Some(Arc::new(move |event| {
            let Some(verification) = safe_url(&event.verification_uri) else {
                rejected_instructions.notify_one();
                return;
            };
            if event.user_code.trim().is_empty() || UNSAFE_CODE.is_match(&event.user_code) {
                rejected_instructions.notify_one();
                return;
            }
            eprintln!(
                "Open {} and enter code {} (expires in {}s).",
                verification, event.user_code, event.expires_in
            );
            if !no_browser && verification.scheme() == "https" {
                open_browser(browser_url(event, &verification).as_str());
            }
        })),
        on_poll: Some(Arc::new(|event| {
            if event.attempt == 1 {
                eprintln!("Waiting for approval in your browser…");
            }
        })),
        timeout_seconds: Some(900.0),
    };
    tokio::select! {
        biased;
        _ = rejected.notified() => Err(DeviceLoginError::Configuration(
            "The provider returned unsafe device login instructions.",
        )),
        result = client.login(&callbacks) => {
            result.map_err(DeviceLoginError::from)?;
            eprintln!("Signed in.");
            Ok(())
        }
    }
}

/// Run apcli login and return the corresponding process exit code.
pub async fn dispatch_login(matches: &clap::ArgMatches) -> i32 {
    let config = ConfigResolver::new(None, Some(PathBuf::from("apcore.yaml")));
    let result = async {
        let client = create_client(&config)
            .await?
            .ok_or(DeviceLoginError::Configuration(
                "Set auth.device in apcore.yaml before running apcli login.",
            ))?;
        run_login(&client, matches.get_flag("no-browser")).await
    }
    .await;

    match result {
        Ok(()) => crate::cli::EXIT_SUCCESS,
        Err(DeviceLoginError::Configuration(message)) => {
            eprintln!("Device login configuration error: {message}");
            crate::cli::EXIT_CONFIG_NOT_FOUND
        }
        Err(error) => {
            eprintln!("{error}");
            crate::cli::EXIT_ACL_DENIED
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use crate::toolkit::auth::{HttpResponse, HttpTransport, RequestBody, TransportError};

    use super::*;

    struct DeviceFlow {
        verification_uri: &'static str,
        polls: std::sync::atomic::AtomicUsize,
    }

    #[async_trait]
    impl HttpTransport for DeviceFlow {
        async fn get(
            &self,
            _url: &str,
            _headers: &HashMap<String, String>,
        ) -> Result<HttpResponse, TransportError> {
            panic!("explicit endpoints need no discovery");
        }

        async fn post(
            &self,
            url: &str,
            _headers: &HashMap<String, String>,
            body: RequestBody,
        ) -> Result<HttpResponse, TransportError> {
            let response = if url.ends_with("/device") {
                assert!(body.as_str().contains("client_id=cli"));
                serde_json::json!({
                    "device_code": "device-secret",
                    "user_code": "TEST-123",
                    "verification_uri": self.verification_uri,
                    "interval": 1
                })
            } else {
                assert!(body.as_str().contains("device_code=device-secret"));
                self.polls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                serde_json::json!({
                    "access_token": "test-token",
                    "refresh_token": "test-refresh",
                })
            };
            Ok(HttpResponse {
                status: 200,
                content_type: Some("application/json".into()),
                body: response.to_string(),
            })
        }
    }

    #[tokio::test]
    async fn login_uses_toolkit_flow_and_persists_only_the_token_set() {
        let scratch = tempfile::tempdir().unwrap();
        let token_path = scratch.path().join("credentials.json");
        let store = Arc::new(FileTokenStore::at(&token_path));
        let config = DeviceAuthConfig {
            device_authorization_endpoint: Some("https://provider.example/device".into()),
            token_endpoint: Some("https://provider.example/token".into()),
            ..DeviceAuthConfig::new("cli")
        };
        let flow = Arc::new(DeviceFlow {
            verification_uri: "https://provider.example/verify",
            polls: Default::default(),
        });
        let client = DeviceAuthClient::new(config, store.clone())
            .unwrap()
            .with_transport(flow)
            .with_sleep(Arc::new(|_| Box::pin(async {})));
        run_login(&client, true).await.unwrap();
        let persisted = store.load(client.store_key()).await.unwrap().unwrap();
        assert_eq!(persisted.access_token, "test-token");
        assert_eq!(persisted.refresh_token.as_deref(), Some("test-refresh"));
        let record = std::fs::read_to_string(token_path).unwrap();
        assert!(!record.contains("device-secret"));
        assert!(!record.contains("TEST-123"));
    }

    #[tokio::test]
    async fn unsafe_device_instructions_stop_login_before_polling() {
        let config = DeviceAuthConfig {
            device_authorization_endpoint: Some("https://provider.example/device".into()),
            token_endpoint: Some("https://provider.example/token".into()),
            ..DeviceAuthConfig::new("cli")
        };
        let flow = Arc::new(DeviceFlow {
            verification_uri: "https://user:secret@provider.example/verify",
            polls: Default::default(),
        });
        let client = DeviceAuthClient::without_store(config)
            .unwrap()
            .with_transport(flow.clone());
        let result = run_login(&client, true).await;
        assert!(matches!(result, Err(DeviceLoginError::Configuration(_))));
        assert_eq!(flow.polls.load(std::sync::atomic::Ordering::SeqCst), 0);
    }

    #[test]
    fn browser_complete_url_must_use_the_verification_origin() {
        let explicit = safe_url("https://provider.example/verify").unwrap();
        let mut event = UserCodeEvent {
            verification_uri: explicit.to_string(),
            verification_uri_complete: Some("https://other.example/verify?code=ABC".into()),
            user_code: "ABC".into(),
            expires_in: 60,
        };
        assert_eq!(browser_url(&event, &explicit), explicit);
        event.verification_uri_complete = Some("https://provider.example/verify?code=ABC".into());
        assert_eq!(
            browser_url(&event, &explicit).as_str(),
            "https://provider.example/verify?code=ABC",
        );
        assert!(safe_url("http://[::1]/verify").is_some());
        assert!(safe_url("http://provider.example/verify").is_none());
        assert!(safe_url("https://example.com\u{202e}/verify").is_none());
    }
}
