use deadpool_postgres::Pool;
use rocket::get;
use rocket::State;

use crate::error::ApiError;

#[get("/health")]
pub async fn health(pool: &State<Pool>) -> Result<&'static str, ApiError> {
    let client = pool.get().await?;
    client.query_one("select 1", &[]).await?;
    Ok("ok")
}
