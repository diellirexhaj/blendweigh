//! A treemap: rectangles whose areas are in proportion to their sizes and that are close to squares
//! (Bruls, Huizing and van Wijk, "Squarified Treemaps", 2000).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tile {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// How long the worst rectangle of a row would be. `side` is the length that the row lies along.
fn worst(least: f64, most: f64, sum: f64, side: f64) -> f64 {
    let (s, k) = (sum * sum, side * side);
    (k * most / s).max(s / (k * least))
}

/// One tile for each size, in the same order. The sizes have to be sorted, largest first.
pub fn layout(sizes: &[f64], into: Tile) -> Vec<Tile> {
    let all: f64 = sizes.iter().filter(|s| **s > 0.0).sum();
    let mut out = vec![Tile { x: into.x, y: into.y, w: 0.0, h: 0.0 }; sizes.len()];
    if all <= 0.0 || into.w <= 0.0 || into.h <= 0.0 {
        return out;
    }
    let scale = into.w as f64 * into.h as f64 / all;
    let (mut x, mut y, mut w, mut h) = (into.x as f64, into.y as f64, into.w as f64, into.h as f64);
    let mut i = 0;
    while i < sizes.len() && sizes[i] > 0.0 {
        let side = w.min(h);
        if side <= 0.0 {
            break;
        }
        let (mut end, mut sum) = (i, 0.0);
        while end < sizes.len() && sizes[end] > 0.0 {
            let a = sizes[end] * scale;
            if end > i && worst(a, sizes[i] * scale, sum + a, side) > worst(sizes[end - 1] * scale, sizes[i] * scale, sum, side) {
                break;
            }
            sum += a;
            end += 1;
        }
        let thick = (sum / side).min(if w >= h { w } else { h });
        let mut at = 0.0;
        for (t, s) in out[i..end].iter_mut().zip(&sizes[i..end]) {
            let long = s * scale / sum * side;
            *t = if w >= h {
                Tile { x: x as f32, y: (y + at) as f32, w: thick as f32, h: long as f32 }
            } else {
                Tile { x: (x + at) as f32, y: y as f32, w: long as f32, h: thick as f32 }
            };
            at += long;
        }
        if w >= h {
            x += thick;
            w -= thick;
        } else {
            y += thick;
            h -= thick;
        }
        i = end;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn areas_fit_and_nothing_overlaps() {
        let sizes: Vec<f64> = (1..60).rev().map(|i| (i * i) as f64).chain([0.0, 0.0]).collect();
        let into = Tile { x: 10.0, y: 20.0, w: 640.0, h: 300.0 };
        let t = layout(&sizes, into);
        let all: f64 = sizes.iter().sum();
        for (t, s) in t.iter().zip(&sizes) {
            assert!(((t.w * t.h) as f64 - s / all * 192_000.0).abs() < 1.0, "{t:?}");
            assert!(t.x >= 9.99 && t.y >= 19.99 && t.x + t.w <= 650.02 && t.y + t.h <= 320.02, "{t:?}");
        }
        for (i, a) in t.iter().enumerate() {
            for b in &t[i + 1..] {
                let over = |a: f32, aw: f32, b: f32, bw: f32| (a + aw).min(b + bw) - a.max(b);
                assert!(over(a.x, a.w, b.x, b.w) < 0.02 || over(a.y, a.h, b.y, b.h) < 0.02);
            }
        }
    }

    #[test]
    fn odd_input_is_fine() {
        assert!(layout(&[], Tile { x: 0.0, y: 0.0, w: 1.0, h: 1.0 }).is_empty());
        assert_eq!(layout(&[5.0], Tile { x: 0.0, y: 0.0, w: 3.0, h: 2.0 })[0], Tile { x: 0.0, y: 0.0, w: 3.0, h: 2.0 });
        assert!(layout(&[5.0, 1.0], Tile { x: 0.0, y: 0.0, w: 0.0, h: 2.0 }).iter().all(|t| t.w * t.h == 0.0));
    }
}
