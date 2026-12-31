//! Conservative flat colour and single-line ink estimates in upright RGB.
pub(super) type Color = [u8; 3];

pub(super) fn distance(a: Color, b: Color) -> u8 {
    a.into_iter()
        .zip(b)
        .map(|(x, y)| x.abs_diff(y))
        .max()
        .unwrap()
}

pub(super) fn median(colors: &[Color]) -> Color {
    std::array::from_fn(|i| {
        let mut values: Vec<_> = colors.iter().map(|c| c[i]).collect();
        let middle = values.len() / 2;
        *values.select_nth_unstable(middle).1
    })
}

// Quantize only to find a cluster. Return medians of actual unquantized pixels.
fn mode(pixels: impl Iterator<Item = Color>) -> Option<Color> {
    let mut bins = [0u32; 4096];
    let mut peak = 0;
    let mut seed = None;
    for p in pixels {
        let bin = p
            .into_iter()
            .fold(0usize, |key, v| key * 16 + usize::from(v / 16));
        bins[bin] += 1;
        if bins[bin] > peak {
            peak = bins[bin];
            seed = Some(p);
        }
    }
    seed
}

pub(super) fn solid(pixels: &[Color]) -> Option<Color> {
    let seed = mode(pixels.iter().copied())?;
    let core: Vec<_> = pixels
        .iter()
        .copied()
        .filter(|&p| distance(p, seed) <= 20)
        .collect();
    (core.len() >= 16 && core.len() * 5 >= pixels.len() * 4).then(|| median(&core))
}

pub(super) struct Ink {
    pub fill: Color,
    pub height: usize,
    pub center: [f32; 2],
    pub width: usize,
    pub density: f32,
    pub single: bool,
}

// Include a thin ring of background around the requested run. Sample its
// perimeter first, then look for interiors of strokes with similar neighbors.
// No transcript or font classifier is involved.
pub(super) fn ink(pixels: &[Color], w: usize) -> Option<Ink> {
    let h = pixels.len() / w;
    if w < 8 || h < 7 {
        return None;
    }
    let rim = |i: usize| i < w || i >= pixels.len() - w || i.is_multiple_of(w) || i % w == w - 1;
    let background = mode(
        pixels
            .iter()
            .enumerate()
            .filter(|(i, _)| rim(*i))
            .map(|(_, p)| *p),
    )?;
    let mut core = Vec::new();
    for (i, &p) in pixels.iter().enumerate() {
        if rim(i) || distance(p, background) < 64 {
            continue;
        }
        let similar = [i - 1, i + 1, i - w, i + w]
            .iter()
            .filter(|&&n| distance(p, pixels[n]) <= 26)
            .count();
        if similar >= 3 {
            core.push(p)
        }
    }
    let seed = mode(core.iter().copied())?;
    let inside: Vec<_> = core
        .iter()
        .copied()
        .filter(|&p| distance(p, seed) <= 28)
        .collect();
    if inside.len() < 8 || inside.len() * 2 < core.len() {
        return None;
    }
    let fill = median(&inside);
    // A second flat, contrasting interior can be the lettering surrounded
    // by a thicker outline. The largest cluster alone cannot disambiguate it.
    let other = core.iter().copied().filter(|&p| distance(p, fill) > 55);
    if let Some(second) = mode(other.clone())
        && other.filter(|&p| distance(p, second) < 22).count() >= 8.max(inside.len() / 12)
    {
        return None;
    }
    let mut rows = vec![0; h];
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
    let mut runs = 0;
    let mut count = 0;
    for (y, row) in pixels.chunks_exact(w).enumerate() {
        let mut prev = false;
        let mut n = 0;
        for (x, &p) in row.iter().enumerate() {
            let on = distance(p, fill) <= 45;
            if on {
                if !prev {
                    n += 1;
                }
                x0 = x0.min(x);
                x1 = x1.max(x);
                y0 = y0.min(y);
                y1 = y1.max(y);
                rows[y] += 1;
                count += 1;
            }
            prev = on;
        }
        runs = runs.max(n);
    }
    if runs < 3 || y1 < y0 + 4 || x1 < x0 + 6 {
        return None;
    }
    let width = x1 - x0 + 1;
    let height = y1 - y0 + 1;
    let density = count as f32 / (width * height) as f32;
    if !(0.05..=0.76).contains(&density) {
        return None;
    }
    let gap = rows[y0..=y1]
        .split(|&n| n != 0)
        .map(<[_]>::len)
        .max()
        .unwrap_or_default();
    Some(Ink {
        fill,
        height,
        width,
        density,
        single: gap <= 1 && width > height,
        center: [(x0 + x1 + 1) as f32 / 2., (y0 + y1 + 1) as f32 / 2.],
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thin_strokes_not_the_dominant_panel_or_border_supply_text_fill() {
        let mut pixels = vec![[40, 23, 70]; 80 * 30];
        for y in 3..27 {
            for x in 0..80 {
                if (4..=10).contains(&(x % 16)) {
                    pixels[y * 80 + x] = if (5..=9).contains(&(x % 16)) {
                        [245, 211, 22]
                    } else {
                        [125, 95, 45]
                    };
                }
            }
        }
        let hit = ink(&pixels, 80).expect("five separate thin yellow strokes");
        assert_eq!(hit.fill, [245, 211, 22]);
        assert_eq!(hit.height, 24);
        assert!(ink(&[[40, 23, 70]; 80 * 30], 80).is_none());
    }
}
