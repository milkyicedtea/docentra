use std::collections::{HashMap, HashSet};

use deadpool_postgres::Pool;
use rocket::http::Status;
use rocket::serde::json::Json;
use rocket::{get, post, State};
use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::audit;
use crate::auth::AuthUser;
use crate::error::{is_unique_violation, ApiError};
use crate::events::Bus;
use crate::pagination::{finish, is_after, Cursor, Page, PageQuery};
use crate::params::parse_uuid;
use crate::submissions::{
    load_submission_views, RequirementBrief, SubmissionBrief, SubmissionView, UserBrief,
};

const TARGET_STATUS: &str =
    "case when t.status = 'approved' and t.expires_at < now() then 'expired' else t.status end";

#[derive(Debug, Serialize)]
pub struct RequestView {
    pub id: Uuid,
    pub assignment_id: Uuid,
    pub status: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub due_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    pub waive_reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub requirement: RequirementBrief,
    pub latest_submission: Option<SubmissionBrief>,
}

#[derive(Debug, rocket::form::FromForm)]
pub struct RequestQuery {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
    pub status: Option<String>,
}

const TARGET_STATUSES: &[&str] = &[
    "pending",
    "submitted",
    "in_review",
    "approved",
    "rejected",
    "expired",
    "waived",
    "cancelled",
];

#[get("/requests?<query..>")]
pub async fn list_requests(
    actor: AuthUser,
    pool: &State<Pool>,
    query: RequestQuery,
) -> Result<Json<Page<RequestView>>, ApiError> {
    if let Some(status) = &query.status {
        if !TARGET_STATUSES.contains(&status.as_str()) {
            return Err(ApiError::bad_request("unknown request status"));
        }
    }
    let page = PageQuery {
        cursor: query.cursor.clone(),
        limit: query.limit,
    };
    let cursor = page.cursor()?;
    let limit = page.limit();
    let (at, id) = is_after(cursor);
    let sql = format!(
        "select a.id, t.id, {TARGET_STATUS}, a.due_at, t.expires_at, t.waive_reason,
                t.created_at, r.id, r.title, r.description, r.validity_days,
                s.id, s.status, s.submitted_at
         from assignment_targets t
         join assignments a on a.id = t.assignment_id
         join requirements r on r.id = t.requirement_id
         left join lateral (
             select id, status, submitted_at
             from submissions
             where assignment_id = t.assignment_id and assignee_user_id = t.user_id
             order by created_at desc
             limit 1
         ) s on true
         where t.user_id = $1
           and ($5::text is null or {TARGET_STATUS} = $5)
           and ($2::timestamptz is null or (t.created_at, t.id) < ($2, $3::uuid))
         order by t.created_at desc, t.id desc
         limit $4"
    );
    let client = pool.get().await?;
    let rows = client
        .query(&sql, &[&actor.id, &at, &id, &(limit + 1), &query.status])
        .await?;
    let items: Vec<RequestView> = rows
        .iter()
        .map(|row| {
            let submission_id: Option<Uuid> = row.get(11);
            RequestView {
                assignment_id: row.get(0),
                id: row.get(1),
                status: row.get(2),
                due_at: row.get(3),
                expires_at: row.get(4),
                waive_reason: row.get(5),
                created_at: row.get(6),
                requirement: RequirementBrief {
                    id: row.get(7),
                    title: row.get(8),
                    description: row.get(9),
                    validity_days: row.get(10),
                },
                latest_submission: submission_id.map(|id| SubmissionBrief {
                    id,
                    status: row.get(12),
                    submitted_at: row.get(13),
                }),
            }
        })
        .collect();
    Ok(Json(finish(items, limit, |item| Cursor {
        at: item.created_at,
        id: item.id,
    })))
}

#[derive(Debug, Serialize)]
pub struct AssignmentSummaryView {
    pub id: Uuid,
    pub requirement: RequirementBrief,
    #[serde(with = "time::serde::rfc3339::option")]
    pub due_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub target_count: i64,
    pub pending_count: i64,
    pub in_review_count: i64,
    pub approved_count: i64,
    pub rejected_count: i64,
    pub expired_count: i64,
    pub waived_count: i64,
}

#[derive(Debug, rocket::form::FromForm)]
pub struct AssignmentListQuery {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
    pub q: Option<String>,
}

#[get("/assignments?<query..>")]
pub async fn list_assignments(
    actor: AuthUser,
    pool: &State<Pool>,
    query: AssignmentListQuery,
) -> Result<Json<Page<AssignmentSummaryView>>, ApiError> {
    actor.require("assignment.manage")?;
    let page = PageQuery {
        cursor: query.cursor.clone(),
        limit: query.limit,
    };
    let cursor = page.cursor()?;
    let limit = page.limit();
    let (at, id) = is_after(cursor);
    let sql = format!(
        "select a.id, r.id, r.title, r.description, r.validity_days, a.due_at, a.created_at,
                count(t.id)::bigint,
                count(t.id) filter (where {TARGET_STATUS} = 'pending')::bigint,
                count(t.id) filter (where {TARGET_STATUS} = 'in_review')::bigint,
                count(t.id) filter (where {TARGET_STATUS} = 'approved')::bigint,
                count(t.id) filter (where {TARGET_STATUS} = 'rejected')::bigint,
                count(t.id) filter (where {TARGET_STATUS} = 'expired')::bigint,
                count(t.id) filter (where {TARGET_STATUS} = 'waived')::bigint
         from assignments a
         join requirements r on r.id = a.requirement_id
         join assignment_targets t on t.assignment_id = a.id
         where ($1::timestamptz is null or (a.created_at, a.id) < ($1, $2::uuid))
         group by a.id, r.id
         order by a.created_at desc, a.id desc
         limit $3"
    );
    let client = pool.get().await?;
    let rows = client.query(&sql, &[&at, &id, &(limit + 1)]).await?;
    let items: Vec<AssignmentSummaryView> = rows
        .iter()
        .map(|row| AssignmentSummaryView {
            id: row.get(0),
            requirement: RequirementBrief {
                id: row.get(1),
                title: row.get(2),
                description: row.get(3),
                validity_days: row.get(4),
            },
            due_at: row.get(5),
            created_at: row.get(6),
            target_count: row.get(7),
            pending_count: row.get(8),
            in_review_count: row.get(9),
            approved_count: row.get(10),
            rejected_count: row.get(11),
            expired_count: row.get(12),
            waived_count: row.get(13),
        })
        .collect();
    Ok(Json(finish(items, limit, |item| Cursor {
        at: item.created_at,
        id: item.id,
    })))
}

#[derive(Debug, Serialize)]
pub struct AssignmentHead {
    pub id: Uuid,
    pub requirement: RequirementBrief,
    #[serde(with = "time::serde::rfc3339::option")]
    pub due_at: Option<OffsetDateTime>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub created_by: UserBrief,
}

#[derive(Debug, Serialize)]
pub struct TargetView {
    pub user: UserBrief,
    pub status: String,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
    pub waive_reason: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub updated_at: OffsetDateTime,
    pub submissions: Vec<SubmissionView>,
}

#[derive(Debug, Serialize)]
pub struct AssignmentDetail {
    pub assignment: AssignmentHead,
    pub targets: Vec<TargetView>,
}

async fn assignment_head<C: deadpool_postgres::GenericClient>(
    client: &C,
    assignment_id: Uuid,
) -> Result<Option<AssignmentHead>, ApiError> {
    let row = client
        .query_opt(
            "select a.id, r.id, r.title, r.description, r.validity_days,
                    a.due_at, a.created_at, u.id, u.display_name
             from assignments a
             join requirements r on r.id = a.requirement_id
             join users u on u.id = a.created_by
             where a.id = $1",
            &[&assignment_id],
        )
        .await?;
    Ok(row.map(|row| AssignmentHead {
        id: row.get(0),
        requirement: RequirementBrief {
            id: row.get(1),
            title: row.get(2),
            description: row.get(3),
            validity_days: row.get(4),
        },
        due_at: row.get(5),
        created_at: row.get(6),
        created_by: UserBrief {
            id: row.get(7),
            display_name: row.get(8),
        },
    }))
}

async fn assignment_detail<C: deadpool_postgres::GenericClient>(
    client: &C,
    assignment_id: Uuid,
    only_user: Option<Uuid>,
    viewer_id: Uuid,
) -> Result<AssignmentDetail, ApiError> {
    let assignment = assignment_head(client, assignment_id)
        .await?
        .ok_or_else(|| ApiError::not_found("assignment"))?;
    let sql = format!(
        "select t.user_id, u.display_name, {TARGET_STATUS}, t.expires_at, t.waive_reason,
                t.created_at, t.updated_at
         from assignment_targets t
         join users u on u.id = t.user_id
         where t.assignment_id = $1
           and ($2::uuid is null or t.user_id = $2)
         order by u.display_name asc"
    );
    let rows = client.query(&sql, &[&assignment_id, &only_user]).await?;
    let mut targets: Vec<TargetView> = rows
        .iter()
        .map(|row| TargetView {
            user: UserBrief {
                id: row.get(0),
                display_name: row.get(1),
            },
            status: row.get(2),
            expires_at: row.get(3),
            waive_reason: row.get(4),
            created_at: row.get(5),
            updated_at: row.get(6),
            submissions: Vec::new(),
        })
        .collect();

    let submissions = load_submission_views(client, &[assignment_id], only_user).await?;
    let mut by_user: HashMap<Uuid, Vec<SubmissionView>> = HashMap::new();
    for submission in submissions {
        // Drafts stay private to their author until sent for review.
        if submission.status == "draft" && submission.submitted_by.id != viewer_id {
            continue;
        }
        by_user
            .entry(submission.submitted_by.id)
            .or_default()
            .push(submission);
    }
    for target in &mut targets {
        target.submissions = by_user.remove(&target.user.id).unwrap_or_default();
    }
    Ok(AssignmentDetail {
        assignment,
        targets,
    })
}

#[get("/assignments/<assignment_id>")]
pub async fn get_assignment(
    actor: AuthUser,
    pool: &State<Pool>,
    assignment_id: String,
) -> Result<Json<AssignmentDetail>, ApiError> {
    let assignment_id = parse_uuid(&assignment_id, "assignment id")?;
    let client = pool.get().await?;
    let privileged =
        actor.can("assignment.manage") || actor.can("submission.review") || actor.can("audit.read");
    let is_target = client
        .query_opt(
            "select 1 from assignment_targets where assignment_id = $1 and user_id = $2",
            &[&assignment_id, &actor.id],
        )
        .await?
        .is_some();
    if !privileged && !is_target {
        return Err(ApiError::forbidden("not allowed to view this assignment"));
    }
    let only_user = if privileged { None } else { Some(actor.id) };
    Ok(Json(
        assignment_detail(&client, assignment_id, only_user, actor.id).await?,
    ))
}

#[derive(Debug, Deserialize)]
pub struct CreateAssignmentBody {
    pub requirement_id: Uuid,
    pub assignee_user_ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pub everyone: bool,
    #[serde(default, with = "time::serde::rfc3339::option")]
    pub due_at: Option<OffsetDateTime>,
}

#[post("/assignments", data = "<body>")]
pub async fn create_assignment(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    body: Json<CreateAssignmentBody>,
) -> Result<(Status, Json<AssignmentDetail>), ApiError> {
    actor.require("assignment.manage")?;
    let listed: Vec<Uuid> = body.assignee_user_ids.clone().unwrap_or_default();
    if body.everyone && !listed.is_empty() {
        return Err(ApiError::unprocessable(
            "choose either everyone or a list of assignees",
        ));
    }
    if !body.everyone && listed.is_empty() {
        return Err(ApiError::unprocessable(
            "select at least one assignee, or use everyone",
        ));
    }

    let mut client = pool.get().await?;
    let requirement = client
        .query_opt(
            "select archived_at from requirements where id = $1",
            &[&body.requirement_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("requirement"))?;
    let archived_at: Option<OffsetDateTime> = requirement.get(0);
    if archived_at.is_some() {
        return Err(ApiError::unprocessable(
            "cannot assign an archived requirement",
        ));
    }

    let user_ids: Vec<Uuid> = if body.everyone {
        client
            .query(
                "select id from users where disabled_at is null order by display_name asc",
                &[],
            )
            .await?
            .iter()
            .map(|row| row.get(0))
            .collect()
    } else {
        let mut seen = HashSet::new();
        let mut unique = Vec::with_capacity(listed.len());
        for id in listed {
            if seen.insert(id) {
                unique.push(id);
            }
        }
        let active = client
            .query(
                "select id from users where id = any($1) and disabled_at is null",
                &[&unique],
            )
            .await?;
        if active.len() != unique.len() {
            return Err(ApiError::unprocessable("unknown or disabled assignee"));
        }
        unique
    };
    if user_ids.is_empty() {
        return Err(ApiError::unprocessable("there is nobody to assign"));
    }

    let assignment_id = Uuid::now_v7();
    let transaction = client.transaction().await?;
    // Expiry is evaluated at read time; normalize it before enforcing the
    // one-active-target-per-person rule so an expired document can be renewed.
    transaction
        .execute(
            "update assignment_targets
             set status = 'expired', updated_at = now()
             where requirement_id = $1 and user_id = any($2)
               and status = 'approved' and expires_at < now()",
            &[&body.requirement_id, &user_ids],
        )
        .await?;
    transaction
        .execute(
            "insert into assignments (id, requirement_id, due_at, created_by)
             values ($1, $2, $3, $4)",
            &[
                &assignment_id,
                &body.requirement_id,
                &body.due_at,
                &actor.id,
            ],
        )
        .await?;
    let mut inserted = 0;
    for user_id in &user_ids {
        let result = transaction
            .execute(
                "insert into assignment_targets
                    (id, assignment_id, requirement_id, user_id)
                 values ($1, $2, $3, $4)",
                &[
                    &Uuid::now_v7(),
                    &assignment_id,
                    &body.requirement_id,
                    user_id,
                ],
            )
            .await;
        if let Err(error) = result {
            if is_unique_violation(&error) {
                return Err(ApiError::conflict(
                    "some people already have an active assignment for this requirement",
                ));
            }
            return Err(error.into());
        }
        inserted += 1;
    }
    audit::record_scoped(
        &transaction,
        Some(actor.id),
        Some(body.requirement_id),
        Some(assignment_id),
        "assignment",
        assignment_id,
        "assignment.created",
        serde_json::json!({
            "requirement_id": body.requirement_id,
            "target_count": inserted,
            "everyone": body.everyone,
            "due_at": body.due_at,
        }),
    )
    .await?;
    transaction.commit().await?;

    bus.emit_all(
        "assignments.changed",
        serde_json::json!({ "assignment_id": assignment_id }),
    );
    let detail = assignment_detail(&client, assignment_id, None, actor.id).await?;
    Ok((Status::Created, Json(detail)))
}

#[derive(Debug, Deserialize)]
pub struct WaiveBody {
    pub reason: String,
}

#[post(
    "/assignments/<assignment_id>/targets/<user_id>/waive",
    data = "<body>"
)]
pub async fn waive_target(
    actor: AuthUser,
    pool: &State<Pool>,
    bus: &State<Bus>,
    assignment_id: String,
    user_id: String,
    body: Json<WaiveBody>,
) -> Result<Status, ApiError> {
    let assignment_id = parse_uuid(&assignment_id, "assignment id")?;
    let user_id = parse_uuid(&user_id, "user id")?;
    actor.require("assignment.waive")?;
    let reason = body.reason.trim();
    if reason.is_empty() || reason.chars().count() > 1000 {
        return Err(ApiError::unprocessable(
            "waive reason must be between 1 and 1000 characters",
        ));
    }
    let mut client = pool.get().await?;
    let row = client
        .query_opt(
            "select requirement_id, status from assignment_targets
             where assignment_id = $1 and user_id = $2",
            &[&assignment_id, &user_id],
        )
        .await?
        .ok_or_else(|| ApiError::not_found("assignment target"))?;
    let requirement_id: Uuid = row.get(0);
    let status: String = row.get(1);
    if status == "waived" {
        return Err(ApiError::conflict("this assignment is already waived"));
    }

    let transaction = client.transaction().await?;
    transaction
        .execute(
            "update assignment_targets
             set status = 'waived', waive_reason = $3, updated_at = now()
             where assignment_id = $1 and user_id = $2",
            &[&assignment_id, &user_id, &reason],
        )
        .await?;
    transaction
        .execute(
            "update submissions set status = 'superseded'
             where assignment_id = $1 and assignee_user_id = $2
               and status in ('draft','pending_review')",
            &[&assignment_id, &user_id],
        )
        .await?;
    audit::record_scoped(
        &transaction,
        Some(actor.id),
        Some(requirement_id),
        Some(assignment_id),
        "assignment_target",
        assignment_id,
        "assignment.target_waived",
        serde_json::json!({ "user_id": user_id, "reason": reason }),
    )
    .await?;
    transaction.commit().await?;

    bus.emit_all(
        "assignments.changed",
        serde_json::json!({ "assignment_id": assignment_id, "user_id": user_id }),
    );
    bus.emit_all(
        "review.queue.changed",
        serde_json::json!({ "assignment_id": assignment_id, "user_id": user_id }),
    );
    Ok(Status::NoContent)
}
