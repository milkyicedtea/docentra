use std::io::Cursor;

use rocket::catch;
use rocket::http::{ContentType, Status};
use rocket::request::Request;
use rocket::response::{self, Responder, Response};

#[cfg(not(debug_assertions))]
use crate::config::Config;
use crate::error::ApiError;

/// The SPA shell rendered for client-side routes. Catchers keep the original
/// 404 status unless the responder sets another one, so this sets 200.
pub struct SpaShell {
    body: String,
}

impl<'r> Responder<'r, 'static> for SpaShell {
    fn respond_to(self, _: &'r Request<'_>) -> response::Result<'static> {
        Response::build()
            .status(Status::Ok)
            .header(ContentType::HTML)
            .sized_body(self.body.len(), Cursor::new(self.body))
            .ok()
    }
}

/// Client-side routes fall back to the SPA shell; API and asset misses do not.
#[catch(404)]
pub async fn not_found(request: &Request<'_>) -> Result<SpaShell, ApiError> {
    #[cfg(debug_assertions)]
    {
        let _ = request;
        Err(ApiError::not_found("route"))
    }

    #[cfg(not(debug_assertions))]
    {
        let path = request.uri().path().as_str();
        let looks_like_asset = path
            .rsplit('/')
            .next()
            .map(|segment| segment.contains('.'))
            .unwrap_or(false);
        if path == "/api"
            || path.starts_with("/api/")
            || (looks_like_asset && !path.ends_with(".html"))
        {
            return Err(ApiError::not_found("route"));
        }
        let config = request
            .rocket()
            .state::<Config>()
            .ok_or_else(|| ApiError::internal(anyhow::anyhow!("config missing from state")))?;
        let body = tokio::fs::read_to_string(config.static_dir.join("index.html"))
            .await
            .map_err(ApiError::internal)?;
        Ok(SpaShell { body })
    }
}
