use aworld_core::soul::FallbackMind;
use aworld_mind::FallbackProviderConfig;

use crate::budget::CallReservation;
use sqlx::Row;

use super::*;

const BACKOFF_SECONDS: [u64; 3] = [2, 4, 8];

/// Future returned by the loop's provider retry sleeper.
pub type SleepFuture = Pin<Box<dyn Future<Output = ()> + Send>>;

pub(super) struct ConfiguredFallback {
    label: String,
    config: FallbackProviderConfig,
    provider: Arc<dyn LlmProvider>,
}

#[derive(Clone, Copy)]
pub(super) struct FallbackSession {
    primary_error: ProviderError,
    last_primary_attempt: OffsetDateTime,
}

pub(super) struct ChatRun {
    pub(super) session: Option<FallbackSession>,
    pub(super) calls: u32,
    pub(super) provider: String,
}

impl ChatRun {
    pub(super) fn new(session: Option<FallbackSession>) -> Self {
        Self {
            session,
            calls: 0,
            provider: "none".to_owned(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct ProviderFailure {
    pub(super) error: ProviderError,
    pub(super) primary_error: Option<ProviderError>,
}

impl From<ProviderError> for ProviderFailure {
    fn from(error: ProviderError) -> Self {
        Self {
            error,
            primary_error: None,
        }
    }
}

impl ProviderFailure {
    pub(super) fn trace_result(self) -> StepResult {
        match self.primary_error {
            Some(primary_error) => StepResult::FallbackProviderError {
                primary_error,
                fallback_error: self.error,
            },
            None => StepResult::ProviderError { error: self.error },
        }
    }

    pub(super) fn reason(self) -> String {
        match self.primary_error {
            Some(primary) => format!(
                "provider_failure: primary: {primary}; fallback: {}",
                self.error
            ),
            None => format!("provider_failure: {}", self.error),
        }
    }
}

pub(super) enum ChatAttempt {
    Completed(Completion),
    Failed(ProviderFailure),
    BudgetDenied {
        calls_used: u32,
        calls_limit: u32,
        at: OffsetDateTime,
    },
}

impl Store {
    /// Records an explicit owner approval for the already saved fallback metadata and the
    /// supplied local endpoint. Call this only after the owner approves that destination.
    pub async fn record_fallback_consent(
        &self,
        id: AgentId,
        label: &str,
        config: &FallbackProviderConfig,
    ) -> Result<(), StoreError> {
        config.validate()?;
        let fingerprint = fallback_fingerprint(label, config)?;
        let mut tx = self.pool().begin_with("BEGIN IMMEDIATE").await?;
        let data: String = sqlx::query_scalar("SELECT data FROM souls WHERE agent_id = ?")
            .bind(id.to_string())
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(StoreError::NotFound(id))?;
        let soul: Soul = serde_json::from_str(&data)?;
        if !matches_fallback(soul.meta.mind.fallback.as_ref(), label, config) {
            return Err(ValidationError::new(
                "fallback",
                "consent must match the saved fallback provider, model and timestamp",
            )
            .into());
        }
        sqlx::query(
            "INSERT INTO fallback_consents (agent_id, fingerprint) VALUES (?, ?)
             ON CONFLICT(agent_id) DO UPDATE SET fingerprint = excluded.fingerprint",
        )
        .bind(id.to_string())
        .bind(fingerprint)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(())
    }
}

fn matches_fallback(
    saved: Option<&FallbackMind>,
    label: &str,
    config: &FallbackProviderConfig,
) -> bool {
    saved.is_some_and(|saved| {
        saved.provider == label
            && Some(saved.chat_model.as_str()) == config.provider.chat_model.as_deref()
            && saved.consented_at == config.consented_at
    })
}

fn fallback_fingerprint(
    label: &str,
    config: &FallbackProviderConfig,
) -> Result<String, serde_json::Error> {
    let destination = serde_json::to_string(&(
        label,
        config.provider.kind,
        &config.provider.chat_model,
        &config.provider.base_url,
        config.consented_at.unix_timestamp_nanos().to_string(),
    ))?;
    Ok(sha256_hex(&destination))
}

impl<C: Clock + Clone> AgentLoop<C> {
    /// Installs a chat backend built from these local fallback settings.
    /// Installing a backend never grants consent.
    pub fn set_fallback_chat_provider(
        &mut self,
        provider: Arc<dyn LlmProvider>,
        label: String,
        config: FallbackProviderConfig,
    ) -> Result<(), ValidationError> {
        config.validate()?;
        if label.trim().is_empty() {
            return Err(ValidationError::new(
                "fallback.provider",
                "must not be blank",
            ));
        }
        self.fallback = Some(ConfiguredFallback {
            label,
            config,
            provider,
        });
        self.fallback_session = None;
        Ok(())
    }

    /// Removes the optional fallback backend from this loop.
    pub fn clear_fallback_chat_provider(&mut self) {
        self.fallback = None;
        self.fallback_session = None;
    }

    /// Whether the agent last committed a switch to the fallback chat provider.
    pub fn is_on_fallback(&self) -> bool {
        self.fallback_session.is_some()
    }

    /// Injects an asynchronous sleeper for retry delays. The default uses Tokio time.
    #[must_use]
    pub fn with_retry_sleeper(
        mut self,
        sleeper: impl Fn(StdDuration) -> SleepFuture + Send + Sync + 'static,
    ) -> Self {
        self.retry_sleep = Arc::new(sleeper);
        self
    }

    async fn has_fallback_consent(&self, fallback: &ConfiguredFallback) -> Result<bool, LoopError> {
        let row = sqlx::query(
            "SELECT s.data, c.fingerprint FROM fallback_consents c
             JOIN souls s ON s.agent_id = c.agent_id WHERE c.agent_id = ?",
        )
        .bind(self.agent_id.to_string())
        .fetch_optional(self.store.pool())
        .await
        .map_err(StoreError::from)?;
        let Some(row) = row else { return Ok(false) };
        let data: &str = row.try_get("data").map_err(StoreError::from)?;
        let fingerprint: &str = row.try_get("fingerprint").map_err(StoreError::from)?;
        let soul: Soul = serde_json::from_str(data)?;
        Ok(matches_fallback(
            soul.meta.mind.fallback.as_ref(),
            &fallback.label,
            &fallback.config,
        ) && fingerprint == fallback_fingerprint(&fallback.label, &fallback.config)?)
    }

    pub(super) async fn route_chat(
        &self,
        request: CompletionRequest,
        primary_label: &str,
        run: &mut ChatRun,
    ) -> Result<ChatAttempt, LoopError> {
        if let (Some(mut session), Some(fallback)) = (run.session, &self.fallback)
            && self.has_fallback_consent(fallback).await?
        {
            let now = self.clock.now();
            if now - session.last_primary_attempt >= self.config.primary_retry_interval {
                match self
                    .budgeted_chat_call(&request, &*self.chat_provider, primary_label, run)
                    .await?
                {
                    ChatAttempt::Failed(err) => {
                        session.primary_error = err.error;
                        session.last_primary_attempt = now;
                        run.session = Some(session);
                    }
                    result @ ChatAttempt::Completed(_) => {
                        run.session = None;
                        return Ok(result);
                    }
                    denied @ ChatAttempt::BudgetDenied { .. } => return Ok(denied),
                }
            }
            return self
                .call_fallback(&request, fallback, session.primary_error, run)
                .await;
        }

        run.session = None;
        let mut result = self
            .budgeted_chat_call(&request, &*self.chat_provider, primary_label, run)
            .await?;
        for (attempt, delay) in BACKOFF_SECONDS.into_iter().enumerate() {
            let ChatAttempt::Failed(failure) = result else {
                return Ok(result);
            };
            if !failure.error.is_retryable() {
                break;
            }
            self.wait_for_retry(delay).await;
            if attempt + 1 < BACKOFF_SECONDS.len() {
                result = self
                    .budgeted_chat_call(&request, &*self.chat_provider, primary_label, run)
                    .await?;
            }
        }

        if let (ChatAttempt::Failed(failure), Some(fallback)) = (&result, &self.fallback) {
            let primary_error = failure.error;
            let last_primary_attempt = self.clock.now();
            result = self
                .call_fallback(&request, fallback, primary_error, run)
                .await?;
            if matches!(result, ChatAttempt::Completed(_)) {
                run.session = Some(FallbackSession {
                    primary_error,
                    last_primary_attempt,
                });
            }
        }
        Ok(result)
    }

    async fn call_fallback(
        &self,
        request: &CompletionRequest,
        fallback: &ConfiguredFallback,
        primary_error: ProviderError,
        run: &mut ChatRun,
    ) -> Result<ChatAttempt, LoopError> {
        let mut failure = ProviderFailure::from(primary_error);
        for delay in BACKOFF_SECONDS {
            if !self.has_fallback_consent(fallback).await? {
                run.session = None;
                break;
            }
            match self
                .budgeted_chat_call(request, &*fallback.provider, &fallback.label, run)
                .await?
            {
                ChatAttempt::Failed(err) => {
                    failure = ProviderFailure {
                        error: err.error,
                        primary_error: Some(primary_error),
                    };
                    if !err.error.is_retryable() {
                        break;
                    }
                    self.wait_for_retry(delay).await;
                }
                result => return Ok(result),
            }
        }
        Ok(ChatAttempt::Failed(failure))
    }

    async fn budgeted_chat_call(
        &self,
        request: &CompletionRequest,
        provider: &dyn LlmProvider,
        label: &str,
        run: &mut ChatRun,
    ) -> Result<ChatAttempt, BudgetError> {
        let at = self.clock.now();
        let budgets = self.store.budgets();
        if let CallReservation::Denied {
            calls_used,
            calls_limit,
            ..
        } = budgets
            .try_reserve_chat_call(self.agent_id, at, self.config.calls_per_hour)
            .await?
        {
            return Ok(ChatAttempt::BudgetDenied {
                calls_used,
                calls_limit,
                at,
            });
        }
        run.calls += 1;
        label.clone_into(&mut run.provider);
        match provider.complete(request.clone()).await {
            Ok(completion) => {
                budgets
                    .record_chat_tokens(self.agent_id, at, completion.usage)
                    .await?;
                Ok(ChatAttempt::Completed(completion))
            }
            Err(error) => Ok(ChatAttempt::Failed(error.into())),
        }
    }

    async fn wait_for_retry(&self, seconds: u64) {
        (self.retry_sleep)(StdDuration::from_secs(seconds)).await;
    }

    pub(super) async fn tracked_embed(
        &self,
        texts: &[String],
        calls: &mut u32,
    ) -> Result<Result<Vec<Vec<f32>>, ProviderError>, BudgetError> {
        let mut result = Err(ProviderError::Unavailable);
        for delay in BACKOFF_SECONDS {
            self.store
                .budgets()
                .record_embed_call(self.agent_id, self.clock.now())
                .await?;
            *calls += 1;
            result = self.embedding_provider.embed(texts).await;
            if !matches!(result, Err(error) if error.is_retryable()) {
                break;
            }
            self.wait_for_retry(delay).await;
        }
        Ok(result)
    }
}
