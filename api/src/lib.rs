pub mod assignments;
pub mod audit;
pub mod auth;
pub mod config;
pub mod db;
pub mod error;
pub mod events;
pub mod health;
pub mod pagination;
pub mod params;
pub mod requirements;
pub mod routes;
pub mod spa;
pub mod storage;
pub mod submissions;
pub mod users;

pub mod app {
    use deadpool_postgres::Pool;
    use rocket::{Build, Rocket};

    #[cfg(not(debug_assertions))]
    use rocket::fs::FileServer;

    use crate::config::Config;
    use crate::events::Bus;
    use crate::storage::Storage;

    pub fn build(pool: Pool, config: Config, storage: Storage, bus: Bus) -> Rocket<Build> {
        #[cfg(not(debug_assertions))]
        let static_dir = config.static_dir.clone();
        let rocket = rocket::build()
            .manage(pool)
            .manage(config)
            .manage(storage)
            .manage(bus)
            .mount("/api/v1", crate::routes::all());
        #[cfg(not(debug_assertions))]
        let rocket = if static_dir.is_dir() {
            rocket.mount("/", FileServer::from(static_dir).rank(10))
        } else {
            rocket
        };
        rocket.register("/", rocket::catchers![crate::spa::not_found])
    }
}
