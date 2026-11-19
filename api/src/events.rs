use std::time::Duration;

use rocket::response::stream::{Event, EventStream};
use rocket::State;
use serde::Serialize;
use serde_json::{json, Value};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::auth::AuthUser;

#[derive(Clone, Debug)]
pub enum Audience {
    Everyone,
    User(Uuid),
}

impl Audience {
    fn visible_to(&self, user_id: Uuid) -> bool {
        match self {
            Audience::Everyone => true,
            Audience::User(id) => *id == user_id,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Delivery {
    pub audience: Audience,
    pub kind: String,
    pub data: Value,
}

pub struct Bus {
    tx: broadcast::Sender<Delivery>,
}

impl Bus {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Self { tx }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Delivery> {
        self.tx.subscribe()
    }

    pub fn emit_all<T: Serialize>(&self, kind: &str, data: T) {
        self.send(Audience::Everyone, kind, data);
    }

    pub fn emit_user<T: Serialize>(&self, user_id: Uuid, kind: &str, data: T) {
        self.send(Audience::User(user_id), kind, data);
    }

    fn send<T: Serialize>(&self, audience: Audience, kind: &str, data: T) {
        let _ = self.tx.send(Delivery {
            audience,
            kind: kind.to_string(),
            data: serde_json::to_value(data).unwrap_or(Value::Null),
        });
    }
}

impl Default for Bus {
    fn default() -> Self {
        Self::new()
    }
}

#[rocket::get("/events")]
pub fn events(user: AuthUser, bus: &State<Bus>) -> EventStream![] {
    let user_id = user.id;
    let mut receiver = bus.subscribe();
    EventStream! {
        yield Event::json(&json!({ "user_id": user_id })).event("hello");
        let mut keepalive = tokio::time::interval(Duration::from_secs(20));
        loop {
            tokio::select! {
                received = receiver.recv() => match received {
                    Ok(delivery) if delivery.audience.visible_to(user_id) => {
                        yield Event::json(&delivery.data).event(delivery.kind);
                    }
                    Ok(_) => {}
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        tracing::warn!(skipped, "sse client lagged");
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                },
                _ = keepalive.tick() => {
                    yield Event::comment("keepalive");
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audience_filters_per_user() {
        let first = Uuid::now_v7();
        let second = Uuid::now_v7();
        assert!(Audience::Everyone.visible_to(first));
        assert!(Audience::User(first).visible_to(first));
        assert!(!Audience::User(first).visible_to(second));
    }
}
