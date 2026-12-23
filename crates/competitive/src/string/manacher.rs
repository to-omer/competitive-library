/// Entry i + j is the maximum length of a palindrome centered at (i + j) / 2.
pub fn manacher<T>(s: &[T]) -> Vec<u32>
where
    T: Eq,
{
    let n = (2 * s.len()).saturating_sub(1);
    let mut lengths = Vec::with_capacity(n);
    let (mut i, mut len) = (0, 1);
    while i < n {
        while len <= i && i + len < n && s[(i - len) / 2] == s[(i + len).div_ceil(2)] {
            len += 2;
        }
        lengths.push(len as u32);
        let mut k = 1;
        while k < len {
            let mirror = lengths[i - k] as usize;
            if mirror == len - k {
                break;
            }
            lengths.push(mirror.min(len - k) as u32);
            k += 1;
        }
        i += k;
        len = if len == 0 { 1 } else { len - k };
    }
    lengths
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::{
        Xorshift,
        testutil::{exhaustive_sequences, sequence_cases},
    };

    #[test]
    fn test_manacher() {
        let mut rng = Xorshift::default();
        for s in
            exhaustive_sequences(0..3, 0..=10).chain(sequence_cases(&mut rng, 0..=u8::MAX, 0..=192))
        {
            let mut expected = vec![0; (s.len() * 2).saturating_sub(1)];
            for i in 0..s.len() {
                for j in i..s.len() {
                    let t = &s[i..=j];
                    if t.iter().eq(t.iter().rev()) {
                        expected[i + j] = expected[i + j].max(t.len() as u32);
                    }
                }
            }
            assert_eq!(manacher(&s), expected);
        }
    }
}
