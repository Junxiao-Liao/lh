use reqwest::{Certificate, Client, ClientBuilder};

pub fn build_http_client(
    configure: impl Fn(ClientBuilder) -> ClientBuilder,
) -> reqwest::Result<Client> {
    configure(Client::builder()).build().or_else(
        |error| match certificates_for_system_without_any() {
            Some(certificates) => configure(Client::builder().tls_certs_only(certificates)).build(),
            None => Err(error),
        },
    )
}

#[cfg(target_os = "linux")]
fn certificates_for_system_without_any() -> Option<Vec<Certificate>> {
    let person_chose_certificates = ["SSL_CERT_FILE", "SSL_CERT_DIR"]
        .into_iter()
        .any(|name| std::env::var_os(name).is_some());
    if person_chose_certificates {
        return Some(Vec::new());
    }
    Some(
        webpki_root_certs::TLS_SERVER_ROOT_CERTS
            .iter()
            .filter_map(|certificate| Certificate::from_der(certificate).ok())
            .collect(),
    )
}

#[cfg(not(target_os = "linux"))]
fn certificates_for_system_without_any() -> Option<Vec<Certificate>> {
    None
}
