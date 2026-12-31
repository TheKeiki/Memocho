//! Timing summaries for the automatic measurements.

use std::time::Duration;

#[derive(Debug, PartialEq)]
pub struct Summary {
    pub count: usize,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
}

pub fn summarize(samples: &[Duration]) -> Option<Summary> {
    let mut ms: Vec<f64> = samples.iter().map(|d| d.as_secs_f64() * 1000.0).collect();
    ms.sort_by(f64::total_cmp);
    let last = ms.len().checked_sub(1)?;
    let at = |q: f64| ms[(last as f64 * q).round() as usize];
    Some(Summary {
        count: ms.len(),
        p50_ms: at(0.5),
        p95_ms: at(0.95),
        max_ms: ms[last],
    })
}

#[cfg(test)]
mod tests {
    use super::summarize;
    use std::time::Duration;

    #[test]
    fn summarizes_unordered_samples() {
        let samples: Vec<_> = (0..=100).rev().map(Duration::from_millis).collect();
        let s = summarize(&samples).unwrap();
        assert_eq!(
            (s.count, s.p50_ms, s.p95_ms, s.max_ms),
            (101, 50.0, 95.0, 100.0)
        );
        assert!(summarize(&[]).is_none());
    }
}
