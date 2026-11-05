use rocket::Route;

pub fn routes() -> Vec<Route> {
    rocket::routes![
        crate::assignments::list_requests,
        crate::assignments::list_assignments,
        crate::assignments::create_assignment,
        crate::assignments::get_assignment,
        crate::assignments::waive_target,
    ]
}
