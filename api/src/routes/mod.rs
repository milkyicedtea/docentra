use rocket::Route;

mod assignments;
mod audit;
mod auth;
mod events;
mod health;
mod requirements;
mod submissions;
mod users;

/// All API routes. Each domain registers its own table.
pub fn all() -> Vec<Route> {
    let mut routes = Vec::new();
    routes.extend(auth::routes());
    routes.extend(users::routes());
    routes.extend(requirements::routes());
    routes.extend(assignments::routes());
    routes.extend(submissions::routes());
    routes.extend(events::routes());
    routes.extend(audit::routes());
    routes.extend(health::routes());
    routes
}
