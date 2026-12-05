//! Where the ask's buttons go in the agent panel: left to right in a row, onto
//! the next row when the panel is too narrow for the next one.

/// Where one button goes, from the top left of the buttons' area.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    /// Its left edge.
    pub x: f64,
    /// Its top edge.
    pub y: f64,
}

/// Places buttons `widths` wide, in order, in `room` points across, `gap` apart
/// in both directions, each row `row` high. Returns where each goes and the total
/// height. A button wider than the room gets a row of its own.
#[must_use]
pub fn flow(widths: &[f64], room: f64, gap: f64, row: f64) -> (Vec<Placed>, f64) {
    let mut out = Vec::with_capacity(widths.len());
    let (mut x, mut y) = (0.0, 0.0);
    for &width in widths {
        if x > 0.0 && x + width > room {
            x = 0.0;
            y += row + gap;
        }
        out.push(Placed { x, y });
        x += width + gap;
    }
    let height = if widths.is_empty() { 0.0 } else { y + row };
    (out, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_share_a_row_while_they_fit() {
        let (placed, height) = flow(&[60.0, 100.0], 264.0, 8.0, 28.0);
        assert_eq!(
            placed,
            [Placed { x: 0.0, y: 0.0 }, Placed { x: 68.0, y: 0.0 }]
        );
        assert_eq!(height, 28.0);
    }

    #[test]
    fn a_button_that_does_not_fit_starts_the_next_row() {
        let (placed, height) = flow(&[67.0, 142.0, 102.0], 264.0, 8.0, 28.0);
        assert_eq!(placed[1], Placed { x: 75.0, y: 0.0 });
        assert_eq!(placed[2], Placed { x: 0.0, y: 36.0 });
        assert_eq!(height, 64.0);
    }

    #[test]
    fn a_button_wider_than_the_room_still_gets_a_place() {
        let (placed, height) = flow(&[300.0, 50.0], 264.0, 8.0, 28.0);
        assert_eq!(placed[0], Placed { x: 0.0, y: 0.0 });
        assert_eq!(placed[1], Placed { x: 0.0, y: 36.0 });
        assert_eq!(height, 64.0);
        assert_eq!(flow(&[], 264.0, 8.0, 28.0), (Vec::new(), 0.0));
    }
}
