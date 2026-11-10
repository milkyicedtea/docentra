use rocket::Route;

pub fn routes() -> Vec<Route> {
    rocket::routes![
        crate::submissions::create_submission,
        crate::submissions::list_review_queue,
        crate::submissions::get_submission,
        crate::submissions::add_file,
        crate::submissions::delete_file,
        crate::submissions::finalize_submission,
        crate::submissions::decide_submission,
        crate::submissions::file_url,
    ]
}
