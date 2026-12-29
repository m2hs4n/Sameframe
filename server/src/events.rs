//! In-process event bus feeding `GET /api/events` (PROTOCOL §2.9).
//!
//! Every event is serialised once when published and shared by all subscribers. The bus is
//! a `tokio::sync::broadcast` channel: publishing never blocks, and a subscriber that falls
//! too far behind skips ahead instead of slowing anyone down.

use std::sync::Arc;

use serde::Serialize;
use serde_json::json;
use tokio::sync::broadcast;

use crate::db::files::LibraryFile;

const CAPACITY: usize = 1024;

/// Who may see an event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Audience {
    Everyone,
    /// The given user (if any) and every admin.
    UserAndAdmins(Option<String>),
    /// The given user only; without one (a shared item), the admins (PRODUCTION §5.4).
    Owner(Option<String>),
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
            Audience::Owner(Some(owner)) => owner == user_id,
            Audience::Owner(None) => is_admin,
        }
    }
}

#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<Arc<Event>>,
    /// Production mode: libraries and downloads are private (PRODUCTION §5.4).
    private_libraries: bool,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(false)
    }
}

impl EventBus {
    /// `private_libraries`: library and download events go to their owner only.
    pub fn new(private_libraries: bool) -> Self {
        Self {
            tx: broadcast::channel(CAPACITY).0,
            private_libraries,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Arc<Event>> {
        self.tx.subscribe()
    }

    /// Who sees an event about a library item owned by `owner`.
    fn library(&self, owner: Option<&str>) -> Audience {
        if self.private_libraries {
            Audience::Owner(owner.map(str::to_owned))
        } else {
            Audience::Everyone
        }
    }

    pub fn publish(&self, name: &'static str, data: &impl Serialize, audience: Audience) {
        if self.tx.receiver_count() == 0 {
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
        let _ = self.tx.send(Arc::new(Event {
            name,
            data,
            audience,
        }));
    }

    /// `file`: a library file was created or changed.
    pub fn file(&self, file: &LibraryFile) {
        let owner = file.owner.as_ref().map(|o| o.id.as_str());
        self.publish("file", file, self.library(owner));
    }

    pub fn file_removed(&self, id: &str, folder_id: Option<&str>, owner: Option<&str>) {
        self.publish(
            "file.removed",
            &json!({ "id": id, "folderId": folder_id }),
            self.library(owner),
        );
    }

    /// `folder`: the listing of `parent_id` (None = root) of `owner`'s library changed.
    pub fn folder(&self, parent_id: Option<&str>, owner: Option<&str>) {
        self.publish(
            "folder",
            &json!({ "parentId": parent_id }),
            self.library(owner),
        );
    }

    fn download_audience(&self, creator: Option<String>) -> Audience {
        if self.private_libraries {
            Audience::Owner(creator)
        } else {
            Audience::UserAndAdmins(creator)
        }
    }

    pub fn download(&self, job: &impl Serialize, creator: Option<String>) {
        self.publish("download", job, self.download_audience(creator));
    }

    pub fn download_removed(&self, id: &str, creator: Option<String>) {
        self.publish(
            "download.removed",
            &json!({ "id": id }),
            self.download_audience(creator),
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
        bus.folder(None, None);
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
    fn private_libraries_reach_the_owner_only() {
        let bus = EventBus::new(true);
        let mut rx = bus.subscribe();
        bus.folder(None, Some("u1"));
        bus.folder(None, None);
        bus.download(&json!({ "id": "d1" }), Some("u1".into()));
        let e = rx.try_recv().unwrap();
        assert!(e.visible_to("u1", false));
        assert!(!e.visible_to("u2", false));
        assert!(!e.visible_to("u2", true));
        let e = rx.try_recv().unwrap();
        assert!(e.visible_to("admin", true));
        assert!(!e.visible_to("u1", false));
        let e = rx.try_recv().unwrap();
        assert!(e.visible_to("u1", false));
        assert!(!e.visible_to("admin", true));
    }

    #[test]
    fn lagging_subscriber_skips_ahead() {
        let bus = EventBus::default();
        let mut rx = bus.subscribe();
        for i in 0..CAPACITY + 10 {
            bus.folder(Some(&i.to_string()), None);
        }
        assert!(matches!(
            rx.try_recv(),
            Err(broadcast::error::TryRecvError::Lagged(10))
        ));
        assert!(rx.try_recv().is_ok());
    }
}
