use serde::{de::DeserializeOwned, Serialize};
use sqlx::{types::Json, PgPool};

// Pending logins have client_state. A grant has only the verified identity.
// Database time is authoritative across replicas. Cleanup never gates expiry.
pub async fn begin(
    db: &PgPool,
    hash: &[u8],
    uri: &str,
    challenge: &str,
    state: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO login_sessions (handle_hash, redirect_uri, challenge, client_state, expires_at)
                 VALUES ($1, $2, $3, $4, clock_timestamp() + interval '10 minutes')")
        .bind(hash).bind(uri).bind(challenge).bind(state).execute(db).await?;
    Ok(())
}

pub async fn resume(
    db: &PgPool,
    hash: &[u8],
) -> Result<Option<(String, String, String)>, sqlx::Error> {
    sqlx::query_as("DELETE FROM login_sessions WHERE handle_hash = $1 AND client_state IS NOT NULL
                    AND expires_at > clock_timestamp() RETURNING redirect_uri, challenge, client_state")
        .bind(hash).fetch_optional(db).await
}

pub async fn issue<T: Serialize + Sync>(
    db: &PgPool,
    hash: &[u8],
    uri: &str,
    challenge: &str,
    identity: &T,
) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO login_sessions (handle_hash, redirect_uri, challenge, identity_claims, expires_at)
                 VALUES ($1, $2, $3, $4, clock_timestamp() + interval '60 seconds')")
        .bind(hash).bind(uri).bind(challenge).bind(Json(identity)).execute(db).await?;
    Ok(())
}

pub async fn redeem<T: DeserializeOwned + Send + Unpin + 'static>(
    db: &PgPool,
    hash: &[u8],
    uri: &str,
    challenge: &str,
) -> Result<Option<T>, sqlx::Error> {
    // Checking and consuming in one statement prevents two concurrent winners.
    let identity: Option<Json<T>> = sqlx::query_scalar(
        "DELETE FROM login_sessions WHERE handle_hash = $1 AND redirect_uri = $2 AND challenge = $3
         AND identity_claims IS NOT NULL AND expires_at > clock_timestamp() RETURNING identity_claims")
        .bind(hash).bind(uri).bind(challenge).fetch_optional(db).await?;
    Ok(identity.map(|Json(value)| value))
}

pub async fn purge(db: &PgPool) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM login_sessions WHERE expires_at <= now()")
        .execute(db)
        .await?;
    Ok(())
}

pub fn start_cleanup(db: &PgPool) {
    let db = db.clone();
    tokio::spawn(async move {
        let mut timer = tokio::time::interval(std::time::Duration::from_secs(60));
        loop {
            timer.tick().await;
            if let Err(error) = purge(&db).await {
                tracing::warn!(%error, "Could not remove expired login sessions");
            }
        }
    });
}
