pub trait ConvolveSteps {
    /// Whether transform multiplication computes modulo x^n - 1 in the coefficient ring.
    const CYCLIC: bool = false;

    type T;
    type F;
    fn length(t: &Self::T) -> usize;
    fn transform(t: Self::T, len: usize) -> Self::F;
    fn inverse_transform(f: Self::F, len: usize) -> Self::T;
    /// Recover coefficients in `half..end` from a transform of length `2 * half`.
    fn inverse_transform_high(f: Self::F, half: usize, end: usize) -> Self::T
    where
        Self::T: IntoIterator + FromIterator<<Self::T as IntoIterator>::Item>,
    {
        Self::inverse_transform(f, end)
            .into_iter()
            .skip(half)
            .collect()
    }
    fn multiply(f: &mut Self::F, g: &Self::F);
    /// Recover an empty coefficient buffer from a discarded transform.
    fn recycle(_f: Self::F) -> Self::T
    where
        Self::T: Default,
    {
        Self::T::default()
    }
    /// Return both the transform and the coefficients of the square at this length.
    fn transform_and_square(t: Self::T, len: usize, _scratch: Self::T) -> (Self::F, Self::T)
    where
        Self::T: Clone,
    {
        (Self::transform(t.clone(), len), Self::square(t, len))
    }
    fn square(t: Self::T, len: usize) -> Self::T
    where
        Self::T: Clone,
    {
        let mut f = Self::transform(t.clone(), len);
        let g = Self::transform(t, len);
        Self::multiply(&mut f, &g);
        Self::inverse_transform(f, len)
    }
    fn convolve(a: Self::T, b: Self::T) -> Self::T {
        let len = (Self::length(&a) + Self::length(&b)).saturating_sub(1);
        let mut a = Self::transform(a, len);
        let b = Self::transform(b, len);
        Self::multiply(&mut a, &b);
        Self::inverse_transform(a, len)
    }
    /// Like `convolve`, allowing small products to borrow both inputs.
    fn convolve_ref(a: &Self::T, b: &Self::T) -> Self::T
    where
        Self::T: Clone,
    {
        Self::convolve(a.clone(), b.clone())
    }

    /// Maximum length for a cyclic product without splitting the inputs.
    const MAX_CYCLIC_LEN: usize = usize::MAX;

    /// Zero disables the interleaved operations below. Otherwise implement all
    /// three for every power-of-two width from one through this limit.
    fn max_interleaved_width() -> usize {
        0
    }

    /// Transform coefficient-major lanes of power-of-two length in place.
    /// At width one, the spectrum may consist of polynomial residues.
    fn transform_interleaved(
        _a: &mut [<Self::T as IntoIterator>::Item],
        _width: usize,
        _inverse: bool,
    ) where
        Self::T: IntoIterator,
    {
        unreachable!()
    }

    /// Like `transform_interleaved`, with x^n = -1 and 2n within `MAX_CYCLIC_LEN`.
    fn transform_interleaved_negacyclic(
        _a: &mut [<Self::T as IntoIterator>::Item],
        _width: usize,
        _inverse: bool,
    ) where
        Self::T: IntoIterator,
    {
        unreachable!()
    }

    /// Multiplies spectra at the supported interleaving width.
    fn multiply_interleaved(
        _f: &mut [<Self::T as IntoIterator>::Item],
        _g: &[<Self::T as IntoIterator>::Item],
        _width: usize,
    ) where
        Self::T: IntoIterator,
    {
        unreachable!()
    }

    /// A degree-sized window of 1/q starting at `start`, when transforms
    /// can be reused across halvings. `invert` computes a prefix of 1/q.
    fn inverse_window(
        _q: &Self::T,
        _start: usize,
        _invert: impl FnOnce(Self::T, usize) -> Self::T,
    ) -> Option<Self::T> {
        None
    }
}
