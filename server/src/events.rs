//! In-process event bus feeding `GET /api/events` (PROTOCOL §2.9).
//!
//! Every event is serialised once when published and shared by all subscribers. The bus is
//! a `tokio::sync::broadcast` channel: publishing never blocks, and a subscriber that falls
//! too far behind skips ahead instead of slowing anyone down.

use std::sync::Arc;

use serde::Serialize;
use serde_json::json;
use tokio::sync::broadcast;

const CAPACITY: usize = 1024;

/// Who may see an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Audience {
    Everyone,
    /// The given user (if any) and every admin.
    UserAndAdmins(Option<String>),
}

#[derive(Debug, Clone)]
pub struct Event {
    /// SSE `event:` name.
    pub name: &'static str,
    /// SSE `data:` (JSON).
    pub data: Arc<str>,
    pub audience: Audience,
}

impl Event {
    pub fn visible_to(&self, user_id: &str, is_admin: bool) -> bool {
        match &self.audience {
            Audience::Everyone => true,
            Audience::UserAndAdmins(owner) => is_admin || owner.as_deref() == Some(user_id),
        }
    }
}

#[derive(Clone)]
pub struct EventBus(broadcast::Sender<Arc<Event>>);

impl Default for EventBus {
    fn default() -> Self {
        Self(broadcast::channel(CAPACITY).0)
    }
}

impl EventBus {
    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Event>> {
        self.0.subscribe()
    }

    pub fn publish(&self, name: &'static str, data: &impl Serialize, audience: Audience) {
        if self.0.receiver_count() == 0 {
            return;
        }
        let data = match serde_json::to_string(data) {
            Ok(s) => Arc::from(s),
            Err(e) => {
                tracing::error!(error = %e, event = name, "could not serialise event");
                return;
            }
        };
        // An error only means nobody is listening right now.
        let _ = self.0.send(Arc::new(Event {
            name,
            data,
            audience,
        }));
    }

    /// `file`: a library file was created or changed.
    pub fn file(&self, file: &impl Serialize) {
        self.publish("file", file, Audience::Everyone);
    }

    pub fn file_removed(&self, id: &str, folder_id: Option<&str>) {
        self.publish(
            "file.removed",
            &json!({ "id": id, "folderId": folder_id }),
            Audience::Everyone,
        );
    }

    /// `folder`: the listing of `parent_id` (None = root) changed.
    pub fn folder(&self, parent_id: Option<&str>) {
        self.publish(
            "folder",
            &json!({ "parentId": parent_id }),
            Audience::Everyone,
        );
    }

    pub fn download(&self, job: &impl Serialize, creator: Option<String>) {
        self.publish("download", job, Audience::UserAndAdmins(creator));
    }

    pub fn download_removed(&self, id: &str, creator: Option<String>) {
        self.publish(
            "download.removed",
            &json!({ "id": id }),
            Audience::UserAndAdmins(creator),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audience_filtering() {
        let bus = EventBus::default();
        let mut rx = bus.subscribe();
        bus.download(&json!({ "id": "d1" }), Some("u1".into()));
        bus.folder(None);
        let e = rx.try_recv().unwrap();
        assert_eq!(e.name, "download");
        assert!(e.visible_to("u1", false));
        assert!(!e.visible_to("u2", false));
        assert!(e.visible_to("u2", true));
        let e = rx.try_recv().unwrap();
        assert_eq!(&*e.data, r#"{"parentId":null}"#);
        assert!(e.visible_to("anyone", false));
    }

    #[test]
    fn lagging_subscriber_skips_ahead() {
        let bus = EventBus::default();
        let mut rx = bus.subscribe();
        for i in 0..CAPACITY + 10 {
            bus.folder(Some(&i.to_string()));
        }
        assert!(matches!(
            rx.try_recv(),
            Err(broadcast::error::TryRecvError::Lagged(10))
        ));
        assert!(rx.try_recv().is_ok());
    }
}
