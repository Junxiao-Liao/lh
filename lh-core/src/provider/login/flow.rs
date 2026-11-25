use std::{collections::HashMap, sync::Arc};

use super::OpenAiLogin;
use crate::{
    provider::{ProviderError, credentials::LoginTokens},
    store::TimestampMs,
};

#[async_trait::async_trait]
pub trait LoginFlow: Send + Sync {
    fn flow_name(&self) -> &str;

    async fn refresh(
        &self,
        provider_id: &str,
        tokens: &LoginTokens,
        now: TimestampMs,
    ) -> Result<LoginTokens, ProviderError>;
}

#[derive(Clone, Default)]
pub struct LoginRegistry {
    flows: HashMap<String, Arc<dyn LoginFlow>>,
}

impl LoginRegistry {
    pub fn new() -> Self {
        Self {
            flows: HashMap::new(),
        }
    }

    pub fn with_openai(login: OpenAiLogin) -> Self {
        let mut registry = Self::new();
        registry.register(Arc::new(login));
        registry
    }

    pub fn register(&mut self, flow: Arc<dyn LoginFlow>) {
        self.flows.insert(flow.flow_name().to_owned(), flow);
    }

    pub fn resolve(&self, name: &str) -> Option<Arc<dyn LoginFlow>> {
        self.flows.get(name).cloned()
    }
}
