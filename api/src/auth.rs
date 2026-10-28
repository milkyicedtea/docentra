use std::collections::HashMap;

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use deadpool_postgres::Pool;
use rand::RngCore;
use rocket::http::{Cookie, CookieJar, SameSite, Status};
use rocket::request::{FromRequest, Outcome};
use rocket::serde::json::Json;
use rocket::time::Duration;
use rocket::{get, post};
use rocket::{Request, State};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::audit;
use crate::config::Config;
use crate::error::ApiError;
use crate::users::{load_roles_for_users, RoleBrief};

pub const SESSION_COOKIE: &str = "docentra_session";
const SESSION_DAYS: i32 = 30;
pub const MIN_PASSWORD_LEN: usize = 10;

#[derive(Debug, Clone)]
pub struct AuthUser {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub is_owner: bool,
    pub is_external: bool,
    pub max_rank: Option<i32>,
    pub permissions: HashMap<String, bool>,
}

impl AuthUser {
    pub fn can(&self, permission: &str) -> bool {
        self.is_owner || self.permissions.get(permission).copied().unwrap_or(false)
    }

    pub fn require(&self, permission: &str) -> Result<(), ApiError> {
        if self.can(permission) {
            Ok(())
        } else {
            Err(ApiError::forbidden(format!(
                "missing permission: {permission}"
            )))
        }
    }

    /// True when the actor's highest role is strictly above `rank`.
    pub fn outranks(&self, rank: i32) -> bool {
        self.is_owner || self.max_rank.map(|own| own < rank).unwrap_or(true)
    }

    pub fn allowed_permissions(&self) -> Vec<String> {
        let mut allowed: Vec<String> = self
            .permissions
            .iter()
            .filter(|(_, allow)| **allow)
            .map(|(key, _)| key.clone())
            .collect();
        allowed.sort();
        allowed
    }
}

#[derive(Debug, Deserialize)]
pub struct LoginBody {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Serialize)]
pub struct MeView {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub is_owner: bool,
    pub is_external: bool,
    pub max_rank: Option<i32>,
    pub permissions: Vec<String>,
    pub roles: Vec<RoleBrief>,
}

impl MeView {
    pub async fn load<C: deadpool_postgres::GenericClient>(
        client: &C,
        user: &AuthUser,
    ) -> Result<Self, ApiError> {
        let roles = load_roles_for_users(client, &[user.id])
            .await?
            .remove(&user.id)
            .unwrap_or_default();
        Ok(Self {
            id: user.id,
            email: user.email.clone(),
            display_name: user.display_name.clone(),
            is_owner: user.is_owner,
            is_external: user.is_external,
            max_rank: user.max_rank,
            permissions: user.allowed_permissions(),
            roles,
        })
    }
}

pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

pub fn is_valid_email(email: &str) -> bool {
    let mut parts = email.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    !local.is_empty() && domain.contains('.') && parts.next().is_none() && email.len() <= 320
}

pub fn random_token() -> String {
    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn hash_token(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

pub async fn hash_password(password: String) -> Result<String, ApiError> {
    tokio::task::spawn_blocking(move || {
        let mut salt_bytes = [0u8; 16];
        rand::rng().fill_bytes(&mut salt_bytes);
        let salt = SaltString::encode_b64(&salt_bytes)
            .map_err(|error| ApiError::internal(anyhow::anyhow!("salt: {error}")))?;
        Argon2::default()
            .hash_password(password.as_bytes(), &salt)
            .map(|hash| hash.to_string())
            .map_err(|error| ApiError::internal(anyhow::anyhow!("hash password: {error}")))
    })
    .await
    .map_err(|error| ApiError::internal(anyhow::anyhow!("password task: {error}")))?
}

pub async fn verify_password(password: String, hash: String) -> bool {
    tokio::task::spawn_blocking(move || match PasswordHash::new(&hash) {
        Ok(parsed) => Argon2::default()
            .verify_password(password.as_bytes(), &parsed)
            .is_ok(),
        Err(_) => false,
    })
    .await
    .unwrap_or(false)
}

async fn load_auth_user<C: deadpool_postgres::GenericClient>(
    client: &C,
    user_id: Uuid,
) -> Result<AuthUser, ApiError> {
    let row = client
        .query_one(
            "select id, email, display_name, is_owner, is_external from users where id = $1",
            &[&user_id],
        )
        .await?;

    let permissions = load_permission_rows(client, user_id).await?;
    let max_rank = client
        .query_one(
            "select min(r.rank) from user_roles ur join roles r on r.id = ur.role_id
             where ur.user_id = $1",
            &[&user_id],
        )
        .await?
        .get::<_, Option<i32>>(0);

    Ok(AuthUser {
        id: row.get(0),
        email: row.get(1),
        display_name: row.get(2),
        is_owner: row.get(3),
        is_external: row.get(4),
        max_rank,
        permissions,
    })
}

async fn load_permission_rows<C: deadpool_postgres::GenericClient>(
    client: &C,
    user_id: Uuid,
) -> Result<HashMap<String, bool>, ApiError> {
    let rows = client
        .query(
            "select rp.permission, rp.allow
             from user_roles ur
             join roles r on r.id = ur.role_id
             join role_permissions rp on rp.role_id = r.id
             where ur.user_id = $1
             order by rp.permission, r.rank asc",
            &[&user_id],
        )
        .await?;
    let mut permissions = HashMap::with_capacity(rows.len());
    for row in rows {
        let key: String = row.get(0);
        let allow: bool = row.get(1);
        permissions.entry(key).or_insert(allow);
    }
    Ok(permissions)
}

/// Resolves the explicit allow/deny of the highest-authority role.
pub fn resolve_permission(rows: &[(i32, bool)]) -> bool {
    rows.iter()
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, allow)| *allow)
        .unwrap_or(false)
}

pub async fn load_auth_user_by_token(
    pool: &Pool,
    token: &str,
) -> Result<Option<AuthUser>, ApiError> {
    let client = pool.get().await?;
    let token_hash = hash_token(token);
    let row = client
        .query_opt(
            "select u.id
             from sessions s join users u on u.id = s.user_id
             where s.token_hash = $1 and s.revoked_at is null
               and s.expires_at > now() and u.disabled_at is null",
            &[&token_hash],
        )
        .await?;
    match row {
        Some(row) => Ok(Some(load_auth_user(&client, row.get(0)).await?)),
        None => Ok(None),
    }
}

pub async fn create_session(pool: &Pool, user_id: Uuid) -> Result<String, ApiError> {
    let token = random_token();
    let client = pool.get().await?;
    client
        .execute(
            "insert into sessions (id, user_id, token_hash, expires_at)
             values ($1, $2, $3, now() + make_interval(days => $4))",
            &[
                &Uuid::now_v7(),
                &user_id,
                &hash_token(&token),
                &SESSION_DAYS,
            ],
        )
        .await?;
    Ok(token)
}

fn session_cookie(token: String, secure: bool) -> Cookie<'static> {
    Cookie::build((SESSION_COOKIE, token))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(secure)
        .max_age(Duration::days(i64::from(SESSION_DAYS)))
        .build()
}

#[get("/me")]
pub async fn me(user: AuthUser, pool: &State<Pool>) -> Result<Json<MeView>, ApiError> {
    let client = pool.get().await?;
    Ok(Json(MeView::load(&client, &user).await?))
}

#[post("/auth/login", data = "<body>")]
pub async fn login(
    pool: &State<Pool>,
    config: &State<Config>,
    cookies: &CookieJar<'_>,
    body: Json<LoginBody>,
) -> Result<Json<MeView>, ApiError> {
    let email = normalize_email(&body.email);
    if email.is_empty() || body.password.is_empty() {
        return Err(ApiError::bad_request("email and password are required"));
    }

    let client = pool.get().await?;
    let row = client
        .query_opt(
            "select id, password_hash from users
             where lower(email) = lower($1) and disabled_at is null",
            &[&email],
        )
        .await?;
    let Some(row) = row else {
        return Err(ApiError::unauthorized());
    };
    let user_id: Uuid = row.get(0);
    let password_hash: String = row.get(1);
    if !verify_password(body.password.clone(), password_hash).await {
        return Err(ApiError::unauthorized());
    }

    let token = create_session(pool, user_id).await?;
    cookies.add(session_cookie(token, config.session_secure));

    audit::record(
        &client,
        Some(user_id),
        "user",
        user_id,
        "auth.login",
        serde_json::json!({}),
    )
    .await?;
    let user = load_auth_user(&client, user_id).await?;
    Ok(Json(MeView::load(&client, &user).await?))
}

#[post("/auth/logout")]
pub async fn logout(pool: &State<Pool>, cookies: &CookieJar<'_>) -> Result<Status, ApiError> {
    if let Some(cookie) = cookies.get(SESSION_COOKIE) {
        let token_hash = hash_token(cookie.value());
        let client = pool.get().await?;
        client
            .execute(
                "update sessions set revoked_at = now()
                 where token_hash = $1 and revoked_at is null",
                &[&token_hash],
            )
            .await?;
    }
    cookies.remove(Cookie::build(SESSION_COOKIE).path("/").build());
    Ok(Status::NoContent)
}

#[rocket::async_trait]
impl<'r> FromRequest<'r> for AuthUser {
    type Error = ApiError;

    async fn from_request(request: &'r Request<'_>) -> Outcome<Self, Self::Error> {
        let Some(cookie) = request.cookies().get(SESSION_COOKIE) else {
            return Outcome::Error((Status::Unauthorized, ApiError::unauthorized()));
        };
        let Some(pool) = request.rocket().state::<Pool>() else {
            return Outcome::Error((
                Status::InternalServerError,
                ApiError::internal(anyhow::anyhow!("database pool missing from state")),
            ));
        };
        match load_auth_user_by_token(pool, cookie.value()).await {
            Ok(Some(user)) => Outcome::Success(user),
            Ok(None) => Outcome::Error((Status::Unauthorized, ApiError::unauthorized())),
            Err(error) => Outcome::Error((Status::InternalServerError, error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn highest_authority_explicit_row_wins() {
        // lower rank = higher authority
        assert!(resolve_permission(&[(10, true), (50, false)]));
        assert!(!resolve_permission(&[(10, false), (50, true)]));
        assert!(resolve_permission(&[(30, false), (10, true), (50, false)]));
    }

    #[test]
    fn absence_is_denied() {
        assert!(!resolve_permission(&[]));
    }

    #[test]
    fn email_normalization() {
        assert!(is_valid_email("a@example.com"));
        assert!(!is_valid_email("a@example"));
        assert!(!is_valid_email("a@@example.com"));
        assert!(!is_valid_email("no-at-sign"));
    }

    #[test]
    fn token_hash_is_stable() {
        let token = "abc";
        assert_eq!(hash_token(token), hash_token(token));
        assert_ne!(hash_token(token), hash_token("abd"));
        assert_ne!(token.as_bytes(), hash_token(token).as_slice());
    }
}
