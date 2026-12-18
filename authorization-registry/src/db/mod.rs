pub mod company;
pub mod login_sessions;
pub mod policy;
pub mod policy_set_template;
pub mod user;

pub async fn initialize(db: &sea_orm::DatabaseConnection) -> Result<(), sea_orm::DbErr> {
    use ar_migration::MigratorTrait;
    use sea_orm::{ConnectionTrait, TransactionTrait};
    // Serialize the migration history check and schema changes across replicas.
    // PostgreSQL releases this lock on commit, rollback or connection loss.
    let tx = db.begin().await?;
    tx.execute_unprepared("SELECT pg_advisory_xact_lock(hashtext('dmi-schema-migrations'))")
        .await?;
    ar_migration::Migrator::up(&tx, None).await?;
    tx.commit().await
}

#[sqlx::test]
async fn login_migrations_support_concurrent_startup(pool: sqlx::PgPool) {
    let second = sqlx::PgPool::connect_with((*pool.connect_options()).clone())
        .await
        .unwrap();
    let a = sea_orm::SqlxPostgresConnector::from_sqlx_postgres_pool(pool);
    let b = sea_orm::SqlxPostgresConnector::from_sqlx_postgres_pool(second.clone());
    let (first, other) = tokio::join!(initialize(&a), initialize(&b));
    first.unwrap();
    other.unwrap();
    second.close().await;
}
