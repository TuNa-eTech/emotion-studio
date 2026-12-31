//! Shared cut estimates from a sequence of RGB thumbnails.
pub const FRAME: usize = 32 * 18 * 3;
pub const FPS: usize = 4;
pub fn cut_indices(data: &[u8]) -> Vec<usize> {
    let mut cuts = Vec::new();
    for (i, pair) in data.as_chunks::<FRAME>().0.windows(2).enumerate() {
        let diff = pair[0]
            .iter()
            .zip(&pair[1])
            .map(|(a, b)| a.abs_diff(*b) as usize)
            .sum::<usize>();
        if diff > FRAME * 53 && cuts.last().is_none_or(|&t| i > t) {
            cuts.push(i + 1)
        }
    }
    cuts
}
