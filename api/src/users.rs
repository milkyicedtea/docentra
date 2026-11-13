use std::collections::HashMap;

use deadpool_postgres::Pool;
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::{get, patch, post, State};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit;
use crate::auth::{hash_password, is_valid_email, normalize_email, AuthUser, MIN_PASSWORD_LEN};
use crate::error::{is_unique_violation, ApiError};
use crate::events::Bus;
use crate::pagination::{finish, is_after, Cursor, Page, PageQuery};
use crate::params::parse_uuid;

#[derive(Debug, Clone, Serialize)]
pub struct RoleBrief {
    pub id: Uuid,
    pub name: String,
    pub rank: i32,
}

#[derive(Debug, Serialize)]
pub struct RolePermissionView {
    pub key: String,
    pub allow: bool,
}

#[derive(Debug, Serialize)]
pub struct RoleView {
    pub id: Uuid,
    pub name: String,
    pub rank: i32,
    pub is_default: bool,
    pub permissions: Vec<RolePermissionView>,
}

#[derive(Debug, Serialize)]
pub struct UserView {
    pub id: Uuid,
    pub email: String,
    pub display_name: String,
    pub is_owner: bool,
    pub is_external: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    pub disabled_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub roles: Vec<RoleBrief>,
}

pub async fn load_roles_for_users<C: deadpool_postgres::GenericClient>(
    client: &C,
    user_ids: &[Uuid],
) -> Result<HashMap<Uuid, Vec<RoleBrief>>, ApiError> {
    if user_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let ids = user_ids.to_vec();
    let rows = client
        .query(
            "select ur.user_id, r.id, r.name, r.rank
             from user_roles ur join roles r on r.id = ur.role_id
             where ur.user_id = any($1)
             order by r.rank asc",
            &[&ids],
        )
        .await?;
    let mut roles: HashMap<Uuid, Vec<RoleBrief>> = HashMap::with_capacity(user_ids.len());
    for row in rows {
        roles.entry(row.get(0)).or_default().push(RoleBrief {
            id: row.get(1),
            name: row.get(2),
            rank: row.get(3),
        });
    }
    Ok(roles)
}

async fn user_view<C: deadpool_postgres::GenericClient>(
    client: &C,
    user_id: Uuid,
) -> Result<UserView, ApiError> {
    let row = client
        .query_opt(
            "select id, email, display_name, is_owner, is_external, disabled_at, created_at
             from users where id = $1",
            &[&user_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("user"))?;
    let mut roles = load_roles_for_users(client, &[user_id]).await?;
    Ok(UserView {
        id: row.get(0),
        email: row.get(1),
        display_name: row.get(2),
        is_owner: row.get(3),
        is_external: row.get(4),
        disabled_at: row.get(5),
        created_at: row.get(6),
        roles: roles.remove(&user_id).unwrap_or_default(),
    })
}

#[derive(Debug, rocket::form::FromForm)]
pub struct UserQuery {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
    pub q: Option<String>,
}

#[get("/users?<query..>")]
pub async fn list_users(
    actor: AuthUser,
    pool: &State<Pool>,
    query: UserQuery,
) -> Result<Json<Page<UserView>>, ApiError> {
    if !actor.can("user.manage") && !actor.can("assignment.manage") {
        return Err(ApiError::forbidden("missing permission: user.manage"));
    }
    let page = PageQuery {
        cursor: query.cursor.clone(),
        limit: query.limit,
    };
    let cursor = page.cursor()?;
    let limit = page.limit();
    let (at, id) = is_after(cursor);
    let search = query
        .q
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| format!("%{text}%"));
    let client = pool.get().await?;
    let rows = client
        .query(
            "select id, email, display_name, is_owner, is_external, disabled_at, created_at
             from users
             where ($1::timestamptz is null or (created_at, id) < ($1, $2::uuid))
               and ($4::text is null or display_name ilike $4 or email ilike $4)
             order by created_at desc, id desc
             limit $3",
            &[&at, &id, &(limit + 1), &search],
        )
        .await?;

    let mut views = Vec::with_capacity(rows.len());
    for row in &rows {
        views.push(UserView {
            id: row.get(0),
            email: row.get(1),
            display_name: row.get(2),
            is_owner: row.get(3),
            is_external: row.get(4),
            disabled_at: row.get(5),
            created_at: row.get(6),
            roles: Vec::new(),
        });
    }
    let ids: Vec<Uuid> = views.iter().map(|view| view.id).collect();
    let mut roles = load_roles_for_users(&client, &ids).await?;
    for view in &mut views {
        view.roles = roles.remove(&view.id).unwrap_or_default();
    }
    Ok(Json(finish(views, limit, |view| Cursor {
        at: view.created_at,
        id: view.id,
    })))
}

#[derive(Debug, Deserialize)]
pub struct CreateUserBody {
    pub email: String,
    pub display_name: String,
    pub password: String,
    #[serde(default)]
    pub role_ids: Vec<Uuid>,
    #[serde(default)]
    pub is_external: bool,
}

async fn load_role_rows<C: deadpool_postgres::GenericClient>(
    client: &C,
    role_ids: &[Uuid],
) -> Result<Vec<(Uuid, i32)>, ApiError> {
    if role_ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids = role_ids.to_vec();
    let rows = client
        .query("select id, rank from roles where id = any($1)", &[&ids])
        .await?;
    Ok(rows.iter().map(|row| (row.get(0), row.get(1))).collect())
}

async fn ensure_roles_assignable<C: deadpool_postgres::GenericClient>(
    client: &C,
    actor: &AuthUser,
    role_ids: &[Uuid],
) -> Result<(), ApiError> {
    if role_ids.is_empty() {
        return Ok(());
    }
    let roles = load_role_rows(client, role_ids).await?;
    if roles.len() != role_ids.len() {
        return Err(ApiError::unprocessable("unknown role"));
    }
    if actor.is_owner {
        return Ok(());
    }
    for (_, rank) in &roles {
        if !actor.outranks(*rank) {
            return Err(ApiError::forbidden(
                "cannot assign a role at or above your authority",
            ));
        }
    }
    let ids = role_ids.to_vec();
    let rows = client
        .query(
            "select permission from role_permissions
             where role_id = any($1) and allow order by permission",
            &[&ids],
        )
        .await?;
    for row in rows {
        let permission: String = row.get(0);
        if !actor.can(&permission) {
            return Err(ApiError::forbidden(format!(
                "cannot grant permission you do not hold: {permission}"
            )));
        }
    }
    Ok(())
}

fn validate_display_name(name: &str) -> Result<String, ApiError> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(ApiError::unprocessable("display_name is required"));
    }
    if trimmed.chars().count() > 120 {
        return Err(ApiError::unprocessable("display_name is too long"));
    }
    Ok(trimmed.to_string())
}

fn validate_password(password: &str) -> Result<(), ApiError> {
    if password.chars().count() < MIN_PASSWORD_LEN {
        return Err(ApiError::unprocessable(format!(
            "password must be at least {MIN_PASSWORD_LEN} characters"
        )));
    }
    if password.len() > 1024 {
        return Err(ApiError::unprocessable("password is too long"));
    }
    Ok(())
}

#[post("/users", data = "<body>")]
pub async fn create_user(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    body: Json<CreateUserBody>,
) -> Result<(Status, Json<UserView>), ApiError> {
    actor.require("user.manage")?;
    let email = normalize_email(&body.email);
    if !is_valid_email(&email) {
        return Err(ApiError::unprocessable("invalid email"));
    }
    let display_name = validate_display_name(&body.display_name)?;
    validate_password(&body.password)?;

    let mut client = pool.get().await?;
    ensure_roles_assignable(&client, &actor, &body.role_ids).await?;

    let mut role_ids = body.role_ids.clone();
    if role_ids.is_empty() {
        if let Some(row) = client
            .query_opt("select id from roles where is_default limit 1", &[])
            .await?
        {
            role_ids.push(row.get(0));
        }
    }

    let password_hash = hash_password(body.password.clone()).await?;
    let user_id = Uuid::now_v7();
    let transaction = client.transaction().await?;
    let inserted = transaction
        .execute(
            "insert into users (id, email, password_hash, display_name, is_external)
             values ($1, $2, $3, $4, $5)",
            &[
                &user_id,
                &email,
                &password_hash,
                &display_name,
                &body.is_external,
            ],
        )
        .await;
    if let Err(error) = inserted {
        if is_unique_violation(&error) {
            return Err(ApiError::conflict("a user with that email already exists"));
        }
        return Err(error.into());
    }
    for role_id in &role_ids {
        transaction
            .execute(
                "insert into user_roles (user_id, role_id) values ($1, $2)",
                &[&user_id, role_id],
            )
            .await?;
    }
    audit::record(
        &transaction,
        Some(actor.id),
        "user",
        user_id,
        "user.created",
        serde_json::json!({ "email": email, "role_ids": role_ids, "is_external": body.is_external }),
    )
    .await?;
    transaction.commit().await?;

    let view = user_view(&client, user_id).await?;
    bus.emit_all("users.changed", serde_json::json!({ "user_id": user_id }));
    Ok((Status::Created, Json(view)))
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserBody {
    pub display_name: Option<String>,
    pub password: Option<String>,
    pub is_external: Option<bool>,
    pub disabled: Option<bool>,
    pub role_ids: Option<Vec<Uuid>>,
}

#[patch("/users/<user_id>", data = "<body>")]
pub async fn update_user(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    user_id: String,
    body: Json<UpdateUserBody>,
) -> Result<Json<UserView>, ApiError> {
    let user_id = parse_uuid(&user_id, "user id")?;
    actor.require("user.manage")?;
    let mut client = pool.get().await?;
    let row = client
        .query_opt(
            "select id, display_name, password_hash, is_external, disabled_at, is_owner
             from users where id = $1",
            &[&user_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("user"))?;

    let target_is_owner: bool = row.get(5);
    if target_is_owner && !actor.is_owner {
        return Err(ApiError::forbidden("cannot modify an owner"));
    }

    let target_max_rank: Option<i32> = client
        .query_one(
            "select min(r.rank) from user_roles ur join roles r on r.id = ur.role_id
             where ur.user_id = $1",
            &[&user_id],
        )
        .await?
        .get(0);
    let may_manage = actor.is_owner || actor.outranks(target_max_rank.unwrap_or(i32::MAX));

    if (body.role_ids.is_some() || body.disabled.is_some()) && !may_manage {
        return Err(ApiError::forbidden(
            "cannot manage a user at or above your authority",
        ));
    }
    if user_id == actor.id && body.disabled == Some(true) {
        return Err(ApiError::unprocessable(
            "you cannot disable your own account",
        ));
    }
    if let Some(role_ids) = &body.role_ids {
        ensure_roles_assignable(&client, &actor, role_ids).await?;
    }

    let display_name = match &body.display_name {
        Some(name) => Some(validate_display_name(name)?),
        None => None,
    };
    let password_hash = match &body.password {
        Some(password) => {
            validate_password(password)?;
            Some(hash_password(password.clone()).await?)
        }
        None => None,
    };

    let current_display_name: String = row.get(1);
    let current_hash: String = row.get(2);
    let current_external: bool = row.get(3);
    let current_disabled: Option<OffsetDateTime> = row.get(4);

    let next_display_name = display_name.unwrap_or(current_display_name);
    let next_hash = password_hash.unwrap_or(current_hash);
    let next_external = body.is_external.unwrap_or(current_external);
    let next_disabled = match body.disabled {
        Some(true) => current_disabled.or_else(|| Some(OffsetDateTime::now_utc())),
        Some(false) => None,
        None => current_disabled,
    };

    let transaction = client.transaction().await?;
    transaction
        .execute(
            "update users
             set display_name = $2, password_hash = $3, is_external = $4, disabled_at = $5
             where id = $1",
            &[
                &user_id,
                &next_display_name,
                &next_hash,
                &next_external,
                &next_disabled,
            ],
        )
        .await?;
    if let Some(role_ids) = &body.role_ids {
        transaction
            .execute("delete from user_roles where user_id = $1", &[&user_id])
            .await?;
        for role_id in role_ids {
            transaction
                .execute(
                    "insert into user_roles (user_id, role_id) values ($1, $2)",
                    &[&user_id, role_id],
                )
                .await?;
        }
    }
    audit::record(
        &transaction,
        Some(actor.id),
        "user",
        user_id,
        "user.updated",
        serde_json::json!({
            "display_name": body.display_name,
            "password_changed": body.password.is_some(),
            "is_external": body.is_external,
            "disabled": body.disabled,
            "role_ids": body.role_ids,
        }),
    )
    .await?;
    transaction.commit().await?;

    let view = user_view(&client, user_id).await?;
    bus.emit_all("users.changed", serde_json::json!({ "user_id": user_id }));
    Ok(Json(view))
}

#[get("/permissions")]
pub async fn list_permissions(pool: &State<Pool>) -> Result<Json<Vec<String>>, ApiError> {
    let client = pool.get().await?;
    let keys = client
        .query("select key from permissions order by key", &[])
        .await?
        .iter()
        .map(|row| row.get::<_, String>(0))
        .collect();
    Ok(Json(keys))
}

#[get("/roles")]
pub async fn list_roles(
    actor: AuthUser,
    pool: &State<Pool>,
) -> Result<Json<Vec<RoleView>>, ApiError> {
    let _ = actor;
    let client = pool.get().await?;
    let role_rows = client
        .query(
            "select id, name, rank, is_default from roles order by rank asc",
            &[],
        )
        .await?;
    let permission_rows = client
        .query(
            "select role_id, permission, allow from role_permissions order by permission asc",
            &[],
        )
        .await?;
    let mut permissions: HashMap<Uuid, Vec<RolePermissionView>> = HashMap::new();
    for row in permission_rows {
        permissions
            .entry(row.get(0))
            .or_default()
            .push(RolePermissionView {
                key: row.get(1),
                allow: row.get(2),
            });
    }
    let roles = role_rows
        .iter()
        .map(|row| {
            let id: Uuid = row.get(0);
            RoleView {
                id,
                name: row.get(1),
                rank: row.get(2),
                is_default: row.get(3),
                permissions: permissions.remove(&id).unwrap_or_default(),
            }
        })
        .collect();
    Ok(Json(roles))
}

#[derive(Debug, Deserialize, Clone)]
pub struct RolePermissionInput {
    pub key: String,
    pub allow: bool,
}

#[derive(Debug, Deserialize)]
pub struct CreateRoleBody {
    pub name: String,
    pub rank: i32,
    #[serde(default)]
    pub is_default: bool,
    #[serde(default)]
    pub permissions: Vec<RolePermissionInput>,
}

fn validate_role_name(name: &str) -> Result<String, ApiError> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 80 {
        return Err(ApiError::unprocessable(
            "role name must be between 1 and 80 characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn permission_map(permissions: &[RolePermissionInput]) -> Result<Vec<(String, bool)>, ApiError> {
    let mut map = HashMap::new();
    for permission in permissions {
        if map
            .insert(permission.key.clone(), permission.allow)
            .is_some()
        {
            return Err(ApiError::unprocessable(format!(
                "duplicate permission: {}",
                permission.key
            )));
        }
    }
    let mut entries: Vec<(String, bool)> = map.into_iter().collect();
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

async fn ensure_permissions_exist<C: deadpool_postgres::GenericClient>(
    client: &C,
    entries: &[(String, bool)],
) -> Result<(), ApiError> {
    if entries.is_empty() {
        return Ok(());
    }
    let keys: Vec<String> = entries.iter().map(|(key, _)| key.clone()).collect();
    let rows = client
        .query("select key from permissions where key = any($1)", &[&keys])
        .await?;
    if rows.len() != keys.len() {
        return Err(ApiError::unprocessable("unknown permission"));
    }
    Ok(())
}

fn ensure_grants_allowed(actor: &AuthUser, entries: &[(String, bool)]) -> Result<(), ApiError> {
    if actor.is_owner {
        return Ok(());
    }
    for (key, allow) in entries {
        if *allow && !actor.can(key) {
            return Err(ApiError::forbidden(format!(
                "cannot grant permission you do not hold: {key}"
            )));
        }
    }
    Ok(())
}

async fn load_role_view<C: deadpool_postgres::GenericClient>(
    client: &C,
    role_id: Uuid,
) -> Result<RoleView, ApiError> {
    let row = client
        .query_opt(
            "select id, name, rank, is_default from roles where id = $1",
            &[&role_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("role"))?;
    let permissions = client
        .query(
            "select permission, allow from role_permissions where role_id = $1 order by permission",
            &[&role_id],
        )
        .await?
        .iter()
        .map(|row| RolePermissionView {
            key: row.get(0),
            allow: row.get(1),
        })
        .collect();
    Ok(RoleView {
        id: row.get(0),
        name: row.get(1),
        rank: row.get(2),
        is_default: row.get(3),
        permissions,
    })
}

#[post("/roles", data = "<body>")]
pub async fn create_role(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    body: Json<CreateRoleBody>,
) -> Result<(Status, Json<RoleView>), ApiError> {
    actor.require("role.manage")?;
    let name = validate_role_name(&body.name)?;
    if body.rank < 0 {
        return Err(ApiError::unprocessable("rank must be >= 0"));
    }
    if !actor.outranks(body.rank) {
        return Err(ApiError::forbidden(
            "cannot create a role at or above your authority",
        ));
    }
    let entries = permission_map(&body.permissions)?;
    let mut client = pool.get().await?;
    ensure_permissions_exist(&client, &entries).await?;
    ensure_grants_allowed(&actor, &entries)?;

    let role_id = Uuid::now_v7();
    let transaction = client.transaction().await?;
    if body.is_default {
        transaction
            .execute("update roles set is_default = false where is_default", &[])
            .await?;
    }
    let inserted = transaction
        .execute(
            "insert into roles (id, name, rank, is_default) values ($1, $2, $3, $4)",
            &[&role_id, &name, &body.rank, &body.is_default],
        )
        .await;
    if let Err(error) = inserted {
        if is_unique_violation(&error) {
            return Err(ApiError::conflict(
                "a role with that name or rank already exists",
            ));
        }
        return Err(error.into());
    }
    for (key, allow) in &entries {
        transaction
            .execute(
                "insert into role_permissions (role_id, permission, allow) values ($1, $2, $3)",
                &[&role_id, key, allow],
            )
            .await?;
    }
    audit::record(
        &transaction,
        Some(actor.id),
        "role",
        role_id,
        "role.created",
        serde_json::json!({ "name": name, "rank": body.rank, "is_default": body.is_default }),
    )
    .await?;
    transaction.commit().await?;

    bus.emit_all("roles.changed", serde_json::json!({ "role_id": role_id }));
    Ok((
        Status::Created,
        Json(load_role_view(&client, role_id).await?),
    ))
}

#[derive(Debug, Deserialize)]
pub struct UpdateRoleBody {
    pub name: Option<String>,
    pub rank: Option<i32>,
    pub is_default: Option<bool>,
    pub permissions: Option<Vec<RolePermissionInput>>,
}

#[patch("/roles/<role_id>", data = "<body>")]
pub async fn update_role(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    role_id: String,
    body: Json<UpdateRoleBody>,
) -> Result<Json<RoleView>, ApiError> {
    let role_id = parse_uuid(&role_id, "role id")?;
    actor.require("role.manage")?;
    let mut client = pool.get().await?;
    let row = client
        .query_opt(
            "select id, name, rank, is_default from roles where id = $1",
            &[&role_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("role"))?;
    let current_name: String = row.get(1);
    let current_rank: i32 = row.get(2);
    let current_default: bool = row.get(3);
    if !actor.outranks(current_rank) {
        return Err(ApiError::forbidden(
            "cannot modify a role at or above your authority",
        ));
    }

    let name = match &body.name {
        Some(name) => Some(validate_role_name(name)?),
        None => None,
    };
    let rank = match body.rank {
        Some(rank) => {
            if rank < 0 {
                return Err(ApiError::unprocessable("rank must be >= 0"));
            }
            if !actor.outranks(rank) {
                return Err(ApiError::forbidden(
                    "cannot move a role to or above your authority",
                ));
            }
            Some(rank)
        }
        None => None,
    };
    let entries = match &body.permissions {
        Some(permissions) => {
            let entries = permission_map(permissions)?;
            ensure_permissions_exist(&client, &entries).await?;
            ensure_grants_allowed(&actor, &entries)?;
            Some(entries)
        }
        None => None,
    };

    let transaction = client.transaction().await?;
    let is_default = body.is_default.unwrap_or(current_default);
    if is_default && !current_default {
        transaction
            .execute("update roles set is_default = false where is_default", &[])
            .await?;
    }
    let updated = transaction
        .execute(
            "update roles set name = $2, rank = $3, is_default = $4 where id = $1",
            &[
                &role_id,
                &name.unwrap_or(current_name),
                &rank.unwrap_or(current_rank),
                &is_default,
            ],
        )
        .await;
    if let Err(error) = updated {
        if is_unique_violation(&error) {
            return Err(ApiError::conflict(
                "a role with that name or rank already exists",
            ));
        }
        return Err(error.into());
    }
    if let Some(entries) = &entries {
        transaction
            .execute(
                "delete from role_permissions where role_id = $1",
                &[&role_id],
            )
            .await?;
        for (key, allow) in entries {
            transaction
                .execute(
                    "insert into role_permissions (role_id, permission, allow) values ($1, $2, $3)",
                    &[&role_id, key, allow],
                )
                .await?;
        }
    }
    audit::record(
        &transaction,
        Some(actor.id),
        "role",
        role_id,
        "role.updated",
        serde_json::json!({
            "name": body.name,
            "rank": body.rank,
            "is_default": body.is_default,
            "permissions": &entries,
        }),
    )
    .await?;
    transaction.commit().await?;

    bus.emit_all("roles.changed", serde_json::json!({ "role_id": role_id }));
    Ok(Json(load_role_view(&client, role_id).await?))
}
