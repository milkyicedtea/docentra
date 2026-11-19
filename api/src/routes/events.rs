use rocket::Route;

pub fn routes() -> Vec<Route> {
    rocket::routes![crate::events::events]
}
