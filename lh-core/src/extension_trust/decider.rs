#[async_trait::async_trait]
pub trait TrustDecider: Send + Sync {
    async fn decide(&self, extension_name: &str, manifest_summary: &str) -> bool;
}

pub struct FailClosedTrust;

#[async_trait::async_trait]
impl TrustDecider for FailClosedTrust {
    async fn decide(&self, _extension_name: &str, _manifest_summary: &str) -> bool {
        false
    }
}
