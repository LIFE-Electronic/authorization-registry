use super::AuthQuery;
use crate::db::login_sessions as sessions;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::{
    digest,
    rand::{SecureRandom, SystemRandom},
};
use sqlx::PgPool;

fn handle() -> anyhow::Result<String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| anyhow::anyhow!("login random generation failed"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn hash(value: &str) -> digest::Digest {
    digest::digest(&digest::SHA256, value.as_bytes())
}

pub(super) async fn begin(db: &PgPool, query: AuthQuery) -> anyhow::Result<Option<String>> {
    if query.code_challenge_method != "S256"
        || query.code_challenge.len() != 43
        || URL_SAFE_NO_PAD.decode(&query.code_challenge).is_err()
        || query.state.is_empty()
        || query.state.len() > 256
    {
        return Ok(None);
    }
    let state = handle()?;
    sessions::begin(
        db,
        hash(&state).as_ref(),
        &query.redirect_uri,
        &query.code_challenge,
        &query.state,
    )
    .await?;
    Ok(Some(state))
}

pub(super) async fn resume(db: &PgPool, state: &str) -> anyhow::Result<Option<AuthQuery>> {
    Ok(sessions::resume(db, hash(state).as_ref()).await?.map(
        |(redirect_uri, code_challenge, state)| AuthQuery {
            redirect_uri,
            code_challenge,
            state,
            code_challenge_method: "S256".into(),
        },
    ))
}

pub(super) async fn issue<T: serde::Serialize + Sync>(
    db: &PgPool,
    login: AuthQuery,
    identity: &T,
) -> anyhow::Result<String> {
    let code = handle()?;
    sessions::issue(
        db,
        hash(&code).as_ref(),
        &login.redirect_uri,
        &login.code_challenge,
        identity,
    )
    .await?;
    Ok(code)
}

pub(super) async fn redeem<T: serde::de::DeserializeOwned + Send + Unpin + 'static>(
    db: &PgPool,
    code: &str,
    verifier: &str,
    uri: &str,
) -> anyhow::Result<Option<T>> {
    if !(43..=128).contains(&verifier.len())
        || !verifier
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~".contains(&b))
    {
        return Ok(None);
    }
    let challenge = URL_SAFE_NO_PAD.encode(hash(verifier));
    Ok(sessions::redeem(db, hash(code).as_ref(), uri, &challenge).await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    const VERIFIER: &str = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
    const URI: &str = "https://app.example/callback";
    fn request() -> AuthQuery {
        AuthQuery {
            redirect_uri: URI.into(),
            state: "nonce".into(),
            code_challenge_method: "S256".into(),
            code_challenge: "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM".into(),
        }
    }

    #[sqlx::test(migrations = false)]
    async fn login_rejects_downgrade_and_malformed_challenge(pool: PgPool) {
        let mut query = request();
        query.code_challenge_method = "plain".into();
        assert!(begin(&pool, query).await.unwrap().is_none());
        let mut query = request();
        query.code_challenge = "abc".into();
        assert!(begin(&pool, query).await.unwrap().is_none());
    }

    #[sqlx::test(migrations = false)]
    async fn login_binds_redirect_and_verifier_across_replicas(pool: PgPool) {
        use ar_migration::MigratorTrait;
        let db = sea_orm::SqlxPostgresConnector::from_sqlx_postgres_pool(pool.clone());
        ar_migration::Migrator::up(&db, None).await.unwrap();
        let replica = PgPool::connect_with((*pool.connect_options()).clone())
            .await
            .unwrap();
        let state = begin(&pool, request()).await.unwrap().unwrap();
        assert!(resume(&replica, "forged").await.unwrap().is_none());
        let login = resume(&replica, &state).await.unwrap().unwrap();
        assert_eq!(login.state, "nonce");
        assert!(resume(&pool, &state).await.unwrap().is_none());
        let code = issue(&replica, login, &"identity").await.unwrap();
        assert!(resume(&pool, &code).await.unwrap().is_none());
        assert!(
            redeem::<String>(&pool, &code, VERIFIER, "https://other.example")
                .await
                .unwrap()
                .is_none()
        );
        assert!(redeem::<String>(&pool, &code, &"a".repeat(43), URI)
            .await
            .unwrap()
            .is_none());
        let (one, two) = tokio::join!(
            redeem::<String>(&pool, &code, VERIFIER, URI),
            redeem::<String>(&replica, &code, VERIFIER, URI)
        );
        let winners: Vec<_> = [one.unwrap(), two.unwrap()].into_iter().flatten().collect();
        assert_eq!(winners, ["identity"]);
        replica.close().await;
    }

    #[sqlx::test(migrations = false)]
    async fn login_expired_entries_are_rejected_and_purged(pool: PgPool) {
        use ar_migration::MigratorTrait;
        let db = sea_orm::SqlxPostgresConnector::from_sqlx_postgres_pool(pool.clone());
        ar_migration::Migrator::up(&db, None).await.unwrap();
        let state = begin(&pool, request()).await.unwrap().unwrap();
        let code = issue(&pool, request(), &"identity").await.unwrap();
        sqlx::query("UPDATE login_sessions SET expires_at = now()")
            .execute(&pool)
            .await
            .unwrap();
        assert!(resume(&pool, &state).await.unwrap().is_none());
        assert!(redeem::<String>(&pool, &code, VERIFIER, URI)
            .await
            .unwrap()
            .is_none());
        sessions::purge(&pool).await.unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM login_sessions")
                .fetch_one(&pool)
                .await
                .unwrap(),
            0
        );
    }
}
