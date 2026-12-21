//! Small vector helpers: points and directions in mm, world coordinates.

pub type V3 = [f64; 3];
pub type V2 = [f64; 2];

pub fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
pub fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
pub fn scale(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
pub fn norm(a: V3) -> f64 {
    dot(a, a).sqrt()
}
pub fn dist(a: V3, b: V3) -> f64 {
    norm(sub(a, b))
}
pub fn unit(a: V3) -> Option<V3> {
    let n = norm(a);
    (n > 1e-12).then(|| scale(a, 1.0 / n))
}
pub fn lerp(a: V3, b: V3, t: f64) -> V3 {
    add(a, scale(sub(b, a), t))
}

/// How far `p` is from the segment `a`-`b`.
pub fn dist_to_segment(p: V3, a: V3, b: V3) -> f64 {
    let ab = sub(b, a);
    let l2 = dot(ab, ab);
    let t = if l2 > 0.0 {
        (dot(sub(p, a), ab) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    dist(p, lerp(a, b, t))
}

/// How far apart the segments `a0`-`a1` and `b0`-`b1` come.
pub fn segment_dist(a0: V3, a1: V3, b0: V3, b1: V3) -> f64 {
    let (d1, d2, r) = (sub(a1, a0), sub(b1, b0), sub(a0, b0));
    let (aa, ee, f) = (dot(d1, d1), dot(d2, d2), dot(d2, r));
    let (s, t);
    if aa <= 1e-12 && ee <= 1e-12 {
        return dist(a0, b0);
    }
    if aa <= 1e-12 {
        s = 0.0;
        t = (f / ee).clamp(0.0, 1.0);
    } else {
        let c = dot(d1, r);
        if ee <= 1e-12 {
            t = 0.0;
            s = (-c / aa).clamp(0.0, 1.0);
        } else {
            let b = dot(d1, d2);
            let den = aa * ee - b * b;
            let mut s0 = if den > 1e-12 {
                ((b * f - c * ee) / den).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut t0 = (b * s0 + f) / ee;
            if t0 < 0.0 {
                t0 = 0.0;
                s0 = (-c / aa).clamp(0.0, 1.0);
            } else if t0 > 1.0 {
                t0 = 1.0;
                s0 = ((b - c) / aa).clamp(0.0, 1.0);
            }
            s = s0;
            t = t0;
        }
    }
    dist(lerp(a0, a1, s), lerp(b0, b1, t))
}

pub fn dist2(a: V2, b: V2) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}
pub fn rot2(p: V2, angle: f64) -> V2 {
    let (s, c) = angle.sin_cos();
    [p[0] * c - p[1] * s, p[0] * s + p[1] * c]
}

/// A plane frame: origin and orthonormal x, y in world coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub origin: V3,
    pub x: V3,
    pub y: V3,
}

impl Frame {
    pub fn normal(&self) -> V3 {
        unit(cross(self.x, self.y)).unwrap_or([0.0, 0.0, 1.0])
    }
    /// World point of a point in the plane.
    pub fn world(&self, p: V2) -> V3 {
        add(self.origin, add(scale(self.x, p[0]), scale(self.y, p[1])))
    }
    /// A world point's coordinates in the plane (dropped straight onto it).
    pub fn local(&self, p: V3) -> V2 {
        let d = sub(p, self.origin);
        [dot(d, self.x), dot(d, self.y)]
    }
}

/// The center of the circle through three points, or `None` when they are (nearly) in a line.
pub fn circumcenter(a: V3, b: V3, c: V3) -> Option<V3> {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let n = cross(ab, ac);
    let n2 = dot(n, n);
    let scale_ = dot(ab, ab).max(dot(ac, ac));
    if n2 <= 1e-12 * scale_ * scale_ {
        return None;
    }
    // a + ((|ac|² (n × ab)) + (|ab|² (ac × n))) / (2 |n|²)
    let t1 = scale(cross(n, ab), dot(ac, ac));
    let t2 = scale(cross(ac, n), dot(ab, ab));
    Some(add(a, scale(add(t1, t2), 1.0 / (2.0 * n2))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn circumcenter_of_a_quarter_circle() {
        let c = circumcenter([5.0, 0.0, 1.0], [0.0, 5.0, 1.0], [-5.0, 0.0, 1.0]).unwrap();
        assert!(dist(c, [0.0, 0.0, 1.0]) < 1e-9, "{c:?}");
        assert!(circumcenter([0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn frame_round_trip() {
        let f = Frame {
            origin: [1.0, 2.0, 3.0],
            x: [0.0, 1.0, 0.0],
            y: [0.0, 0.0, 1.0],
        };
        let p = f.world([4.0, -2.0]);
        assert_eq!(p, [1.0, 6.0, 1.0]);
        let l = f.local(p);
        assert!((l[0] - 4.0).abs() < 1e-12 && (l[1] + 2.0).abs() < 1e-12);
        assert_eq!(f.normal(), [1.0, 0.0, 0.0]);
    }
}
