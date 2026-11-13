use rocket::Route;

pub fn routes() -> Vec<Route> {
    rocket::routes![
        crate::users::list_users,
        crate::users::create_user,
        crate::users::update_user,
        crate::users::list_permissions,
        crate::users::list_roles,
        crate::users::create_role,
        crate::users::update_role,
    ]
}
