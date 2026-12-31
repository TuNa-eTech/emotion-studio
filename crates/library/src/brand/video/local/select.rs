//! Rank the scan, never bytes from the sharp evidence or an agent answer.
use super::decode::{H, W};
use crate::dna::cuts::{FRAME, cut_indices};

const N: usize = W * H * 3;
const MAX: usize = 10;

pub(super) struct Picks {
    pub cuts: Vec<u64>,
    pub times: Vec<u64>,
}

// A small graphic changing can be important even when most of a shot is static.
// Distinguish it from a cut: it must not count as independent corroboration.
fn distance(a: &[u8], b: &[u8]) -> (usize, usize) {
    let mut tiles = [0usize; (W / 6) * (H / 6)];
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        let p = i / 3;
        tiles[(p / W / 6) * (W / 6) + p % W / 6] += usize::from(x.abs_diff(*y));
    }
    (
        tiles.iter().sum::<usize>() / N,
        tiles.into_iter().max().unwrap() / 108,
    )
}

fn useful(rgb: &[u8]) -> bool {
    let mut low = 255;
    let mut high = 0;
    let mut light = 0;
    for p in rgb.as_chunks::<3>().0 {
        let v = (usize::from(p[0]) + usize::from(p[1]) * 2 + usize::from(p[2])) / 4;
        low = low.min(v);
        high = high.max(v);
        light += usize::from(v > 24);
    }
    high - low >= 20 && light >= 10
}

pub(super) fn choose(times: &[u64], data: &[u8]) -> Picks {
    let frames: Vec<_> = data
        .as_chunks::<N>()
        .0
        .iter()
        .map(|v| v.as_slice())
        .collect();
    // Use the same 32 × 18 averages as DNA. The higher-resolution scan is
    // also used to distinguish title changes from a new background.
    let mut small = Vec::with_capacity(times.len() * FRAME);
    for frame in &frames {
        let mut sum = [0u16; FRAME];
        for (p, rgb) in frame.as_chunks::<3>().0.iter().enumerate() {
            let off = (p / W / 3 * 32 + p % W / 3) * 3;
            for c in 0..3 {
                sum[off + c] += u16::from(rgb[c]);
            }
        }
        small.extend(sum.map(|v| (v / 9) as u8));
    }
    let dna = cut_indices(&small);
    let mut cuts = Vec::new();
    let mut starts = vec![0];
    for (j, pair) in frames.windows(2).enumerate() {
        let i = j + 1;
        let (global, peak) = distance(pair[0], pair[1]);
        if dna.contains(&i) || global >= 28 {
            cuts.push(times[i]);
            starts.push(i);
        } else if peak >= 18 || global >= 7 {
            starts.push(i);
        }
    }
    starts.push(times.len());
    let mut candidates = Vec::new();
    for group in starts.windows(2) {
        let [start, end] = [group[0], group[1]];
        let mid = (start + end) / 2;
        let mut best = None;
        for (i, frame) in frames.iter().enumerate().take(end).skip(start) {
            if useful(frame) && best.is_none_or(|n: usize| i.abs_diff(mid) < n.abs_diff(mid)) {
                best = Some(i);
            }
        }
        if let Some(i) = best {
            candidates.push(i);
        }
    }
    let mut selected = Vec::new();
    // Give opening and closing graphics a chance, then fill temporal gaps.
    // Suppress near-duplicates even across non-adjacent shots.
    while selected.len() < MAX && !candidates.is_empty() {
        let next = match selected.len() {
            0 => 0,
            1 => candidates.len() - 1,
            _ => {
                candidates
                    .iter()
                    .enumerate()
                    .max_by_key(|&(_, &i)| {
                        let nearest = selected
                            .iter()
                            .map(|&n: &usize| times[i].abs_diff(times[n]))
                            .min()
                            .unwrap();
                        let stable = i > 0 && distance(frames[i - 1], frames[i]).0 < 6
                            || i + 1 < frames.len() && distance(frames[i], frames[i + 1]).0 < 6;
                        nearest * if stable { 3 } else { 1 }
                    })
                    .unwrap()
                    .0
            }
        };
        let i = candidates.remove(next);
        selected.push(i);
        candidates.retain(|&j| {
            let (mean, peak) = distance(frames[i], frames[j]);
            mean >= 6 || peak >= 18
        });
    }
    selected.sort_unstable();
    Picks {
        cuts,
        times: selected.into_iter().map(|i| times[i]).collect(),
    }
}
