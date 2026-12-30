//! Smooth lines for the graphs. They go through every value and never above or below what was
//! measured around it, so nothing shows that did not happen.

/// How many pieces a line has between two values.
pub const PIECES: usize = 4;

/// More points on a smooth line through these, which go from left to right.
pub fn through(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let slope = |i: usize| (points[i + 1][1] - points[i][1]) / (points[i + 1][0] - points[i][0]).max(f32::EPSILON);
    // Flat at every peak; elsewhere between the slopes on both sides, nearer to the gentler one.
    let lean = |i: usize| match (i.checked_sub(1).map(slope), (i + 1 < points.len()).then(|| slope(i))) {
        (Some(a), Some(b)) if a * b > 0.0 => 2.0 * a * b / (a + b),
        (Some(_), Some(_)) => 0.0,
        (a, b) => a.or(b).unwrap_or(0.0),
    };
    let mut out = Vec::with_capacity(points.len() * PIECES);
    for (i, pair) in points.windows(2).enumerate() {
        let ([x, y], [to_x, to_y]) = (pair[0], pair[1]);
        let (w, from, to) = (to_x - x, lean(i), lean(i + 1));
        out.extend((0..PIECES).map(|n| {
            let t = n as f32 / PIECES as f32;
            let (t2, t3) = (t * t, t * t * t);
            [x + w * t, (2.0 * t3 - 3.0 * t2 + 1.0) * y + (t3 - 2.0 * t2 + t) * w * from + (3.0 * t2 - 2.0 * t3) * to_y + (t3 - t2) * w * to]
        }));
    }
    out.extend(points.last());
    out
}

/// The same for values at equal distances: value `n` is at `n * PIECES`. One that is not a number
/// leaves a gap.
pub fn smooth(values: &[f32]) -> Vec<f32> {
    let mut out = vec![f32::NAN; (values.len() * PIECES).saturating_sub(PIECES - 1)];
    let points: Vec<[f32; 2]> = values.iter().enumerate().map(|(i, v)| [i as f32, *v]).collect();
    for run in points.split(|p| !p[1].is_finite()).filter(|run| !run.is_empty()) {
        let first = run[0][0] as usize * PIECES;
        for (i, [_, y]) in through(run).into_iter().enumerate() {
            out[first + i] = y;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_goes_through_its_values_and_not_beyond_them() {
        let values = [1.0, 1.0, 9.0, 2.0, 2.5, f32::NAN, 4.0, f32::NAN, 3.0, 5.0];
        let line = smooth(&values);
        assert_eq!(line.len(), 9 * PIECES + 1);
        for (i, v) in values.iter().enumerate() {
            let at = line[i * PIECES];
            assert!(at == *v || (at.is_nan() && v.is_nan()), "{i}: {at}");
        }
        for (i, pair) in values.windows(2).enumerate() {
            let (lo, hi) = (pair[0].min(pair[1]) - 1e-4, pair[0].max(pair[1]) + 1e-4);
            for v in &line[i * PIECES + 1..(i + 1) * PIECES] {
                assert!(if pair.iter().all(|v| v.is_finite()) { (lo..=hi).contains(v) } else { v.is_nan() }, "{i}: {v}");
            }
        }
        assert!(smooth(&[]).is_empty() && smooth(&[2.0]) == [2.0]);
        assert_eq!(through(&[[0.0, 1.0], [8.0, 5.0]]), [[0.0, 1.0], [2.0, 2.0], [4.0, 3.0], [6.0, 4.0], [8.0, 5.0]]);
    }
}
