use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rocket::form::FromForm;
use rocket::get;
use rocket::serde::json::Json;
use rocket::State;
use serde::Serialize;
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::auth::AuthUser;
use crate::error::ApiError;
use crate::pagination::Page;
use crate::params::parse_uuid;

/// Writes an audit row on the connection or transaction passed in.
pub async fn record<C: deadpool_postgres::GenericClient>(
    client: &C,
    actor: Option<Uuid>,
    entity_type: &str,
    entity_id: Uuid,
    action: &str,
    data: Value,
) -> Result<(), tokio_postgres::Error> {
    record_scoped(
        client,
        actor,
        None,
        None,
        entity_type,
        entity_id,
        action,
        data,
    )
    .await
}

/// Audit row linked to the requirement and/or assignment it belongs to.
#[allow(clippy::too_many_arguments)]
pub async fn record_scoped<C: deadpool_postgres::GenericClient>(
    client: &C,
    actor: Option<Uuid>,
    requirement_id: Option<Uuid>,
    assignment_id: Option<Uuid>,
    entity_type: &str,
    entity_id: Uuid,
    action: &str,
    data: Value,
) -> Result<(), tokio_postgres::Error> {
    client
        .execute(
            "insert into audit_events
                (actor_user_id, requirement_id, assignment_id, entity_type, entity_id, action, data)
             values ($1, $2, $3, $4, $5, $6, $7)",
            &[
                &actor,
                &requirement_id,
                &assignment_id,
                &entity_type,
                &entity_id,
                &action,
                &data,
            ],
        )
        .await?;
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct ActorView {
    pub id: Uuid,
    pub display_name: String,
}

#[derive(Debug, Serialize)]
pub struct AuditEntry {
    pub id: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: OffsetDateTime,
    pub actor: Option<ActorView>,
    pub entity_type: String,
    pub entity_id: Uuid,
    pub action: String,
    pub data: Value,
}

#[derive(Clone, Copy)]
struct AuditCursor {
    at: OffsetDateTime,
    id: i64,
}

impl AuditCursor {
    fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(format!("{}|{}", self.at.unix_timestamp_nanos(), self.id))
    }

    fn decode(raw: &str) -> Result<Self, ()> {
        let bytes = URL_SAFE_NO_PAD.decode(raw).map_err(|_| ())?;
        let decoded = String::from_utf8(bytes).map_err(|_| ())?;
        let (at, id) = decoded.split_once('|').ok_or(())?;
        let nanos: i128 = at.parse().map_err(|_| ())?;
        Ok(Self {
            at: OffsetDateTime::from_unix_timestamp_nanos(nanos).map_err(|_| ())?,
            id: id.parse().map_err(|_| ())?,
        })
    }
}

#[derive(Debug, FromForm)]
pub struct AuditQuery {
    pub cursor: Option<String>,
    pub limit: Option<u32>,
    pub requirement_id: Option<String>,
    pub assignment_id: Option<String>,
    pub entity_type: Option<String>,
    pub entity_id: Option<String>,
    pub action: Option<String>,
    pub actor_id: Option<String>,
}

fn optional_uuid(value: Option<&str>, what: &str) -> Result<Option<Uuid>, ApiError> {
    match value {
        Some(raw) if !raw.trim().is_empty() => Ok(Some(parse_uuid(raw, what)?)),
        _ => Ok(None),
    }
}

fn optional_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

#[get("/audit?<query..>")]
pub async fn list_audit(
    actor: AuthUser,
    pool: &State<deadpool_postgres::Pool>,
    query: AuditQuery,
) -> Result<Json<Page<AuditEntry>>, ApiError> {
    actor.require("audit.read")?;
    let limit = i64::from(query.limit.unwrap_or(50).clamp(1, 200));
    let cursor = match query.cursor.as_deref() {
        Some(raw) => {
            Some(AuditCursor::decode(raw).map_err(|_| ApiError::bad_request("invalid cursor"))?)
        }
        None => None,
    };
    let requirement_id = optional_uuid(query.requirement_id.as_deref(), "requirement id")?;
    let assignment_id = optional_uuid(query.assignment_id.as_deref(), "assignment id")?;
    let entity_id = optional_uuid(query.entity_id.as_deref(), "entity id")?;
    let actor_id = optional_uuid(query.actor_id.as_deref(), "actor id")?;
    let entity_type = optional_text(query.entity_type.as_deref());
    let action = optional_text(query.action.as_deref());
    let (at, id) = match cursor {
        Some(cursor) => (Some(cursor.at), Some(cursor.id)),
        None => (None, None),
    };

    let client = pool.get().await?;
    let rows = client
        .query(
            "select e.id, e.created_at, e.actor_user_id, u.display_name,
                    e.entity_type, e.entity_id, e.action, e.data
             from audit_events e
             left join users u on u.id = e.actor_user_id
             where ($1::uuid is null or e.requirement_id = $1)
               and ($2::uuid is null or e.assignment_id = $2)
               and ($3::text is null or e.entity_type = $3)
               and ($4::uuid is null or e.entity_id = $4)
               and ($5::text is null or e.action = $5)
               and ($6::uuid is null or e.actor_user_id = $6)
               and ($7::timestamptz is null or (e.created_at, e.id) < ($7, $8::bigint))
             order by e.created_at desc, e.id desc
             limit $9",
            &[
                &requirement_id,
                &assignment_id,
                &entity_type,
                &entity_id,
                &action,
                &actor_id,
                &at,
                &id,
                &(limit + 1),
            ],
        )
        .await?;

    let mut entries: Vec<AuditEntry> = rows
        .iter()
        .map(|row| AuditEntry {
            id: row.get(0),
            created_at: row.get(1),
            actor: match (
                row.get::<_, Option<Uuid>>(2),
                row.get::<_, Option<String>>(3),
            ) {
                (Some(id), Some(display_name)) => Some(ActorView { id, display_name }),
                _ => None,
            },
            entity_type: row.get(4),
            entity_id: row.get(5),
            action: row.get(6),
            data: row.get(7),
        })
        .collect();
    let has_more = entries.len() > limit as usize;
    entries.truncate(limit as usize);
    let next_cursor = has_more
        .then(|| {
            entries.last().map(|entry| {
                AuditCursor {
                    at: entry.created_at,
                    id: entry.id,
                }
                .encode()
            })
        })
        .flatten();
    Ok(Json(Page::new(entries, next_cursor)))
}
