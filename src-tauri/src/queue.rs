use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Track {
    pub id: String,
    pub name: String,
    pub artists: String,
    pub artist_id: String,
    pub album_id: Option<String>,
    pub album: Option<String>,
    pub image: Option<String>,
    pub duration_ms: u64,
    pub isrc: Option<String>,
}
impl Track {
    pub fn uri(&self) -> String {
        format!("spotify:track:{}", self.id)
    }
}
pub fn valid_id(id: &str) -> bool {
    id.len() == 22 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    #[serde(default)]
    pub queued: bool,
    #[serde(default)]
    pub radio_session_id: Option<i64>,
    pub key: u64,
    pub track: Track,
}
#[derive(Clone, Copy, Default, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Queue {
    pub current: Option<Entry>,
    pub upcoming: Vec<Entry>,
    pub history: Vec<Entry>,
    pub shuffle: bool,
    pub repeat: Repeat,
    pub dirty: bool,
    #[serde(default)]
    pub source: Option<String>,
    #[serde(default)]
    pub radio_session_id: Option<i64>,
    canonical: Vec<Entry>,
    original: Vec<Entry>,
    next_key: u64,
    #[serde(skip)]
    pub window: Vec<Entry>,
    #[serde(skip)]
    pub window_cursor: usize,
}
impl Queue {
    fn entry(&mut self, track: Track) -> Entry {
        self.next_key += 1;
        Entry {
            queued: false,
            radio_session_id: None,
            key: self.next_key,
            track,
        }
    }
    pub fn replace(&mut self, tracks: Vec<Track>) {
        let repeat = self.repeat;
        let shuffle = self.shuffle;
        let next_key = self.next_key;
        *self = Self {
            repeat,
            shuffle,
            next_key,
            ..Self::default()
        };
        let mut entries: Vec<_> = tracks.into_iter().map(|t| self.entry(t)).collect();
        self.original = entries.clone();
        if !entries.is_empty() {
            self.current = Some(entries.remove(0));
        }
        self.canonical = entries.clone();
        self.upcoming = entries;
        if shuffle {
            self.upcoming.shuffle(&mut rand::thread_rng());
        }
        self.dirty = true;
    }
    pub fn append(&mut self, tracks: Vec<Track>, next: bool) {
        if self.current.is_none() && self.upcoming.is_empty() {
            self.replace(tracks);
            return;
        }
        let entries: Vec<_> = tracks.into_iter().map(|t| self.entry(t)).collect();
        if next {
            let at = self
                .original
                .iter()
                .position(|e| Some(e.key) == self.current.as_ref().map(|c| c.key))
                .map_or(self.original.len(), |i| i + 1);
            self.original.splice(at..at, entries.clone());
        } else {
            self.original.extend(entries.clone());
        }
        if next {
            self.upcoming.splice(0..0, entries.clone());
            self.canonical.splice(0..0, entries);
        } else {
            self.upcoming.extend(entries.clone());
            self.canonical.extend(entries);
        }
        self.dirty = true;
    }
    /// Explicit additions are FIFO ahead of the remaining collection/radio.
    /// An empty queue stays stopped until the user chooses Play.
    pub fn enqueue(&mut self, tracks: Vec<Track>) {
        if tracks.is_empty() {
            return;
        }
        let entries: Vec<_> = tracks
            .into_iter()
            .map(|track| {
                let mut entry = self.entry(track);
                entry.queued = true;
                entry
            })
            .collect();
        for list in [&mut self.upcoming, &mut self.canonical] {
            let at = list.iter().rposition(|e| e.queued).map_or(0, |i| i + 1);
            list.splice(at..at, entries.clone());
        }
        let current_end = self
            .original
            .iter()
            .position(|e| Some(e.key) == self.current.as_ref().map(|c| c.key))
            .map_or(0, |i| i + 1);
        let at = self
            .original
            .iter()
            .rposition(|e| e.queued)
            .map_or(current_end, |i| (i + 1).max(current_end));
        self.original.splice(at..at, entries);
        self.dirty = true;
    }
    fn tag_radio_after(&mut self, id: i64, key: u64) {
        self.radio_session_id = Some(id);
        self.source = Some("radio".into());
        for e in self
            .current
            .iter_mut()
            .chain(self.upcoming.iter_mut())
            .chain(self.canonical.iter_mut())
            .chain(self.original.iter_mut())
        {
            if e.key > key {
                e.radio_session_id = Some(id);
            }
        }
    }
    pub fn mark_radio(&mut self, id: i64) {
        self.tag_radio_after(id, 0);
    }
    pub fn start_radio(&mut self, seed: Option<Track>, tracks: Vec<Track>, id: i64) {
        let shuffle = self.shuffle;
        self.shuffle = false;
        self.replace(seed.into_iter().chain(tracks).collect());
        self.shuffle = shuffle;
        self.mark_radio(id);
    }
    pub fn drop_radio_after(&mut self, keep: usize, matches: impl Fn(&Track) -> bool) {
        let drop: std::collections::HashSet<_> = self
            .upcoming
            .iter()
            .filter(|e| e.radio_session_id.is_some() && !e.queued)
            .skip(keep)
            .filter(|e| matches(&e.track))
            .map(|e| e.key)
            .collect();
        for key in drop {
            self.remove(key);
        }
    }
    pub fn append_radio(&mut self, tracks: Vec<Track>, id: i64) {
        let key = self.next_key;
        self.append(tracks, false);
        self.tag_radio_after(id, key);
    }
    pub fn remove(&mut self, key: u64) {
        self.upcoming.retain(|e| e.key != key);
        self.canonical.retain(|e| e.key != key);
        self.original.retain(|e| e.key != key);
        self.dirty = true;
    }
    pub fn move_by(&mut self, key: u64, delta: i32) {
        if let Some(i) = self.upcoming.iter().position(|e| e.key == key) {
            let j = (i as i64 + i64::from(delta)).clamp(0, self.upcoming.len() as i64 - 1) as usize;
            let e = self.upcoming.remove(i);
            self.upcoming.insert(j, e);
            if !self.shuffle {
                self.canonical = self.upcoming.clone();
                let upcoming_keys: std::collections::HashSet<_> =
                    self.upcoming.iter().map(|e| e.key).collect();
                self.original.retain(|e| !upcoming_keys.contains(&e.key));
                self.original.extend(self.upcoming.clone());
            }
            self.dirty = true;
        }
    }
    pub fn clear(&mut self) {
        let keys: std::collections::HashSet<_> = self.upcoming.iter().map(|e| e.key).collect();
        self.original.retain(|e| !keys.contains(&e.key));
        self.upcoming.clear();
        self.canonical.clear();
        self.dirty = true;
    }
    pub fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        if self.shuffle {
            self.canonical = self.upcoming.clone();
            let (queued, mut context): (Vec<_>, Vec<_>) =
                self.upcoming.drain(..).partition(|e| e.queued);
            context.shuffle(&mut rand::thread_rng());
            self.upcoming = queued.into_iter().chain(context).collect();
        } else {
            self.upcoming = self.canonical.clone();
        }
        self.dirty = true;
    }
    pub fn build_window(&mut self) {
        self.window = self
            .current
            .iter()
            .cloned()
            .chain(self.upcoming.iter().take(20).cloned())
            .collect();
        self.window_cursor = 0;
        self.dirty = false;
    }
    pub fn advance(&mut self) -> bool {
        if let Some(c) = self.current.take() {
            self.history.push(c);
            if self.history.len() > 100 {
                self.history.remove(0);
            }
        }
        if self.upcoming.is_empty() && self.repeat == Repeat::All {
            let original = self.original.clone();
            let entries: Vec<_> = original
                .into_iter()
                .map(|e| {
                    let mut fresh = self.entry(e.track);
                    fresh.radio_session_id = e.radio_session_id;
                    fresh.queued = e.queued;
                    fresh
                })
                .collect();
            self.original = entries.clone();
            self.canonical = entries.clone();
            self.upcoming = entries;
            if self.shuffle {
                let (queued, mut context): (Vec<_>, Vec<_>) =
                    self.upcoming.drain(..).partition(|e| e.queued);
                context.shuffle(&mut rand::thread_rng());
                self.upcoming = queued.into_iter().chain(context).collect();
            }
        }
        self.current = if self.upcoming.is_empty() {
            None
        } else {
            Some(self.upcoming.remove(0))
        };
        if let Some(e) = &self.current {
            self.canonical.retain(|c| c.key != e.key);
        }
        self.current.is_some()
    }
    pub fn previous(&mut self) -> bool {
        if let Some(e) = self.history.pop() {
            if let Some(c) = self.current.replace(e) {
                self.upcoming.insert(0, c.clone());
                self.canonical.insert(0, c);
            }
            self.dirty = true;
            true
        } else {
            false
        }
    }
    pub fn select(&mut self, key: u64) -> bool {
        if let Some(i) = self.upcoming.iter().position(|e| e.key == key) {
            let selected = self.upcoming.remove(i);
            self.canonical.retain(|e| e.key != key);
            if let Some(c) = self.current.replace(selected) {
                self.history.push(c);
            }
            self.dirty = true;
            true
        } else {
            self.current.as_ref().is_some_and(|c| c.key == key)
        }
    }
    // Match occurrences in the sent window, rather than collapsing duplicate track IDs.
    pub fn observe(&mut self, id: &str, rollover: bool) -> bool {
        let start = self.window_cursor
            + usize::from(rollover || self.current.as_ref().is_none_or(|e| e.track.id != id));
        let Some(i) = self
            .window
            .iter()
            .enumerate()
            .skip(start)
            .find(|(_, e)| e.track.id == id)
            .map(|(i, _)| i)
            .or_else(|| {
                (!rollover)
                    .then(|| {
                        self.window[..self.window_cursor]
                            .iter()
                            .rposition(|e| e.track.id == id)
                    })
                    .flatten()
            })
        else {
            return false;
        };
        if i == self.window_cursor {
            return false;
        }
        if i < self.window_cursor {
            let target = self.window[i].clone();
            let replay = self.window[i + 1..=self.window_cursor].to_vec();
            self.current = Some(target.clone());
            if let Some(p) = self.history.iter().position(|e| e.key == target.key) {
                self.history.truncate(p);
            }
            for e in replay.iter().rev() {
                self.upcoming.retain(|u| u.key != e.key);
                self.canonical.retain(|u| u.key != e.key);
                self.upcoming.insert(0, e.clone());
                self.canonical.insert(0, e.clone());
            }
            self.window_cursor = i;
            return true;
        }
        if self.needs_reissue() {
            self.advance();
            self.window_cursor = i;
            return true;
        }
        let target = self.window[i].clone();
        if let Some(c) = self.current.replace(target.clone()) {
            self.history.push(c);
        }
        for e in &self.window[self.window_cursor + 1..=i] {
            self.upcoming.retain(|u| u.key != e.key);
            self.canonical.retain(|u| u.key != e.key);
        }
        self.window_cursor = i;
        true
    }
    pub fn window_stale(&self) -> bool {
        let Some(sent) = self
            .window
            .get(self.window_cursor..)
            .filter(|w| !w.is_empty())
        else {
            return true;
        };
        let wanted: Vec<_> = self
            .current
            .iter()
            .chain(&self.upcoming)
            .take(sent.len())
            .map(|e| e.key)
            .collect();
        sent.len() != wanted.len() || sent.iter().zip(&wanted).any(|(e, key)| e.key != *key)
    }
    pub fn needs_reissue(&self) -> bool {
        self.dirty && self.window_stale()
    }
    pub fn needs_refill(&self) -> bool {
        self.window.len().saturating_sub(self.window_cursor + 1) <= 3
            && self.upcoming.len() > self.window.len().saturating_sub(self.window_cursor + 1)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explicit_queue_is_fifo_before_context_and_survives_shuffle_and_restore() {
        let mut q = Queue::default();
        q.replace(tracks(5));
        q.build_window();
        let current = q.current.clone();
        let sent = q.window.clone();
        q.enqueue(vec![Track {
            id: "manual-a".into(),
            ..Default::default()
        }]);
        q.enqueue(vec![Track {
            id: "manual-b".into(),
            ..Default::default()
        }]);
        assert_eq!(q.current, current);
        assert_eq!(q.window, sent);
        assert_eq!(q.upcoming[0].track.id, "manual-a");
        assert_eq!(q.upcoming[1].track.id, "manual-b");
        q.toggle_shuffle();
        assert_eq!(q.upcoming[0].track.id, "manual-a");
        assert_eq!(q.upcoming[1].track.id, "manual-b");
        q.toggle_shuffle();
        let mut restored: Queue =
            serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert!(restored.advance());
        assert_eq!(restored.current.as_ref().unwrap().track.id, "manual-a");
        restored.remove(restored.upcoming[0].key);
        assert!(restored.advance());
        assert_eq!(restored.current.as_ref().unwrap().track.id, tracks(2)[1].id);
    }
    #[test]
    fn empty_additions_stay_stopped_and_duplicates_are_distinct() {
        let mut q = Queue::default();
        q.enqueue(tracks(1));
        q.enqueue(tracks(1));
        assert!(q.current.is_none());
        assert_eq!(q.upcoming.len(), 2);
        assert_ne!(q.upcoming[0].key, q.upcoming[1].key);
        let first_key = q.upcoming[0].key;
        q.append(tracks(2), true);
        assert!(q.upcoming.iter().any(|e| e.key == first_key));
        assert_eq!(q.upcoming.len(), 4);
        assert!(q.select(q.upcoming[0].key));
        assert!(q.current.is_some());
        let legacy = serde_json::to_value(&q).unwrap();
        let mut entry = legacy["upcoming"][0].clone();
        entry.as_object_mut().unwrap().remove("queued");
        assert!(!serde_json::from_value::<Entry>(entry).unwrap().queued);
    }
    #[test]
    fn radio_occurrences_keep_session_through_edit_restore_and_repeat() {
        let mut q = Queue::default();
        let track = |id: &str| Track {
            id: id.into(),
            ..Default::default()
        };
        q.replace(vec![track("radio1"), track("radio2")]);
        q.mark_radio(7);
        q.append(vec![track("manual")], false);
        q.append_radio(vec![track("radio3")], 7);
        q.toggle_shuffle();
        q.toggle_shuffle();
        assert_eq!(
            q.upcoming
                .iter()
                .find(|e| e.track.id == "manual")
                .unwrap()
                .radio_session_id,
            None
        );
        assert!(q
            .upcoming
            .iter()
            .filter(|e| e.track.id != "manual")
            .all(|e| e.radio_session_id == Some(7)));
        let mut restored: Queue =
            serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        restored.repeat = Repeat::All;
        for _ in 0..4 {
            restored.advance();
        }
        assert_eq!(restored.current.as_ref().unwrap().radio_session_id, Some(7));
        assert_eq!(
            restored
                .upcoming
                .iter()
                .find(|e| e.track.id == "manual")
                .unwrap()
                .radio_session_id,
            None
        );
        let mut empty = Queue::default();
        empty.append_radio(vec![track("first"), track("second")], 7);
        assert_eq!(empty.current.as_ref().unwrap().track.id, "first");
        assert_eq!(empty.current.as_ref().unwrap().radio_session_id, Some(7));
    }
    #[test]
    fn radio_station_plays_its_seed_track_first() {
        let mut q = Queue {
            shuffle: true,
            ..Queue::default()
        };
        q.start_radio(Some(tracks(1).remove(0)), tracks(6).split_off(1), 3);
        let current = q.current.as_ref().unwrap();
        assert_eq!(current.track.id, format!("{:022}", 0));
        assert_eq!(current.radio_session_id, Some(3));
        assert_eq!(q.upcoming.len(), 5);
        assert!(q.upcoming.iter().all(|e| e.radio_session_id == Some(3)));
        assert_eq!(
            q.upcoming
                .iter()
                .map(|e| e.track.id.clone())
                .collect::<Vec<_>>(),
            (1..6).map(|i| format!("{i:022}")).collect::<Vec<_>>()
        );
        assert!(q.shuffle);
        q.enqueue(vec![Track {
            id: "mine".into(),
            ..Default::default()
        }]);
        q.drop_radio_after(2, |_| true);
        assert_eq!(
            q.upcoming
                .iter()
                .map(|e| e.track.id.as_str())
                .collect::<Vec<_>>(),
            vec!["mine", &format!("{:022}", 1), &format!("{:022}", 2)]
        );
        assert_eq!(q.source.as_deref(), Some("radio"));
        let mut artist = Queue::default();
        artist.start_radio(None, tracks(3), 4);
        assert_eq!(
            artist.current.as_ref().unwrap().track.id,
            format!("{:022}", 0)
        );
        assert_eq!(artist.upcoming.len(), 2);
    }
    fn tracks(n: usize) -> Vec<Track> {
        (0..n)
            .map(|i| Track {
                id: format!("{i:022}"),
                ..Track::default()
            })
            .collect()
    }
    #[test]
    fn window_and_boundary_edits() {
        let mut q = Queue::default();
        q.replace(tracks(30));
        q.build_window();
        assert_eq!(q.window.len(), 21);
        let sent = q.window.clone();
        q.move_by(q.upcoming[2].key, -2);
        assert_eq!(q.window, sent);
        assert!(q.dirty);
        assert!(q.observe(&sent[1].track.id, false));
        assert_eq!(q.current.as_ref().unwrap().track.id, sent[3].track.id);
        q.build_window();
        assert!(!q.dirty);
        assert_eq!(q.window[1].track.id, sent[1].track.id);
    }
    #[test]
    fn edits_beyond_the_window_do_not_restart_playback() {
        let mut q = Queue::default();
        q.replace(tracks(40));
        q.build_window();
        let sent = q.window.clone();
        q.remove(q.upcoming[30].key);
        q.append(tracks(2), false);
        assert!(q.dirty && !q.needs_reissue());
        assert!(q.observe(&sent[1].track.id, false));
        assert_eq!(q.current.as_ref().unwrap().key, sent[1].key);
        assert!(!q.needs_reissue());
        q.remove(q.upcoming[3].key);
        assert!(q.needs_reissue());
    }
    #[test]
    fn shuffle_restore_respects_removal_and_insert() {
        let mut q = Queue::default();
        q.replace(tracks(10));
        let before = q.upcoming.clone();
        q.toggle_shuffle();
        q.remove(before[2].key);
        q.append(tracks(1), true);
        let inserted = q.upcoming[0].clone();
        q.toggle_shuffle();
        assert_eq!(q.upcoming[0], inserted);
        assert_eq!(
            q.upcoming[1..],
            before
                .into_iter()
                .filter(|e| e.key != 3 + 1)
                .collect::<Vec<_>>()
        );
    }
    #[test]
    fn duplicates_keep_occurrence_keys() {
        let t = tracks(1);
        let mut q = Queue::default();
        q.replace(vec![t[0].clone(), t[0].clone()]);
        q.build_window();
        let first = q.current.as_ref().unwrap().key;
        assert!(q.observe(&t[0].id, true));
        assert_ne!(q.current.unwrap().key, first);
    }
    #[test]
    fn repeat_and_restore() {
        let mut q = Queue::default();
        q.replace(tracks(2));
        q.repeat = Repeat::All;
        assert!(q.advance());
        assert!(q.advance());
        assert_eq!(q.current.as_ref().unwrap().track.id, tracks(1)[0].id);
        let restored: Queue = serde_json::from_str(&serde_json::to_string(&q).unwrap()).unwrap();
        assert!(restored.window.is_empty());
        assert_eq!(restored.upcoming.len(), 1);
    }
    #[test]
    fn native_previous_restores_upcoming() {
        let mut q = Queue::default();
        q.replace(tracks(5));
        q.build_window();
        let window = q.window.clone();
        assert!(q.observe(&window[1].track.id, false));
        assert!(q.observe(&window[2].track.id, false));
        assert!(q.observe(&window[1].track.id, false));
        assert_eq!(q.current.as_ref().unwrap().key, window[1].key);
        assert_eq!(q.upcoming[0].key, window[2].key);
        assert_eq!(q.history.len(), 1);
    }
    #[test]
    fn repeat_excludes_deleted_and_keeps_appended() {
        let mut q = Queue::default();
        q.replace(tracks(3));
        q.remove(q.upcoming[0].key);
        q.append(
            vec![Track {
                id: "appended".into(),
                ..Track::default()
            }],
            false,
        );
        q.repeat = Repeat::All;
        q.advance();
        q.advance();
        q.advance();
        assert_eq!(q.current.as_ref().unwrap().track.id, tracks(1)[0].id);
        assert_eq!(q.upcoming.len(), 2);
        assert!(q.upcoming.iter().all(|e| e.track.id != tracks(2)[1].id));
    }
}
