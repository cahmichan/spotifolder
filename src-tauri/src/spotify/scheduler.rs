use super::limits::LimitStore;
use crate::auth::Auth;
use futures_util::{stream::FuturesUnordered, StreamExt};
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot, Mutex};

#[derive(Clone, Copy)]
pub enum Priority {
    Interactive = 0,
    Playback = 1,
    Radio = 2,
    Sync = 3,
}
struct Job {
    lane: usize,
    method: reqwest::Method,
    path: String,
    query: Vec<(String, String)>,
    body: Option<Value>,
    result: oneshot::Sender<Result<Value, String>>,
}
fn cooldown_error(until: Instant) -> Option<String> {
    let remaining = until.saturating_duration_since(Instant::now());
    if remaining.is_zero() {
        return None;
    }
    let seconds = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
    Some(format!("Spotify rate limited; retry in {seconds} seconds. Playback and Radio cannot start until then."))
}
fn apply_body(
    request: reqwest::RequestBuilder,
    method: &reqwest::Method,
    body: Option<&Value>,
) -> reqwest::RequestBuilder {
    if let Some(body) = body {
        return request.json(body);
    }
    if method == reqwest::Method::PUT
        || method == reqwest::Method::POST
        || method == reqwest::Method::DELETE
    {
        request
            .header(reqwest::header::CONTENT_LENGTH, "0")
            .body(Vec::<u8>::new())
    } else {
        request
    }
}
fn decode_success(
    method: &reqwest::Method,
    path: &str,
    status: u16,
    bytes: &[u8],
) -> Result<Value, String> {
    let void = method != reqwest::Method::GET
        && matches!(
            path,
            "/me/player"
                | "/me/player/play"
                | "/me/player/pause"
                | "/me/player/shuffle"
                | "/me/player/repeat"
                | "/me/player/seek"
                | "/me/player/next"
                | "/me/player/previous"
                | "/me/player/volume"
                | "/me/player/queue"
                | "/me/library"
        );
    if void || bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(Value::Null);
    }
    serde_json::from_slice(bytes).map_err(|_| {
        format!(
            "Invalid Spotify JSON for {path} (HTTP {status}, {} bytes)",
            bytes.len()
        )
    })
}
#[derive(Clone)]
pub struct Scheduler {
    tx: mpsc::Sender<Job>,
    calls: Arc<AtomicUsize>,
    stats: Arc<std::sync::Mutex<Vec<(Instant, usize)>>>,
    limited: Arc<AtomicUsize>,
    notices: tokio::sync::watch::Receiver<u64>,
    lane_totals: Arc<[AtomicUsize; 4]>,
    blocked: Arc<Mutex<Instant>>,
    offline: bool,
    limit_store: Arc<LimitStore>,
}
impl Scheduler {
    pub fn new(auth: Arc<Auth>) -> Self {
        Self::with_limits(
            auth,
            usize::MAX,
            Some(crate::data_dir().join("spotify-cooldowns.json")),
        )
    }
    pub fn offline(auth: Arc<Auth>) -> Self {
        let mut scheduler = Self::with_budget(auth, 0);
        scheduler.offline = true;
        scheduler
    }
    pub fn with_budget(auth: Arc<Auth>, budget: usize) -> Self {
        Self::with_limits(auth, budget, None)
    }
    fn with_limits(auth: Arc<Auth>, budget: usize, path: Option<std::path::PathBuf>) -> Self {
        let (tx, mut rx) = mpsc::channel::<Job>(128);
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let lane_totals = Arc::new(std::array::from_fn(|_| AtomicUsize::new(0)));
        let lane_counts = lane_totals.clone();
        let stats = Arc::new(std::sync::Mutex::new(Vec::new()));
        let samples = stats.clone();
        let limited = Arc::new(AtomicUsize::new(0));
        let limits = limited.clone();
        let (notice_tx, notices) = tokio::sync::watch::channel(0u64);
        let notice_tx = Arc::new(notice_tx);
        let limit_store = Arc::new(LimitStore::new(path));
        let worker_limits = limit_store.clone();
        let blocked = Arc::new(Mutex::new(Instant::now()));
        let cooldown = blocked.clone();
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(20))
            .build()
            .expect("HTTP client");
        let worker = async move {
            let mut queues: [std::collections::VecDeque<Job>; 4] =
                std::array::from_fn(|_| Default::default());
            let mut inflight = FuturesUnordered::new();
            let mut closed = false;
            loop {
                while let Ok(job) = rx.try_recv() {
                    queues[job.lane].push_back(job);
                }
                while inflight.len() < 3 {
                    let Some(job) = queues.iter_mut().find_map(|q| q.pop_front()) else {
                        break;
                    };
                    let auth = auth.clone();
                    let http = http.clone();
                    let blocked = blocked.clone();
                    let count = count.clone();
                    let lane_counts = lane_counts.clone();
                    let samples = samples.clone();
                    let limits = limits.clone();
                    let notices = notice_tx.clone();
                    let endpoint_limits = worker_limits.clone();
                    inflight.push(async move {
                        if job.result.is_closed() {
                            return;
                        }
                        let result = execute(
                            &job,
                            &auth,
                            &http,
                            &blocked,
                            &count,
                            budget,
                            &samples,
                            &limits,
                            &notices,
                            &endpoint_limits,
                            &lane_counts,
                        )
                        .await;
                        let _ = job.result.send(result);
                    });
                }
                if closed && inflight.is_empty() && queues.iter().all(|q| q.is_empty()) {
                    break;
                }
                tokio::select! {
                    job=rx.recv(), if !closed => match job { Some(job)=>queues[job.lane].push_back(job),None=>closed=true },
                    _=inflight.next(), if !inflight.is_empty()=>{},
                }
            }
        };
        // Tauri setup executes outside a Tokio context; its shared runtime enters here.
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(worker);
        } else {
            std::thread::spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap()
                    .block_on(worker)
            });
        }
        Self {
            tx,
            calls,
            stats,
            limited,
            notices,
            lane_totals,
            blocked: cooldown,
            offline: false,
            limit_store,
        }
    }
    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::Relaxed)
    }
    pub fn lane_calls(&self, lane: Priority) -> usize {
        self.lane_totals[lane as usize].load(Ordering::Relaxed)
    }
    pub async fn ensure_available(&self, path: &str) -> Result<(), String> {
        if self.offline {
            return Err("Offline mode: Spotify requests are disabled.".into());
        }
        if let Some(error) =
            cooldown_error(*self.blocked.lock().await).or_else(|| self.limit_store.error(path))
        {
            return Err(error);
        }
        Ok(())
    }
    pub fn notices(&self) -> tokio::sync::watch::Receiver<u64> {
        self.notices.clone()
    }
    pub fn diagnostics(&self) -> Value {
        let mut samples = self.stats.lock().unwrap();
        samples.retain(|(at, _)| at.elapsed().as_secs() < 60);
        let lanes: [usize; 4] =
            std::array::from_fn(|lane| samples.iter().filter(|(_, l)| *l == lane).count());
        serde_json::json!({"total":self.calls(),"last_minute":{"interactive":lanes[0],"playback":lanes[1],"radio":lanes[2],"sync":lanes[3]},"rate_limits":self.limited.load(Ordering::Relaxed),"cooldowns":self.limit_store.diagnostics()})
    }
    pub async fn request(
        &self,
        lane: Priority,
        method: reqwest::Method,
        path: &str,
        query: Vec<(String, String)>,
        body: Option<Value>,
    ) -> Result<Value, String> {
        if self.offline {
            return Err("Offline mode: Spotify requests are disabled.".into());
        }
        if !path.starts_with('/') || path.contains("..") || path.contains('?') {
            return Err("Invalid Spotify endpoint".into());
        }
        self.ensure_available(path).await?;
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(Job {
                lane: lane as usize,
                method,
                path: path.into(),
                query,
                body,
                result: tx,
            })
            .await
            .map_err(|_| "Scheduler unavailable")?;
        rx.await.map_err(|_| "Scheduler stopped")?
    }
}
#[allow(clippy::too_many_arguments)]
async fn execute(
    job: &Job,
    auth: &Auth,
    http: &reqwest::Client,
    blocked: &Mutex<Instant>,
    count: &AtomicUsize,
    budget: usize,
    samples: &std::sync::Mutex<Vec<(Instant, usize)>>,
    limits: &AtomicUsize,
    notices: &tokio::sync::watch::Sender<u64>,
    endpoint_limits: &LimitStore,
    lane_counts: &[AtomicUsize; 4],
) -> Result<Value, String> {
    let mut refreshed = false;
    let mut retries = 0;
    // Queue additions are not idempotent: an uncertain response must not add twice.
    let max_retries = if job.method == reqwest::Method::POST && job.path == "/me/player/queue" {
        0
    } else if job.lane == 0 {
        1
    } else {
        2
    };
    loop {
        if job.result.is_closed() {
            return Err("Request cancelled".into());
        }
        if let Some(error) =
            cooldown_error(*blocked.lock().await).or_else(|| endpoint_limits.error(&job.path))
        {
            return Err(error);
        }
        let token = auth.access_token().await?;
        if job.result.is_closed() {
            return Err("Request cancelled".into());
        }
        if let Some(error) =
            cooldown_error(*blocked.lock().await).or_else(|| endpoint_limits.error(&job.path))
        {
            return Err(error);
        }
        let request = http
            .request(
                job.method.clone(),
                format!("https://api.spotify.com/v1{}", job.path),
            )
            .bearer_auth(token)
            .query(&job.query);
        let request = apply_body(request, &job.method, job.body.as_ref());
        #[allow(deprecated)] // Remain compatible with stable toolchains predating try_update.
        count
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| {
                if n < budget {
                    Some(n + 1)
                } else {
                    None
                }
            })
            .map_err(|_| "Spotify station request budget reached; no further calls made")?;
        lane_counts[job.lane].fetch_add(1, Ordering::Relaxed);
        let response = match request.send().await {
            Ok(r) => r,
            Err(_) => {
                if retries >= max_retries {
                    return Err("Spotify network request failed".into());
                }
                tokio::time::sleep(Duration::from_millis(500 * (1 << retries))).await;
                retries += 1;
                continue;
            }
        };
        {
            let mut stats = samples.lock().unwrap();
            stats.retain(|(at, _)| at.elapsed().as_secs() < 60);
            stats.push((Instant::now(), job.lane));
        }
        let status = response.status();
        if status.as_u16() == 401 && !refreshed {
            auth.invalidate().await;
            refreshed = true;
            continue;
        }
        if status.as_u16() == 429 {
            let seconds = response
                .headers()
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(30);
            limits.fetch_add(1, Ordering::Relaxed);
            let body = response.text().await.unwrap_or_default();
            let notice = endpoint_limits.record(&job.path, seconds, &body);
            if notice.scope == "global" {
                let mut until = blocked.lock().await;
                if let Some(deadline) =
                    Instant::now().checked_add(Duration::from_secs(notice.remaining()))
                {
                    *until = (*until).max(deadline);
                }
                let _ = notices.send(notice.remaining());
            }
            return Err(notice.error());
        }
        if status.is_server_error() && retries < max_retries {
            tokio::time::sleep(Duration::from_millis(500 * (1 << retries))).await;
            retries += 1;
            continue;
        }
        if !status.is_success() {
            return Err(format!(
                "Spotify returned HTTP {} for {}",
                status.as_u16(),
                job.path
            ));
        }
        if status.as_u16() == 204 {
            return Ok(Value::Null);
        }
        let bytes = response
            .bytes()
            .await
            .map_err(|_| "Cannot read Spotify response")?;
        return decode_success(&job.method, &job.path, status.as_u16(), &bytes);
    }
}
#[cfg(test)]
mod wire_tests {
    use super::*;
    #[tokio::test]
    async fn search_quota_rejects_all_lanes_and_queued_jobs_before_auth() {
        let scheduler = Scheduler::with_budget(Auth::new(), 0);
        scheduler
            .limit_store
            .record("/search", 70106, r#"{"error":{"reason":"QUOTA_EXCEEDED"}}"#);
        for lane in [
            Priority::Interactive,
            Priority::Playback,
            Priority::Radio,
            Priority::Sync,
        ] {
            let error = scheduler
                .request(lane, reqwest::Method::GET, "/search", vec![], None)
                .await
                .unwrap_err();
            assert!(error.contains("quota exceeded for /search"));
        }
        scheduler.ensure_available("/me/player/play").await.unwrap();
        let (tx, _rx) = oneshot::channel();
        let job = Job {
            lane: 2,
            method: reqwest::Method::GET,
            path: "/search".into(),
            query: vec![],
            body: None,
            result: tx,
        };
        let (notices, _) = tokio::sync::watch::channel(0u64);
        let error = execute(
            &job,
            &Auth::new(),
            &reqwest::Client::new(),
            &scheduler.blocked,
            &scheduler.calls,
            0,
            &scheduler.stats,
            &scheduler.limited,
            &notices,
            &scheduler.limit_store,
            &scheduler.lane_totals,
        )
        .await
        .unwrap_err();
        assert!(error.contains("quota exceeded for /search"));
        assert_eq!(scheduler.calls(), 0);
    }
    #[tokio::test]
    async fn saved_global_cooldown_blocks_after_scheduler_restart() {
        let path =
            std::env::temp_dir().join(format!("spotifolder-scheduler-{}.json", std::process::id()));
        let scheduler = Scheduler::with_limits(Auth::new(), 0, Some(path.clone()));
        scheduler.limit_store.record("/search", 70106, "unknown");
        drop(scheduler);
        let scheduler = Scheduler::with_limits(Auth::new(), 0, Some(path.clone()));
        assert!(scheduler
            .request(
                Priority::Playback,
                reqwest::Method::PUT,
                "/me/player/play",
                vec![],
                None
            )
            .await
            .unwrap_err()
            .contains("rate limited"));
        assert_eq!(scheduler.calls(), 0);
        std::fs::remove_file(path).unwrap();
    }
    #[tokio::test]
    async fn cancelled_cooldown_request_never_reaches_auth_or_network() {
        let (tx, rx) = oneshot::channel();
        let job = Job {
            lane: 2,
            method: reqwest::Method::GET,
            path: "/search".into(),
            query: vec![],
            body: None,
            result: tx,
        };
        drop(rx);
        let blocked = Mutex::new(Instant::now() + Duration::from_secs(3600));
        let count = AtomicUsize::new(0);
        let lanes = std::array::from_fn(|_| AtomicUsize::new(0));
        let (notices, _) = tokio::sync::watch::channel(0u64);
        let result = tokio::time::timeout(
            Duration::from_secs(2),
            execute(
                &job,
                &Auth::new(),
                &reqwest::Client::new(),
                &blocked,
                &count,
                60,
                &std::sync::Mutex::new(vec![]),
                &AtomicUsize::new(0),
                &notices,
                &LimitStore::new(None),
                &lanes,
            ),
        )
        .await
        .unwrap();
        assert_eq!(result.unwrap_err(), "Request cancelled");
        assert_eq!(count.load(Ordering::Relaxed), 0);
    }
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    #[tokio::test]
    async fn offline_mode_never_authenticates_or_dispatches() {
        let scheduler = Scheduler::offline(Auth::new());
        for lane in [
            Priority::Interactive,
            Priority::Playback,
            Priority::Radio,
            Priority::Sync,
        ] {
            assert_eq!(
                scheduler
                    .request(lane, reqwest::Method::GET, "/me", vec![], None)
                    .await
                    .unwrap_err(),
                "Offline mode: Spotify requests are disabled."
            );
        }
        assert_eq!(scheduler.calls(), 0);
    }
    #[tokio::test]
    async fn cooldown_rejects_every_lane_without_auth_network_or_waiting() {
        let scheduler = Scheduler::with_budget(Auth::new(), 60);
        *scheduler.blocked.lock().await = Instant::now() + Duration::from_secs(79496);
        for lane in [
            Priority::Interactive,
            Priority::Playback,
            Priority::Radio,
            Priority::Sync,
        ] {
            let error = tokio::time::timeout(
                Duration::from_millis(100),
                scheduler.request(lane, reqwest::Method::PUT, "/me/player/play", vec![], None),
            )
            .await
            .unwrap()
            .unwrap_err();
            assert!(error.contains("Spotify rate limited; retry in"));
            assert!(error.contains("Playback and Radio cannot start"));
        }
        assert_eq!(scheduler.calls(), 0);
        // A job admitted just before a 429 must also release its worker slot.
        let (tx, _rx) = oneshot::channel();
        let job = Job {
            lane: 0,
            method: reqwest::Method::GET,
            path: "/me/player".into(),
            query: vec![],
            body: None,
            result: tx,
        };
        let (notices, _) = tokio::sync::watch::channel(0u64);
        let result = tokio::time::timeout(
            Duration::from_millis(100),
            execute(
                &job,
                &Auth::new(),
                &reqwest::Client::new(),
                &scheduler.blocked,
                &scheduler.calls,
                60,
                &scheduler.stats,
                &scheduler.limited,
                &notices,
                &LimitStore::new(None),
                &scheduler.lane_totals,
            ),
        )
        .await
        .unwrap();
        assert!(result.unwrap_err().contains("Spotify rate limited"));
        assert_eq!(scheduler.calls(), 0);
    }
    #[test]
    fn successful_control_reply_needs_no_json() {
        assert_eq!(
            decode_success(
                &reqwest::Method::PUT,
                "/me/player/shuffle",
                200,
                b"Command sent successfully"
            )
            .unwrap(),
            Value::Null
        );
        assert!(
            decode_success(&reqwest::Method::GET, "/me/player/devices", 200, b"invalid").is_err()
        );
        assert_eq!(
            decode_success(
                &reqwest::Method::GET,
                "/me/player/devices",
                200,
                br#"{"devices":[]}"#
            )
            .unwrap(),
            serde_json::json!({"devices":[]})
        );
    }
    #[tokio::test]
    async fn bodyless_writes_send_length_on_wire() {
        for method in [
            reqwest::Method::PUT,
            reqwest::Method::POST,
            reqwest::Method::DELETE,
        ] {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let addr = listener.local_addr().unwrap();
            let server = tokio::spawn(async move {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut bytes = Vec::new();
                let mut buf = [0u8; 1024];
                loop {
                    let n = stream.read(&mut buf).await.unwrap();
                    assert!(n > 0);
                    bytes.extend_from_slice(&buf[..n]);
                    if bytes.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let request = String::from_utf8(bytes).unwrap().to_lowercase();
                let has_length = request.lines().any(|l| l == "content-length: 0");
                let status = if has_length {
                    "204 No Content"
                } else {
                    "411 Length Required"
                };
                stream
                    .write_all(
                        format!(
                            "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                has_length
            });
            let client = reqwest::Client::new();
            let response = apply_body(
                client.request(method.clone(), format!("http://{addr}/control")),
                &method,
                None,
            )
            .send()
            .await
            .unwrap();
            assert_eq!(response.status().as_u16(), 204);
            assert!(server.await.unwrap());
        }
    }
    #[test]
    fn get_stays_bodyless_and_json_is_preserved() {
        let client = reqwest::Client::new();
        let request = apply_body(
            client.get("http://127.0.0.1/read"),
            &reqwest::Method::GET,
            None,
        )
        .build()
        .unwrap();
        assert!(!request
            .headers()
            .contains_key(reqwest::header::CONTENT_LENGTH));
        let value = serde_json::json!({"uris":["spotify:track:0000000000000000000001"]});
        let request = apply_body(
            client.put("http://127.0.0.1/play"),
            &reqwest::Method::PUT,
            Some(&value),
        )
        .build()
        .unwrap();
        assert_eq!(
            request.body().unwrap().as_bytes().unwrap(),
            serde_json::to_vec(&value).unwrap()
        );
    }
}
