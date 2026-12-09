//! The two summaries screens use.

pub fn median(a: &[f64]) -> f64 {
    percentile(a, 0.5)
}
pub fn percentile(a: &[f64], p: f64) -> f64 {
    if a.is_empty() {
        return 0.0;
    }
    let mut s = a.to_vec();
    s.sort_by(|x, y| x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal));
    s[(((s.len() - 1) as f64 * p + 0.5) as usize).min(s.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn middle_values() {
        assert_eq!(median(&[]), 0.0);
        assert_eq!(median(&[5.0]), 5.0);
        assert_eq!(median(&[1.0, 2.0, 3.0, 4.0]), 3.0); // index (3*0.5+0.5) = 2
        assert_eq!(median(&[9.0, 1.0, 5.0]), 5.0);
    }
}
