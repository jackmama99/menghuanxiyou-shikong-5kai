//! 五开窗口 2+3 排布算法。

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn right(self) -> i32 {
        self.x + self.width
    }
    pub fn bottom(self) -> i32 {
        self.y + self.height
    }

    pub fn contains(self, other: Self) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.right() <= self.right()
            && other.bottom() <= self.bottom()
    }

    pub fn intersects(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TileLayout {
    pub cells: [Rect; 5],
}

impl TileLayout {
    pub const GAP: i32 = 6;
    pub const EDGE: i32 = 2;
    pub const MIN_CLIENT_WIDTH: i32 = 600;

    pub fn two_plus_three(work: Rect) -> Option<Self> {
        let wb = (work.width - 2 * Self::EDGE - 2 * Self::GAP) / 3;
        let hb = (wb * 3 + 2) / 4;
        let room_h = work.height - 2 * Self::EDGE - Self::GAP - hb;
        let wt = ((work.width - 2 * Self::EDGE - Self::GAP) / 2).min(room_h * 4 / 3);
        let ht = (wt * 3 + 2) / 4;
        if wb < Self::MIN_CLIENT_WIDTH || wt < Self::MIN_CLIENT_WIDTH {
            return None;
        }
        let y_bottom = work.y + work.height - Self::EDGE - hb;
        let y_top = y_bottom - Self::GAP - ht;
        let x_bottom = work.x + (work.width - (3 * wb + 2 * Self::GAP)) / 2;
        let x_top = work.x + (work.width - (2 * wt + Self::GAP)) / 2;
        Some(Self {
            cells: [
                Rect::new(x_top, y_top, wt, ht),
                Rect::new(x_top + wt + Self::GAP, y_top, wt, ht),
                Rect::new(x_bottom, y_bottom, wb, hb),
                Rect::new(x_bottom + wb + Self::GAP, y_bottom, wb, hb),
                Rect::new(x_bottom + 2 * (wb + Self::GAP), y_bottom, wb, hb),
            ],
        })
    }

    pub fn fits(work: Rect, layout: Option<&Self>) -> bool {
        let Some(layout) = layout else { return false };
        for (i, cell) in layout.cells.iter().enumerate() {
            if !work.contains(*cell) || (3 * cell.width - 4 * cell.height).abs() > 2 {
                return false;
            }
            if layout.cells[..i]
                .iter()
                .any(|other| cell.intersects(*other))
            {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_valid_2_plus_3_layout() {
        let work = Rect::new(0, 0, 2560, 1392);
        let layout = TileLayout::two_plus_three(work);
        assert!(TileLayout::fits(work, layout.as_ref()));
        let cells = layout.unwrap().cells;
        assert!(cells[0].width > cells[2].width);
        assert_eq!(cells[0].y, cells[1].y);
        assert_eq!(cells[2].y, cells[3].y);
    }

    #[test]
    fn rejects_small_work_area() {
        assert!(TileLayout::two_plus_three(Rect::new(0, 0, 800, 600)).is_none());
    }
}
