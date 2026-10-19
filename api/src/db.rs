use anyhow::Result;
use deadpool_postgres::{Manager, ManagerConfig, Pool, RecyclingMethod};
use refinery::embed_migrations;

embed_migrations!("migrations");

pub fn pool(database_url: &str, max_size: usize) -> Result<Pool> {
    let pg_config: tokio_postgres::Config = database_url.parse()?;
    let manager = Manager::from_config(
        pg_config,
        tokio_postgres::NoTls,
        ManagerConfig {
            recycling_method: RecyclingMethod::Fast,
        },
    );
    Ok(Pool::builder(manager).max_size(max_size).build()?)
}

pub async fn migrate(pool: &Pool) -> Result<()> {
    let mut client = pool.get().await?;
    migrations::runner().run_async(&mut **client).await?;
    Ok(())
}
