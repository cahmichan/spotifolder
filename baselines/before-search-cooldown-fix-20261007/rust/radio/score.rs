use super::{Candidate, Resolved};
use rand::{
    distributions::{Distribution, WeightedIndex},
    Rng,
};
use std::collections::HashSet;
pub fn score(pool: &mut [Candidate], a: f64) {
    let max = pool.iter().map(|c| c.listeners).fold(0., f64::max);
    for c in pool.iter_mut() {
        let pop = if max > 0. {
            (c.listeners + 1.).log10() / (max + 1.).log10()
        } else {
            0.
        };
        // No imported history yet: known=0, unheard=1. Retention/recency are Phase 1 integrations.
        c.score = 0.55 * c.similarity + 0.20 * ((1. - a) * pop + a * (1. - pop)) + 0.25 * a;
    }
    pool.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.artist.cmp(&b.artist))
            .then(a.title.cmp(&b.title))
    });
}
pub fn v1_score(sim: f64, pop: f64, known: bool, unheard: bool, a: f64) -> f64 {
    0.55 * sim
        + 0.20 * ((1. - a) * pop + a * (1. - pop))
        + 0.25 * ((1. - a) * f64::from(known) + a * f64::from(unheard))
}
pub fn station(
    pool: Vec<Resolved>,
    a: f64,
    seed_artist: &str,
    track_seed: bool,
    rng: &mut impl Rng,
) -> Vec<Resolved> {
    station_with_context(pool, a, seed_artist, track_seed, &[], 25, rng)
}
pub fn duplicate_keys(t: &Resolved) -> Vec<String> {
    let mut keys = vec![
        format!("id:{}", t.id),
        format!("{}|{}", t.artist_id, super::normalize::normalize(&t.title)),
    ];
    if let Some(isrc) = t.isrc.as_ref().filter(|s| !s.is_empty()) {
        keys.push(format!("isrc:{}", isrc.to_uppercase()));
    }
    keys
}
pub fn station_with_context(
    mut pool: Vec<Resolved>,
    a: f64,
    seed_artist: &str,
    track_seed: bool,
    recent: &[Resolved],
    limit: usize,
    rng: &mut impl Rng,
) -> Vec<Resolved> {
    let mut seen = HashSet::new();
    pool.retain(|t| {
        let keys = duplicate_keys(t);
        if keys.iter().any(|k| seen.contains(k)) {
            return false;
        }
        seen.extend(keys);
        true
    });
    let mut out: Vec<Resolved> = vec![];
    while !pool.is_empty() && out.len() < limit {
        let seed_allowed = |t: &Resolved| {
            !track_seed
                || super::normalize::normalize(&t.artist)
                    != super::normalize::normalize(seed_artist)
                || !out
                    .iter()
                    .rev()
                    .chain(recent.iter().rev())
                    .take(9)
                    .any(|p| {
                        super::normalize::normalize(&p.artist)
                            == super::normalize::normalize(seed_artist)
                    })
        };
        let mut indices = vec![];
        for relaxation in 0..4 {
            indices = (0..pool.len())
                .filter(|&i| {
                    let t = &pool[i];
                    if !seed_allowed(t) {
                        return false;
                    }
                    (relaxation >= 3
                        || !out
                            .iter()
                            .rev()
                            .chain(recent.iter().rev())
                            .take(4)
                            .any(|p| p.artist_id == t.artist_id))
                        && (relaxation >= 2
                            || out
                                .iter()
                                .rev()
                                .chain(recent.iter().rev())
                                .take(20)
                                .filter(|p| p.artist_id == t.artist_id)
                                .count()
                                < 2)
                        && (relaxation >= 1
                            || out
                                .last()
                                .or_else(|| recent.last())
                                .is_none_or(|p| p.album_id != t.album_id || t.album_id.is_empty()))
                })
                .collect();
            if !indices.is_empty() {
                break;
            }
        }
        if indices.is_empty() {
            break;
        }
        let weights: Vec<_> = indices
            .iter()
            .map(|&i| {
                ((pool[i].score * if pool[i].confidence < 0.8 { 0.5 } else { 1. })
                    / (0.15 + 0.35 * a))
                    .exp()
            })
            .collect();
        let chosen = WeightedIndex::new(weights).unwrap().sample(rng);
        out.push(pool.remove(indices[chosen]));
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;
    fn track(id: &str, artist: &str, isrc: Option<&str>) -> Resolved {
        Resolved {
            track: None,
            id: id.into(),
            uri: format!("spotify:track:{id}"),
            artist_id: artist.into(),
            artist: artist.into(),
            title: id.into(),
            album_id: id.into(),
            isrc: isrc.map(str::to_string),
            confidence: 1.,
            score: 0.5,
        }
    }
    #[test]
    fn duplicates_and_spacing() {
        let mut pool = vec![
            track("one", "a", Some("same")),
            track("two", "a", Some("same")),
        ];
        for i in 0..30 {
            pool.push(track(&format!("{i}"), &format!("artist{}", i % 8), None));
        }
        let out = station(
            pool,
            0.2,
            "seed",
            false,
            &mut rand::rngs::StdRng::seed_from_u64(42),
        );
        assert_eq!(out.len(), 25);
        assert_eq!(
            out.iter()
                .filter(|t| t.isrc.as_deref() == Some("same"))
                .count(),
            1
        );
        for (i, t) in out.iter().enumerate().take(20) {
            assert!(!out[i.saturating_sub(4)..i]
                .iter()
                .any(|p| p.artist_id == t.artist_id));
        }
    }
    #[test]
    fn familiar_and_unheard_terms_follow_slider() {
        assert!(
            (v1_score(0.5, 0.5, true, false, 0.) - v1_score(0.5, 0.5, false, false, 0.) - 0.25)
                .abs()
                < 1e-9
        );
        assert!(
            (v1_score(0.5, 0.5, false, true, 1.) - v1_score(0.5, 0.5, false, false, 1.) - 0.25)
                .abs()
                < 1e-9
        );
        assert_eq!(
            v1_score(0.5, 0.5, true, false, 1.),
            v1_score(0.5, 0.5, false, false, 1.)
        );
    }
    #[test]
    fn title_dedup_survives_different_isrcs_and_refill_spacing() {
        let mut one = track("one", "a", Some("isrc1"));
        one.title = "Song".into();
        let mut two = track("two", "a", Some("isrc2"));
        two.title = "Song - 2020 Remaster".into();
        let output = station(
            vec![one, two],
            0.5,
            "seed",
            false,
            &mut rand::rngs::StdRng::seed_from_u64(42),
        );
        assert_eq!(output.len(), 1);
        let recent = vec![track("old", "a", None)];
        let pool = (0..20)
            .map(|i| track(&i.to_string(), &format!("artist{}", i % 6), None))
            .chain([track("new", "a", None)])
            .collect();
        let output = station_with_context(
            pool,
            0.5,
            "seed",
            false,
            &recent,
            15,
            &mut rand::rngs::StdRng::seed_from_u64(42),
        );
        assert!(output.iter().take(4).all(|t| t.artist_id != "a"));
    }
}
