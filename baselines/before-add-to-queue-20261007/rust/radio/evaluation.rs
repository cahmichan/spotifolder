//! Phase 4 evaluation only. No v2 scoring is enabled without listening evidence.
use serde::{Deserialize, Serialize};
#[derive(Clone, Deserialize, Serialize)]
pub struct SessionRate {
    pub id: i64,
    pub ended: u64,
    pub early: u64,
}
pub fn compare(v1: &[SessionRate], v2: &[SessionRate]) -> Result<serde_json::Value, String> {
    let mut ids = std::collections::HashSet::new();
    for row in v1.iter().chain(v2) {
        if row.id <= 0 || !ids.insert(row.id) {
            return Err("Cohorts must use unique, non-overlapping session IDs".into());
        }
        if row.early > row.ended {
            return Err("Invalid early-skip counts".into());
        }
    }
    let cohort = |rows: &[SessionRate]| {
        let valid: Vec<_> = rows.iter().filter(|r| r.ended > 0).collect();
        let mean = if valid.is_empty() {
            None
        } else {
            Some(
                valid
                    .iter()
                    .map(|r| r.early as f64 / r.ended as f64)
                    .sum::<f64>()
                    / valid.len() as f64,
            )
        };
        (valid.len(), mean)
    };
    let (n1, r1) = cohort(v1);
    let (n2, r2) = cohort(v2);
    let improvement = r1.zip(r2).map(|(a, b)| (a - b) * 100.);
    let decision = if n1 < 10 || n2 < 10 {
        "pending_listening"
    } else if improvement.is_some_and(|p| p + 1e-9 >= 5.) {
        "keep_candidate_pending_controlled_review"
    } else {
        "remove_candidate"
    };
    Ok(
        serde_json::json!({"v1_sessions":n1,"v2_sessions":n2,"v1_mean_session_early_skip_rate":r1,"v2_mean_session_early_skip_rate":r2,"improvement_percentage_points":improvement,"decision":decision,"definition":"mean of session rates; completed+skipped denominator; stopped and zero-ended sessions excluded; no proof of balanced seeds/settings"}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    fn cohort(start: i64, early: u64, n: i64) -> Vec<SessionRate> {
        (start..start + n)
            .map(|id| SessionRate {
                id,
                ended: 20,
                early,
            })
            .collect()
    }
    #[test]
    fn listening_gate_and_percentage_points_are_required() {
        assert_eq!(
            compare(&cohort(1, 6, 9), &cohort(20, 1, 10)).unwrap()["decision"],
            "pending_listening"
        );
        assert_eq!(
            compare(&cohort(1, 6, 10), &cohort(20, 5, 10)).unwrap()["decision"],
            "keep_candidate_pending_controlled_review"
        );
        assert_eq!(
            compare(&cohort(1, 6, 10), &cohort(20, 6, 10)).unwrap()["decision"],
            "remove_candidate"
        );
    }
    #[test]
    fn no_events_and_overlapping_cohorts_never_pass() {
        assert!(compare(&cohort(1, 1, 10), &cohort(1, 1, 10)).is_err());
        let rows: Vec<_> = (1..11)
            .map(|id| SessionRate {
                id,
                ended: 0,
                early: 0,
            })
            .collect();
        let report = compare(&rows, &cohort(20, 1, 10)).unwrap();
        assert_eq!(report["decision"], "pending_listening");
        assert!(report["v1_mean_session_early_skip_rate"].is_null());
    }
}
