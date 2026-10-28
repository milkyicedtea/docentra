use rocket::Route;

pub fn routes() -> Vec<Route> {
    rocket::routes![crate::auth::login, crate::auth::logout, crate::auth::me]
}
