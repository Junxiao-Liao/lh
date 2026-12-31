#[async_trait::async_trait]
pub trait TrustDecider: Send + Sync {
    async fn decide(&self, extension_name: &str, manifest_summary: &str) -> bool;
    async fn decide_workflow(&self, name: &str, script: &str, arguments: &str) -> bool;
}

pub struct FailClosedTrust;

#[async_trait::async_trait]
impl TrustDecider for FailClosedTrust {
    async fn decide(&self, _extension_name: &str, _manifest_summary: &str) -> bool {
        false
    }

    async fn decide_workflow(&self, _name: &str, _script: &str, _arguments: &str) -> bool {
        false
    }
}
