//! HTTPS for the optional integrations (Last.fm): ureq on rustls with a pure-Rust crypto provider, so no C is
//! compiled. graviola (Rust plus verified assembly) when the CPU has the extensions it needs, else RustCrypto's.
//! The pattern is the owner's dsd-fme-rs `https.rs`.

use std::sync::Arc;
use std::time::Duration;

pub use ureq;

pub fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    if graviola_runs() {
        return Arc::new(rustls_graviola::default_provider());
    }
    Arc::new(rustls_rustcrypto::provider())
}

/// graviola's own CPU requirements (it asserts them on first use; checked here so it never panics).
#[cfg(target_arch = "x86_64")]
fn graviola_runs() -> bool {
    use std::arch::is_x86_feature_detected as has;
    has!("aes") && has!("pclmulqdq") && has!("ssse3") && has!("avx") && has!("avx2") && has!("adx") && has!("bmi1") && has!("bmi2")
}

#[cfg(target_arch = "aarch64")]
fn graviola_runs() -> bool {
    use std::arch::is_aarch64_feature_detected as has;
    has!("aes") && has!("sha2") && has!("pmull") && has!("neon")
}

/// For internet radio: no overall time limit (a stream doesn't end), only for connecting and the first answer.
pub fn stream_agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(provider()).build();
    ureq::Agent::config_builder()
        .user_agent("Snowbeat/0.1")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(15)))
        .http_status_as_error(false)
        .tls_config(tls)
        .build()
        .into()
}

/// An agent with short timeouts (the car drops in and out of signal); 4xx/5xx come back as `Error::StatusCode`.
pub fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(provider()).build();
    ureq::Agent::config_builder()
        .user_agent("Snowbeat/0.1")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_global(Some(Duration::from_secs(30)))
        .http_status_as_error(false)
        .tls_config(tls)
        .build()
        .into()
}

/// For network shares (WebDAV, DLNA): their methods (PROPFIND), and no overall limit, since songs can be big.
pub fn share_agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().unversioned_rustls_crypto_provider(provider()).build();
    ureq::Agent::config_builder()
        .user_agent("Snowbeat/0.1")
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(30 * 60)))
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .tls_config(tls)
        .build()
        .into()
}

/// An answer from [`send`].
pub type Response = ureq::http::Response<ureq::Body>;

/// Any HTTP method, e.g. WebDAV's PROPFIND, with extra headers and a body.
pub fn send(agent: &ureq::Agent, method: &str, url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<Response, ureq::Error> {
    let mut b = ureq::http::Request::builder().method(method).uri(url);
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    let req = b.body(body.to_vec()).map_err(ureq::Error::from)?;
    agent.run(req)
}

/// An error as short text, never the URL or the request (they carry the session key).
pub fn error_text(e: &ureq::Error) -> String {
    use ureq::Error as E;
    match e {
        E::StatusCode(c) => format!("HTTP {c}"),
        E::Timeout(_) => "timed out".into(),
        E::HostNotFound => "no connection".into(),
        E::ConnectionFailed | E::Io(_) => "connection failed".into(),
        E::Tls(_) | E::Rustls(_) | E::Pem(_) | E::TlsRequired => "TLS error".into(),
        _ => "protocol error".into(),
    }
}

#[cfg(test)]
#[test]
fn provider_is_usable() {
    let p = provider();
    assert!(!p.cipher_suites.is_empty() && !p.kx_groups.is_empty());
    rustls::ClientConfig::builder_with_provider(p).with_safe_default_protocol_versions().expect("TLS 1.2 / 1.3");
}
