pub use sea_orm_migration::prelude::*;

mod m20220101_000001_create_table;
mod m20250127_143038_policy_set_template;
mod m20250613_125956_policy_set_template_description_column;
mod m20250619_124921_add_audit_log_table;
mod m20250624_113240_policy_set_creation_column;
mod m20250728_104738_audit_log_entry;
mod m20261218_000001_login_sessions;

pub struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![
            Box::new(m20220101_000001_create_table::Migration),
            Box::new(m20250127_143038_policy_set_template::Migration),
            Box::new(m20250613_125956_policy_set_template_description_column::Migration),
            Box::new(m20250619_124921_add_audit_log_table::Migration),
            Box::new(m20250624_113240_policy_set_creation_column::Migration),
            Box::new(m20250728_104738_audit_log_entry::Migration),
            Box::new(m20261218_000001_login_sessions::Migration),
        ]
    }
}
