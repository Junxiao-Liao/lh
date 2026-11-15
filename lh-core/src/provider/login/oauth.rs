//! Pure OAuth parameter building for the official Sign in with ChatGPT
//! open-source flow: the authorize URL, the code-exchange, refresh and
//! revocation form bodies. Endpoints default to production and are overridable
//! so a local stub can exercise the flow.

use url::form_urlencoded;

pub const ISSUER: &str = "https://auth.openai.com";
pub const RESOURCE: &str = "https://api.openai.com/v1";
pub const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
pub const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
pub const DYNAMIC_CLIENT: &str = "dynamic_agent_client";
pub const AGENT_NAME: &str = "lh";
pub const CALLBACK_PATH: &str = "/auth/callback";

#[derive(Clone, Debug)]
pub struct Endpoints {
    pub authorize: String,
    pub token: String,
    pub well_known: String,
    pub issuer: String,
    pub resource: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            authorize: format!("{ISSUER}/api/accounts/authorize"),
            token: format!("{ISSUER}/api/accounts/oauth/token"),
            well_known: format!("{ISSUER}/.well-known/openid-configuration"),
            issuer: ISSUER.to_owned(),
            resource: RESOURCE.to_owned(),
        }
    }
}

pub struct AuthorizeRequest<'a> {
    pub client_id: &'a str,
    pub host_id: &'a str,
    pub redirect_uri: &'a str,
    pub state: &'a str,
    pub nonce: &'a str,
    pub challenge: &'a str,
    pub agent_name_hint: Option<&'a str>,
    pub id_token_hint: Option<&'a str>,
}

pub fn authorize_url(endpoints: &Endpoints, request: &AuthorizeRequest) -> String {
    let mut params = vec![
        ("client_id", request.client_id),
        ("ext_agent_host_id", request.host_id),
        ("response_type", "code"),
        ("redirect_uri", request.redirect_uri),
        ("scope", SCOPES),
        ("resource", endpoints.resource.as_str()),
        ("state", request.state),
        ("nonce", request.nonce),
        ("code_challenge_method", "S256"),
        ("code_challenge", request.challenge),
    ];
    if let Some(hint) = request.agent_name_hint {
        params.push(("agent_name_hint", hint));
    }
    if let Some(hint) = request.id_token_hint {
        params.push(("id_token_hint", hint));
    }
    let query = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(params)
        .finish();
    format!("{}?{query}", endpoints.authorize)
}

pub fn exchange_form(
    client_id: &str,
    code: &str,
    verifier: &str,
    redirect_uri: &str,
    resource: &str,
) -> String {
    form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "authorization_code")
        .append_pair("client_id", client_id)
        .append_pair("code", code)
        .append_pair("code_verifier", verifier)
        .append_pair("redirect_uri", redirect_uri)
        .append_pair("resource", resource)
        .finish()
}

pub fn refresh_form(client_id: &str, refresh_token: &str, resource: &str) -> String {
    form_urlencoded::Serializer::new(String::new())
        .append_pair("grant_type", "refresh_token")
        .append_pair("client_id", client_id)
        .append_pair("refresh_token", refresh_token)
        .append_pair("resource", resource)
        .finish()
}

pub fn revocation_form(client_id: &str, refresh_token: &str) -> String {
    form_urlencoded::Serializer::new(String::new())
        .append_pair("token", refresh_token)
        .append_pair("token_type_hint", "refresh_token")
        .append_pair("client_id", client_id)
        .finish()
}

pub fn redirect_uri(port: u16) -> String {
    format!("http://127.0.0.1:{port}{CALLBACK_PATH}")
}
