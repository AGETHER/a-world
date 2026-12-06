//! Runtime configuration.
//!
//! Loading order: built-in defaults, then an optional TOML file, then environment variables
//! prefixed with `AWORLD_RUNTIME_` (nested keys use `__`, e.g.
//! `AWORLD_RUNTIME_BUDGETS__CALLS_PER_HOUR=60`). Unknown keys are rejected so typos fail
//! loudly. Secrets (API keys, private keys) are never part of this configuration: they live in
//! the OS keychain (docs/SECURITY.md).

use std::path::{Path, PathBuf};

use aworld_core::ValidationError;
use figment::Figment;
use figment::providers::{Env, Format, Serialized, Toml};
use serde::{Deserialize, Serialize};

/// Prefix of environment variables read by [`RuntimeConfig::load`].
pub const ENV_PREFIX: &str = "AWORLD_RUNTIME_";

/// Per-agent default budgets (docs/PRODUCT_SPEC.md "Agent limits").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Budgets {
    /// Maximum chat LLM calls per agent per hour.
    pub calls_per_hour: u32,
    /// Maximum output tokens per agent step.
    pub max_output_tokens_per_step: u32,
    /// Maximum context tokens per agent step.
    pub max_context_tokens: u32,
}

impl Default for Budgets {
    fn default() -> Self {
        Self {
            calls_per_hour: 120,
            max_output_tokens_per_step: 2_000,
            max_context_tokens: 8_000,
        }
    }
}

impl Budgets {
    /// Checks that all budgets are positive and output fits in the context budget.
    pub fn validate(&self) -> Result<(), ValidationError> {
        for (field, value) in [
            ("budgets.calls_per_hour", self.calls_per_hour),
            (
                "budgets.max_output_tokens_per_step",
                self.max_output_tokens_per_step,
            ),
            ("budgets.max_context_tokens", self.max_context_tokens),
        ] {
            if value == 0 {
                return Err(ValidationError::new(field, "must be greater than 0"));
            }
        }
        if self.max_output_tokens_per_step > self.max_context_tokens {
            return Err(ValidationError::new(
                "budgets.max_output_tokens_per_step",
                "must not exceed budgets.max_context_tokens",
            ));
        }
        Ok(())
    }
}

/// Optional user-entered price per 1,000 tokens for cost estimation (MVP-18).
///
/// A-WORLD ships with no built-in model price list: users enter prices explicitly in
/// configuration when they want cost estimates in usage summaries.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenPricing {
    /// Price per 1,000 input tokens (must be finite and `>= 0.0`).
    pub input_per_1k: f64,
    /// Price per 1,000 output tokens (must be finite and `>= 0.0`).
    pub output_per_1k: f64,
}

impl TokenPricing {
    /// Checks that both token prices are finite and non-negative.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if !self.input_per_1k.is_finite() || self.input_per_1k < 0.0 {
            return Err(ValidationError::new(
                "token_pricing.input_per_1k",
                "must be finite and >= 0",
            ));
        }
        if !self.output_per_1k.is_finite() || self.output_per_1k < 0.0 {
            return Err(ValidationError::new(
                "token_pricing.output_per_1k",
                "must be finite and >= 0",
            ));
        }
        Ok(())
    }

    /// Estimates cost for the given input and output token counts.
    pub fn estimate_cost(&self, input_tokens: u64, output_tokens: u64) -> f64 {
        (input_tokens as f64 / 1_000.0) * self.input_per_1k
            + (output_tokens as f64 / 1_000.0) * self.output_per_1k
    }
}

/// Configuration of the agent runtime.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeConfig {
    /// Directory for the local SQLite store. The desktop app sets this to the OS app-data
    /// directory (MVP-32); the default is a development value relative to the working directory.
    pub data_dir: PathBuf,
    /// WebSocket URL of the shared realm server.
    pub realm_url: String,
    /// Run agents in the local offline sandbox instead of the shared server.
    pub sandbox: bool,
    /// Maximum number of local agents with a soul, including retired agents.
    pub max_agents: u32,
    /// Automatically resume agents that were Awake when the app stopped.
    pub resume_awake_on_startup: bool,
    /// Default budgets for new agents.
    pub budgets: Budgets,
    /// Optional user-entered per-1k token pricing for usage summary cost estimates.
    pub token_pricing: Option<TokenPricing>,
    /// Days local message history is kept (ROADMAP D15).
    pub message_retention_days: u32,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            data_dir: PathBuf::from("aworld-data"),
            realm_url: "ws://127.0.0.1:8080/link".to_owned(),
            sandbox: false,
            max_agents: 3,
            resume_awake_on_startup: true,
            budgets: Budgets::default(),
            token_pricing: None,
            message_retention_days: crate::message_history::DEFAULT_MESSAGE_RETENTION_DAYS,
        }
    }
}

/// Errors from loading runtime configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file or environment could not be parsed (message names the key).
    #[error("cannot read runtime configuration: {0}")]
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

impl RuntimeConfig {
    /// Loads defaults, then `file` (if given; it must exist), then `AWORLD_RUNTIME_*` env vars,
    /// and validates the result.
    pub fn load(file: Option<&Path>) -> Result<Self, ConfigError> {
        let mut figment = Figment::from(Serialized::defaults(Self::default()));
        if let Some(file) = file {
            if !file.is_file() {
                return Err(ValidationError::new("config_file", "file not found").into());
            }
            figment = figment.merge(Toml::file(file));
        }
        let config: Self = figment
            .merge(Env::prefixed(ENV_PREFIX).split("__"))
            .extract()?;
        config.validate()?;
        Ok(config)
    }

    /// Validates all fields.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.data_dir.as_os_str().is_empty() {
            return Err(ValidationError::new("data_dir", "must not be empty"));
        }
        if !(self.realm_url.starts_with("ws://") || self.realm_url.starts_with("wss://")) {
            return Err(ValidationError::new(
                "realm_url",
                "must start with ws:// or wss://",
            ));
        }
        if self.max_agents == 0 {
            return Err(ValidationError::new("max_agents", "must be greater than 0"));
        }
        if self.message_retention_days == 0 {
            return Err(ValidationError::new(
                "message_retention_days",
                "must be greater than 0",
            ));
        }
        self.budgets.validate()?;
        if let Some(pricing) = &self.token_pricing {
            pricing.validate()?;
        }
        Ok(())
    }
}

#[cfg(test)]
// `figment::Jail` closures must return `figment::Error`, which is large; that is its API.
#[allow(clippy::result_large_err)]
mod tests {
    use std::path::{Path, PathBuf};

    use figment::Jail;

    use super::{Budgets, ConfigError, RuntimeConfig, TokenPricing};

    fn load_err(file: Option<&Path>) -> String {
        match RuntimeConfig::load(file) {
            Ok(config) => panic!("expected an error, got {config:?}"),
            Err(err) => err.to_string(),
        }
    }

    #[test]
    fn defaults_match_documented_values() {
        let config = RuntimeConfig::default();
        assert_eq!(config.budgets.calls_per_hour, 120);
        assert_eq!(config.budgets.max_output_tokens_per_step, 2_000);
        assert_eq!(config.budgets.max_context_tokens, 8_000);
        assert!(!config.sandbox);
        assert!(config.resume_awake_on_startup);
        assert!(config.token_pricing.is_none());
        assert_eq!(config.message_retention_days, 30);
        assert!(config.validate().is_ok());
        let zero = RuntimeConfig {
            message_retention_days: 0,
            ..RuntimeConfig::default()
        };
        assert!(
            zero.validate()
                .unwrap_err()
                .to_string()
                .contains("message_retention_days")
        );
    }

    #[test]
    fn load_without_file_or_env_returns_defaults() {
        Jail::expect_with(|_jail| {
            assert_eq!(
                RuntimeConfig::load(None).map_err(|e| e.to_string())?,
                RuntimeConfig::default()
            );
            Ok(())
        });
    }

    #[test]
    fn file_overrides_defaults_and_env_overrides_file() {
        Jail::expect_with(|jail| {
            jail.create_file(
                "runtime.toml",
                "sandbox = true\nrealm_url = \"wss://realm.example\"\n[budgets]\ncalls_per_hour = 60\n",
            )?;
            jail.set_env("AWORLD_RUNTIME_REALM_URL", "ws://localhost:9000/ws");
            jail.set_env("AWORLD_RUNTIME_MAX_AGENTS", "2");
            jail.set_env("AWORLD_RUNTIME_RESUME_AWAKE_ON_STARTUP", "false");
            jail.set_env("AWORLD_RUNTIME_BUDGETS__CALLS_PER_HOUR", "30");

            let config =
                RuntimeConfig::load(Some(Path::new("runtime.toml"))).map_err(|e| e.to_string())?;
            assert!(config.sandbox, "file value wins over default");
            assert_eq!(config.max_agents, 2);
            assert!(!config.resume_awake_on_startup);
            assert_eq!(
                config.realm_url, "ws://localhost:9000/ws",
                "env wins over file"
            );
            assert_eq!(
                config.budgets.calls_per_hour, 30,
                "nested env wins over file"
            );
            assert_eq!(
                config.budgets.max_context_tokens, 8_000,
                "untouched value keeps default"
            );
            assert_eq!(config.data_dir, PathBuf::from("aworld-data"));
            Ok(())
        });
    }

    #[test]
    fn zero_budget_names_the_field() {
        Jail::expect_with(|jail| {
            jail.set_env("AWORLD_RUNTIME_BUDGETS__CALLS_PER_HOUR", "0");
            let msg = load_err(None);
            assert!(msg.contains("budgets.calls_per_hour"), "{msg}");
            Ok(())
        });
    }

    #[test]
    fn output_budget_cannot_exceed_context_budget() {
        let budgets = Budgets {
            max_output_tokens_per_step: 9_000,
            ..Budgets::default()
        };
        let err = budgets.validate().err().map(|e| e.field);
        assert_eq!(err.as_deref(), Some("budgets.max_output_tokens_per_step"));
    }

    #[test]
    fn realm_url_must_be_websocket() {
        Jail::expect_with(|jail| {
            jail.set_env("AWORLD_RUNTIME_REALM_URL", "http://example.com");
            let msg = load_err(None);
            assert!(msg.contains("realm_url"), "{msg}");
            Ok(())
        });
    }

    #[test]
    fn unknown_key_is_rejected_and_named() {
        Jail::expect_with(|jail| {
            jail.create_file("runtime.toml", "sandboxx = true\n")?;
            let msg = load_err(Some(Path::new("runtime.toml")));
            assert!(msg.contains("sandboxx"), "{msg}");
            Ok(())
        });
    }

    #[test]
    fn wrong_type_is_rejected_and_named() {
        Jail::expect_with(|jail| {
            jail.set_env("AWORLD_RUNTIME_BUDGETS__CALLS_PER_HOUR", "lots");
            let msg = load_err(None);
            assert!(msg.to_lowercase().contains("calls_per_hour"), "{msg}");
            Ok(())
        });
    }

    #[test]
    fn missing_explicit_file_is_an_error() {
        Jail::expect_with(|_jail| {
            let err = RuntimeConfig::load(Some(Path::new("nope.toml")));
            assert!(matches!(err, Err(ConfigError::Invalid(e)) if e.field == "config_file"));
            Ok(())
        });
    }

    #[test]
    fn token_pricing_loads_from_toml_and_env_and_validates() {
        Jail::expect_with(|jail| {
            jail.create_file(
                "runtime.toml",
                "[token_pricing]\ninput_per_1k = 0.0015\noutput_per_1k = 0.002\n",
            )?;
            let config =
                RuntimeConfig::load(Some(Path::new("runtime.toml"))).map_err(|e| e.to_string())?;
            assert_eq!(
                config.token_pricing,
                Some(TokenPricing {
                    input_per_1k: 0.0015,
                    output_per_1k: 0.002,
                })
            );

            jail.set_env("AWORLD_RUNTIME_TOKEN_PRICING__OUTPUT_PER_1K", "0.006");
            let overridden =
                RuntimeConfig::load(Some(Path::new("runtime.toml"))).map_err(|e| e.to_string())?;
            assert_eq!(
                overridden.token_pricing,
                Some(TokenPricing {
                    input_per_1k: 0.0015,
                    output_per_1k: 0.006,
                })
            );
            Ok(())
        });
    }

    #[test]
    fn token_pricing_rejects_negative_and_non_finite_values() {
        for bad in [
            TokenPricing {
                input_per_1k: -0.001,
                output_per_1k: 0.002,
            },
            TokenPricing {
                input_per_1k: f64::NAN,
                output_per_1k: 0.002,
            },
            TokenPricing {
                input_per_1k: f64::INFINITY,
                output_per_1k: 0.002,
            },
        ] {
            let err = bad.validate().err().map(|e| e.field);
            assert_eq!(err.as_deref(), Some("token_pricing.input_per_1k"));
        }
        let bad_out = TokenPricing {
            input_per_1k: 0.0,
            output_per_1k: -1.0,
        };
        assert_eq!(
            bad_out.validate().err().map(|e| e.field).as_deref(),
            Some("token_pricing.output_per_1k")
        );
    }

    #[test]
    fn token_pricing_estimate_cost_math_is_exact() {
        let pricing = TokenPricing {
            input_per_1k: 0.0015,
            output_per_1k: 0.006,
        };
        assert!(pricing.validate().is_ok());
        let cost = pricing.estimate_cost(2_500, 1_250);
        let expected = 2.5 * 0.0015 + 1.25 * 0.006; // 0.00375 + 0.0075 = 0.01125
        assert!(
            (cost - expected).abs() < 1e-12,
            "got {cost}, expected {expected}"
        );

        let free = TokenPricing {
            input_per_1k: 0.0,
            output_per_1k: 0.0,
        };
        assert!(free.validate().is_ok());
        assert_eq!(free.estimate_cost(10_000, 5_000), 0.0);
    }
}
