use std::{
    io::Write,
    sync::Mutex,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
pub struct Perf {
    pub started: Instant,
    pub epoch_ms: f64,
    file: Mutex<std::fs::File>,
}
impl Perf {
    pub fn new(started: Instant, epoch_ms: f64) -> Result<Self, String> {
        let folder = crate::data_dir().join("logs");
        std::fs::create_dir_all(&folder).map_err(|_| "Cannot create logs")?;
        let path = folder.join("perf.jsonl");
        if path.metadata().is_ok_and(|m| m.len() > 5 * 1024 * 1024) {
            for i in (1..3).rev() {
                let _ = std::fs::rename(
                    folder.join(format!("perf.{i}.jsonl")),
                    folder.join(format!("perf.{}.jsonl", i + 1)),
                );
            }
            let _ = std::fs::rename(&path, folder.join("perf.1.jsonl"));
        }
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|_| "Cannot open perf log")?;
        Ok(Self {
            started,
            epoch_ms,
            file: Mutex::new(file),
        })
    }
    pub fn mark(&self, name: &str, value: f64) -> Result<(), String> {
        if ![
            "db_open",
            "first_paint",
            "interactive",
            "sdk_ready",
            "play_latency",
            "csp_violation",
            "state_error",
            "window_reissue",
            "api_calls",
            "sdk_error",
            "cached_library",
            "search_results",
            "requests_at_first_paint",
        ]
        .contains(&name)
            || !value.is_finite()
        {
            return Err("Invalid performance mark".into());
        }
        let line = serde_json::json!({"launch_id":self.epoch_ms,"epoch_ms":epoch_ms(),"process_ms":self.started.elapsed().as_secs_f64()*1000.,"mark":name,"value_ms":value});
        let mut file = self.file.lock().map_err(|_| "Perf log unavailable")?;
        writeln!(file, "{line}").map_err(|_| "Cannot write perf log".into())
    }
}
pub fn epoch_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64()
        * 1000.
}
