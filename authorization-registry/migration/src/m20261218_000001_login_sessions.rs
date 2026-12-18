use sea_orm_migration::prelude::*;

#[derive(DeriveMigrationName)]
pub struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared(
                r#"
CREATE TABLE login_sessions (
    handle_hash BYTEA PRIMARY KEY CHECK (octet_length(handle_hash) = 32),
    redirect_uri TEXT NOT NULL,
    challenge TEXT NOT NULL,
    client_state TEXT,
    identity_claims JSONB,
    expires_at TIMESTAMPTZ NOT NULL,
    CHECK ((client_state IS NULL) <> (identity_claims IS NULL))
);
CREATE INDEX login_sessions_expiry ON login_sessions (expires_at);
REVOKE ALL ON login_sessions FROM PUBLIC;
"#,
            )
            .await?;
        Ok(())
    }

    async fn down(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .get_connection()
            .execute_unprepared("DROP TABLE login_sessions")
            .await?;
        Ok(())
    }
}
