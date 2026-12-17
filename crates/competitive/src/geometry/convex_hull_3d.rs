use super::{Point3D, Signed, Xorshift};

/// Original vertex indices and outward-oriented polygonal faces.
#[derive(Clone, Debug)]
pub struct ConvexHull3D {
    pub vertices: Vec<usize>,
    pub faces: Vec<Vec<usize>>,
}

struct HullFace {
    ids: [usize; 3],
    adjacent: [(usize, usize); 3],
    outside: Vec<usize>,
    active: bool,
}

impl ConvexHull3D {
    /// Randomized incremental hull. Returns None for coplanar input.
    /// Products of three coordinate differences and their sums must fit in T.
    pub fn from_points<T>(ps: &[Point3D<T>]) -> Option<Self>
    where
        T: Signed,
    {
        let n = ps.len();
        if n < 4 {
            return None;
        }
        let mut order: Vec<_> = (0..n).collect();
        Xorshift::new().shuffle(&mut order);
        let mut points: Vec<_> = order.iter().map(|&i| ps[i]).collect();
        let origin = points[0];
        for i in 1..4 {
            let j = (i..n).find(|&j| {
                let d = points[j] - origin;
                match i {
                    1 => points[j] != origin,
                    2 => (points[1] - origin).cross(d) != Point3D::default(),
                    _ => (points[1] - origin).cross(points[2] - origin).dot(d) != T::zero(),
                }
            })?;
            points.swap(i, j);
            order.swap(i, j);
        }
        let points = points.as_slice();
        let plane = |[a, b, c]: [usize; 3]| {
            let u = points[a];
            let normal = (points[b] - u).cross(points[c] - u);
            move |i: usize| normal.dot(points[i] - u)
        };
        let mut faces = Vec::new();
        let mut visible = vec![Vec::new(); n];
        let mut label = vec![0; n];
        let mut seen = vec![usize::MAX; n];
        let mut triangle = [0, 1, 2];
        if plane(triangle)(3) < T::zero() {
            triangle.swap(1, 2);
        }
        for _ in 0..2 {
            faces.push(HullFace {
                ids: triangle,
                adjacent: [
                    (1 - faces.len(), 2),
                    (1 - faces.len(), 1),
                    (1 - faces.len(), 0),
                ],
                outside: Vec::new(),
                active: true,
            });
            triangle.swap(1, 2);
        }
        let side = plane(triangle);
        for (i, conflicts) in visible.iter_mut().enumerate().skip(3) {
            let j = usize::from(side(i) < T::zero());
            faces[j].outside.push(i);
            conflicts.push(j);
        }
        for i in 3..n {
            let mut removed = std::mem::take(&mut visible[i]);
            removed.retain(|&j| std::mem::take(&mut faces[j].active));
            let first = faces.len();
            for &j in &removed {
                for (e, (k, h)) in faces[j].adjacent.into_iter().enumerate() {
                    if !faces[k].active {
                        continue;
                    }
                    let a = faces[j].ids[e];
                    let b = faces[j].ids[(e + 1) % 3];
                    let ids = [a, b, i];
                    let idx = faces.len();
                    label[a] = idx;
                    let mut outside = Vec::new();
                    let side = plane(ids);
                    // A new face can see only points seen by an incident old face.
                    for &v in faces[j].outside.iter().chain(&faces[k].outside) {
                        if v > i && seen[v] != idx {
                            seen[v] = idx;
                            if side(v) > T::zero() {
                                outside.push(v);
                                visible[v].push(idx);
                            }
                        }
                    }
                    faces[k].adjacent[h] = (idx, 0);
                    faces.push(HullFace {
                        ids,
                        adjacent: [(k, h), (0, 0), (0, 0)],
                        outside,
                        active: true,
                    });
                }
            }
            for j in first..faces.len() {
                let k = label[faces[j].ids[1]];
                faces[j].adjacent[1] = (k, 2);
                faces[k].adjacent[2] = (j, 1);
            }
            for j in removed {
                faces[j].outside = Vec::new();
            }
        }
        let mut polygons = Vec::new();
        let mut vertices = Vec::new();
        let mut stack = Vec::new();
        for j in 0..faces.len() {
            if !std::mem::take(&mut faces[j].active) {
                continue;
            }
            let side = plane(faces[j].ids);
            stack.push(j);
            let mut start = 0;
            while let Some(k) = stack.pop() {
                for (e, (v, h)) in faces[k].adjacent.into_iter().enumerate() {
                    if side(faces[v].ids[(h + 2) % 3]) == T::zero() {
                        if std::mem::take(&mut faces[v].active) {
                            stack.push(v);
                        }
                    } else {
                        start = faces[k].ids[e];
                        label[start] = faces[k].ids[(e + 1) % 3];
                    }
                }
            }
            let mut polygon = Vec::new();
            let mut a = start;
            loop {
                let b = label[a];
                if (points[b] - points[a]).cross(points[label[b]] - points[b]) != Point3D::default()
                {
                    polygon.push(order[b]);
                }
                a = b;
                if a == start {
                    break;
                }
            }
            vertices.extend_from_slice(&polygon);
            polygons.push(polygon);
        }
        vertices.sort_unstable();
        vertices.dedup();
        Some(Self {
            vertices,
            faces: polygons,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn test_supporting_faces() {
        let mut rng = Xorshift::default();
        for n in 0..=21 {
            for m in [2, 3, 9, 100] {
                for _ in 0..20 {
                    let mut coord = || i64::MAX - rng.rand(m) as i64;
                    let ps: Vec<_> = (0..n)
                        .map(|_| Point3D::new(coord(), coord(), coord()))
                        .collect();
                    let support = |a: usize, b: usize, c: usize| {
                        let u = ps[a];
                        let normal = (ps[b] - u)
                            .map(i128::from)
                            .cross((ps[c] - u).map(i128::from));
                        let mut pos = false;
                        let mut neg = false;
                        let mut mask = 0u32;
                        for (i, &p) in ps.iter().enumerate() {
                            let d = normal.dot((p - u).map(i128::from));
                            pos |= d > 0;
                            neg |= d < 0;
                            if d == 0 {
                                mask |= 1 << i;
                            }
                        }
                        (pos != neg).then_some((mask, neg))
                    };
                    let mut expected = BTreeSet::new();
                    for a in 0..n {
                        for b in 0..a {
                            for c in 0..b {
                                if let Some((mask, _)) = support(a, b, c) {
                                    expected.insert(mask);
                                }
                            }
                        }
                    }
                    let Some(h) = ConvexHull3D::from_points(&ps) else {
                        assert!(expected.is_empty());
                        continue;
                    };
                    let mut edges = BTreeSet::new();
                    let mut vertices = BTreeSet::new();
                    for face in &h.faces {
                        let (mask, neg) = support(face[0], face[1], face[2]).unwrap();
                        assert!(neg && expected.remove(&mask));
                        for i in 0..face.len() {
                            let a = face[i];
                            let b = face[(i + 1) % face.len()];
                            let c = face[(i + 2) % face.len()];
                            assert_eq!(support(a, b, c), Some((mask, true)));
                            assert!(edges.insert((a, b)));
                            vertices.insert(a);
                        }
                    }
                    assert!(expected.is_empty());
                    assert!(edges.iter().all(|&(a, b)| edges.contains(&(b, a))));
                    assert_eq!(h.vertices, vertices.into_iter().collect::<Vec<_>>());
                    assert_eq!(h.vertices.len() + h.faces.len(), 2 + edges.len() / 2);
                }
            }
        }
    }

    #[test]
    fn cube_and_plane() {
        let mut rng = Xorshift::default();
        for size in 1..=9i32 {
            let mut ps: Vec<_> = (0..=size)
                .flat_map(|x| (0..=size).map(move |y| Point3D::new(x, y, x + y)))
                .collect();
            assert!(ConvexHull3D::from_points(&ps).is_none());
            for z in 1..=size {
                ps.extend(
                    (0..=size).flat_map(|x| (0..=size).map(move |y| Point3D::new(x, y, x + y + z))),
                );
            }
            ps.extend_from_within(..=size as usize);
            rng.shuffle(&mut ps);
            let hull = ConvexHull3D::from_points(&ps).unwrap();
            assert_eq!(hull.vertices.len(), 8);
            assert_eq!(hull.faces.len(), 6);
            assert!(hull.faces.iter().all(|f| f.len() == 4));
            for i in hull.vertices {
                let p = ps[i];
                assert!(
                    [p.x, p.y, p.z - p.x - p.y]
                        .into_iter()
                        .all(|v| v == 0 || v == size)
                );
            }
        }
    }
}
