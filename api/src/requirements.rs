use deadpool_postgres::Pool;
use rocket::form::FromForm;
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::{get, patch, post, State};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit;
use crate::auth::AuthUser;
use crate::error::ApiError;
use crate::events::Bus;
use crate::pagination::{finish, is_after, Cursor, Page, PageQuery};
use crate::params::parse_uuid;

#[derive(Debug, Serialize)]
pub struct RequirementView {
    pub id: Uuid,
    pub title: String,
    pub description: Option<String>,
    pub validity_days: Option<i32>,
    pub created_by: Uuid,
    #[serde(with = "time::serde::rfc3339::option")]
    pub archived_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, FromForm)]
pub struct RequirementQuery {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
    pub include_archived: Option<bool>,
    pub q: Option<String>,
}

impl RequirementQuery {
    fn page(&self) -> PageQuery {
        PageQuery {
            cursor: self.cursor.clone(),
            limit: self.limit,
        }
    }
}

fn validate_title(title: &str) -> Result<String, ApiError> {
    let trimmed = title.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 200 {
        return Err(ApiError::unprocessable(
            "title must be between 1 and 200 characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_description(description: Option<String>) -> Result<Option<String>, ApiError> {
    match description {
        Some(value) if value.chars().count() > 5000 => {
            Err(ApiError::unprocessable("description is too long"))
        }
        Some(value) if value.trim().is_empty() => Ok(None),
        other => Ok(other),
    }
}

fn validate_validity(days: Option<i32>) -> Result<Option<i32>, ApiError> {
    match days {
        Some(0) => Ok(None),
        Some(days) if !(1..=3650).contains(&days) => Err(ApiError::unprocessable(
            "validity_days must be between 1 and 3650",
        )),
        other => Ok(other),
    }
}

#[get("/requirements?<query..>")]
pub async fn list_requirements(
    actor: AuthUser,
    pool: &State<Pool>,
    query: RequirementQuery,
) -> Result<Json<Page<RequirementView>>, ApiError> {
    let _ = actor;
    let include_archived = query.include_archived.unwrap_or(false);
    let page = query.page();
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
            "select id, title, description, validity_days, created_by, archived_at, created_at
             from requirements
             where ($1 or archived_at is null)
               and ($2::timestamptz is null or (created_at, id) < ($2, $3::uuid))
               and ($5::text is null or title ilike $5 or coalesce(description, '') ilike $5)
             order by created_at desc, id desc
             limit $4",
            &[&include_archived, &at, &id, &(limit + 1), &search],
        )
        .await?;
    let items = rows
        .iter()
        .map(|row| RequirementView {
            id: row.get(0),
            title: row.get(1),
            description: row.get(2),
            validity_days: row.get(3),
            created_by: row.get(4),
            archived_at: row.get(5),
            created_at: row.get(6),
        })
        .collect();
    Ok(Json(finish(items, limit, |view| Cursor {
        at: view.created_at,
        id: view.id,
    })))
}

#[derive(Debug, Deserialize)]
pub struct CreateRequirementBody {
    pub title: String,
    pub description: Option<String>,
    pub validity_days: Option<i32>,
}

#[post("/requirements", data = "<body>")]
pub async fn create_requirement(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    body: Json<CreateRequirementBody>,
) -> Result<(Status, Json<RequirementView>), ApiError> {
    actor.require("requirement.manage")?;
    let title = validate_title(&body.title)?;
    let description = validate_description(body.description.clone())?;
    let validity_days = validate_validity(body.validity_days)?;
    let id = Uuid::now_v7();
    let mut client = pool.get().await?;
    let transaction = client.transaction().await?;
    transaction
        .execute(
            "insert into requirements (id, title, description, validity_days, created_by)
             values ($1, $2, $3, $4, $5)",
            &[&id, &title, &description, &validity_days, &actor.id],
        )
        .await?;
    audit::record_scoped(
        &transaction,
        Some(actor.id),
        Some(id),
        None,
        "requirement",
        id,
        "requirement.created",
        serde_json::json!({ "title": title, "validity_days": validity_days }),
    )
    .await?;
    transaction.commit().await?;

    let row = client
        .query_one(
            "select id, title, description, validity_days, created_by, archived_at, created_at
             from requirements where id = $1",
            &[&id],
        )
        .await?;
    bus.emit_all(
        "requirements.changed",
        serde_json::json!({ "requirement_id": id }),
    );
    Ok((
        Status::Created,
        Json(RequirementView {
            id: row.get(0),
            title: row.get(1),
            description: row.get(2),
            validity_days: row.get(3),
            created_by: row.get(4),
            archived_at: row.get(5),
            created_at: row.get(6),
        }),
    ))
}

#[derive(Debug, Deserialize)]
pub struct UpdateRequirementBody {
    pub title: Option<String>,
    pub description: Option<String>,
    pub validity_days: Option<i32>,
    pub archived: Option<bool>,
}

#[patch("/requirements/<requirement_id>", data = "<body>")]
pub async fn update_requirement(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    requirement_id: String,
    body: Json<UpdateRequirementBody>,
) -> Result<Json<RequirementView>, ApiError> {
    let requirement_id = parse_uuid(&requirement_id, "requirement id")?;
    actor.require("requirement.manage")?;
    let mut client = pool.get().await?;
    let row = client
        .query_opt(
            "select id, title, description, validity_days, archived_at
             from requirements where id = $1",
            &[&requirement_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("requirement"))?;

    let current_title: String = row.get(1);
    let current_description: Option<String> = row.get(2);
    let current_validity: Option<i32> = row.get(3);
    let current_archived: Option<OffsetDateTime> = row.get(4);

    let title = match &body.title {
        Some(title) => validate_title(title)?,
        None => current_title,
    };
    let description = match &body.description {
        Some(value) => validate_description(Some(value.clone()))?,
        None => current_description,
    };
    let validity_days = match body.validity_days {
        Some(days) => validate_validity(Some(days))?,
        None => current_validity,
    };
    let archived_at = match body.archived {
        Some(true) => current_archived.or_else(|| Some(OffsetDateTime::now_utc())),
        Some(false) => None,
        None => current_archived,
    };

    let transaction = client.transaction().await?;
    transaction
        .execute(
            "update requirements
             set title = $2, description = $3, validity_days = $4, archived_at = $5
             where id = $1",
            &[
                &requirement_id,
                &title,
                &description,
                &validity_days,
                &archived_at,
            ],
        )
        .await?;
    audit::record_scoped(
        &transaction,
        Some(actor.id),
        Some(requirement_id),
        None,
        "requirement",
        requirement_id,
        "requirement.updated",
        serde_json::json!({
            "title": body.title,
            "description_changed": body.description.is_some(),
            "validity_days": body.validity_days,
            "archived": body.archived,
        }),
    )
    .await?;
    transaction.commit().await?;

    let row = client
        .query_one(
            "select id, title, description, validity_days, created_by, archived_at, created_at
             from requirements where id = $1",
            &[&requirement_id],
        )
        .await?;
    bus.emit_all(
        "requirements.changed",
        serde_json::json!({ "requirement_id": requirement_id }),
    );
    Ok(Json(RequirementView {
        id: row.get(0),
        title: row.get(1),
        description: row.get(2),
        validity_days: row.get(3),
        created_by: row.get(4),
        archived_at: row.get(5),
        created_at: row.get(6),
    }))
}
