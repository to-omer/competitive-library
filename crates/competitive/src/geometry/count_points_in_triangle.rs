use super::{Complex, Zero};
use std::ops::{Mul, Sub};

/// Strict interior queries on triples of vertices, with multiplicity.
pub struct TrianglePointCounter<T> {
    vertices: Vec<Complex<T>>,
    edges: Vec<isize>,
    at: Vec<isize>,
}

impl<T> TrianglePointCounter<T>
where
    T: Copy + Ord + Zero + Sub<Output = T> + Mul<Output = T>,
{
    pub fn new(vertices: Vec<Complex<T>>, mut points: Vec<Complex<T>>) -> Self {
        let n = vertices.len();
        points.sort_unstable();
        let ranks: Vec<_> = vertices
            .iter()
            .map(|a| points.partition_point(|p| p < a))
            .collect();
        let at = vertices
            .iter()
            .zip(&ranks)
            .map(|(a, &i)| points[i..].partition_point(|p| p == a) as isize)
            .collect();
        let mut edges = vec![0; n * n];
        for (i, &a) in vertices.iter().enumerate() {
            for (j, &b) in vertices.iter().enumerate() {
                if ranks[i] >= ranks[j] {
                    continue;
                }
                let u = b - a;
                let (mut above, mut on) = (0, 0);
                for &p in &points[ranks[i]..ranks[j]] {
                    let det = u.cross(p - a);
                    above += isize::from(det > T::zero());
                    on += isize::from(det == T::zero());
                }
                edges[i * n + j] = above;
                edges[j * n + i] = -above - on;
            }
        }
        Self {
            vertices,
            edges,
            at,
        }
    }

    pub fn count(&self, i: usize, mut j: usize, mut k: usize) -> usize {
        let v = &self.vertices;
        let n = v.len();
        let d = (v[j] - v[i]).cross(v[k] - v[i]);
        if d == T::zero() {
            return 0;
        }
        if d < T::zero() {
            std::mem::swap(&mut j, &mut k);
        }
        // The two half-open edge spans both include the lexicographically first vertex.
        let first = if v[i] < v[j] && v[i] < v[k] {
            i
        } else if v[j] < v[k] {
            j
        } else {
            k
        };
        (self.edges[i * n + j] + self.edges[j * n + k] + self.edges[k * n + i] + self.at[first])
            as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::testutil::integer_cases;

    #[test]
    fn strict_interior() {
        for start in integer_cases(i8::MIN..=i8::MAX - 5) {
            let p = |x: i8, y: i8| Complex::new(start + x, start + y);
            let mut vertices: Vec<_> = (0..=3)
                .flat_map(|x| (0..=3).map(move |y| p(x, y)))
                .collect();
            vertices.push(vertices[0]);
            let ps: Vec<_> = vertices
                .iter()
                .copied()
                .chain([p(1, 1), p(1, 1), p(5, 5)])
                .collect();
            let n = vertices.len();
            let table = TrianglePointCounter::new(vertices.clone(), ps.clone());
            for i in 0..n {
                for j in 0..n {
                    for k in 0..n {
                        let [a, b, c] = [i, j, k].map(|l| vertices[l].map(i128::from));
                        let expected = ps
                            .iter()
                            .filter(|p| {
                                let p = p.map(i128::from);
                                let side =
                                    |(a, b): (Complex<i128>, Complex<i128>)| (b - a).cross(p - a);
                                let signs = [(a, b), (b, c), (c, a)].map(side);
                                signs.iter().all(|&s| s > 0) || signs.iter().all(|&s| s < 0)
                            })
                            .count();
                        assert_eq!(table.count(i, j, k), expected);
                    }
                }
            }
        }
    }
}
