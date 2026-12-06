//! Deterministic scripted [`LlmProvider`] for tests and offline development.

use std::{collections::VecDeque, sync::Mutex};

use crate::provider::{
    Completion, CompletionRequest, Embedding, LlmProvider, ProviderError, ProviderFuture,
    TokenUsage,
};

/// Successful scripted embedding response with optional token usage to record.
#[derive(Debug, Clone, PartialEq)]
pub struct MockEmbeddingBatch {
    /// Vectors returned to the caller.
    pub embeddings: Vec<Embedding>,
    /// Token usage to record when available.
    pub usage: Option<TokenUsage>,
}

impl MockEmbeddingBatch {
    /// Creates an embedding batch without token usage.
    pub fn new(embeddings: Vec<Embedding>) -> Self {
        Self {
            embeddings,
            usage: None,
        }
    }

    /// Attaches token usage to this scripted embedding batch.
    #[must_use]
    pub fn with_usage(mut self, usage: TokenUsage) -> Self {
        self.usage = Some(usage);
        self
    }
}

impl From<Vec<Embedding>> for MockEmbeddingBatch {
    fn from(embeddings: Vec<Embedding>) -> Self {
        Self::new(embeddings)
    }
}

/// One call observed by [`MockProvider`], including failed and unscripted calls.
#[derive(Debug, Clone, PartialEq)]
pub enum MockCall {
    /// Chat completion.
    Complete {
        /// Original chat request.
        request: CompletionRequest,
        /// Token usage returned by a successful call.
        usage: Option<TokenUsage>,
    },
    /// Embedding batch.
    Embed {
        /// Input texts in batch order.
        texts: Vec<String>,
        /// Token usage supplied by the script, if any.
        usage: Option<TokenUsage>,
    },
}

/// Deterministic FIFO mock for [`LlmProvider`].
///
/// Serves scripted `Ok`/`Err` results for `complete` and `embed`, records every incoming request
/// and its reported token usage, and makes no network calls. An exhausted queue returns
/// [`ProviderError::Unavailable`].
#[derive(Debug, Default)]
pub struct MockProvider {
    state: Mutex<State>,
}

#[derive(Debug, Default)]
struct State {
    completions: VecDeque<Result<Completion, ProviderError>>,
    embeddings: VecDeque<Result<MockEmbeddingBatch, ProviderError>>,
    calls: Vec<MockCall>,
}

impl MockProvider {
    /// Preloads FIFO scripts for chat completions and embeddings.
    pub fn new(
        completions: impl IntoIterator<Item = Result<Completion, ProviderError>>,
        embeddings: impl IntoIterator<Item = Result<MockEmbeddingBatch, ProviderError>>,
    ) -> Self {
        Self {
            state: Mutex::new(State {
                completions: completions.into_iter().collect(),
                embeddings: embeddings.into_iter().collect(),
                calls: Vec::new(),
            }),
        }
    }

    /// Creates a mock preloaded with scripted chat completions and an empty embedding queue.
    pub fn with_completions(
        completions: impl IntoIterator<Item = Result<Completion, ProviderError>>,
    ) -> Self {
        Self::new(completions, std::iter::empty())
    }

    /// Creates a mock preloaded with scripted embeddings and an empty completion queue.
    pub fn with_embeddings(
        embeddings: impl IntoIterator<Item = Result<MockEmbeddingBatch, ProviderError>>,
    ) -> Self {
        Self::new(std::iter::empty(), embeddings)
    }

    /// Appends one scripted completion result to the back of the FIFO queue.
    pub fn push_completion(&self, result: Result<Completion, ProviderError>) {
        self.lock_state().completions.push_back(result);
    }

    /// Appends one scripted embedding result to the back of the FIFO queue.
    pub fn push_embedding(&self, result: Result<MockEmbeddingBatch, ProviderError>) {
        self.lock_state().embeddings.push_back(result);
    }

    /// Returns a snapshot of all calls in the order the mock processed them.
    pub fn calls(&self) -> Vec<MockCall> {
        self.lock_state().calls.clone()
    }

    /// Returns all recorded chat completion requests in call order.
    pub fn completion_requests(&self) -> Vec<CompletionRequest> {
        self.lock_state()
            .calls
            .iter()
            .filter_map(|call| match call {
                MockCall::Complete { request, .. } => Some(request.clone()),
                MockCall::Embed { .. } => None,
            })
            .collect()
    }

    /// Returns all recorded embedding input batches in call order.
    pub fn embedding_requests(&self) -> Vec<Vec<String>> {
        self.lock_state()
            .calls
            .iter()
            .filter_map(|call| match call {
                MockCall::Embed { texts, .. } => Some(texts.clone()),
                MockCall::Complete { .. } => None,
            })
            .collect()
    }

    /// Returns the total token usage recorded across all successful calls.
    pub fn total_usage(&self) -> TokenUsage {
        self.lock_state()
            .calls
            .iter()
            .filter_map(|call| match call {
                MockCall::Complete { usage, .. } | MockCall::Embed { usage, .. } => *usage,
            })
            .fold(TokenUsage::default(), TokenUsage::saturating_add)
    }

    fn lock_state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl LlmProvider for MockProvider {
    fn complete(&self, request: CompletionRequest) -> ProviderFuture<'_, Completion> {
        Box::pin(async move {
            let mut state = self.state.lock().map_err(|_| ProviderError::Unavailable)?;
            let result = state
                .completions
                .pop_front()
                .unwrap_or(Err(ProviderError::Unavailable));
            state.calls.push(MockCall::Complete {
                request,
                usage: result.as_ref().ok().map(|completion| completion.usage),
            });
            result
        })
    }

    fn embed<'a>(&'a self, texts: &'a [String]) -> ProviderFuture<'a, Vec<Embedding>> {
        Box::pin(async move {
            let mut state = self.state.lock().map_err(|_| ProviderError::Unavailable)?;
            let result = state
                .embeddings
                .pop_front()
                .unwrap_or(Err(ProviderError::Unavailable));
            state.calls.push(MockCall::Embed {
                texts: texts.to_vec(),
                usage: result.as_ref().ok().and_then(|batch| batch.usage),
            });
            result.map(|batch| batch.embeddings)
        })
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::Arc, time::Duration};

    use super::{MockCall, MockEmbeddingBatch, MockProvider};
    use crate::provider::{
        Completion, CompletionRequest, LlmProvider, Message, ProviderError, TokenUsage,
    };

    fn sample_request(text: &str) -> CompletionRequest {
        CompletionRequest {
            messages: vec![Message::user(text)],
            max_tokens: 12,
            temperature: Some(0.5),
            json_output: true,
        }
    }

    fn sample_completion(text: &str, input_tokens: u32, output_tokens: u32) -> Completion {
        Completion {
            text: text.to_owned(),
            usage: TokenUsage {
                input_tokens,
                output_tokens,
            },
            latency: Duration::from_millis(7),
        }
    }

    async fn run_generic<P: LlmProvider>(
        provider: &P,
        request: CompletionRequest,
    ) -> Result<Completion, ProviderError> {
        provider.complete(request).await
    }

    #[tokio::test]
    async fn trait_object_serves_scripts_and_records_inputs_and_usage()
    -> Result<(), tokio::task::JoinError> {
        let request = sample_request("hello");
        let texts = vec!["first".to_owned(), "second".to_owned()];
        let completion = sample_completion("{}", 3, 2);
        let embed_usage = TokenUsage {
            input_tokens: 4,
            output_tokens: 0,
        };
        let embeddings = vec![vec![1.0, 0.0], vec![0.0, 1.0]];
        let mock = Arc::new(MockProvider::new(
            [Err(ProviderError::RateLimit), Ok(completion.clone())],
            [
                Ok(MockEmbeddingBatch::new(embeddings.clone()).with_usage(embed_usage)),
                Err(ProviderError::Timeout),
            ],
        ));
        let provider: Arc<dyn LlmProvider> = mock.clone();
        let request_for_task = request.clone();
        let texts_for_task = texts.clone();
        let usage = completion.usage;
        tokio::spawn(async move {
            assert_eq!(
                provider.complete(request_for_task.clone()).await,
                Err(ProviderError::RateLimit)
            );
            assert_eq!(provider.embed(&texts_for_task).await, Ok(embeddings));
            assert_eq!(
                provider.complete(request_for_task.clone()).await,
                Ok(completion)
            );
            assert_eq!(
                provider.embed(&texts_for_task).await,
                Err(ProviderError::Timeout)
            );
            assert_eq!(
                provider.complete(request_for_task).await,
                Err(ProviderError::Unavailable)
            );
            assert_eq!(
                provider.embed(&texts_for_task).await,
                Err(ProviderError::Unavailable)
            );
        })
        .await?;

        assert_eq!(
            mock.calls(),
            [
                MockCall::Complete {
                    request: request.clone(),
                    usage: None,
                },
                MockCall::Embed {
                    texts: texts.clone(),
                    usage: Some(embed_usage),
                },
                MockCall::Complete {
                    request: request.clone(),
                    usage: Some(usage),
                },
                MockCall::Embed {
                    texts: texts.clone(),
                    usage: None,
                },
                MockCall::Complete {
                    request: request.clone(),
                    usage: None,
                },
                MockCall::Embed {
                    texts: texts.clone(),
                    usage: None,
                },
            ]
        );
        assert_eq!(
            mock.completion_requests(),
            vec![request.clone(), request.clone(), request]
        );
        assert_eq!(
            mock.embedding_requests(),
            vec![texts.clone(), texts.clone(), texts]
        );
        assert_eq!(
            mock.total_usage(),
            TokenUsage {
                input_tokens: 7,
                output_tokens: 2,
            }
        );
        Ok(())
    }

    #[tokio::test]
    async fn push_and_role_specific_constructors_work_through_generic_and_boxed_providers() {
        let chat_mock = MockProvider::with_completions([Ok(sample_completion("first", 5, 3))]);
        chat_mock.push_completion(Ok(sample_completion("second", 6, 4)));

        let r1 = sample_request("one");
        let r2 = sample_request("two");
        assert_eq!(
            run_generic(&chat_mock, r1.clone()).await,
            Ok(sample_completion("first", 5, 3))
        );
        assert_eq!(
            run_generic(&chat_mock, r2.clone()).await,
            Ok(sample_completion("second", 6, 4))
        );
        assert_eq!(chat_mock.completion_requests(), vec![r1, r2]);
        assert_eq!(
            chat_mock.total_usage(),
            TokenUsage {
                input_tokens: 11,
                output_tokens: 7,
            }
        );

        let embed_mock = MockProvider::with_embeddings([Err(ProviderError::Unsupported)]);
        embed_mock.push_embedding(Ok(MockEmbeddingBatch::from(vec![vec![0.25, 0.75]])));
        let boxed: Box<dyn LlmProvider> = Box::new(embed_mock);
        let texts = vec!["memory".to_owned()];
        assert_eq!(boxed.embed(&texts).await, Err(ProviderError::Unsupported));
        assert_eq!(boxed.embed(&texts).await, Ok(vec![vec![0.25, 0.75]]));
    }

    #[tokio::test]
    async fn default_mock_returns_unavailable_and_records_zero_usage() {
        let mock = MockProvider::default();
        assert_eq!(
            mock.complete(sample_request("ping")).await,
            Err(ProviderError::Unavailable)
        );
        assert_eq!(
            mock.embed(&["text".to_owned()]).await,
            Err(ProviderError::Unavailable)
        );
        assert_eq!(mock.calls().len(), 2);
        assert_eq!(mock.total_usage(), TokenUsage::default());
    }
}
