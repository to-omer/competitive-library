use super::{Ccwable, Complex};

/// Face 0 is the exterior. Half-edges 2i and 2i+1 traverse edge i forwards and backwards.
pub struct PlanarFaces {
    pub vertices: Vec<Vec<usize>>,
    pub half_edges: Vec<Vec<usize>>,
    pub left: Vec<usize>,
}

impl PlanarFaces {
    /// Connected straight-line embedding without crossings or overlapping edges.
    pub fn new<T>(ps: &[Complex<T>], edges: &[(usize, usize)]) -> Self
    where
        T: Ccwable + Ord,
    {
        let mut adj = vec![vec![]; ps.len()];
        for (i, &(a, b)) in edges.iter().enumerate() {
            adj[a].push((ps[b] - ps[a], 2 * i));
            adj[b].push((ps[a] - ps[b], 2 * i + 1));
        }
        let mut next = vec![0; 2 * edges.len()];
        for list in &mut adj {
            list.sort_unstable_by(|a, b| a.0.cmp_by_arg(b.0));
            for (&(_, a), &(_, b)) in list.iter().zip(list.iter().cycle().skip(1)) {
                next[b ^ 1] = a;
            }
        }
        let mut left = vec![usize::MAX; next.len()];
        let mut vertices = Vec::new();
        let mut half_edges = Vec::new();
        if edges.is_empty() {
            vertices.push((0..ps.len()).collect());
            half_edges.push(vec![]);
        } else {
            let first = (0..ps.len()).min_by_key(|&i| ps[i]).unwrap();
            let exterior = adj[first][0].1 ^ 1;
            for start in std::iter::once(exterior).chain(0..next.len()) {
                if left[start] != usize::MAX {
                    continue;
                }
                let mut e = start;
                let mut boundary = Vec::new();
                let mut face = Vec::new();
                loop {
                    let (u, v) = edges[e / 2];
                    face.push(if e % 2 == 0 { u } else { v });
                    boundary.push(e);
                    left[e] = vertices.len();
                    e = next[e];
                    if e == start {
                        break;
                    }
                }
                vertices.push(face);
                half_edges.push(boundary);
            }
        }
        Self {
            vertices,
            half_edges,
            left,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Polygon;

    type P = Complex<i64>;

    #[test]
    fn test_faces() {
        let mut rng = crate::tools::Xorshift::default();
        for n in 1..=64 {
            let ps: Vec<_> = (0..=n).flat_map(|x| [P::new(x, 0), P::new(x, 2)]).collect();
            let mut edges: Vec<_> = (0..=n as usize).map(|i| (2 * i, 2 * i + 1)).collect();
            edges.extend((0..2 * n as usize).map(|i| (i, i + 2)));
            rng.shuffle(&mut edges);
            for e in &mut edges {
                if rng.rand(2) != 0 {
                    *e = (e.1, e.0);
                }
            }
            let f = PlanarFaces::new(&ps, &edges);
            assert_eq!(f.vertices.len(), n as usize + 1);
            for (i, face) in f.vertices.iter().enumerate() {
                let points: Vec<_> = face.iter().map(|&j| ps[j]).collect();
                assert_eq!(
                    Polygon(&points).twice_signed_area(),
                    if i == 0 { -4 * n } else { 4 }
                );
                for (j, &e) in f.half_edges[i].iter().enumerate() {
                    assert_eq!(f.left[e], i);
                    let (a, b) = edges[e / 2];
                    assert_eq!(
                        (face[j], face[(j + 1) % face.len()]),
                        if e % 2 == 0 { (a, b) } else { (b, a) }
                    );
                }
            }
        }
    }
}
