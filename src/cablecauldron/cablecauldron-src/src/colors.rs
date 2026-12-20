//! Color schemes: one choice colors the jacket, every conductor's insulation and the copper.
//! Striped colors (white-blue, green-yellow) are drawn as one tint: SolidCraft colors whole
//! bodies, not stripes along them.

use crate::catalog::CableType;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scheme {
    /// TIA-568 data pairs: blue, orange, green, brown with their white partners.
    Tia568,
    /// US AC wiring (NEC): black, white, red, blue, green ground.
    Nec,
    /// IEC 60445 / EU: brown, black, gray, blue, green-yellow ground.
    Iec,
    /// DC and low voltage: red positive, black negative.
    Dc,
}

/// A named color.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub name: &'static str,
    pub hex: &'static str,
}

const fn c(name: &'static str, hex: &'static str) -> Color {
    Color { name, hex }
}

pub const BLACK: Color = c("black", "#1f1f1f");
pub const WHITE: Color = c("white", "#f2f2ee");
pub const RED: Color = c("red", "#c62828");
pub const BLUE: Color = c("blue", "#1e5bb8");
pub const ORANGE: Color = c("orange", "#ef7d1a");
pub const GREEN: Color = c("green", "#2e8b3e");
pub const BROWN: Color = c("brown", "#6d4022");
pub const GRAY: Color = c("gray", "#8a8d91");
pub const SLATE: Color = c("slate", "#6b7b8c");
pub const YELLOW: Color = c("yellow", "#f2c230");
pub const GREEN_YELLOW: Color = c("green-yellow", "#9cc43a");
pub const WHITE_BLUE: Color = c("white-blue", "#d9e4f6");
pub const WHITE_ORANGE: Color = c("white-orange", "#f9e2cc");
pub const WHITE_GREEN: Color = c("white-green", "#d8ecd9");
pub const WHITE_BROWN: Color = c("white-brown", "#eadfd5");

/// Bare copper.
pub const COPPER: Color = c("copper", "#c87533");

impl Scheme {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "tia568" => Scheme::Tia568,
            "nec" => Scheme::Nec,
            "iec" => Scheme::Iec,
            "dc" => Scheme::Dc,
            _ => return None,
        })
    }

    pub fn id(self) -> &'static str {
        match self {
            Scheme::Tia568 => "tia568",
            Scheme::Nec => "nec",
            Scheme::Iec => "iec",
            Scheme::Dc => "dc",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Scheme::Tia568 => "TIA-568 data",
            Scheme::Nec => "US AC (NEC)",
            Scheme::Iec => "IEC / EU",
            Scheme::Dc => "DC / low voltage",
        }
    }

    pub fn all() -> [Scheme; 4] {
        [Scheme::Tia568, Scheme::Nec, Scheme::Iec, Scheme::Dc]
    }

    /// Each pair's two colors, in pair order.
    fn pairs(self) -> [[Color; 2]; 4] {
        match self {
            Scheme::Tia568 => [
                [WHITE_BLUE, BLUE],
                [WHITE_ORANGE, ORANGE],
                [WHITE_GREEN, GREEN],
                [WHITE_BROWN, BROWN],
            ],
            Scheme::Nec => [[BLACK, WHITE], [RED, WHITE], [BLUE, WHITE], [ORANGE, WHITE]],
            Scheme::Iec => [[BROWN, BLUE], [BLACK, GRAY], [GRAY, BLUE], [BLACK, BROWN]],
            Scheme::Dc => [
                [RED, BLACK],
                [WHITE, GREEN],
                [YELLOW, BLUE],
                [ORANGE, BROWN],
            ],
        }
    }

    /// The colors of `n` single conductors, 1..=5.
    fn conductors(self, n: usize) -> Vec<Color> {
        let set: &[Color] = match (self, n) {
            (Scheme::Tia568, _) => &[BLUE, ORANGE, GREEN, BROWN, SLATE],
            (Scheme::Nec, 1) => &[BLACK],
            (Scheme::Nec, 2) => &[BLACK, WHITE],
            (Scheme::Nec, 3) => &[BLACK, WHITE, GREEN],
            (Scheme::Nec, 4) => &[BLACK, RED, WHITE, GREEN],
            (Scheme::Nec, _) => &[BLACK, RED, BLUE, WHITE, GREEN],
            (Scheme::Iec, 1) => &[BROWN],
            (Scheme::Iec, 2) => &[BROWN, BLUE],
            (Scheme::Iec, 3) => &[BROWN, BLUE, GREEN_YELLOW],
            (Scheme::Iec, 4) => &[BROWN, BLACK, GRAY, GREEN_YELLOW],
            (Scheme::Iec, _) => &[BROWN, BLACK, GRAY, BLUE, GREEN_YELLOW],
            (Scheme::Dc, _) => &[RED, BLACK, WHITE, GREEN, YELLOW],
        };
        // More than the scheme has (an assembled multi-core): the other colors after its own.
        let mut out: Vec<Color> = set.to_vec();
        for c in [
            ORANGE, YELLOW, BROWN, GRAY, SLATE, WHITE, BLUE, RED, GREEN, BLACK,
        ] {
            if out.len() >= n {
                break;
            }
            if !out.contains(&c) {
                out.push(c);
            }
        }
        out.into_iter().take(n).collect()
    }

    /// The insulation color of every conductor of a cable, in layout order (pairs: each pair's
    /// two conductors side by side).
    pub fn insulation(self, cable: CableType) -> Vec<Color> {
        match cable {
            CableType::Conductors(n) => self.conductors(n as usize),
            CableType::Pairs(n) => self
                .pairs()
                .iter()
                .take(n as usize)
                .flat_map(|p| p.iter().copied())
                .collect(),
        }
    }

    /// The jacket color. NEC: the NM-B color code by gauge (14 white, 12 yellow, 10 orange,
    /// 8 and larger black).
    pub fn jacket(self, awg: &str) -> Color {
        match self {
            Scheme::Tia568 => c("blue jacket", "#3a73c9"),
            Scheme::Nec => match awg {
                "12" => c("yellow jacket", "#f2c230"),
                "10" => c("orange jacket", "#e8812c"),
                "8" | "6" => c("black jacket", "#232323"),
                _ => c("white jacket", "#efefea"),
            },
            Scheme::Iec => c("black jacket", "#2b2b2b"),
            Scheme::Dc => c("black jacket", "#232323"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_scheme_colors_every_type() {
        for s in Scheme::all() {
            for t in CableType::all() {
                let colors = s.insulation(t);
                assert_eq!(colors.len(), t.count(), "{s:?} {t:?}");
                for c in &colors {
                    assert!(crate::catalog::valid_hex(c.hex), "{}", c.hex);
                }
            }
            assert!(crate::catalog::valid_hex(s.jacket("14").hex));
        }
    }

    #[test]
    fn known_codes() {
        assert_eq!(
            Scheme::Nec.insulation(CableType::Conductors(3)),
            vec![BLACK, WHITE, GREEN]
        );
        assert_eq!(
            Scheme::Iec.insulation(CableType::Conductors(3)),
            vec![BROWN, BLUE, GREEN_YELLOW]
        );
        assert_eq!(
            Scheme::Tia568.insulation(CableType::Pairs(1)),
            vec![WHITE_BLUE, BLUE]
        );
        assert_eq!(
            Scheme::Dc.insulation(CableType::Conductors(2)),
            vec![RED, BLACK]
        );
        assert_eq!(Scheme::Nec.jacket("12").name, "yellow jacket");
    }
}
