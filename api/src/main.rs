use std::time::Duration;

use docentra_api::{app, config::Config, db, events::Bus, storage::Storage};

#[rocket::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("fatal: {error:#}");
        std::process::exit(1);
    }
}

async fn run() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    // tracing_subscriber::fmt()
    //     .with_env_filter(
    //         tracing_subscriber::EnvFilter::try_from_default_env()
    //             .unwrap_or_else(|_| "docentra_api=info,rocket=info".into()),
    //     )
    //     .init();

    let config = Config::from_env()?;
    let pool = db::pool(&config.database_url, 16)?;
    db::migrate(&pool).await?;

    let storage = Storage::from_config(&config);
    let mut last_error = None;
    for attempt in 1..=10 {
        match storage.ensure_bucket().await {
            Ok(()) => {
                if attempt > 1 {
                    tracing::info!(attempt, "object storage became ready");
                }
                last_error = None;
                break;
            }
            Err(error) => {
                tracing::warn!(attempt, "object storage not ready: {error:#}");
                last_error = Some(error);
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
        }
    }
    if let Some(error) = last_error {
        return Err(error);
    }

    let rocket = app::build(pool, config, storage, Bus::new());
    rocket.launch().await?;
    Ok(())
}
