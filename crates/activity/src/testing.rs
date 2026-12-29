//! What tests of several modules need.

/// A client like the one the program has.
pub(crate) fn http() -> reqwest::Client {
    #[expect(deprecated, reason = "the one the program has")]
    let provider = rustls::crypto::ring::default_provider();
    // Only the first one is used.
    let _ = provider.install_default();
    reqwest::Client::new()
}
