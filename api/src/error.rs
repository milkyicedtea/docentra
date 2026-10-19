use std::io::Cursor;

use rocket::http::{ContentType, Status};
use rocket::response::{self, Responder};
use rocket::{Request, Response};
use serde_json::{json, Value};

/// RFC 9457 problem details.
#[derive(Debug)]
pub struct ApiError {
    pub status: Status,
    pub title: &'static str,
    pub detail: String,
    pub errors: Option<Value>,
    pub source: Option<anyhow::Error>,
}

impl ApiError {
    fn new(status: Status, title: &'static str, detail: impl Into<String>) -> Self {
        Self {
            status,
            title,
            detail: detail.into(),
            errors: None,
            source: None,
        }
    }

    pub fn bad_request(detail: impl Into<String>) -> Self {
        Self::new(Status::BadRequest, "Bad Request", detail)
    }

    pub fn unauthorized() -> Self {
        Self::new(
            Status::Unauthorized,
            "Unauthorized",
            "authentication is required",
        )
    }

    pub fn forbidden(detail: impl Into<String>) -> Self {
        Self::new(Status::Forbidden, "Forbidden", detail)
    }

    pub fn not_found(what: &str) -> Self {
        Self::new(Status::NotFound, "Not Found", format!("{what} not found"))
    }

    pub fn conflict(detail: impl Into<String>) -> Self {
        Self::new(Status::Conflict, "Conflict", detail)
    }

    pub fn unprocessable(detail: impl Into<String>) -> Self {
        Self::new(Status::UnprocessableEntity, "Unprocessable Entity", detail)
    }

    pub fn internal(error: impl Into<anyhow::Error>) -> Self {
        let mut err = Self::new(
            Status::InternalServerError,
            "Internal Server Error",
            "internal server error",
        );
        err.source = Some(error.into());
        err
    }

    pub fn with_errors(mut self, errors: Value) -> Self {
        self.errors = Some(errors);
        self
    }
}

impl From<tokio_postgres::Error> for ApiError {
    fn from(error: tokio_postgres::Error) -> Self {
        Self::internal(error)
    }
}

impl From<deadpool_postgres::PoolError> for ApiError {
    fn from(error: deadpool_postgres::PoolError) -> Self {
        Self::internal(error)
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(error: anyhow::Error) -> Self {
        Self::internal(error)
    }
}

impl<'r> Responder<'r, 'static> for ApiError {
    fn respond_to(self, _: &'r Request<'_>) -> response::Result<'static> {
        if let Some(source) = &self.source {
            tracing::error!(status = %self.status, detail = %self.detail, "request failed: {source:#}");
        }
        let mut payload = json!({
            "type": "about:blank",
            "title": self.title,
            "status": self.status.code,
            "detail": self.detail,
        });
        if let Some(errors) = self.errors {
            payload["errors"] = errors;
        }
        let body = payload.to_string();
        Response::build()
            .status(self.status)
            .header(ContentType::new("application", "problem+json"))
            .sized_body(body.len(), Cursor::new(body))
            .ok()
    }
}

/// Map a unique-violation to a conflict, everything else stays internal.
pub fn is_unique_violation(error: &tokio_postgres::Error) -> bool {
    error
        .code()
        .map(|code| *code == tokio_postgres::error::SqlState::UNIQUE_VIOLATION)
        .unwrap_or(false)
}
