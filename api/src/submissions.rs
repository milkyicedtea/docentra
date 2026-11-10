use std::collections::HashMap;

use deadpool_postgres::Pool;
use rocket::form::FromForm;
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::{delete, get, post, State};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::audit;
use crate::auth::AuthUser;
use crate::error::ApiError;
use crate::events::Bus;
use crate::pagination::{finish, is_after, Cursor, Page, PageQuery};
use crate::params::parse_uuid;
use crate::storage::{storage_key, Storage};

const MAX_FILE_BYTES: i64 = 25 * 1024 * 1024;
const PRESIGN_PUT_TTL_SECONDS: i64 = 15 * 60;
const PRESIGN_GET_TTL_SECONDS: i64 = 5 * 60;

const ALLOWED_CONTENT_TYPES: &[&str] = &[
    "application/pdf",
    "application/msword",
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    "application/vnd.ms-excel",
    "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    "image/png",
    "image/jpeg",
    "image/webp",
    "text/plain",
    "text/csv",
];

#[derive(Debug, Clone, Serialize)]
pub struct SubmissionBrief {
    pub id: Uuid,
    pub status: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub submitted_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UserBrief {
    pub id: Uuid,
    pub display_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RequirementBrief {
    pub id: Uuid,
    pub title: String,
    pub description: Option<String>,
    pub validity_days: Option<i32>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileView {
    pub id: Uuid,
    pub original_filename: String,
    pub content_type: String,
    pub size_bytes: i64,
    #[serde(with = "time::serde::rfc3339::option")]
    pub uploaded_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Serialize)]
pub struct SubmissionView {
    pub id: Uuid,
    pub assignment_id: Uuid,
    pub status: String,
    pub note: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub submitted_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
    pub decision_reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub submitted_by: UserBrief,
    pub files: Vec<FileView>,
}

pub async fn load_submission_views<C: deadpool_postgres::GenericClient>(
    client: &C,
    assignment_ids: &[Uuid],
    only_user: Option<Uuid>,
) -> Result<Vec<SubmissionView>, ApiError> {
    if assignment_ids.is_empty() {
        return Ok(Vec::new());
    }
    let ids = assignment_ids.to_vec();
    let filter_user = only_user;
    let (sql, params): (&str, Vec<&(dyn tokio_postgres::types::ToSql + Sync)>) =
        if filter_user.is_some() {
            (
                "select s.id, s.assignment_id, s.status, s.note, s.submitted_at, s.decided_at,
                        s.decision_reason, s.created_at, u.id, u.display_name
                 from submissions s join users u on u.id = s.assignee_user_id
                 where s.assignment_id = any($1) and s.assignee_user_id = $2
                 order by s.created_at desc",
                vec![&ids, &filter_user],
            )
        } else {
            (
                "select s.id, s.assignment_id, s.status, s.note, s.submitted_at, s.decided_at,
                        s.decision_reason, s.created_at, u.id, u.display_name
                 from submissions s join users u on u.id = s.assignee_user_id
                 where s.assignment_id = any($1)
                 order by s.created_at desc",
                vec![&ids],
            )
        };
    let rows = client.query(sql, &params).await?;
    let mut views: Vec<SubmissionView> = rows
        .iter()
        .map(|row| SubmissionView {
            id: row.get(0),
            assignment_id: row.get(1),
            status: row.get(2),
            note: row.get(3),
            submitted_at: row.get(4),
            decided_at: row.get(5),
            decision_reason: row.get(6),
            created_at: row.get(7),
            submitted_by: UserBrief {
                id: row.get(8),
                display_name: row.get(9),
            },
            files: Vec::new(),
        })
        .collect();
    if views.is_empty() {
        return Ok(views);
    }
    let submission_ids: Vec<Uuid> = views.iter().map(|view| view.id).collect();
    let file_rows = client
        .query(
            "select id, submission_id, original_filename, content_type, size_bytes,
                    uploaded_at, created_at
             from submission_files
             where submission_id = any($1)
             order by created_at asc",
            &[&submission_ids],
        )
        .await?;
    let mut files: HashMap<Uuid, Vec<FileView>> = HashMap::new();
    for row in file_rows {
        files.entry(row.get(1)).or_default().push(FileView {
            id: row.get(0),
            original_filename: row.get(2),
            content_type: row.get(3),
            size_bytes: row.get(4),
            uploaded_at: row.get(5),
            created_at: row.get(6),
        });
    }
    for view in &mut views {
        view.files = files.remove(&view.id).unwrap_or_default();
    }
    Ok(views)
}

pub async fn load_submission_view<C: deadpool_postgres::GenericClient>(
    client: &C,
    submission_id: Uuid,
) -> Result<SubmissionView, ApiError> {
    let assignment_id: Uuid = client
        .query_opt(
            "select assignment_id from submissions where id = $1",
            &[&submission_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("submission"))?
        .get(0);
    let views = load_submission_views(client, &[assignment_id], None).await?;
    views
        .into_iter()
        .find(|view| view.id == submission_id)
        .ok_or_else(|| ApiError::not_found("submission"))
}

pub struct SubmissionContext {
    pub submission_id: Uuid,
    pub assignment_id: Uuid,
    pub status: String,
    pub assignee_id: Uuid,
    pub requirement: RequirementBrief,
}

pub async fn load_submission_context<C: deadpool_postgres::GenericClient>(
    client: &C,
    submission_id: Uuid,
) -> Result<SubmissionContext, ApiError> {
    let row = client
        .query_opt(
            "select s.id, s.assignment_id, s.status, s.assignee_user_id,
                    r.id, r.title, r.description, r.validity_days
             from submissions s
             join assignments a on a.id = s.assignment_id
             join requirements r on r.id = a.requirement_id
             where s.id = $1",
            &[&submission_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("submission"))?;
    Ok(SubmissionContext {
        submission_id: row.get(0),
        assignment_id: row.get(1),
        status: row.get(2),
        assignee_id: row.get(3),
        requirement: RequirementBrief {
            id: row.get(4),
            title: row.get(5),
            description: row.get(6),
            validity_days: row.get(7),
        },
    })
}

pub fn may_view_submission(actor: &AuthUser, assignee_id: Uuid) -> bool {
    actor.id == assignee_id
        || actor.can("submission.review")
        || actor.can("audit.read")
        || actor.can("assignment.manage")
}

#[post("/assignments/<assignment_id>/submissions")]
pub async fn create_submission(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    assignment_id: String,
) -> Result<(Status, Json<SubmissionView>), ApiError> {
    let assignment_id = parse_uuid(&assignment_id, "assignment id")?;
    let client = pool.get().await?;
    let row = client
        .query_opt(
            "select requirement_id, status, expires_at from assignment_targets
             where assignment_id = $1 and user_id = $2",
            &[&assignment_id, &actor.id],
        )
        .await?
        .ok_or_else(|| ApiError::forbidden("you are not assigned this requirement"))?;
    let requirement_id: Uuid = row.get(0);
    let status: String = row.get(1);
    let expires_at: Option<OffsetDateTime> = row.get(2);

    let effective = effective_status(&status, expires_at);
    if !matches!(effective.as_str(), "pending" | "rejected" | "expired") {
        return Err(ApiError::conflict(
            "this assignment is not open for a new submission",
        ));
    }

    let submission_id = Uuid::now_v7();
    let inserted = client
        .execute(
            "insert into submissions (id, assignment_id, assignee_user_id)
             values ($1, $2, $3)",
            &[&submission_id, &assignment_id, &actor.id],
        )
        .await;
    if let Err(error) = inserted {
        if crate::error::is_unique_violation(&error) {
            return Err(ApiError::conflict(
                "an open submission already exists for this person",
            ));
        }
        return Err(error.into());
    }
    audit::record_scoped(
        &client,
        Some(actor.id),
        Some(requirement_id),
        Some(assignment_id),
        "submission",
        submission_id,
        "submission.created",
        serde_json::json!({ "assignment_id": assignment_id }),
    )
    .await?;

    bus.emit_all(
        "submissions.changed",
        serde_json::json!({ "submission_id": submission_id, "assignment_id": assignment_id }),
    );
    let view = load_submission_view(&client, submission_id).await?;
    Ok((Status::Created, Json(view)))
}

#[derive(Debug, Deserialize)]
pub struct AddFileBody {
    pub filename: String,
    pub content_type: String,
    pub size_bytes: i64,
}

#[derive(Debug, Serialize)]
pub struct UploadTicket {
    pub file: FileView,
    pub upload_url: String,
    pub upload_headers: HashMap<String, String>,
    pub expires_in_seconds: i64,
}

fn validate_filename(filename: &str) -> Result<String, ApiError> {
    let trimmed = filename.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 255 {
        return Err(ApiError::unprocessable(
            "filename must be between 1 and 255 characters",
        ));
    }
    if trimmed.contains('/') || trimmed.contains('\\') || trimmed.chars().any(char::is_control) {
        return Err(ApiError::unprocessable(
            "filename contains invalid characters",
        ));
    }
    Ok(trimmed.to_string())
}

fn validate_content_type(content_type: &str) -> Result<String, ApiError> {
    let normalized = content_type.trim().to_lowercase();
    if !ALLOWED_CONTENT_TYPES.contains(&normalized.as_str()) {
        return Err(ApiError::unprocessable("file type is not allowed"));
    }
    Ok(normalized)
}

#[post("/submissions/<submission_id>/files", data = "<body>")]
pub async fn add_file(
    actor: AuthUser,
    pool: &State<Pool>,
    storage: &State<Storage>,
    bus: &State<Bus>,
    submission_id: String,
    body: Json<AddFileBody>,
) -> Result<(Status, Json<UploadTicket>), ApiError> {
    let submission_id = parse_uuid(&submission_id, "submission id")?;
    let filename = validate_filename(&body.filename)?;
    let content_type = validate_content_type(&body.content_type)?;
    if body.size_bytes <= 0 || body.size_bytes > MAX_FILE_BYTES {
        return Err(ApiError::unprocessable(format!(
            "file size must be between 1 and {MAX_FILE_BYTES} bytes"
        )));
    }

    let client = pool.get().await?;
    let context = load_submission_context(&client, submission_id).await?;
    if actor.id != context.assignee_id {
        return Err(ApiError::forbidden("only the assignee can upload files"));
    }
    if context.status != "draft" {
        return Err(ApiError::conflict(
            "files can only be added to a draft submission",
        ));
    }

    let file_id = Uuid::now_v7();
    let key = storage_key(context.assignment_id, submission_id, file_id);
    client
        .execute(
            "insert into submission_files
                (id, submission_id, storage_key, original_filename, content_type, size_bytes)
             values ($1, $2, $3, $4, $5, $6)",
            &[
                &file_id,
                &submission_id,
                &key,
                &filename,
                &content_type,
                &body.size_bytes,
            ],
        )
        .await?;

    let upload_url = match storage.presign_put(&key, &content_type).await {
        Ok(url) => url,
        Err(error) => {
            let _ = client
                .execute("delete from submission_files where id = $1", &[&file_id])
                .await;
            return Err(ApiError::internal(error));
        }
    };

    let row = client
        .query_one(
            "select id, submission_id, original_filename, content_type, size_bytes,
                    uploaded_at, created_at
             from submission_files where id = $1",
            &[&file_id],
        )
        .await?;
    let mut headers = HashMap::new();
    headers.insert("Content-Type".to_string(), content_type);
    audit::record_scoped(
        &client,
        Some(actor.id),
        Some(context.requirement.id),
        Some(context.assignment_id),
        "submission",
        submission_id,
        "submission.file_added",
        serde_json::json!({ "file_id": file_id, "filename": filename, "size_bytes": body.size_bytes }),
    )
    .await?;
    bus.emit_user(
        context.assignee_id,
        "submissions.files_changed",
        serde_json::json!({ "submission_id": submission_id }),
    );
    Ok((
        Status::Created,
        Json(UploadTicket {
            file: FileView {
                id: row.get(0),
                original_filename: row.get(2),
                content_type: row.get(3),
                size_bytes: row.get(4),
                uploaded_at: row.get(5),
                created_at: row.get(6),
            },
            upload_url,
            upload_headers: headers,
            expires_in_seconds: PRESIGN_PUT_TTL_SECONDS,
        }),
    ))
}

#[delete("/submissions/<submission_id>/files/<file_id>")]
pub async fn delete_file(
    actor: AuthUser,
    pool: &State<Pool>,
    storage: &State<Storage>,
    bus: &State<Bus>,
    submission_id: String,
    file_id: String,
) -> Result<Status, ApiError> {
    let submission_id = parse_uuid(&submission_id, "submission id")?;
    let file_id = parse_uuid(&file_id, "file id")?;
    let client = pool.get().await?;
    let context = load_submission_context(&client, submission_id).await?;
    if actor.id != context.assignee_id {
        return Err(ApiError::forbidden("only the assignee can remove files"));
    }
    if context.status != "draft" {
        return Err(ApiError::conflict(
            "files can only be removed from a draft submission",
        ));
    }
    let row = client
        .query_opt(
            "select storage_key from submission_files where id = $1 and submission_id = $2",
            &[&file_id, &submission_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("file"))?;
    let key: String = row.get(0);
    client
        .execute("delete from submission_files where id = $1", &[&file_id])
        .await?;
    if let Err(error) = storage.delete(&key).await {
        tracing::warn!("failed to delete object {key}: {error:#}");
    }
    audit::record_scoped(
        &client,
        Some(actor.id),
        Some(context.requirement.id),
        Some(context.assignment_id),
        "submission",
        submission_id,
        "submission.file_removed",
        serde_json::json!({ "file_id": file_id }),
    )
    .await?;
    bus.emit_user(
        context.assignee_id,
        "submissions.files_changed",
        serde_json::json!({ "submission_id": submission_id }),
    );
    Ok(Status::NoContent)
}

#[post("/submissions/<submission_id>/finalize")]
pub async fn finalize_submission(
    actor: AuthUser,
    pool: &State<Pool>,
    storage: &State<Storage>,
    bus: &State<Bus>,
    submission_id: String,
) -> Result<Json<SubmissionView>, ApiError> {
    let submission_id = parse_uuid(&submission_id, "submission id")?;
    let mut client = pool.get().await?;
    let context = load_submission_context(&client, submission_id).await?;
    if actor.id != context.assignee_id {
        return Err(ApiError::forbidden("only the assignee can finalize"));
    }
    if context.status != "draft" {
        return Err(ApiError::conflict("submission is not a draft"));
    }

    let files = client
        .query(
            "select id, storage_key, original_filename, size_bytes
             from submission_files where submission_id = $1 order by created_at asc",
            &[&submission_id],
        )
        .await?;
    if files.is_empty() {
        return Err(ApiError::unprocessable(
            "add at least one file before submitting",
        ));
    }
    let mut file_ids = Vec::with_capacity(files.len());
    for row in &files {
        let key: String = row.get(1);
        let filename: String = row.get(2);
        let declared: i64 = row.get(3);
        match storage.head(&key).await {
            Ok(Some(head)) if head.size == declared => {}
            Ok(Some(head)) => {
                return Err(ApiError::unprocessable(format!(
                    "uploaded size for {filename} is {} bytes, expected {declared}",
                    head.size
                )));
            }
            Ok(None) => {
                return Err(ApiError::unprocessable(format!(
                    "file not uploaded: {filename}"
                )));
            }
            Err(error) => return Err(ApiError::internal(error)),
        }
        file_ids.push(row.get::<_, Uuid>(0));
    }

    let ids = file_ids.clone();
    let transaction = client.transaction().await?;
    transaction
        .execute(
            "update submission_files set uploaded_at = now()
             where submission_id = $1 and id = any($2) and uploaded_at is null",
            &[&submission_id, &ids],
        )
        .await?;
    transaction
        .execute(
            "update submissions set status = 'pending_review', submitted_at = now()
             where id = $1 and status = 'draft'",
            &[&submission_id],
        )
        .await?;
    transaction
        .execute(
            "update assignment_targets set status = 'in_review', updated_at = now()
             where assignment_id = $1 and user_id = $2",
            &[&context.assignment_id, &context.assignee_id],
        )
        .await?;
    audit::record_scoped(
        &transaction,
        Some(actor.id),
        Some(context.requirement.id),
        Some(context.assignment_id),
        "submission",
        submission_id,
        "submission.finalized",
        serde_json::json!({
            "assignment_id": context.assignment_id,
            "requirement_id": context.requirement.id,
            "file_count": file_ids.len(),
        }),
    )
    .await?;
    transaction.commit().await?;

    bus.emit_all(
        "review.queue.changed",
        serde_json::json!({ "submission_id": submission_id }),
    );
    Ok(Json(load_submission_view(&client, submission_id).await?))
}

#[derive(Debug, Deserialize)]
pub struct DecisionBody {
    pub approve: bool,
    pub reason: Option<String>,
}

#[post("/submissions/<submission_id>/decision", data = "<body>")]
pub async fn decide_submission(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    submission_id: String,
    body: Json<DecisionBody>,
) -> Result<Json<SubmissionView>, ApiError> {
    let submission_id = parse_uuid(&submission_id, "submission id")?;
    actor.require("submission.review")?;
    let mut client = pool.get().await?;
    let context = load_submission_context(&client, submission_id).await?;
    if context.assignee_id == actor.id {
        return Err(ApiError::forbidden("you cannot review your own submission"));
    }
    if context.status != "pending_review" {
        return Err(ApiError::conflict("submission is not awaiting review"));
    }
    let reason = body
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    if !body.approve && reason.is_none() {
        return Err(ApiError::unprocessable(
            "a reason is required when rejecting",
        ));
    }
    let now = OffsetDateTime::now_utc();
    let expires_at = if body.approve {
        context
            .requirement
            .validity_days
            .map(|days| now + Duration::days(i64::from(days)))
    } else {
        None
    };
    let submission_status = if body.approve { "approved" } else { "rejected" };
    let target_status = submission_status;

    let transaction = client.transaction().await?;
    transaction
        .execute(
            "update submissions
             set status = $2, decided_by = $3, decided_at = $4, decision_reason = $5
             where id = $1",
            &[&submission_id, &submission_status, &actor.id, &now, &reason],
        )
        .await?;
    transaction
        .execute(
            "update assignment_targets set status = $3, expires_at = $4, updated_at = now()
             where assignment_id = $1 and user_id = $2",
            &[
                &context.assignment_id,
                &context.assignee_id,
                &target_status,
                &expires_at,
            ],
        )
        .await?;
    audit::record_scoped(
        &transaction,
        Some(actor.id),
        Some(context.requirement.id),
        Some(context.assignment_id),
        "submission",
        submission_id,
        "submission.decided",
        serde_json::json!({
            "assignment_id": context.assignment_id,
            "approve": body.approve,
            "reason": reason,
            "expires_at": expires_at,
        }),
    )
    .await?;
    transaction.commit().await?;

    bus.emit_all(
        "review.queue.changed",
        serde_json::json!({ "submission_id": submission_id }),
    );
    Ok(Json(load_submission_view(&client, submission_id).await?))
}

#[get("/submissions/<submission_id>")]
pub async fn get_submission(
    actor: AuthUser,
    pool: &State<Pool>,
    submission_id: String,
) -> Result<Json<SubmissionView>, ApiError> {
    let submission_id = parse_uuid(&submission_id, "submission id")?;
    let client = pool.get().await?;
    let context = load_submission_context(&client, submission_id).await?;
    if !may_view_submission(&actor, context.assignee_id) {
        return Err(ApiError::forbidden("not allowed to view this submission"));
    }
    Ok(Json(load_submission_view(&client, submission_id).await?))
}

#[get("/submissions/<submission_id>/files/<file_id>/url")]
pub async fn file_url(
    actor: AuthUser,
    pool: &State<Pool>,
    storage: &State<Storage>,
    submission_id: String,
    file_id: String,
) -> Result<Json<serde_json::Value>, ApiError> {
    let submission_id = parse_uuid(&submission_id, "submission id")?;
    let file_id = parse_uuid(&file_id, "file id")?;
    let client = pool.get().await?;
    let context = load_submission_context(&client, submission_id).await?;
    if !may_view_submission(&actor, context.assignee_id) {
        return Err(ApiError::forbidden("not allowed to access this file"));
    }
    let row = client
        .query_opt(
            "select storage_key from submission_files where id = $1 and submission_id = $2",
            &[&file_id, &submission_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("file"))?;
    let key: String = row.get(0);
    let url = storage.presign_get(&key).await?;
    Ok(Json(serde_json::json!({
        "url": url,
        "expires_in_seconds": PRESIGN_GET_TTL_SECONDS,
    })))
}

#[derive(Debug, FromForm)]
pub struct ReviewQuery {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
    pub q: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct AssignmentBrief {
    pub id: Uuid,
    pub status: String,
}

#[derive(Debug, Serialize)]
pub struct ReviewItem {
    pub id: Uuid,
    pub status: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub submitted_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub file_count: i64,
    pub assignment: AssignmentBrief,
    pub requirement: RequirementBrief,
    pub assignee: UserBrief,
}

#[get("/submissions?<query..>")]
pub async fn list_review_queue(
    actor: AuthUser,
    pool: &State<Pool>,
    query: ReviewQuery,
) -> Result<Json<Page<ReviewItem>>, ApiError> {
    actor.require("submission.review")?;
    let page = PageQuery {
        cursor: query.cursor,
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
            "select s.id, s.status, s.submitted_at, s.created_at, count(f.id)::bigint,
                    a.id,
                    case when t.status = 'approved' and t.expires_at < now()
                         then 'expired' else t.status end,
                    r.id, r.title, r.description, r.validity_days, u.id, u.display_name
             from submissions s
             join assignments a on a.id = s.assignment_id
             join assignment_targets t
               on t.assignment_id = s.assignment_id and t.user_id = s.assignee_user_id
             join requirements r on r.id = a.requirement_id
             join users u on u.id = s.assignee_user_id
             left join submission_files f on f.submission_id = s.id
             where s.status = 'pending_review'
               and s.assignee_user_id <> $4
               and ($1::timestamptz is null or (s.created_at, s.id) < ($1, $2::uuid))
               and ($5::text is null or r.title ilike $5)
             group by s.id, a.id, t.id, r.id, u.id
             order by s.created_at desc, s.id desc
             limit $3",
            &[&at, &id, &(limit + 1), &actor.id, &search],
        )
        .await?;
    let items: Vec<ReviewItem> = rows
        .iter()
        .map(|row| ReviewItem {
            id: row.get(0),
            status: row.get(1),
            submitted_at: row.get(2),
            created_at: row.get(3),
            file_count: row.get(4),
            assignment: AssignmentBrief {
                id: row.get(5),
                status: row.get(6),
            },
            requirement: RequirementBrief {
                id: row.get(7),
                title: row.get(8),
                description: row.get(9),
                validity_days: row.get(10),
            },
            assignee: UserBrief {
                id: row.get(11),
                display_name: row.get(12),
            },
        })
        .collect();
    Ok(Json(finish(items, limit, |item| Cursor {
        at: item.created_at,
        id: item.id,
    })))
}

pub fn effective_status(status: &str, expires_at: Option<OffsetDateTime>) -> String {
    if status == "approved"
        && expires_at
            .map(|expires| expires < OffsetDateTime::now_utc())
            .unwrap_or(false)
    {
        "expired".to_string()
    } else {
        status.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_assignment_is_expired_after_expiry() {
        let past = OffsetDateTime::now_utc() - Duration::days(1);
        let future = OffsetDateTime::now_utc() + Duration::days(1);
        assert_eq!(effective_status("approved", Some(past)), "expired");
        assert_eq!(effective_status("approved", Some(future)), "approved");
        assert_eq!(effective_status("approved", None), "approved");
        assert_eq!(effective_status("pending", Some(past)), "pending");
    }
}
