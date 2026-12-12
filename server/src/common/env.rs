use config::{Config, File};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fmt;
use std::fmt::Display;
use std::path::PathBuf;

pub const LOCAL_DEVELOPMENT_PIXIV_KEY: &str =
    "picfolio-local-development-key-change-before-production";

#[derive(Debug, Clone, Deserialize)]
pub struct AppConfig {
    pub env: Environment,
    pub storage: StorageConfig,
    pub logging: LoggingConfig,
    #[serde(default)]
    pub pixiv: PixivConfig,
    #[serde(default)]
    pub channel: ChannelCredentialConfig,
    #[serde(default)]
    pub browser: LegacyBrowserConfig,
    #[serde(default)]
    pub jobs: JobConfig,
    #[serde(default)]
    pub events: EventConfig,
    #[serde(default)]
    pub crawler: CrawlerConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct EventConfig {
    pub delay_ms: u64,
    pub max_retries: u32,
    pub terminal_retention_days: u32,
    pub failed_retention_days: u32,
}
impl Default for EventConfig {
    fn default() -> Self {
        Self {
            delay_ms: 3000,
            max_retries: 3,
            terminal_retention_days: 7,
            failed_retention_days: 30,
        }
    }
}
impl EventConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1..=60_000).contains(&self.delay_ms) {
            return Err("events.delay_ms must be 1–60000");
        }
        if self.max_retries > 10 {
            return Err("events.max_retries must be 0–10");
        }
        if !(1..=365).contains(&self.terminal_retention_days)
            || !(1..=365).contains(&self.failed_retention_days)
        {
            return Err("events retention must be 1–365 days");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct JobConfig {
    #[serde(default = "default_worker_concurrency")]
    pub worker_concurrency: usize,
    #[serde(default = "default_batch_size")]
    pub batch_size: usize,
    #[serde(default = "default_max_batch_seconds")]
    pub max_batch_seconds: u64,
    #[serde(default)]
    pub kinds: HashMap<String, JobKindConfig>,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct JobKindConfig {
    pub batch_size: Option<usize>,
    pub max_batch_seconds: Option<u64>,
    pub schedule_interval_seconds: Option<u64>,
}

fn default_worker_concurrency() -> usize {
    2
}

fn default_batch_size() -> usize {
    10
}

fn default_max_batch_seconds() -> u64 {
    30
}

impl Default for JobConfig {
    fn default() -> Self {
        Self {
            worker_concurrency: default_worker_concurrency(),
            batch_size: default_batch_size(),
            max_batch_seconds: default_max_batch_seconds(),
            kinds: HashMap::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct StorageConfig {
    pub root: String,
    pub data_dir: String,
    pub cache_dir: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LoggingConfig {
    pub dir: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PixivConfig {
    #[serde(
        default = "default_pixiv_request_interval",
        deserialize_with = "deserialize_pixiv_request_interval"
    )]
    pub request_interval_ms: u64,
    #[serde(default)]
    pub encryption: EncryptionConfig,
}

fn default_pixiv_request_interval() -> u64 {
    3000
}
fn deserialize_pixiv_request_interval<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<u64, D::Error> {
    let value = u64::deserialize(d)?;
    if !(100..=60_000).contains(&value) {
        return Err(serde::de::Error::custom(
            "Pixiv request_interval_ms must be 100–60000",
        ));
    }
    Ok(value)
}
impl Default for PixivConfig {
    fn default() -> Self {
        Self {
            request_interval_ms: default_pixiv_request_interval(),
            encryption: EncryptionConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct ChannelCredentialConfig {
    // None preserves the original development fallback; an explicit invalid key
    // disables credentials rather than silently selecting a different key.
    #[serde(default)]
    pub encryption: Option<EncryptionConfig>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TelegramPacingConfig {
    pub chat_interval_ms: u64,
    pub bot_interval_ms: u64,
    pub max_chat_interval_ms: u64,
    pub retry_margin_ms: u64,
    pub recovery_successes: u32,
}
impl Default for TelegramPacingConfig {
    fn default() -> Self {
        Self {
            chat_interval_ms: 4000,
            bot_interval_ms: 100,
            max_chat_interval_ms: 60000,
            retry_margin_ms: 1000,
            recovery_successes: 20,
        }
    }
}
impl TelegramPacingConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(1000..=60000).contains(&self.chat_interval_ms)
            || !(100..=60000).contains(&self.bot_interval_ms)
            || self.max_chat_interval_ms < self.chat_interval_ms
            || self.max_chat_interval_ms > 3600000
            || self.retry_margin_ms > 60000
            || !(1..=10000).contains(&self.recovery_successes)
        {
            return Err("invalid telegram pacing configuration");
        }
        Ok(())
    }
}
const LOCAL_DEVELOPMENT_CHANNEL_KEY: &str = "picfolio-channel-development-only-key";
// Also recognize previously shipped public defaults in existing configuration files.
pub fn is_development_key(key: &str) -> bool {
    let key = key.trim();
    if matches!(
        key,
        LOCAL_DEVELOPMENT_PIXIV_KEY | LOCAL_DEVELOPMENT_CHANNEL_KEY
    ) {
        return true;
    }
    let fingerprint = format!("{:x}", Sha256::digest(key.as_bytes()));
    matches!(
        fingerprint.as_str(),
        "5ff3459c114120ebf421283140b81f7125f3e9fa39def93278ca1bce48815989"
            | "c7e85df41cfa3e08054fe07f39f81e34aa23c91e5defa6aa3fc8f406a2162c9c"
    )
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct EncryptionConfig {
    #[serde(default)]
    pub key: String,
}

#[derive(Debug, Clone, Deserialize, Default)]
pub struct LegacyBrowserConfig {
    #[serde(default)]
    pub bridge: PixivConfig,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    Dev,
    Prod,
    Test,
}

pub fn load_config() -> Result<AppConfig, config::ConfigError> {
    let mut builder = Config::builder();
    builder = builder.add_source(File::with_name("config").required(false));
    builder = builder.add_source(config::Environment::with_prefix("PICFOLIO").separator("_"));

    let cfg = builder.build()?;
    let config: AppConfig = cfg.try_deserialize()?;
    config
        .events
        .validate()
        .map_err(|e| config::ConfigError::Message(e.into()))?;
    Ok(config)
}

impl AppConfig {
    pub fn channel_encryption_key(&self) -> Option<&str> {
        match &self.channel.encryption {
            Some(encryption)
                if self.env == Environment::Prod && is_development_key(&encryption.key) =>
            {
                None
            }
            Some(encryption) => Some(&encryption.key),
            None if self.env != Environment::Prod => Some(LOCAL_DEVELOPMENT_CHANNEL_KEY),
            None => None,
        }
    }
    pub fn pixiv_encryption_key(&self) -> &str {
        let configured = self.pixiv.encryption.key.trim();
        let legacy = self.browser.bridge.encryption.key.trim();
        if !legacy.is_empty() && (configured.is_empty() || is_development_key(configured)) {
            &self.browser.bridge.encryption.key
        } else {
            &self.pixiv.encryption.key
        }
    }

    pub fn storage_root(&self) -> PathBuf {
        PathBuf::from(&self.storage.root)
    }

    pub fn data_dir(&self) -> PathBuf {
        self.storage_root().join(&self.storage.data_dir)
    }

    pub fn cache_dir(&self) -> PathBuf {
        self.storage_root().join(&self.storage.cache_dir)
    }

    pub fn log_dir(&self) -> PathBuf {
        self.storage_root().join(&self.logging.dir)
    }
}

impl Display for AppConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "AppConfig {{")?;
        writeln!(f, "  env: {}", self.env)?;
        writeln!(f, "  storage:")?;
        writeln!(f, "    root: {}", self.storage.root)?;
        writeln!(f, "    data_dir: {}", self.storage.data_dir)?;
        writeln!(f, "    cache_dir: {}", self.storage.cache_dir)?;
        writeln!(f, "  logging:")?;
        writeln!(f, "    dir: {}", self.logging.dir)?;
        writeln!(
            f,
            "  pixiv: encryption_key_configured: {}",
            !self.pixiv_encryption_key().trim().is_empty()
        )?;
        writeln!(
            f,
            "    request_interval_ms: {}",
            self.pixiv.request_interval_ms
        )?;
        writeln!(
            f,
            "  channel: encryption_key_configured: {}",
            self.channel_encryption_key()
                .is_some_and(|key| key.trim().len() >= 16)
        )?;
        writeln!(f, "  jobs:")?;
        writeln!(
            f,
            "    worker_concurrency: {}",
            self.jobs.worker_concurrency
        )?;
        writeln!(f, "    batch_size: {}", self.jobs.batch_size)?;
        writeln!(f, "    max_batch_seconds: {}", self.jobs.max_batch_seconds)?;
        for (kind, config) in &self.jobs.kinds {
            writeln!(f, "    kind {}:", kind)?;
            if let Some(batch_size) = config.batch_size {
                writeln!(f, "      batch_size: {}", batch_size)?;
            }
            if let Some(seconds) = config.max_batch_seconds {
                writeln!(f, "      max_batch_seconds: {}", seconds)?;
            }
            if let Some(interval) = config.schedule_interval_seconds {
                writeln!(f, "      schedule_interval_seconds: {}", interval)?;
            }
        }
        write!(f, "}}")
    }
}

impl Display for Environment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Environment::Dev => "dev",
            Environment::Prod => "prod",
            Environment::Test => "test",
        };
        write!(f, "{}", s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> AppConfig {
        AppConfig {
            crawler: Default::default(),
            env: Environment::Test,
            storage: StorageConfig {
                root: "/tmp/picfolio-config-test".into(),
                data_dir: "media".into(),
                cache_dir: "derived".into(),
            },
            logging: LoggingConfig {
                dir: "runtime-logs".into(),
            },
            pixiv: PixivConfig {
                request_interval_ms: 3000,
                encryption: EncryptionConfig {
                    key: "test-pixiv-encryption-key".into(),
                },
            },
            channel: ChannelCredentialConfig::default(),
            browser: LegacyBrowserConfig::default(),
            jobs: JobConfig::default(),
            events: EventConfig::default(),
        }
    }

    #[test]
    fn pixiv_request_interval_defaults_and_rejects_unbounded_waits() {
        let empty: PixivConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.request_interval_ms, 3000);
        assert_eq!(PixivConfig::default().request_interval_ms, 3000);
        for value in [0, 99, 60001] {
            assert!(
                serde_json::from_value::<PixivConfig>(
                    serde_json::json!({"request_interval_ms":value})
                )
                .is_err()
            );
        }
        assert_eq!(
            serde_json::from_value::<PixivConfig>(serde_json::json!({"request_interval_ms":5000}))
                .unwrap()
                .request_interval_ms,
            5000
        );
    }

    #[test]
    fn app_config_resolves_all_storage_paths_from_the_root() {
        let config = config();
        assert_eq!(
            config.storage_root(),
            PathBuf::from("/tmp/picfolio-config-test")
        );
        assert_eq!(
            config.data_dir(),
            PathBuf::from("/tmp/picfolio-config-test/media")
        );
        assert_eq!(
            config.cache_dir(),
            PathBuf::from("/tmp/picfolio-config-test/derived")
        );
        assert_eq!(
            config.log_dir(),
            PathBuf::from("/tmp/picfolio-config-test/runtime-logs")
        );
    }

    #[test]
    fn environment_deserialization_and_display_use_lowercase_names() {
        for (raw, expected, display) in [
            ("\"dev\"", Environment::Dev, "dev"),
            ("\"prod\"", Environment::Prod, "prod"),
            ("\"test\"", Environment::Test, "test"),
        ] {
            let parsed: Environment = serde_json::from_str(raw).unwrap();
            assert_eq!(parsed, expected);
            assert_eq!(parsed.to_string(), display);
        }
        assert!(serde_json::from_str::<Environment>("\"DEV\"").is_err());

        let rendered = config().to_string();
        assert!(rendered.contains("env: test"));
        assert!(rendered.contains("root: /tmp/picfolio-config-test"));
        assert!(rendered.contains("data_dir: media"));
        assert!(rendered.contains("dir: runtime-logs"));
    }

    #[test]
    fn legacy_encryption_key_can_override_the_bundled_development_default() {
        let mut config = config();
        config.pixiv.encryption.key = LOCAL_DEVELOPMENT_PIXIV_KEY.into();
        config.browser.bridge.encryption.key = "existing-production-secret-key".into();
        assert_eq!(
            config.pixiv_encryption_key(),
            "existing-production-secret-key"
        );
        config.pixiv.encryption.key = "new-production-secret-key".into();
        assert_eq!(config.pixiv_encryption_key(), "new-production-secret-key");
    }

    #[test]
    fn telegram_pacing_defaults_and_validation() {
        let mut pacing = TelegramPacingConfig::default();
        assert_eq!(pacing.chat_interval_ms, 4000);
        assert!(pacing.validate().is_ok());
        pacing.chat_interval_ms = 999;
        assert!(pacing.validate().is_err());
        pacing.chat_interval_ms = 5000;
        pacing.max_chat_interval_ms = 4000;
        assert!(pacing.validate().is_err());
    }

    #[test]
    fn channel_key_defaults_preserve_legacy_development_and_production_behavior() {
        let mut config = config();
        assert_eq!(
            config.channel_encryption_key(),
            Some(LOCAL_DEVELOPMENT_CHANNEL_KEY)
        );
        config.env = Environment::Prod;
        assert_eq!(config.channel_encryption_key(), None);
        config.channel.encryption = Some(EncryptionConfig {
            key: "test-channel-production-key".into(),
        });
        assert_eq!(
            config.channel_encryption_key(),
            Some("test-channel-production-key")
        );
        config.channel.encryption.as_mut().unwrap().key = LOCAL_DEVELOPMENT_CHANNEL_KEY.into();
        assert_eq!(config.channel_encryption_key(), None);
        config.env = Environment::Dev;
        config.channel.encryption.as_mut().unwrap().key = "".into();
        assert_eq!(config.channel_encryption_key(), Some(""));
        assert!(
            crate::common::credential_cipher::CredentialCipher::new(
                config.channel_encryption_key().unwrap()
            )
            .is_err()
        );
    }

    #[test]
    fn channel_key_uses_the_same_file_and_environment_precedence_as_pixiv() {
        let configured = |source| -> AppConfig {
            Config::builder()
                .add_source(File::from_str(
                    r#"
                env = "prod"
                [storage]
                root = "/tmp/picfolio-config-test"
                data_dir = "media"
                cache_dir = "cache"
                [logging]
                dir = "logs"
                [pixiv.encryption]
                key = "test-pixiv-file-key"
                [channel.encryption]
                key = "test-channel-file-key"
            "#,
                    config::FileFormat::Toml,
                ))
                .add_source(
                    config::Environment::with_prefix("PICFOLIO")
                        .separator("_")
                        .source(Some(source)),
                )
                .build()
                .unwrap()
                .try_deserialize()
                .unwrap()
        };
        let file = configured(HashMap::new());
        assert_eq!(file.channel_encryption_key(), Some("test-channel-file-key"));
        let config = configured(HashMap::from([
            (
                "PICFOLIO_CHANNEL_ENCRYPTION_KEY".into(),
                "test-channel-env-key".into(),
            ),
            (
                "PICFOLIO_PIXIV_ENCRYPTION_KEY".into(),
                "test-pixiv-env-key".into(),
            ),
        ]));
        assert_eq!(
            config.channel_encryption_key(),
            Some("test-channel-env-key")
        );
        assert_eq!(config.pixiv_encryption_key(), "test-pixiv-env-key");
        assert!(!config.to_string().contains("test-channel-env-key"));
        assert!(!config.to_string().contains("test-pixiv-env-key"));
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CrawlerConfig {
    #[serde(alias = "discovery_interval_seconds")]
    pub interval_seconds: u64,
    pub discovery_accounts_per_run: usize,
    pub discovery_pages_per_account: usize,
    pub discovery_budget_seconds: u64,
    // Read old configuration without retaining a second scheduling clock.
    #[serde(rename = "download_interval_seconds", skip_serializing)]
    _legacy_download_interval_seconds: Option<u64>,
    pub download_links_per_run: usize,
    pub download_budget_seconds: u64,
    pub network_failure_threshold: usize,
    pub max_feed_pages: usize,
}
impl Default for CrawlerConfig {
    fn default() -> Self {
        Self {
            interval_seconds: 3600,
            discovery_accounts_per_run: 10,
            discovery_pages_per_account: 2,
            discovery_budget_seconds: 30,
            _legacy_download_interval_seconds: None,
            download_links_per_run: 10,
            download_budget_seconds: 30,
            network_failure_threshold: 3,
            max_feed_pages: 50,
        }
    }
}
impl CrawlerConfig {
    pub fn validate(&self) -> Result<(), String> {
        if !(60..=604800).contains(&self.interval_seconds)
            || !(1..=100).contains(&self.discovery_accounts_per_run)
            || !(1..=100).contains(&self.download_links_per_run)
            || !(2..=10).contains(&self.discovery_pages_per_account)
            || !(1..=300).contains(&self.discovery_budget_seconds)
            || !(1..=300).contains(&self.download_budget_seconds)
            || !(1..=10).contains(&self.network_failure_threshold)
            || !(2..=100).contains(&self.max_feed_pages)
        {
            return Err("Invalid crawler limits".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod crawler_config_tests {
    use super::CrawlerConfig;
    #[test]
    fn crawler_has_one_interval_and_accepts_legacy_config_without_a_download_clock() {
        let legacy: CrawlerConfig = serde_json::from_value(serde_json::json!({
            "discovery_interval_seconds":7200,"download_interval_seconds":1800
        }))
        .unwrap();
        assert_eq!(legacy.interval_seconds, 7200);
        legacy.validate().unwrap();
        let current: CrawlerConfig =
            serde_json::from_value(serde_json::json!({"interval_seconds":600})).unwrap();
        assert_eq!(current.interval_seconds, 600);
        current.validate().unwrap();
        let invalid: CrawlerConfig =
            serde_json::from_value(serde_json::json!({"interval_seconds":0})).unwrap();
        assert!(invalid.validate().is_err());
    }
}
