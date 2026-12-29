use super::{ConvolveSteps, Field, Invertible, Matrix, SemiRing};
use std::{collections::BTreeMap, marker::PhantomData};

/// Convolution on the n! lexicographically ordered permutations, with `(pq)[i] = p[q[i]]`.
/// The coefficient field must have characteristic zero or greater than n.
/// Pass n! as `len`. The Fourier blocks are (partition, weighted sum of
/// representation matrices), in decreasing lexicographic partition order.
pub struct SymmetricGroupConvolve<R> {
    _marker: PhantomData<fn() -> R>,
}

impl<R> ConvolveSteps for SymmetricGroupConvolve<R>
where
    R: Field<T: Copy + PartialEq + From<usize>, Additive: Invertible, Multiplicative: Invertible>,
{
    type T = Vec<R::T>;
    type F = Vec<(Vec<usize>, Matrix<R>)>;

    fn length(t: &Self::T) -> usize {
        t.len()
    }

    fn transform(t: Self::T, len: usize) -> Self::F {
        assert_eq!(t.len(), len);
        let levels = young_lattice(len);
        Transform::<R, false>::new(&levels).forward(t)
    }

    fn inverse_transform(f: Self::F, len: usize) -> Self::T {
        let levels = young_lattice(len);
        Transform::<R, true>::new(&levels).inverse(f, len)
    }

    fn multiply(f: &mut Self::F, g: &Self::F) {
        assert_eq!(f.len(), g.len());
        for ((_, a), (_, b)) in f.iter_mut().zip(g) {
            *a = &*a * b;
        }
    }

    fn convolve(mut a: Self::T, mut b: Self::T) -> Self::T {
        let len = a.len();
        assert_eq!(len, b.len());
        let levels = young_lattice(len);
        let mut fft = Transform::<R, false>::new(&levels);
        fft.run(&mut a);
        fft.run(&mut b);
        for s in levels.last().unwrap() {
            let range = s.offset..s.offset + s.dim * s.dim;
            let shape = (s.dim, s.dim);
            let x = Matrix::<R>::from_flat(shape, a[range.clone()].to_vec());
            let y = Matrix::<R>::from_flat(shape, b[range.clone()].to_vec());
            a[range].copy_from_slice(&(x * y).data);
        }
        Transform::<R, true>::new(&levels).run(&mut a);
        a
    }
}

struct Edge {
    index: usize,
    content: isize,
    start: usize,
}

struct Shape {
    parts: Vec<usize>,
    dim: usize,
    offset: usize,
    parents: Vec<Edge>,
    children: Vec<Edge>,
}

fn young_lattice(len: usize) -> Vec<Vec<Shape>> {
    let mut levels = vec![vec![Shape {
        parts: Vec::new(),
        dim: 1,
        offset: 0,
        parents: Vec::new(),
        children: Vec::new(),
    }]];
    let mut order = 1;
    loop {
        order *= levels.len();
        let mut next = BTreeMap::<_, Vec<_>>::new();
        let previous = levels.last_mut().unwrap();
        for (i, s) in previous.iter().enumerate() {
            for row in 0..=s.parts.len() {
                let col = s.parts.get(row).copied().unwrap_or(0);
                if row != 0 && s.parts[row - 1] == col {
                    continue;
                }
                let mut parts = s.parts.clone();
                if row == parts.len() {
                    parts.push(0);
                }
                parts[row] += 1;
                next.entry(parts)
                    .or_default()
                    .push((i, col as isize - row as isize));
            }
        }
        let mut offset = 0;
        let mut shapes = Vec::with_capacity(next.len());
        for (parts, edges) in next.into_iter().rev() {
            let mut dim = 0;
            let mut parents = Vec::with_capacity(edges.len());
            for (i, content) in edges {
                previous[i].children.push(Edge {
                    index: shapes.len(),
                    content,
                    start: dim,
                });
                parents.push(Edge {
                    index: i,
                    content,
                    start: dim,
                });
                dim += previous[i].dim;
            }
            shapes.push(Shape {
                parts,
                dim,
                offset,
                parents,
                children: Vec::new(),
            });
            offset += dim * dim;
        }
        levels.push(shapes);
        if order >= len {
            break;
        }
    }
    assert_eq!(order, len);
    levels
}

#[derive(Clone, Copy)]
struct Row<T> {
    coset: usize,
    index: usize,
    scale: T,
}

// Inducing a shape mu of size k uses k+1 cosets. Its children partition
// the same rows, so each change of basis can reuse the input positions.
struct Branch<T> {
    rows: Vec<Vec<Row<T>>>,
    mixing: Vec<T>,
}

fn branches<R, const INVERSE: bool>(levels: &[Vec<Shape>]) -> Vec<Vec<Branch<R::T>>>
where
    R: Field<T: Copy + PartialEq + From<usize>, Additive: Invertible, Multiplicative: Invertible>,
{
    let mut result = vec![vec![Branch {
        rows: vec![vec![Row {
            coset: 0,
            index: 0,
            scale: R::one(),
        }]],
        mixing: Vec::new(),
    }]];
    for k in 1..levels.len() - 1 {
        let shapes = &levels[k];
        let mut branches = Vec::with_capacity(shapes.len());
        for (mu, s) in shapes.iter().enumerate() {
            let parent_rows = |i: usize, beta: usize| {
                let edge = &s.parents[i];
                let children = &levels[k - 1][edge.index].children;
                let j = children.iter().position(|e| e.index == beta).unwrap();
                result[k - 1][edge.index].rows[j]
                    .iter()
                    .map(move |row| Row {
                        coset: row.coset + 1,
                        index: row.index + edge.start,
                        scale: row.scale,
                    })
            };
            let reciprocal = |d: isize| {
                let x = R::inv(&R::T::from(d.unsigned_abs()));
                if d < 0 { R::neg(&x) } else { x }
            };
            // The adjacent transposition on a path through mu has
            // diagonal 1/(added content - removed content). The fixing
            // coset contributes the first column of ones.
            let r = s.children.len();
            let mut matrix = Matrix::<R>::new_with((r, r), |i, j| {
                if j == 0 {
                    R::one()
                } else {
                    reciprocal(s.children[i].content - s.parents[j - 1].content)
                }
            });
            if INVERSE {
                matrix = matrix.inverse().unwrap();
            }
            let fixed = (0..s.dim).map(|index| Row {
                coset: 0,
                index,
                scale: R::one(),
            });
            let mut sources = vec![fixed.collect::<Vec<_>>()];
            for i in 0..s.parents.len() {
                sources.push(parent_rows(i, mu).collect());
            }
            let mut mixing = Vec::with_capacity(s.dim * r * r);
            for (i, _) in sources[0].iter().enumerate() {
                for (j, row) in matrix.data.iter().enumerate() {
                    for (l, a) in row.iter().enumerate() {
                        let source = if INVERSE { j } else { l };
                        mixing.push(R::mul(a, &sources[source][i].scale));
                    }
                }
            }
            let mut rows = Vec::with_capacity(r);
            for (c, source) in s.children.iter().zip(sources) {
                let mut block = Vec::with_capacity(levels[k + 1][c.index].dim);
                for b in &levels[k + 1][c.index].parents {
                    if b.index == mu {
                        block.extend(source.iter().map(|&row| Row {
                            scale: R::one(),
                            ..row
                        }));
                    } else {
                        // A different intermediate shape gives a unique
                        // diamond. Defer its scalar until the row is mixed.
                        let i = s
                            .parents
                            .iter()
                            .position(|p| p.content == b.content)
                            .unwrap();
                        let mut factor = R::add(&R::one(), &reciprocal(c.content - b.content));
                        if INVERSE {
                            factor = R::inv(&factor);
                        }
                        block.extend(parent_rows(i, b.index).map(|row| Row {
                            scale: R::mul(&row.scale, &factor),
                            ..row
                        }));
                    }
                }
                rows.push(block);
            }
            branches.push(Branch { rows, mixing });
        }
        result.push(branches);
    }
    result
}

struct Transform<'a, R, const INVERSE: bool>
where
    R: SemiRing,
{
    levels: &'a [Vec<Shape>],
    branches: Vec<Vec<Branch<R::T>>>,
    positions: Vec<usize>,
    stride: usize,
}

impl<R> Transform<'_, R, false>
where
    R: Field<T: Copy + PartialEq + From<usize>, Additive: Invertible, Multiplicative: Invertible>,
{
    fn forward(&mut self, mut data: Vec<R::T>) -> Vec<(Vec<usize>, Matrix<R>)> {
        self.run(&mut data);
        self.levels
            .last()
            .unwrap()
            .iter()
            .map(|s| {
                let rows = data[s.offset..s.offset + s.dim * s.dim]
                    .chunks_exact(s.dim)
                    .map(<[_]>::to_vec)
                    .collect();
                (s.parts.clone(), Matrix::from_vec(rows))
            })
            .collect()
    }
}

impl<R> Transform<'_, R, true>
where
    R: Field<T: Copy + PartialEq + From<usize>, Additive: Invertible, Multiplicative: Invertible>,
{
    fn inverse(&mut self, blocks: Vec<(Vec<usize>, Matrix<R>)>, len: usize) -> Vec<R::T> {
        let mut data = Vec::with_capacity(len);
        for row in blocks.into_iter().flat_map(|(_, m)| m.data) {
            data.extend(row);
        }
        assert_eq!(data.len(), len);
        self.run(&mut data);
        data
    }
}

impl<'a, R, const INVERSE: bool> Transform<'a, R, INVERSE>
where
    R: Field<T: Copy + PartialEq + From<usize>, Additive: Invertible, Multiplicative: Invertible>,
{
    fn new(levels: &'a [Vec<Shape>]) -> Self {
        Self {
            levels,
            branches: branches::<R, INVERSE>(levels),
            positions: Vec::new(),
            stride: 0,
        }
    }

    // Restrict mu to all shapes one box smaller, induce those recursively,
    // then combine paths with the same intermediate tableau.
    fn induce(&mut self, k: usize, mu: usize, width: usize, a: &mut [R::T], work: &mut [R::T]) {
        let s = &self.levels[k][mu];
        let restrict = |this: &mut Self, a: &mut [R::T], work: &mut [R::T]| {
            if k > 2 {
                for p in &s.parents {
                    this.induce(
                        k - 1,
                        p.index,
                        width,
                        &mut a[this.stride + p.start * width..],
                        work,
                    );
                }
            }
        };
        if !INVERSE {
            restrict(self, a, work);
        }
        let branch = &self.branches[k][mu];
        let r = s.children.len();
        for (j, coeff) in branch.mixing.chunks_exact(r * r).enumerate() {
            self.positions.clear();
            for (c, rows) in s.children.iter().zip(&branch.rows) {
                let row = rows[c.start + j];
                self.positions
                    .push(row.coset * self.stride + row.index * width);
            }
            let first = &a[j * width..(j + 1) * width];
            for (dst, row) in work.chunks_exact_mut(width).zip(coeff.chunks_exact(r)) {
                if INVERSE {
                    dst.fill(R::zero());
                    R::add_scaled_assign(dst, first, &row[0]);
                } else {
                    dst.copy_from_slice(first);
                }
                for (&pos, factor) in self.positions[1..].iter().zip(&row[1..]) {
                    R::add_scaled_assign(dst, &a[pos..pos + width], factor);
                }
            }
            for (&pos, row) in self.positions.iter().zip(work.chunks_exact(width)) {
                a[pos..pos + width].copy_from_slice(row);
            }
        }
        if INVERSE {
            restrict(self, a, work);
        }
    }

    fn stage(&mut self, m: usize, w: usize, input: &mut [R::T], output: &mut [R::T]) {
        let stride = (1..m).product::<usize>() * w;
        self.stride = stride;
        let shapes = &self.levels[m - 1];
        let scatter = |this: &Self, src: &[R::T], dst: &mut [R::T]| {
            for (s, branch) in shapes.iter().zip(&this.branches[m - 1]) {
                let width = s.dim * w;
                for (c, rows) in s.children.iter().zip(&branch.rows) {
                    let next = &this.levels[m][c.index];
                    for (j, row) in rows.iter().enumerate() {
                        let from = s.offset * w + row.coset * stride + row.index * width;
                        let to = (next.offset + j * next.dim + c.start) * w;
                        let (a, b) = if INVERSE { (to, from) } else { (from, to) };
                        let values = &src[a..a + width];
                        let out = &mut dst[b..b + width];
                        if R::is_one(&row.scale) {
                            out.copy_from_slice(values);
                        } else {
                            out.fill(R::zero());
                            R::add_scaled_assign(out, values, &row.scale);
                        }
                    }
                }
            }
        };
        // Conjugating by reversal makes the cosets fixing the first image
        // contiguous. All S_2 butterflies use the last two cosets.
        let half = if INVERSE {
            R::inv(&R::T::from(2))
        } else {
            R::one()
        };
        let pair = |a: &mut [R::T]| {
            let (x, y) = a[(m - 2) * stride..].split_at_mut(stride);
            for (x, y) in x.iter_mut().zip(y) {
                if INVERSE {
                    let u = R::mul(&R::add(x, y), &half);
                    *y = R::sub(x, &u);
                    *x = u;
                } else {
                    (*x, *y) = (R::add(x, y), R::sub(x, y));
                }
            }
        };
        for (src, dst) in input
            .chunks_exact_mut(m * stride)
            .zip(output.chunks_exact_mut(m * stride))
        {
            let (a, work) = if INVERSE {
                scatter(self, src, dst);
                (dst, src)
            } else {
                pair(src);
                (src, dst)
            };
            if m > 2 {
                for (i, s) in shapes.iter().enumerate() {
                    self.induce(m - 1, i, s.dim * w, &mut a[s.offset * w..], work);
                }
            }
            if INVERSE {
                pair(a);
            } else {
                scatter(self, a, work);
            }
        }
    }

    fn run(&mut self, data: &mut Vec<R::T>) {
        let n = self.levels.len() - 1;
        if n < 2 {
            return;
        }
        let mut scratch = vec![R::zero(); data.len()];
        // Batch prefixes of length two as adjacent columns for the short rows.
        let split = n - 2;
        let size = (1..=split).product::<usize>();
        let batch = data.len() / size;
        let transpose = |a: &[R::T], b: &mut [R::T], width: usize| {
            let height = a.len() / width;
            for (i, row) in a.chunks_exact(width).enumerate() {
                for (x, col) in row.iter().zip(b.chunks_exact_mut(height)) {
                    col[i] = *x;
                }
            }
        };
        let (first, last) = if INVERSE { (split, 2) } else { (2, split) };
        for step in 2..=n {
            let m = if INVERSE { n + 2 - step } else { step };
            let w = if m <= split { batch } else { 1 };
            if w > 1 && m == first {
                transpose(data, &mut scratch, size);
                std::mem::swap(data, &mut scratch);
            }
            self.stage(m, w, data, &mut scratch);
            std::mem::swap(data, &mut scratch);
            if w > 1 && m == last {
                transpose(data, &mut scratch, batch);
                std::mem::swap(data, &mut scratch);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        algebra::AddMulOperation,
        algorithm::SliceCombinationsExt,
        num::{One, Zero, mint_basic::MInt998244353 as M},
        rand,
        tools::Xorshift,
    };

    type C = SymmetricGroupConvolve<AddMulOperation<M>>;

    #[test]
    fn test_symmetric_group_convolve() {
        let mut rng = Xorshift::default();
        for n in 1..=6 {
            let mut p: Vec<_> = (0..n).collect();
            let mut perms = vec![p.clone()];
            while p.next_permutation() {
                perms.push(p.clone());
            }
            let len = perms.len();
            rand!(rng, mut a: [..; len], mut b: [..; len]);
            a[0] = -M::one();
            b[len - 1] = M::one();
            if len > 1 {
                a[1] = M::zero();
            }
            let mut expected = vec![M::zero(); len];
            let mut product = vec![0; n];
            for (p, &x) in perms.iter().zip(&a) {
                for (q, &y) in perms.iter().zip(&b) {
                    for (r, &j) in product.iter_mut().zip(q) {
                        *r = p[j];
                    }
                    expected[perms.binary_search(&product).unwrap()] += x * y;
                }
            }
            assert_eq!(C::convolve(a, b), expected);
        }
    }

    #[test]
    fn test_fourier_blocks() {
        let mut rng = Xorshift::default();
        for n in 1..=9 {
            let len = (1..=n).product();
            rand!(rng, mut a: [..; len]);
            a[0] = M::zero();
            let mut p: Vec<_> = (0..n).collect();
            let mut trace = M::zero();
            for &x in &a {
                let fixed = p.iter().enumerate().filter(|&(i, &j)| i == j).count();
                trace += x * (M::from(fixed) - M::one());
                p.next_permutation();
            }
            let f = C::transform(a.clone(), len);
            assert!(f.windows(2).all(|pair| pair[0].0 > pair[1].0));
            assert_eq!(f[0].0, [n]);
            assert_eq!(f[0].1[0][0], a.iter().copied().sum::<M>());
            if n > 1 {
                let (shape, block) = &f[1];
                assert_eq!(shape, &[n - 1, 1]);
                assert_eq!(block.shape, (n - 1, n - 1));
                assert_eq!((0..n - 1).map(|i| block[i][i]).sum::<M>(), trace);
            }
            assert_eq!(C::inverse_transform(f, len), a);
        }
    }
}
