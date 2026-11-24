use std::io::{self, Write};

use docentra_api::{audit, auth, db};
use uuid::Uuid;

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("error: {error:#}");
        std::process::exit(1);
    }
}

async fn run() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("create-owner") => create_owner(args.collect()).await,
        _ => {
            eprintln!(
                "usage:\n  docentra-admin create-owner --email <email> [--name <display name>]"
            );
            std::process::exit(2);
        }
    }
}

async fn create_owner(args: Vec<String>) -> anyhow::Result<()> {
    let mut email = None;
    let mut name = None;
    let mut iter = args.into_iter();
    while let Some(flag) = iter.next() {
        match flag.as_str() {
            "--email" => email = Some(iter.next().unwrap_or_default()),
            "--name" => name = Some(iter.next().unwrap_or_default()),
            other => anyhow::bail!("unknown argument: {other}"),
        }
    }
    let email =
        auth::normalize_email(&email.ok_or_else(|| anyhow::anyhow!("--email is required"))?);
    if !auth::is_valid_email(&email) {
        anyhow::bail!("invalid email");
    }
    let display_name =
        name.unwrap_or_else(|| email.split('@').next().unwrap_or("owner").to_string());

    eprint!("password for {email}: ");
    io::stderr().flush()?;
    let mut password = String::new();
    io::stdin().read_line(&mut password)?;
    let password = password.trim_end_matches(['\r', '\n']).to_string();
    if password.chars().count() < auth::MIN_PASSWORD_LEN {
        anyhow::bail!(
            "password must be at least {} characters",
            auth::MIN_PASSWORD_LEN
        );
    }

    let config_url =
        std::env::var("DATABASE_URL").map_err(|_| anyhow::anyhow!("DATABASE_URL is required"))?;
    let pool = db::pool(&config_url, 4)?;
    db::migrate(&pool).await?;

    let password_hash = auth::hash_password(password)
        .await
        .map_err(|error| anyhow::anyhow!("{}", error.detail))?;
    let user_id = Uuid::now_v7();
    let mut client = pool.get().await?;
    let transaction = client.transaction().await?;
    transaction
        .execute(
            "insert into users (id, email, password_hash, display_name, is_owner)
             values ($1, $2, $3, $4, true)",
            &[&user_id, &email, &password_hash, &display_name],
        )
        .await
        .map_err(|error| {
            if docentra_api::error::is_unique_violation(&error) {
                anyhow::anyhow!("a user with that email already exists")
            } else {
                error.into()
            }
        })?;
    let admin_role = transaction
        .query_opt("select id from roles order by rank asc limit 1", &[])
        .await?;
    if let Some(row) = admin_role {
        let role_id: Uuid = row.get(0);
        transaction
            .execute(
                "insert into user_roles (user_id, role_id) values ($1, $2)",
                &[&user_id, &role_id],
            )
            .await?;
    }
    audit::record(
        &transaction,
        None,
        "user",
        user_id,
        "user.owner_created",
        serde_json::json!({ "email": email, "display_name": display_name }),
    )
    .await?;
    transaction.commit().await?;

    println!("owner created: {email} ({user_id})");
    Ok(())
}
