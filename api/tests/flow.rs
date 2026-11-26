use docentra_api::{app, auth, config::Config, db, events::Bus, storage::Storage};
use rocket::http::Status;
use rocket::local::asynchronous::Client;
use serde_json::{json, Value};
use uuid::Uuid;

fn test_database_url() -> String {
    let url = std::env::var("TEST_DATABASE_URL")
        .expect("TEST_DATABASE_URL must point at a disposable test database");
    assert!(
        url.to_lowercase().contains("test"),
        "refusing to reset a database whose name does not contain 'test'"
    );
    url
}

fn config(url: &str) -> Config {
    Config {
        database_url: url.to_string(),
        s3_endpoint: "http://127.0.0.1:8333".into(),
        s3_region: "us-east-1".into(),
        s3_bucket: "docentra-test".into(),
        s3_access_key: "docentra".into(),
        s3_secret_key: "docentra-dev-secret".into(),
        session_secure: false,
        static_dir: std::path::PathBuf::from("../web/build"),
    }
}

async fn api(config: &Config) -> Client {
    let pool = db::pool(&config.database_url, 8).unwrap();
    let storage = Storage::from_config(config);
    Client::tracked(app::build(pool, config.clone(), storage, Bus::new()))
        .await
        .expect("rocket client")
}

async fn login(client: &Client, email: &str, password: &str) {
    let response = client
        .post("/api/v1/auth/login")
        .json(&json!({ "email": email, "password": password }))
        .dispatch()
        .await;
    assert_eq!(response.status(), Status::Ok, "login for {email}");
}

async fn json_body(response: rocket::local::asynchronous::LocalResponse<'_>) -> Value {
    response.into_json().await.expect("json body")
}

#[rocket::async_test]
async fn end_to_end_flow() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter("docentra_api=debug")
        .try_init();
    let url = test_database_url();
    let pool = db::pool(&url, 8).unwrap();
    {
        let client = pool.get().await.unwrap();
        client
            .batch_execute("drop schema public cascade; create schema public;")
            .await
            .unwrap();
    }
    db::migrate(&pool).await.unwrap();

    let owner_id = Uuid::now_v7();
    let owner_password = "owner-password-123";
    let hash = auth::hash_password(owner_password.into()).await.unwrap();
    {
        let client = pool.get().await.unwrap();
        client
            .execute(
                "insert into users (id, email, password_hash, display_name, is_owner)
                 values ($1, 'owner@example.com', $2, 'Owner', true)",
                &[&owner_id, &hash],
            )
            .await
            .unwrap();
        client
            .execute(
                "insert into user_roles (user_id, role_id)
                 select $1, id from roles order by rank asc limit 1",
                &[&owner_id],
            )
            .await
            .unwrap();
    }

    let config = config(&url);
    let owner = api(&config).await;
    login(&owner, "owner@example.com", owner_password).await;

    let me: Value = json_body(owner.get("/api/v1/me").dispatch().await).await;
    assert_eq!(me["is_owner"], true);

    let health = owner.get("/api/v1/health").dispatch().await;
    assert_eq!(health.status(), Status::Ok);

    let roles_value: Value = json_body(owner.get("/api/v1/roles").dispatch().await).await;
    let roles: Vec<Value> = roles_value.as_array().unwrap().clone();
    let role_id = |name: &str| -> Uuid {
        roles
            .iter()
            .find(|role| role["name"] == name)
            .map(|role| role["id"].as_str().unwrap().parse().unwrap())
            .unwrap()
    };
    let contractor = role_id("Contractor");
    let reviewer_role = role_id("Reviewer");

    // A higher-authority deny (rank 5) must beat the rank 10 Reviewer allow.
    let deny = owner
        .post("/api/v1/roles")
        .json(&json!({
            "name": "Review Denier",
            "rank": 5,
            "permissions": [{ "key": "submission.review", "allow": false }]
        }))
        .dispatch()
        .await;
    assert_eq!(deny.status(), Status::Created);
    let deny_role: Uuid = json_body(deny).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let worker_password = "worker-password-123";
    let worker = owner
        .post("/api/v1/users")
        .json(&json!({
            "email": "worker@example.com",
            "display_name": "Worker",
            "password": worker_password,
            "role_ids": [contractor]
        }))
        .dispatch()
        .await;
    assert_eq!(worker.status(), Status::Created);
    let worker_id: Uuid = json_body(worker).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let reviewer_password = "reviewer-password-123";
    let reviewer = owner
        .post("/api/v1/users")
        .json(&json!({
            "email": "reviewer@example.com",
            "display_name": "Reviewer",
            "password": reviewer_password,
            "role_ids": [reviewer_role, deny_role]
        }))
        .dispatch()
        .await;
    assert_eq!(reviewer.status(), Status::Created);
    let reviewer_id: Uuid = json_body(reviewer).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let reviewer_api = api(&config).await;
    login(&reviewer_api, "reviewer@example.com", reviewer_password).await;
    let reviewer_me: Value = json_body(reviewer_api.get("/api/v1/me").dispatch().await).await;
    let permissions: Vec<&str> = reviewer_me["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert!(
        !permissions.contains(&"submission.review"),
        "higher-authority deny must win: {permissions:?}"
    );

    let flipped = owner
        .patch(format!("/api/v1/roles/{deny_role}"))
        .json(&json!({
            "permissions": [{ "key": "submission.review", "allow": true }]
        }))
        .dispatch()
        .await;
    assert_eq!(flipped.status(), Status::Ok);
    let reviewer_me: Value = json_body(reviewer_api.get("/api/v1/me").dispatch().await).await;
    let permissions: Vec<&str> = reviewer_me["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_str().unwrap())
        .collect();
    assert!(permissions.contains(&"submission.review"));

    // An owner cannot lock themselves out.
    let self_disable = owner
        .patch(format!("/api/v1/users/{owner_id}"))
        .json(&json!({ "disabled": true }))
        .dispatch()
        .await;
    assert_eq!(self_disable.status(), Status::UnprocessableEntity);

    let requirement = owner
        .post("/api/v1/requirements")
        .json(&json!({
            "title": "Passport",
            "description": "Valid passport page",
            "validity_days": 30
        }))
        .dispatch()
        .await;
    assert_eq!(requirement.status(), Status::Created);
    let requirement_id: Uuid = json_body(requirement).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    let worker_api = api(&config).await;
    login(&worker_api, "worker@example.com", worker_password).await;
    assert_eq!(
        worker_api
            .post("/api/v1/requirements")
            .json(&json!({ "title": "Nope" }))
            .dispatch()
            .await
            .status(),
        Status::Forbidden
    );

    // One assignment, two people.
    let assignment = owner
        .post("/api/v1/assignments")
        .json(&json!({
            "requirement_id": requirement_id,
            "assignee_user_ids": [worker_id, reviewer_id]
        }))
        .dispatch()
        .await;
    assert_eq!(assignment.status(), Status::Created);
    let assignment: Value = json_body(assignment).await;
    let assignment_id: Uuid = assignment["assignment"]["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(assignment["targets"].as_array().unwrap().len(), 2);

    // Same person cannot hold two active targets for the same requirement.
    let duplicate = owner
        .post("/api/v1/assignments")
        .json(&json!({
            "requirement_id": requirement_id,
            "assignee_user_ids": [worker_id]
        }))
        .dispatch()
        .await;
    assert_eq!(duplicate.status(), Status::Conflict);

    // The owner is not a target and cannot submit for someone else.
    assert_eq!(
        owner
            .post(format!("/api/v1/assignments/{assignment_id}/submissions"))
            .dispatch()
            .await
            .status(),
        Status::Forbidden
    );

    let worker_requests: Value = json_body(
        worker_api
            .get("/api/v1/requests?limit=100")
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(worker_requests["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        worker_requests["items"][0]["assignment_id"],
        assignment_id.to_string()
    );
    assert_eq!(worker_requests["items"][0]["status"], "pending");

    let submission = worker_api
        .post(format!("/api/v1/assignments/{assignment_id}/submissions"))
        .dispatch()
        .await;
    assert_eq!(submission.status(), Status::Created);
    let submission_id: Uuid = json_body(submission).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();

    assert_eq!(
        worker_api
            .post(format!("/api/v1/assignments/{assignment_id}/submissions"))
            .dispatch()
            .await
            .status(),
        Status::Conflict
    );

    let ticket = worker_api
        .post(format!("/api/v1/submissions/{submission_id}/files"))
        .json(&json!({
            "filename": "passport.pdf",
            "content_type": "application/pdf",
            "size_bytes": 1024
        }))
        .dispatch()
        .await;
    assert_eq!(ticket.status(), Status::Created);

    // Worker cannot review.
    assert_eq!(
        worker_api
            .post(format!("/api/v1/submissions/{submission_id}/decision"))
            .json(&json!({ "approve": true }))
            .dispatch()
            .await
            .status(),
        Status::Forbidden
    );

    // Simulate finalize: only the worker's target moves into review.
    {
        let client = pool.get().await.unwrap();
        client
            .execute(
                "update submission_files set uploaded_at = now() where submission_id = $1",
                &[&submission_id],
            )
            .await
            .unwrap();
        client
            .execute(
                "update submissions set status = 'pending_review', submitted_at = now() where id = $1",
                &[&submission_id],
            )
            .await
            .unwrap();
        client
            .execute(
                "update assignment_targets set status = 'in_review'
                 where assignment_id = $1 and user_id = $2",
                &[&assignment_id, &worker_id],
            )
            .await
            .unwrap();
    }

    let queue: Value = json_body(reviewer_api.get("/api/v1/submissions").dispatch().await).await;
    assert_eq!(queue["items"].as_array().unwrap().len(), 1);
    assert_eq!(queue["items"][0]["assignee"]["id"], worker_id.to_string());
    let filtered_queue: Value = json_body(
        reviewer_api
            .get("/api/v1/submissions?q=Passport&limit=100")
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(filtered_queue["items"].as_array().unwrap().len(), 1);

    let decision = reviewer_api
        .post(format!("/api/v1/submissions/{submission_id}/decision"))
        .json(&json!({ "approve": true }))
        .dispatch()
        .await;
    assert_eq!(decision.status(), Status::Ok);

    // Worker target approved with expiry; reviewer target untouched.
    let detail: Value = json_body(
        owner
            .get(format!("/api/v1/assignments/{assignment_id}"))
            .dispatch()
            .await,
    )
    .await;
    let targets = detail["targets"].as_array().unwrap();
    assert_eq!(targets.len(), 2);
    let worker_target = targets
        .iter()
        .find(|target| target["user"]["id"] == worker_id.to_string())
        .unwrap();
    let reviewer_target = targets
        .iter()
        .find(|target| target["user"]["id"] == reviewer_id.to_string())
        .unwrap();
    assert_eq!(worker_target["status"], "approved");
    assert!(worker_target["expires_at"].is_string());
    assert_eq!(
        worker_target["submissions"][0]["files"][0]["original_filename"],
        "passport.pdf"
    );
    assert_eq!(reviewer_target["status"], "pending");
    assert!(reviewer_target["submissions"]
        .as_array()
        .unwrap()
        .is_empty());

    // Audit timeline: assignment and requirement scopes include related events.
    let audit: Value = json_body(
        owner
            .get(format!(
                "/api/v1/audit?assignment_id={assignment_id}&limit=100"
            ))
            .dispatch()
            .await,
    )
    .await;
    let actions: Vec<&str> = audit["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["action"].as_str().unwrap())
        .collect();
    assert!(actions.contains(&"assignment.created"));
    assert!(actions.contains(&"submission.created"));
    assert!(actions.contains(&"submission.decided"));
    assert!(audit["items"][0]["actor"]["display_name"].is_string());

    let requirement_audit: Value = json_body(
        owner
            .get(format!(
                "/api/v1/audit?requirement_id={requirement_id}&limit=100"
            ))
            .dispatch()
            .await,
    )
    .await;
    assert!(requirement_audit["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["action"] == "requirement.created"));

    // Filters.
    let filtered: Value = json_body(
        owner
            .get("/api/v1/requirements?q=Pass&limit=100")
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    let filtered: Value = json_body(
        owner
            .get("/api/v1/users?q=Worker&limit=100")
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    let filtered: Value = json_body(
        worker_api
            .get("/api/v1/requests?status=approved&limit=100")
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);
    let filtered: Value = json_body(
        owner
            .get("/api/v1/assignments?q=Passport&limit=100")
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(filtered["items"].as_array().unwrap().len(), 1);

    // A non-privileged assignee sees only their own target row.
    let worker_detail: Value = json_body(
        worker_api
            .get(format!("/api/v1/assignments/{assignment_id}"))
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(worker_detail["targets"].as_array().unwrap().len(), 1);
    assert_eq!(
        worker_detail["targets"][0]["user"]["id"],
        worker_id.to_string()
    );

    // The reviewer can satisfy their own obligation independently.
    let own_submission = reviewer_api
        .post(format!("/api/v1/assignments/{assignment_id}/submissions"))
        .dispatch()
        .await;
    assert_eq!(own_submission.status(), Status::Created);
    let own_submission_id: Uuid = json_body(own_submission).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    {
        let client = pool.get().await.unwrap();
        client
            .execute(
                "update submissions set status = 'pending_review', submitted_at = now() where id = $1",
                &[&own_submission_id],
            )
            .await
            .unwrap();
        client
            .execute(
                "update assignment_targets set status = 'in_review'
                 where assignment_id = $1 and user_id = $2",
                &[&assignment_id, &reviewer_id],
            )
            .await
            .unwrap();
    }

    // Reviewers cannot decide their own submission, and their own item is not
    // in their queue.
    assert_eq!(
        reviewer_api
            .post(format!("/api/v1/submissions/{own_submission_id}/decision"))
            .json(&json!({ "approve": true }))
            .dispatch()
            .await
            .status(),
        Status::Forbidden
    );
    let own_queue: Value =
        json_body(reviewer_api.get("/api/v1/submissions").dispatch().await).await;
    assert_eq!(own_queue["items"].as_array().unwrap().len(), 0);

    // Rejection requires a reason.
    assert_eq!(
        owner
            .post(format!("/api/v1/submissions/{own_submission_id}/decision"))
            .json(&json!({ "approve": false }))
            .dispatch()
            .await
            .status(),
        Status::UnprocessableEntity
    );

    // Waiving one person supersedes their open submission and leaves others alone.
    let waive = owner
        .post(format!(
            "/api/v1/assignments/{assignment_id}/targets/{reviewer_id}/waive"
        ))
        .json(&json!({ "reason": "Contractor covers this role" }))
        .dispatch()
        .await;
    assert_eq!(waive.status(), Status::NoContent);

    let reviewer_requests: Value = json_body(
        reviewer_api
            .get("/api/v1/requests?limit=100")
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(reviewer_requests["items"][0]["status"], "waived");
    let detail: Value = json_body(
        owner
            .get(format!("/api/v1/assignments/{assignment_id}"))
            .dispatch()
            .await,
    )
    .await;
    let reviewer_target = detail["targets"]
        .as_array()
        .unwrap()
        .iter()
        .find(|target| target["user"]["id"] == reviewer_id.to_string())
        .unwrap();
    assert_eq!(reviewer_target["status"], "waived");
    assert_eq!(reviewer_target["submissions"][0]["status"], "superseded");
    let waived_audit: Value = json_body(
        owner
            .get(format!(
                "/api/v1/audit?assignment_id={assignment_id}&limit=100"
            ))
            .dispatch()
            .await,
    )
    .await;
    assert!(waived_audit["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|entry| entry["action"] == "assignment.target_waived"));
    assert_eq!(
        detail["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|target| target["user"]["id"] == worker_id.to_string())
            .unwrap()["status"],
        "approved"
    );

    // A waived target can be assigned again.
    let reassigned = owner
        .post("/api/v1/assignments")
        .json(&json!({
            "requirement_id": requirement_id,
            "assignee_user_ids": [reviewer_id]
        }))
        .dispatch()
        .await;
    assert_eq!(reassigned.status(), Status::Created);

    // @everyone snapshots all active accounts.
    let requirement2 = owner
        .post("/api/v1/requirements")
        .json(&json!({ "title": "Safety briefing" }))
        .dispatch()
        .await;
    let requirement2_id: Uuid = json_body(requirement2).await["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let everyone = owner
        .post("/api/v1/assignments")
        .json(&json!({ "requirement_id": requirement2_id, "everyone": true }))
        .dispatch()
        .await;
    assert_eq!(everyone.status(), Status::Created);
    let everyone: Value = json_body(everyone).await;
    assert_eq!(everyone["targets"].as_array().unwrap().len(), 3);

    // Assignment summaries expose progress counts.
    let summaries: Value =
        json_body(owner.get("/api/v1/assignments?limit=10").dispatch().await).await;
    let first = summaries["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == assignment_id.to_string())
        .unwrap();
    assert_eq!(first["target_count"], 2);
    assert_eq!(first["approved_count"], 1);
    assert_eq!(first["waived_count"], 1);

    // An expired approval can be assigned again.
    {
        let client = pool.get().await.unwrap();
        client
            .execute(
                "update assignment_targets set expires_at = now() - interval '1 day'
                 where assignment_id = $1 and user_id = $2",
                &[&assignment_id, &worker_id],
            )
            .await
            .unwrap();
    }
    let renewal = owner
        .post("/api/v1/assignments")
        .json(&json!({
            "requirement_id": requirement_id,
            "assignee_user_ids": [worker_id]
        }))
        .dispatch()
        .await;
    assert_eq!(renewal.status(), Status::Created);

    let pending_requests: Value = json_body(
        worker_api
            .get("/api/v1/requests?status=pending&limit=100")
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(pending_requests["items"].as_array().unwrap().len(), 2);
    assert!(pending_requests["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|item| item["status"] == "pending"));
    assert!(pending_requests["items"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["requirement"]["id"] == requirement_id.to_string()));

    // Cursor pagination.
    owner
        .post("/api/v1/requirements")
        .json(&json!({ "title": "Third" }))
        .dispatch()
        .await;
    let first_page: Value =
        json_body(owner.get("/api/v1/requirements?limit=1").dispatch().await).await;
    assert_eq!(first_page["items"].as_array().unwrap().len(), 1);
    let cursor = first_page["next_cursor"].as_str().unwrap().to_string();
    let second_page: Value = json_body(
        owner
            .get(format!("/api/v1/requirements?limit=1&cursor={cursor}"))
            .dispatch()
            .await,
    )
    .await;
    assert_eq!(second_page["items"].as_array().unwrap().len(), 1);
    assert_ne!(first_page["items"][0]["id"], second_page["items"][0]["id"]);
}
