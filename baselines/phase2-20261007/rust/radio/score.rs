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
pub fn station(
    mut pool: Vec<Resolved>,
    a: f64,
    seed_artist: &str,
    track_seed: bool,
    rng: &mut impl Rng,
) -> Vec<Resolved> {
    let mut seen = HashSet::new();
    pool.retain(|t| {
        seen.insert(
            t.isrc
                .as_ref()
                .filter(|s| !s.is_empty())
                .map(|s| format!("isrc:{s}"))
                .unwrap_or_else(|| {
                    format!("{}|{}", t.artist_id, super::normalize::normalize(&t.title))
                }),
        )
    });
    let mut out: Vec<Resolved> = vec![];
    while !pool.is_empty() && out.len() < 25 {
        let seed_allowed = |t: &Resolved| {
            !track_seed
                || super::normalize::normalize(&t.artist)
                    != super::normalize::normalize(seed_artist)
                || !out.iter().rev().take(9).any(|p| {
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
                        || !out.iter().rev().take(4).any(|p| p.artist_id == t.artist_id))
                        && (relaxation >= 2
                            || out
                                .iter()
                                .rev()
                                .take(20)
                                .filter(|p| p.artist_id == t.artist_id)
                                .count()
                                < 2)
                        && (relaxation >= 1
                            || out
                                .last()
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
}
