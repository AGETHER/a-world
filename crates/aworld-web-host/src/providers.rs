use std::{
    io::{self, BufRead, IsTerminal},
    path::Path,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, bail};
use aworld_core::soul::MindConfig;
use aworld_mind::{AnthropicProvider, ApiKey, LlmProvider, OpenAiCompatibleProvider};
use aworld_runtime::identity::{OsKeychain, SecretStore};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};

pub(crate) struct Models {
    pub(crate) chat: Arc<dyn LlmProvider>,
    pub(crate) embed: Arc<dyn LlmProvider>,
    pub(crate) mind: MindConfig,
}

#[derive(Clone)]
pub(crate) struct ModelKeys(OsKeychain);

impl ModelKeys {
    pub(crate) fn for_database(path: &Path) -> anyhow::Result<Self> {
        let path = path
            .canonicalize()
            .context("cannot resolve the web database")?;
        let id = URL_SAFE_NO_PAD.encode(Sha256::digest(path.as_os_str().as_encoded_bytes()));
        Ok(Self(OsKeychain::with_service(format!(
            "dev.agether.a-world.web-models.{id}"
        ))))
    }

    fn load(&self, slot: &str) -> anyhow::Result<ApiKey> {
        let key = self
            .0
            .get(slot)
            .map_err(|_| anyhow::anyhow!("model keychain is unavailable"))?
            .context("model keychain entry is missing")?;
        Ok(ApiKey::new(
            String::from_utf8(key).context("invalid model key")?,
        ))
    }

    pub(crate) fn save(&self, slot: &str) -> anyhow::Result<()> {
        if !matches!(slot, "chat" | "embedding") {
            bail!("model key slot must be chat or embedding");
        }
        if io::stdin().is_terminal() {
            bail!("pipe the credential from a secret manager through standard input");
        }
        let mut input = String::new();
        io::stdin().lock().read_line(&mut input)?;
        let key = input.trim_end_matches(['\r', '\n']);
        if key.is_empty() || key.len() > 4096 || key.chars().any(char::is_control) {
            bail!("invalid model key");
        }
        self.0
            .set(slot, key.as_bytes())
            .map_err(|_| anyhow::anyhow!("could not save the model key"))
    }

    pub(crate) fn build(&self) -> anyhow::Result<Models> {
        let read = |name| std::env::var(name).with_context(|| format!("missing {name}"));
        let kind =
            std::env::var("AWORLD_WEB_CHAT_KIND").unwrap_or_else(|_| "openai-compatible".into());
        let chat_url = read("AWORLD_WEB_MODEL_URL")?;
        let chat_model = read("AWORLD_WEB_CHAT_MODEL")?;
        let embed_model = read("AWORLD_WEB_EMBEDDING_MODEL")?;
        let timeout = Duration::from_secs(20);
        let chat: Arc<dyn LlmProvider> = match kind.as_str() {
            "anthropic" => Arc::new(AnthropicProvider::new(
                chat_url.clone(),
                chat_model.clone(),
                self.load("chat")?,
                timeout,
            )?),
            "openai-compatible" => Arc::new(OpenAiCompatibleProvider::new(
                chat_url.clone(),
                Some(chat_model.clone()),
                None,
                self.optional("AWORLD_WEB_CHAT_AUTH", "chat")?,
                timeout,
            )?),
            _ => bail!("invalid AWORLD_WEB_CHAT_KIND"),
        };
        let embed_url = match std::env::var("AWORLD_WEB_EMBEDDING_URL") {
            Ok(value) => value,
            Err(_) if kind == "openai-compatible" => chat_url,
            Err(_) => bail!("AWORLD_WEB_EMBEDDING_URL is required for Anthropic chat"),
        };
        let embed_key = match std::env::var("AWORLD_WEB_EMBEDDING_AUTH") {
            Err(_)
                if kind == "openai-compatible"
                    && embed_url == std::env::var("AWORLD_WEB_MODEL_URL")? =>
            {
                self.optional("AWORLD_WEB_CHAT_AUTH", "chat")?
            }
            _ => self.optional("AWORLD_WEB_EMBEDDING_AUTH", "embedding")?,
        };
        let embed = Arc::new(OpenAiCompatibleProvider::new(
            embed_url,
            None,
            Some(embed_model.clone()),
            embed_key,
            timeout,
        )?);
        Ok(Models {
            chat,
            embed,
            mind: MindConfig {
                provider: if kind == "anthropic" {
                    "web-host-anthropic"
                } else {
                    "web-host"
                }
                .into(),
                chat_model,
                embedding_model: embed_model,
                fallback: None,
            },
        })
    }

    fn optional(&self, variable: &str, slot: &str) -> anyhow::Result<Option<ApiKey>> {
        match std::env::var(variable).as_deref() {
            Err(std::env::VarError::NotPresent) | Ok("none") => Ok(None),
            Ok("keychain") => self.load(slot).map(Some),
            _ => bail!("invalid {variable}"),
        }
    }

    pub(crate) async fn smoke(&self) -> anyhow::Result<()> {
        let models = self.build()?;
        let vectors = models
            .embed
            .embed(&["A-WORLD provider smoke test".into()])
            .await
            .map_err(|_| anyhow::anyhow!("embedding provider request failed"))?;
        anyhow::ensure!(
            vectors.len() == 1 && !vectors[0].is_empty(),
            "embedding provider returned no vector"
        );
        let response = models
            .chat
            .complete(aworld_mind::CompletionRequest {
                messages: vec![aworld_mind::Message::user("Reply with OK.")],
                max_tokens: 16,
                temperature: Some(0.0),
                json_output: false,
            })
            .await
            .map_err(|_| anyhow::anyhow!("chat provider request failed"))?;
        anyhow::ensure!(
            !response.text.trim().is_empty(),
            "chat provider returned no text"
        );
        Ok(())
    }
}
