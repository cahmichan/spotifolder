use super::normalize::normalize;
use serde_json::Value;
use std::collections::HashMap;

pub type Fingerprint = HashMap<String, f64>;

const NOISE: &[&str] = &[
    "seen live",
    "favorites",
    "favourites",
    "favorite",
    "favourite",
    "my favorite",
    "favorite artists",
    "favourite artists",
    "love",
    "loved",
    "awesome",
    "amazing",
    "beautiful",
    "best",
    "cool",
    "good",
    "great",
    "albums i own",
    "spotify",
    "under 2000 listeners",
    "male vocalists",
    "female vocalists",
    "male vocalist",
    "female vocalist",
    "american",
    "british",
    "uk",
    "usa",
    "english",
    "canadian",
    "australian",
    "german",
    "swedish",
    "japanese",
    "french",
    "all",
    "music",
    "check out",
    "other",
];

fn noise(tag: &str, artist: &str) -> bool {
    tag.is_empty()
        || tag == artist
        || NOISE.contains(&tag)
        || tag.chars().all(|c| c.is_ascii_digit() || c == 's')
}

pub fn fingerprint(value: &Value, artist: &str) -> Fingerprint {
    let artist = normalize(artist);
    let mut out = Fingerprint::new();
    let rows = value["toptags"]["tag"].as_array().into_iter().flatten();
    for row in rows.take(25) {
        let Some(name) = row["name"].as_str() else {
            continue;
        };
        let tag = normalize(name);
        if noise(&tag, &artist) {
            continue;
        }
        let count = row["count"]
            .as_f64()
            .or_else(|| row["count"].as_str().and_then(|s| s.parse().ok()))
            .unwrap_or(0.);
        if count > 0. {
            let weight = out.entry(tag).or_default();
            *weight = weight.max(count / 100.);
        }
    }
    out
}

pub fn blend(primary: &Fingerprint, secondary: &Fingerprint, secondary_weight: f64) -> Fingerprint {
    let mut out = primary.clone();
    for (tag, w) in secondary {
        *out.entry(tag.clone()).or_default() += w * secondary_weight;
    }
    out
}

pub fn similarity(a: &Fingerprint, b: &Fingerprint) -> Option<f64> {
    if a.is_empty() || b.is_empty() {
        return None;
    }
    let dot: f64 = a
        .iter()
        .filter_map(|(tag, w)| b.get(tag).map(|v| w * v))
        .sum();
    let na = a.values().map(|w| w * w).sum::<f64>().sqrt();
    let nb = b.values().map(|w| w * w).sum::<f64>().sqrt();
    (na > 0. && nb > 0.).then(|| (dot / (na * nb)).clamp(0., 1.))
}

pub fn weight(adventurousness: f64) -> f64 {
    0.6 - 0.35 * adventurousness
}

pub fn adjust(score: f64, matched: Option<f64>, adventurousness: f64) -> Option<f64> {
    let Some(m) = matched else {
        return Some(score * (1. - weight(adventurousness) * 0.5));
    };
    if m < 0.12 * (1. - adventurousness) {
        return None;
    }
    let w = weight(adventurousness);
    Some(score * (1. - w + w * m.sqrt()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tags(rows: &[(&str, u32)]) -> Value {
        json!({"toptags":{"tag":rows.iter().map(|(n,c)|json!({"name":n,"count":c})).collect::<Vec<_>>()}})
    }

    #[test]
    fn noise_and_artist_name_are_dropped() {
        let f = fingerprint(
            &tags(&[
                ("Deftones", 100),
                ("alternative metal", 100),
                ("seen live", 90),
                ("90s", 40),
                ("Shoegaze", 30),
                ("american", 20),
            ]),
            "Deftones",
        );
        assert_eq!(f.len(), 2);
        assert_eq!(f["alternative metal"], 1.);
        assert_eq!(f["shoegaze"], 0.3);
    }

    #[test]
    fn same_scene_scores_above_genre_jump() {
        let deftones = fingerprint(
            &tags(&[
                ("alternative metal", 100),
                ("nu metal", 80),
                ("shoegaze", 40),
                ("alternative", 50),
                ("dream pop", 15),
            ]),
            "Deftones",
        );
        let hum = fingerprint(
            &tags(&[
                ("alternative rock", 100),
                ("shoegaze", 70),
                ("alternative", 60),
                ("space rock", 40),
            ]),
            "Hum",
        );
        let pop = fingerprint(&tags(&[("pop", 100), ("dance", 60), ("rnb", 40)]), "X");
        let near = similarity(&deftones, &hum).unwrap();
        assert!(near > 0.2);
        assert_eq!(similarity(&deftones, &pop), Some(0.));
        assert!(similarity(&deftones, &Fingerprint::new()).is_none());
    }

    #[test]
    fn adjustment_cuts_jumps_and_loosens_with_adventurousness() {
        assert!(adjust(1., Some(0.05), 0.).is_none());
        assert!(adjust(1., Some(0.05), 1.).is_some());
        let close = adjust(1., Some(0.8), 0.25).unwrap();
        let far = adjust(1., Some(0.2), 0.25).unwrap();
        let unknown = adjust(1., None, 0.25).unwrap();
        assert!(close > unknown && unknown > far);
        let spread = |a| adjust(1., Some(0.9), a).unwrap() - adjust(1., Some(0.2), a).unwrap();
        assert!(spread(0.) > spread(1.));
    }
}
