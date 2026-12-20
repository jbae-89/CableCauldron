//! The cable's cross-section, in the profile sketch's plane: where each conductor sits, how big
//! each layer is, and a point inside each region to pick it for a sweep. The cable's axis is at
//! (0, 0); `place` moves it onto the path.

use crate::catalog::{CableSpec, CableType, Conductor, Shape};
use crate::geom::{V2, dist2, rot2};
use std::f64::consts::PI;

#[derive(Debug, Clone, PartialEq)]
pub enum Jacket {
    /// A tube: inner and outer radius.
    Ring { r_in: f64, r_out: f64 },
    /// A flat jacket: a slot between two arc centers, its half thickness; the insulated
    /// conductors are holes in it.
    Slot { p0: V2, p1: V2, half_width: f64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// Insulated conductor centers, in layout order (colors follow this order).
    pub centers: Vec<V2>,
    /// Conductor radius.
    pub r_conductor: f64,
    /// Insulation outer radius.
    pub r_insulation: f64,
    /// Strand radius and the offsets of the seven strands from a conductor's center, when
    /// stranded.
    pub strands: Option<(f64, Vec<V2>)>,
    pub jacket: Option<Jacket>,
    /// The smallest gap left between neighboring circles, so no two sketch circles touch.
    pub gap: f64,
}

impl Section {
    pub fn new(spec: &CableSpec) -> Section {
        let r_c = spec.conductor_diameter / 2.0;
        let r_i = r_c + spec.insulation_wall;
        let d_i = 2.0 * r_i;
        let gap = (0.03 * d_i).max(0.02);
        let n = spec.cable_type.count();
        let centers = match (spec.shape, spec.cable_type) {
            (Shape::Round, CableType::Conductors(1)) => vec![[0.0, 0.0]],
            // Seven or more: one in the middle, the rest round it (a multi-core's lay-up).
            (Shape::Round, CableType::Conductors(n)) if n >= 7 => {
                let mut c = vec![[0.0, 0.0]];
                let k = n as usize - 1;
                c.extend(ring(
                    k,
                    ((d_i + gap) / (2.0 * (PI / k as f64).sin())).max(d_i + gap),
                ));
                c
            }
            (Shape::Round, CableType::Conductors(n)) => {
                ring(n as usize, (d_i + gap) / (2.0 * (PI / n as f64).sin()))
            }
            (Shape::Round, CableType::Pairs(k)) => round_pairs(k as usize, d_i, gap),
            (Shape::Flat, CableType::Conductors(_)) => {
                let p = d_i + gap;
                (0..n)
                    .map(|j| [(j as f64 - (n as f64 - 1.0) / 2.0) * p, 0.0])
                    .collect()
            }
            (Shape::Flat, CableType::Pairs(k)) => {
                let k = k as usize;
                let h = (d_i + gap) / 2.0;
                let pitch = 2.0 * d_i + 4.0 * gap;
                (0..k)
                    .flat_map(|j| {
                        let x = (j as f64 - (k as f64 - 1.0) / 2.0) * pitch;
                        [[x - h, 0.0], [x + h, 0.0]]
                    })
                    .collect()
            }
        };
        let strands = (spec.conductor == Conductor::Stranded && spec.draw_strands).then(|| {
            // Seven strands inside the conductor's circle, none touching another or the circle.
            let r_s = r_c / 3.0 * 0.94;
            let ring_r = 2.0 * r_c / 3.0;
            let mut offs = vec![[0.0, 0.0]];
            offs.extend((0..6).map(|j| {
                let a = j as f64 * PI / 3.0;
                [ring_r * a.cos(), ring_r * a.sin()]
            }));
            (r_s, offs)
        });
        let jacket = spec.jacket.then(|| match spec.shape {
            Shape::Round => {
                let reach = centers.iter().map(|c| c[0].hypot(c[1])).fold(0.0, f64::max) + r_i;
                let r_in = reach + gap;
                Jacket::Ring {
                    r_in,
                    r_out: r_in + spec.jacket_wall,
                }
            }
            Shape::Flat => {
                let xs = centers.iter().map(|c| c[0]);
                let x0 = xs.clone().fold(f64::INFINITY, f64::min);
                let x1 = xs.fold(f64::NEG_INFINITY, f64::max);
                Jacket::Slot {
                    p0: [x0, 0.0],
                    p1: [x1, 0.0],
                    half_width: r_i + spec.jacket_wall,
                }
            }
        });
        Section {
            centers,
            r_conductor: r_c,
            r_insulation: r_i,
            strands,
            jacket,
            gap,
        }
    }

    /// The cable's outside size: the largest distance across it, mm.
    pub fn outside(&self) -> f64 {
        match &self.jacket {
            Some(Jacket::Ring { r_out, .. }) => 2.0 * r_out,
            Some(Jacket::Slot { p0, p1, half_width }) => dist2(*p0, *p1) + 2.0 * half_width,
            None => {
                let mut best: f64 = 2.0 * self.r_insulation;
                for a in &self.centers {
                    for b in &self.centers {
                        best = best.max(dist2(*a, *b) + 2.0 * self.r_insulation);
                    }
                }
                best
            }
        }
    }

    /// The size a bend radius is measured against: a round jacket's diameter, a flat jacket's
    /// thickness, or an insulated conductor's diameter without a jacket.
    pub fn bend_size(&self) -> f64 {
        match &self.jacket {
            Some(Jacket::Ring { r_out, .. }) => 2.0 * r_out,
            Some(Jacket::Slot { half_width, .. }) => 2.0 * half_width,
            None => self.outside(),
        }
    }

    /// The conductors' copper area, mm²: what one swept meter of them holds per mm of path.
    pub fn copper_area(&self) -> f64 {
        let per = match &self.strands {
            Some((r_s, offs)) => offs.len() as f64 * PI * r_s * r_s,
            None => PI * self.r_conductor * self.r_conductor,
        };
        per * self.centers.len() as f64
    }

    /// A point inside conductor `i`'s insulation (between its two circles).
    pub fn insulation_pick(&self, i: usize) -> V2 {
        let c = self.centers[i];
        [c[0] + (self.r_conductor + self.r_insulation) / 2.0, c[1]]
    }

    /// Points inside conductor `i`'s copper: its center, or each strand's.
    pub fn conductor_picks(&self, i: usize) -> Vec<V2> {
        let c = self.centers[i];
        match &self.strands {
            Some((_, offs)) => offs.iter().map(|o| [c[0] + o[0], c[1] + o[1]]).collect(),
            None => vec![c],
        }
    }

    /// A point inside the jacket.
    pub fn jacket_pick(&self) -> Option<V2> {
        match &self.jacket {
            Some(Jacket::Ring { r_in, r_out }) => Some([(r_in + r_out) / 2.0, 0.0]),
            Some(Jacket::Slot { p0, p1, half_width }) => {
                // Beside the first conductor, square to the slot's line, in the jacket wall.
                let c = self.centers[0];
                let len = dist2(*p0, *p1);
                let n = if len > 1e-12 {
                    [-(p1[1] - p0[1]) / len, (p1[0] - p0[0]) / len]
                } else {
                    [0.0, 1.0]
                };
                let off = (self.r_insulation + half_width) / 2.0;
                Some([c[0] + n[0] * off, c[1] + n[1] * off])
            }
            None => None,
        }
    }

    /// The same section turned by `roll` radians about the axis and moved to `at`.
    pub fn place(&self, roll: f64, at: V2) -> Section {
        let m = |p: V2| {
            let r = rot2(p, roll);
            [r[0] + at[0], r[1] + at[1]]
        };
        let rot_only = |p: V2| rot2(p, roll);
        Section {
            centers: self.centers.iter().map(|p| m(*p)).collect(),
            r_conductor: self.r_conductor,
            r_insulation: self.r_insulation,
            strands: self
                .strands
                .as_ref()
                .map(|(r, offs)| (*r, offs.iter().map(|o| rot_only(*o)).collect())),
            jacket: self.jacket.as_ref().map(|j| match j {
                Jacket::Ring { r_in, r_out } => Jacket::Ring {
                    r_in: *r_in,
                    r_out: *r_out,
                },
                Jacket::Slot { p0, p1, half_width } => Jacket::Slot {
                    p0: m(*p0),
                    p1: m(*p1),
                    half_width: *half_width,
                },
            }),
            gap: self.gap,
        }
    }

    /// Where the jacket's center is (the cable's axis) after `place`: the mean of the centers.
    pub fn axis(&self) -> V2 {
        let n = self.centers.len() as f64;
        let s = self
            .centers
            .iter()
            .fold([0.0, 0.0], |a, c| [a[0] + c[0], a[1] + c[1]]);
        [s[0] / n, s[1] / n]
    }
}

/// `n` points evenly round a circle of radius `r`: odd counts with one at the top, even counts
/// level (two side by side, four in a square).
fn ring(n: usize, r: f64) -> Vec<[f64; 2]> {
    let start = if n.is_multiple_of(2) {
        PI / n as f64 - PI / 2.0
    } else {
        PI / 2.0
    };
    (0..n)
        .map(|j| {
            let a = start + 2.0 * PI * j as f64 / n as f64;
            [r * a.cos(), r * a.sin()]
        })
        .collect()
}

/// Pairs round a center, each pair's two conductors side by side across the radius, as close as
/// they go without touching.
fn round_pairs(k: usize, d_i: f64, gap: f64) -> Vec<[f64; 2]> {
    let h = (d_i + gap) / 2.0;
    let at = |r: f64| -> Vec<[f64; 2]> {
        if k == 1 {
            return vec![[-h, 0.0], [h, 0.0]];
        }
        (0..k)
            .flat_map(|j| {
                let a = PI / 2.0 + 2.0 * PI * j as f64 / k as f64;
                let (s, c) = a.sin_cos();
                let (cx, cy) = (r * c, r * s);
                // Across the radius: the pair's line is the tangent.
                [[cx + h * s, cy - h * c], [cx - h * s, cy + h * c]]
            })
            .collect()
    };
    if k == 1 {
        return at(0.0);
    }
    let ok = |pts: &[[f64; 2]]| {
        for i in 0..pts.len() {
            for j in (i + 1)..pts.len() {
                if i / 2 != j / 2 && dist2(pts[i], pts[j]) < d_i + gap - 1e-12 {
                    return false;
                }
            }
        }
        true
    };
    let (mut lo, mut hi) = (0.0, 20.0 * d_i);
    for _ in 0..80 {
        let mid = (lo + hi) / 2.0;
        if ok(&at(mid)) { hi = mid } else { lo = mid }
    }
    at(hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::CableSpec;
    use serde_json::json;

    fn spec(t: &str, layout: &str, conductor: &str) -> CableSpec {
        CableSpec::from_params(&json!({"cable_type": t, "layout": layout, "conductor": conductor, "awg": "22", "jacket": true})).unwrap()
    }

    /// Every pair of circles in the sketch is apart (no tangencies), every insulated conductor is
    /// inside the jacket, and each pick point is in its own region.
    fn check(sec: &Section) {
        let r_i = sec.r_insulation;
        for i in 0..sec.centers.len() {
            for j in (i + 1)..sec.centers.len() {
                let d = dist2(sec.centers[i], sec.centers[j]);
                assert!(
                    d >= 2.0 * r_i + sec.gap * 0.999,
                    "conductors {i} and {j} too close: {d}"
                );
            }
        }
        if let Some((r_s, offs)) = &sec.strands {
            for (a, oa) in offs.iter().enumerate() {
                assert!(
                    oa[0].hypot(oa[1]) + r_s < sec.r_conductor,
                    "strand {a} leaves the conductor"
                );
                for ob in offs.iter().skip(a + 1) {
                    assert!(dist2(*oa, *ob) > 2.0 * r_s, "strands touch");
                }
            }
        }
        match &sec.jacket {
            Some(Jacket::Ring { r_in, r_out }) => {
                assert!(r_out > r_in);
                for c in &sec.centers {
                    assert!(
                        c[0].hypot(c[1]) + r_i < *r_in,
                        "outside the jacket's inner wall"
                    );
                }
                let p = sec.jacket_pick().unwrap();
                let r = p[0].hypot(p[1]);
                assert!(r > *r_in && r < *r_out);
            }
            Some(Jacket::Slot { p0, p1, half_width }) => {
                // Every center on the slot's center line, between its arc centers.
                let len = dist2(*p0, *p1);
                for c in &sec.centers {
                    assert!(
                        (dist2(*p0, *c) + dist2(*c, *p1) - len).abs() < 1e-9,
                        "{c:?} off the slot's line"
                    );
                    assert!(*half_width > r_i);
                }
                // The pick is inside the slot and outside every insulated conductor.
                let p = sec.jacket_pick().unwrap();
                let d = [p1[0] - p0[0], p1[1] - p0[1]];
                let t =
                    (((p[0] - p0[0]) * d[0] + (p[1] - p0[1]) * d[1]) / (len * len)).clamp(0.0, 1.0);
                let foot = [p0[0] + t * d[0], p0[1] + t * d[1]];
                assert!(
                    dist2(foot, p) < *half_width && sec.centers.iter().all(|c| dist2(*c, p) > r_i)
                );
            }
            None => {}
        }
        for i in 0..sec.centers.len() {
            let p = sec.insulation_pick(i);
            let d = dist2(p, sec.centers[i]);
            assert!(d > sec.r_conductor && d < r_i);
            assert!(
                sec.centers
                    .iter()
                    .enumerate()
                    .all(|(j, c)| j == i || dist2(*c, p) > r_i)
            );
        }
    }

    #[test]
    fn every_type_lays_out_cleanly() {
        for t in CableType::all() {
            for layout in ["round", "flat"] {
                if layout == "flat" && !t.can_be_flat() {
                    continue;
                }
                for cond in ["solid", "stranded"] {
                    let s = spec(&t.id(), layout, cond);
                    let sec = Section::new(&s);
                    assert_eq!(sec.centers.len(), t.count());
                    check(&sec);
                    // Turned and moved, it is the same section.
                    check(&sec.place(0.7, [0.0, 0.0]));
                    let moved = sec.place(0.0, [3.0, -2.0]);
                    let ax = moved.axis();
                    assert!(
                        (ax[0] - 3.0).abs() < 1e-9 && (ax[1] + 2.0).abs() < 1e-9,
                        "{t:?} {layout}: {ax:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn centerd_on_the_axis() {
        // The centers' mean is the axis: the sum of every conductor's sweep then equals area x
        // path length even round bends (no first moment about the path).
        for t in CableType::all() {
            let sec = Section::new(&spec(&t.id(), "round", "solid"));
            let a = sec.axis();
            assert!(a[0].abs() < 1e-9 && a[1].abs() < 1e-9, "{t:?}: {a:?}");
        }
    }

    #[test]
    fn a_pair_is_side_by_side_and_two_pairs_are_a_square() {
        let sec = Section::new(&spec("p1", "round", "solid"));
        assert_eq!(sec.centers.len(), 2);
        assert!(sec.centers[0][1].abs() < 1e-12 && sec.centers[1][1].abs() < 1e-12);
        let sec = Section::new(&spec("p2", "round", "solid"));
        let d = |i: usize, j: usize| dist2(sec.centers[i], sec.centers[j]);
        // Four corners of a square: two sides equal to the pitch, the diagonal √2 longer.
        let p = 2.0 * sec.r_insulation + sec.gap;
        assert!((d(0, 1) - p).abs() < 1e-6, "{}", d(0, 1));
        let mut all: Vec<f64> = (0..4)
            .flat_map(|i| ((i + 1)..4).map(move |j| (i, j)))
            .map(|(i, j)| d(i, j))
            .collect();
        all.sort_by(f64::total_cmp);
        assert!((all[5] - p * 2f64.sqrt()).abs() < 1e-3 * p, "{all:?}");
    }

    #[test]
    fn copper_area() {
        let sec = Section::new(&spec("c2", "round", "solid"));
        assert!((sec.copper_area() - 2.0 * PI * sec.r_conductor.powi(2)).abs() < 1e-12);
    }
}
