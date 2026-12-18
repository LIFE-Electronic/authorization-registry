pub(super) fn validate(raw: &str, allowed: &[String]) -> Option<reqwest::Url> {
    if !allowed.iter().any(|uri| uri == raw) {
        return None;
    }
    let url = reqwest::Url::parse(raw).ok()?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (local && url.scheme() == "http"))
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.as_str() != raw
    {
        return None;
    }
    Some(url)
}

#[test]
fn login_redirect_requires_exact_registered_callback() {
    let good = "https://app.example/callback";
    let allowed = [good.to_owned(), "http://localhost:5173/callback".into()];
    assert!(validate(good, &allowed).is_some());
    assert!(validate(&allowed[1], &allowed).is_some());
    assert!(validate(good, &[]).is_none());
    for raw in [
        "https://app.example.evil.test/callback",
        "https://app.example@evil.test/callback",
        "https://app.example:8443/callback",
        "https://app.example/other",
        "https://app.example/../callback",
        "https://app.example/callback?token=x",
        "https://app.example/callback#fragment",
        "http://localhost:5174/callback",
        "//evil.test/callback",
    ] {
        assert!(validate(raw, &allowed).is_none(), "{raw}");
    }
}

#[test]
fn login_requires_pkce() {
    let legacy = r#"{"redirect_uri":"https://app.example/callback","state":"nonce"}"#;
    assert!(serde_json::from_str::<super::AuthQuery>(legacy).is_err());
}
