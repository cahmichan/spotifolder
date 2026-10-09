use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Notice {
    pub reason: String,
    pub endpoint: String,
    pub scope: String,
    pub retry_after_seconds: u64,
    pub observed_at_ms: u64,
    pub retry_at_ms: u64,
}
#[derive(Default, Serialize, Deserialize)]
struct State {
    global: Option<Notice>,
    endpoints: BTreeMap<String, Notice>,
    last_limit: Option<Notice>,
    #[serde(skip)]
    persistence_error: Option<String>,
}
pub struct LimitStore {
    path: Option<PathBuf>,
    state: Mutex<State>,
}
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}
fn endpoint(path: &str) -> String {
    path.split('?')
        .next()
        .unwrap_or_default()
        .split('/')
        .map(|part| {
            if part.len() == 22 && part.bytes().all(|b| b.is_ascii_alphanumeric()) {
                ":id"
            } else {
                part
            }
        })
        .collect::<Vec<_>>()
        .join("/")
}
impl Notice {
    pub fn remaining(&self) -> u64 {
        self.retry_at_ms.saturating_sub(now_ms()).div_ceil(1000)
    }
    pub fn error(&self) -> String {
        if self.scope == "endpoint" {
            format!(
                "Spotify quota exceeded for {}; retry in {} seconds. This endpoint is paused.",
                self.endpoint,
                self.remaining()
            )
        } else {
            format!("Spotify rate limited; retry in {} seconds. Playback and Radio cannot start until then.", self.remaining())
        }
    }
}
impl LimitStore {
    pub fn new(path: Option<PathBuf>) -> Self {
        let mut state = State::default();
        if let Some(path) = &path {
            match std::fs::read(path) {
                Ok(bytes) if bytes.len() <= 65536 => match serde_json::from_slice(&bytes) {
                    Ok(saved) => state = saved,
                    Err(_) => {
                        state.persistence_error =
                            Some("Cannot decode saved Spotify cooldowns".into())
                    }
                },
                Ok(_) => {
                    state.persistence_error =
                        Some("Saved Spotify cooldowns exceed size limit".into())
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => {
                    state.persistence_error = Some("Cannot read saved Spotify cooldowns".into())
                }
            }
        }
        Self {
            path,
            state: Mutex::new(state),
        }
    }
    pub fn record(&self, path: &str, seconds: u64, body: &str) -> Notice {
        let quota = serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .and_then(|v| {
                v.pointer("/error/reason")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned)
            })
            .as_deref()
            == Some("QUOTA_EXCEEDED");
        let at = now_ms();
        // Spotify does not publish quota bucket membership. Scope confirmed quota
        // locally to this endpoint; other endpoints still handle their own 429s.
        // Ambiguous/rate-limit responses remain globally conservative.
        let mut notice = Notice {
            reason: if quota { "QUOTA_EXCEEDED" } else { "HTTP_429" }.into(),
            endpoint: endpoint(path),
            scope: if quota { "endpoint" } else { "global" }.into(),
            retry_after_seconds: seconds,
            observed_at_ms: at,
            retry_at_ms: at.saturating_add(seconds.saturating_mul(1000)),
        };
        let mut state = self.state.lock().unwrap();
        state.endpoints.retain(|_, n| n.retry_at_ms > at);
        let previous = if quota {
            state.endpoints.get(&notice.endpoint)
        } else {
            state.global.as_ref()
        };
        if let Some(previous) = previous {
            notice.retry_at_ms = notice.retry_at_ms.max(previous.retry_at_ms);
        }
        if quota {
            state
                .endpoints
                .insert(notice.endpoint.clone(), notice.clone());
        } else {
            state.global = Some(notice.clone());
        }
        state.last_limit = Some(notice.clone());
        if let Some(path) = &self.path {
            let saved = (|| -> std::io::Result<()> {
                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)?;
                }
                let bytes = serde_json::to_vec(&*state)?;
                let mut file = std::fs::File::create(path)?;
                use std::io::Write;
                file.write_all(&bytes)?;
                file.sync_all()
            })();
            state.persistence_error = saved
                .err()
                .map(|_| "Cannot save Spotify cooldowns; restart may forget them".into());
        }
        notice
    }
    pub fn error(&self, path: &str) -> Option<String> {
        let state = self.state.lock().unwrap();
        state
            .global
            .as_ref()
            .filter(|n| n.remaining() > 0)
            .or_else(|| {
                state
                    .endpoints
                    .get(&endpoint(path))
                    .filter(|n| n.remaining() > 0)
            })
            .map(Notice::error)
    }
    pub fn diagnostics(&self) -> serde_json::Value {
        let state = self.state.lock().unwrap();
        serde_json::json!({"global":state.global.as_ref().filter(|n| n.remaining()>0),
            "endpoints":state.endpoints.iter().filter(|(_,n)| n.remaining()>0).collect::<BTreeMap<_,_>>(),
            "last_limit":state.last_limit,"persistence_error":state.persistence_error})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const QUOTA: &str = r#"{"error":{"status":429,"reason":"QUOTA_EXCEEDED"}}"#;
    #[test]
    fn quota_is_endpoint_scoped_but_unknown_is_global() {
        let store = LimitStore::new(None);
        store.record("/search", 70106, QUOTA);
        assert!(store
            .error("/search")
            .unwrap()
            .contains("quota exceeded for /search"));
        assert!(store.error("/me/player/play").is_none());
        store.record("/search", 30, r#"{"error":{"message":"QUOTA_EXCEEDED"}}"#);
        assert!(store
            .error("/me/player/play")
            .unwrap()
            .contains("rate limited"));
    }
    #[test]
    fn restart_preserves_deadlines_without_query_or_track_ids() {
        let path = std::env::temp_dir().join(format!(
            "spotifolder-limits-{}-{}.json",
            std::process::id(),
            now_ms()
        ));
        let store = LimitStore::new(Some(path.clone()));
        store.record(
            "/tracks/1234567890123456789012?secret=example",
            70106,
            QUOTA,
        );
        store.record("/search", 300, "unknown");
        store.record("/search", 1, "unknown");
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(!saved.contains("secret"));
        assert!(!saved.contains("1234567890123456789012"));
        let reloaded = LimitStore::new(Some(path.clone()));
        assert!(reloaded.error("/me/player").is_some());
        assert!(
            reloaded.diagnostics()["global"]["retry_at_ms"]
                .as_u64()
                .unwrap()
                > now_ms() + 290000
        );
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn expired_cooldown_does_not_block_and_write_failure_is_visible() {
        let store = LimitStore::new(None);
        store.record("/search", 0, QUOTA);
        assert!(store.error("/search").is_none());
        let store = LimitStore::new(Some(std::env::temp_dir()));
        store.record("/search", 30, QUOTA);
        assert!(store.diagnostics()["persistence_error"].is_string());
        assert!(store.error("/search").is_some());
    }
}
