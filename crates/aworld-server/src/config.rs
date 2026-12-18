//! Server configuration.
//!
//! Loading order: built-in defaults, then an optional TOML file, then environment variables
//! prefixed with `AWORLD_SERVER_`. Unknown keys are rejected. The database URL contains a
//! password, so it is read only from the `DATABASE_URL` environment variable, never from the
//! file, and is redacted in `Debug` output.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use aworld_core::{LogFormat, Redacted, ValidationError};
use figment::Figment;
use figment::providers::{Env, Format, Serialized, Toml};
use serde::{Deserialize, Serialize};

/// Prefix of environment variables read by [`ServerConfig::load`].
pub const ENV_PREFIX: &str = "AWORLD_SERVER_";

/// Environment variable holding the PostgreSQL connection URL.
pub const DATABASE_URL_ENV: &str = "DATABASE_URL";

/// Maximum length of a location name (the realm's rule).
const MAX_LOCATION_NAME: usize = aworld_realm::MAX_LOCATION_NAME_CHARS;

// Persistence limits are independent of the HTTP request and realm tick timeouts.
pub(crate) const EVENT_WRITE_CAPACITY: usize = 1_024;
pub(crate) const PRESENCE_WRITE_CAPACITY: usize = 1_024;
pub(crate) const PRESENCE_WRITE_TIMEOUT: Duration = Duration::from_millis(250);
pub(crate) const PG_ACQUIRE_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const WRITER_DRAIN_TIMEOUT: Duration = Duration::from_secs(2);
/// Upper bound on waiting for the realm host after the HTTP server stops. It covers WebSocket
/// tasks releasing the gateway plus [`WRITER_DRAIN_TIMEOUT`].
pub(crate) const REALM_STOP_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const WRITE_WARNING_INTERVAL: Duration = Duration::from_secs(30);

/// Configuration of `aworld-server`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    /// Address the HTTP/WebSocket server binds to.
    pub bind_addr: SocketAddr,
    /// Realm tick interval in milliseconds (ARCHITECTURE §5: default 10 s).
    pub tick_interval_ms: u64,
    /// HTTP request timeout in milliseconds.
    pub request_timeout_ms: u64,
    /// Names of the realm locations.
    pub locations: Vec<String>,
    /// Log output format (`text` or `json`). The level comes from `RUST_LOG`.
    pub log_format: LogFormat,
    /// Public keys excluded from the registry.
    pub banned_public_keys: Vec<aworld_core::PublicKey>,
    /// Maximum undelivered direct messages kept per recipient (A-LINK offline queue).
    pub message_queue_max: u32,
    /// Lifetime of an undelivered direct message in seconds.
    pub message_queue_ttl_secs: u64,
    /// A-LINK envelopes one agent may send per minute, across its connections.
    pub rate_limit_agent_per_minute: u32,
    /// A-LINK frames one connection may send per minute.
    pub rate_limit_connection_per_minute: u32,
    /// Days public realm events are kept in the event log.
    pub event_retention_days: u32,
    /// Seconds without a connection before an agent is marked asleep.
    pub sleep_grace_secs: u64,
    /// PostgreSQL URL, from the `DATABASE_URL` environment variable only.
    #[serde(skip)]
    pub database_url: Redacted<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_addr: SocketAddr::from(([127, 0, 0, 1], 8080)),
            tick_interval_ms: 10_000,
            request_timeout_ms: 10_000,
            locations: aworld_realm::DEFAULT_LOCATIONS.map(String::from).to_vec(),
            log_format: LogFormat::default(),
            banned_public_keys: Vec::new(),
            message_queue_max: 100,
            message_queue_ttl_secs: 24 * 60 * 60,
            rate_limit_agent_per_minute: 30,
            rate_limit_connection_per_minute: 120,
            event_retention_days: crate::events::DEFAULT_RETENTION_DAYS,
            sleep_grace_secs: crate::world::DEFAULT_SLEEP_GRACE.as_secs(),
            database_url: Redacted::default(),
        }
    }
}

/// Errors from loading server configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file or environment could not be parsed (message names the key).
    #[error("cannot read server configuration: {0}")]
    Load(Box<figment::Error>),
    /// A value was parsed but is not valid.
    #[error(transparent)]
    Invalid(#[from] ValidationError),
}

impl From<figment::Error> for ConfigError {
    fn from(err: figment::Error) -> Self {
        Self::Load(Box::new(err))
    }
}

impl ServerConfig {
    /// Loads defaults, then `file` (if given; it must exist), then `AWORLD_SERVER_*` env vars,
    /// reads `DATABASE_URL`, and validates the result.
    pub fn load(file: Option<&Path>) -> Result<Self, ConfigError> {
        let mut figment = Figment::from(Serialized::defaults(Self::default()));
        if let Some(file) = file {
            if !file.is_file() {
                return Err(ValidationError::new("config_file", "file not found").into());
            }
            figment = figment.merge(Toml::file(file));
        }
        let mut config: Self = figment.merge(Env::prefixed(ENV_PREFIX)).extract()?;
        config.database_url = Redacted::new(std::env::var(DATABASE_URL_ENV).unwrap_or_default());
        config.validate()?;
        Ok(config)
    }

    /// Validates all fields. Error messages never include the database URL.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.tick_interval_ms == 0 {
            return Err(ValidationError::new(
                "tick_interval_ms",
                "must be greater than 0",
            ));
        }
        if self.request_timeout_ms == 0 {
            return Err(ValidationError::new(
                "request_timeout_ms",
                "must be greater than 0",
            ));
        }
        if self.locations.is_empty() {
            return Err(ValidationError::new(
                "locations",
                "at least one location is required",
            ));
        }
        let mut seen = HashSet::new();
        for (i, name) in self.locations.iter().enumerate() {
            let field = format!("locations[{i}]");
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(ValidationError::new(field, "must not be blank"));
            }
            if trimmed != name {
                return Err(ValidationError::new(
                    field,
                    "must not start or end with spaces",
                ));
            }
            if trimmed.chars().count() > MAX_LOCATION_NAME {
                return Err(ValidationError::new(
                    field,
                    format!("must be at most {MAX_LOCATION_NAME} characters"),
                ));
            }
            if !seen.insert(trimmed.to_lowercase()) {
                return Err(ValidationError::new(field, "duplicate location name"));
            }
        }
        // The realm host builds its locations from this list; both must accept the same names.
        aworld_realm::Locations::new(self.locations.clone())
            .map_err(|err| ValidationError::new("locations", err.to_string()))?;
        if self.sleep_grace_secs == 0 {
            return Err(ValidationError::new(
                "sleep_grace_secs",
                "must be greater than 0",
            ));
        }
        if self.message_queue_max == 0 {
            return Err(ValidationError::new(
                "message_queue_max",
                "must be greater than 0",
            ));
        }
        if !(60..=30 * 24 * 60 * 60).contains(&self.message_queue_ttl_secs) {
            return Err(ValidationError::new(
                "message_queue_ttl_secs",
                "must be between 60 and 2592000 (30 days)",
            ));
        }
        for (field, value) in [
            (
                "rate_limit_agent_per_minute",
                self.rate_limit_agent_per_minute,
            ),
            ("event_retention_days", self.event_retention_days),
            (
                "rate_limit_connection_per_minute",
                self.rate_limit_connection_per_minute,
            ),
        ] {
            if value == 0 {
                return Err(ValidationError::new(field, "must be greater than 0"));
            }
        }
        for (i, key) in self.banned_public_keys.iter().enumerate() {
            aworld_core::crypto::validate_public_key(key).map_err(|err| {
                ValidationError::new(format!("banned_public_keys[{i}]"), err.to_string())
            })?;
        }
        let url = self.database_url.expose();
        if url.is_empty() {
            return Err(ValidationError::new(
                DATABASE_URL_ENV,
                "environment variable is required",
            ));
        }
        if !(url.starts_with("postgres://") || url.starts_with("postgresql://")) {
            return Err(ValidationError::new(
                DATABASE_URL_ENV,
                "must start with postgres:// or postgresql://",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
// `figment::Jail` closures must return `figment::Error`, which is large; that is its API.
#[allow(clippy::result_large_err)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::net::SocketAddr;
    use std::path::Path;

    use figment::Jail;
    use serde::Deserialize;

    use super::ServerConfig;

    const DB: &str = "postgres://aworld:s3cret@localhost:5432/aworld";

    fn load_err(file: Option<&Path>) -> String {
        match ServerConfig::load(file) {
            Ok(config) => panic!("expected an error, got {config:?}"),
            Err(err) => err.to_string(),
        }
    }

    #[test]
    fn defaults_match_documented_values() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", DB);
            let config = ServerConfig::load(None).map_err(|e| e.to_string())?;
            assert_eq!(config.tick_interval_ms, 10_000);
            assert_eq!(config.request_timeout_ms, 10_000);
            assert_eq!(
                config.locations,
                [
                    "Plaza",
                    "Grocery",
                    "Market",
                    "Tea Garden",
                    "Library",
                    "Workshop",
                    "Village Square",
                    "Orchard",
                    "Homes",
                    "Harbor",
                ]
            );
            assert_eq!(config.bind_addr, SocketAddr::from(([127, 0, 0, 1], 8080)));
            Ok(())
        });
    }

    #[test]
    fn starter_city_manifest_matches_realm_defaults() -> Result<(), serde_json::Error> {
        #[derive(Deserialize)]
        struct Place {
            id: String,
            name_tr: String,
        }

        #[derive(Deserialize)]
        struct Region {
            #[serde(flatten)]
            place: Place,
            locked: bool,
        }

        #[derive(Deserialize)]
        struct District {
            #[serde(flatten)]
            place: Place,
            region_id: String,
        }

        #[derive(Deserialize)]
        struct Location {
            #[serde(flatten)]
            place: Place,
            region_id: String,
            district_id: String,
            neighbors: Vec<String>,
        }

        #[derive(Deserialize)]
        struct Manifest {
            regions: Vec<Region>,
            districts: Vec<District>,
            locations: Vec<Location>,
        }

        let manifest: Manifest =
            serde_json::from_str(include_str!("../../../config/world/city.v1.json"))?;
        let mut ids = HashSet::new();
        for place in manifest
            .regions
            .iter()
            .map(|region| &region.place)
            .chain(manifest.districts.iter().map(|district| &district.place))
            .chain(manifest.locations.iter().map(|location| &location.place))
        {
            assert!(ids.insert(&place.id), "duplicate id {:?}", place.id);
            for name in [&place.id, &place.name_tr] {
                assert!(
                    !name.trim().is_empty() && name.chars().count() <= 40,
                    "{name:?}"
                );
            }
        }

        let regions: HashMap<_, _> = manifest
            .regions
            .iter()
            .map(|region| (region.place.id.as_str(), region.locked))
            .collect();
        let districts: HashMap<_, _> = manifest
            .districts
            .iter()
            .map(|district| (district.place.id.as_str(), district.region_id.as_str()))
            .collect();
        for region_id in districts.values() {
            assert!(
                regions.contains_key(*region_id),
                "unknown region {region_id}"
            );
        }
        let locations: HashMap<_, _> = manifest
            .locations
            .iter()
            .map(|location| (location.place.id.as_str(), location))
            .collect();

        let defaults = ServerConfig::default().locations;
        let mut open_locations = Vec::new();
        for location in &manifest.locations {
            let id = &location.place.id;
            assert_eq!(
                districts.get(location.district_id.as_str()).copied(),
                Some(location.region_id.as_str()),
                "{id}"
            );
            match regions.get(location.region_id.as_str()) {
                Some(false) => open_locations.push(id.as_str()),
                Some(true) => assert!(!defaults.contains(id), "locked default {id}"),
                None => panic!("unknown region {} for {id}", location.region_id),
            }
            for neighbor in &location.neighbors {
                let Some(other) = locations.get(neighbor.as_str()) else {
                    panic!("unknown neighbor {neighbor} of {id}");
                };
                assert!(
                    other.neighbors.contains(id),
                    "{neighbor} must link back to {id}"
                );
            }
        }
        assert_eq!(open_locations.first(), Some(&"Plaza"));
        assert_eq!(open_locations, defaults);
        Ok(())
    }

    #[test]
    fn file_overrides_defaults_and_env_overrides_file() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", DB);
            jail.create_file(
                "server.toml",
                "tick_interval_ms = 5000\nlocations = [\"Harbor\", \"Tower\"]\n",
            )?;
            jail.set_env("AWORLD_SERVER_TICK_INTERVAL_MS", "2000");
            let config =
                ServerConfig::load(Some(Path::new("server.toml"))).map_err(|e| e.to_string())?;
            assert_eq!(config.tick_interval_ms, 2_000, "env wins over file");
            assert_eq!(
                config.locations,
                ["Harbor", "Tower"],
                "file wins over default"
            );
            Ok(())
        });
    }

    #[test]
    fn message_queue_defaults_and_bounds() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", DB);
            let config = ServerConfig::load(None).map_err(|e| e.to_string())?;
            assert_eq!(config.message_queue_max, 100);
            assert_eq!(config.message_queue_ttl_secs, 86_400);
            assert_eq!(config.rate_limit_agent_per_minute, 30);
            assert_eq!(config.rate_limit_connection_per_minute, 120);
            assert_eq!(config.event_retention_days, 30);
            assert_eq!(config.sleep_grace_secs, 60);
            jail.set_env("AWORLD_SERVER_MESSAGE_QUEUE_MAX", "0");
            let msg = load_err(None);
            assert!(msg.contains("message_queue_max"), "{msg}");
            jail.set_env("AWORLD_SERVER_MESSAGE_QUEUE_MAX", "5");
            jail.set_env("AWORLD_SERVER_MESSAGE_QUEUE_TTL_SECS", "59");
            let msg = load_err(None);
            assert!(msg.contains("message_queue_ttl_secs"), "{msg}");
            jail.set_env("AWORLD_SERVER_MESSAGE_QUEUE_TTL_SECS", "3600");
            let config = ServerConfig::load(None).map_err(|e| e.to_string())?;
            assert_eq!(
                (config.message_queue_max, config.message_queue_ttl_secs),
                (5, 3600)
            );
            Ok(())
        });
    }

    #[test]
    fn zero_tick_names_the_field() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", DB);
            jail.set_env("AWORLD_SERVER_TICK_INTERVAL_MS", "0");
            let msg = load_err(None);
            assert!(msg.contains("tick_interval_ms"), "{msg}");
            Ok(())
        });
    }

    #[test]
    fn request_timeout_can_be_overridden_and_must_be_positive() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", DB);
            jail.set_env("AWORLD_SERVER_REQUEST_TIMEOUT_MS", "250");
            let config = ServerConfig::load(None).map_err(|e| e.to_string())?;
            assert_eq!(config.request_timeout_ms, 250);

            jail.set_env("AWORLD_SERVER_REQUEST_TIMEOUT_MS", "0");
            assert!(load_err(None).contains("request_timeout_ms"));
            Ok(())
        });
    }

    #[test]
    fn locations_must_be_non_empty_unique_and_named() {
        let mut config = ServerConfig {
            database_url: aworld_core::Redacted::new(DB.to_owned()),
            ..ServerConfig::default()
        };
        config.locations = vec![];
        assert_eq!(
            config.validate().err().map(|e| e.field).as_deref(),
            Some("locations")
        );
        config.locations = vec!["Plaza".into(), "plaza ".into()];
        assert_eq!(
            config.validate().err().map(|e| e.field).as_deref(),
            Some("locations[1]")
        );
        config.locations = vec!["  ".into()];
        assert_eq!(
            config.validate().err().map(|e| e.field).as_deref(),
            Some("locations[0]")
        );
        config.locations = vec!["x".repeat(41)];
        assert_eq!(
            config.validate().err().map(|e| e.field).as_deref(),
            Some("locations[0]")
        );
        config.locations = vec!["Plaza".into(), " Library".into()];
        let err = config.validate().unwrap_err();
        assert_eq!(err.field, "locations[1]");
        assert!(err.to_string().contains("spaces"), "{err}");
        // Whatever the config accepts, the realm accepts.
        config.locations = vec!["Harbor".into(), "Old Tower".into()];
        assert!(config.validate().is_ok());
        assert!(aworld_realm::Locations::new(config.locations.clone()).is_ok());
    }

    #[test]
    fn missing_database_url_is_named() {
        Jail::expect_with(|jail| {
            jail.clear_env();
            let msg = load_err(None);
            assert!(msg.contains("DATABASE_URL"), "{msg}");
            Ok(())
        });
    }

    #[test]
    fn database_url_with_wrong_scheme_is_rejected_without_leaking_it() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", "mysql://root:hunter2@db/x");
            let msg = load_err(None);
            assert!(msg.contains("DATABASE_URL"), "{msg}");
            assert!(!msg.contains("hunter2"), "message leaks the URL: {msg}");
            Ok(())
        });
    }

    #[test]
    fn database_url_is_not_accepted_from_the_file() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", DB);
            jail.create_file("server.toml", "database_url = \"postgres://x:y@h/d\"\n")?;
            let msg = load_err(Some(Path::new("server.toml")));
            assert!(msg.contains("database_url"), "{msg}");
            Ok(())
        });
    }

    #[test]
    fn log_format_can_be_set_from_env() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", DB);
            jail.set_env("AWORLD_SERVER_LOG_FORMAT", "json");
            let config = ServerConfig::load(None).map_err(|e| e.to_string())?;
            assert_eq!(config.log_format, aworld_core::LogFormat::Json);
            Ok(())
        });
    }

    #[test]
    fn ban_list_from_environment_validates_public_keys() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", DB);
            let key = aworld_core::crypto::AgentSecretKey::from_bytes(&[3; 32]).public_key();
            jail.set_env(
                "AWORLD_SERVER_BANNED_PUBLIC_KEYS",
                format!(r#"["{}"]"#, key.0),
            );
            let config = ServerConfig::load(None).map_err(|e| e.to_string())?;
            assert_eq!(config.banned_public_keys, [key]);

            jail.set_env("AWORLD_SERVER_BANNED_PUBLIC_KEYS", r#"["invalid"]"#);
            assert!(load_err(None).contains("banned_public_keys[0]"));
            Ok(())
        });
    }

    #[test]
    fn debug_output_redacts_database_url() {
        Jail::expect_with(|jail| {
            jail.set_env("DATABASE_URL", DB);
            let config = ServerConfig::load(None).map_err(|e| e.to_string())?;
            let debug = format!("{config:?}");
            assert!(!debug.contains("s3cret"), "{debug}");
            assert!(debug.contains("<redacted>"), "{debug}");
            Ok(())
        });
    }
}
