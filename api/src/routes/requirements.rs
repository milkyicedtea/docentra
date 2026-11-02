use rocket::Route;

pub fn routes() -> Vec<Route> {
    rocket::routes![
        crate::requirements::list_requirements,
        crate::requirements::create_requirement,
        crate::requirements::update_requirement,
    ]
}
