//! Where the Overview's cards go, and how editing rearranges them.
use perch_proto::{Card, CardKind};

/// Each card's column, row and width in a grid `columns` wide. A card takes the first
/// place it fits, so a narrow one fills the hole a wide one left.
pub fn place(widths: &[u8], columns: usize) -> Vec<(i32, i32, i32)> {
    let mut taken: Vec<Vec<bool>> = Vec::new();
    widths
        .iter()
        .map(|&width| {
            let width = usize::from(width).clamp(1, columns);
            let mut row = 0;
            loop {
                if row == taken.len() {
                    taken.push(vec![false; columns]);
                }
                let free =
                    (0..=columns - width).find(|&c| !taken[row][c..c + width].contains(&true));
                if let Some(column) = free {
                    taken[row][column..column + width].fill(true);
                    return (column as i32, row as i32, width as i32);
                }
                row += 1;
            }
        })
        .collect()
}

/// Swaps `kind` with the card shown `step` places from it, past any that are not shown.
pub fn shift(cards: &mut [Card], kind: CardKind, step: isize, shown: &[CardKind]) {
    let at = shown.iter().position(|&k| k == kind);
    let other = at
        .and_then(|at| at.checked_add_signed(step))
        .and_then(|to| shown.get(to));
    let index = |k: CardKind| cards.iter().position(|c| c.kind == k);
    if let (Some(a), Some(b)) = (index(kind), other.and_then(|&k| index(k))) {
        cards.swap(a, b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_card_fills_the_hole_a_wide_one_left() {
        let places = place(&[1, 2, 1, 1], 2);
        assert_eq!(places, [(0, 0, 1), (0, 1, 2), (1, 0, 1), (0, 2, 1)]);
        assert_eq!(place(&[2, 1], 1), [(0, 0, 1), (0, 1, 1)]);
    }

    #[test]
    fn moving_a_card_passes_over_those_not_shown() {
        use CardKind::*;
        let mut cards = Card::defaults();
        let order = |cards: &[Card]| cards.iter().map(|c| c.kind).collect::<Vec<_>>();
        let shown = [Cpu, Memory, Disk, Network, Temperature];
        shift(&mut cards, Disk, -1, &shown);
        assert_eq!(
            order(&cards),
            [Cpu, Disk, Gpu, Memory, Network, Temperature]
        );
        shift(&mut cards, Cpu, -1, &shown);
        assert_eq!(order(&cards)[0], Cpu);
    }
}
