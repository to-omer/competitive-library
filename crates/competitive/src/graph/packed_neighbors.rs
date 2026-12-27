use super::advise_huge_pages;

// One-based vertices, zero padding. A link above n replaces the tail of a triple.
#[derive(Clone, Copy, Default)]
pub struct PackedNeighbors([u32; 3]);

impl PackedNeighbors {
    pub fn push(&mut self, v: usize, n: usize, overflow: &mut Vec<Self>) {
        let [a, b, c] = self.0;
        self.0 = if c == 0 {
            [v as u32 + 1, a, b]
        } else {
            overflow.push(*self);
            [v as u32 + 1, (n + overflow.len()) as u32, 0]
        };
    }

    pub fn next(&mut self, n: usize, overflow: &[Self]) -> Option<u32> {
        let [a, b, c] = self.0;
        if a == 0 {
            return None;
        }
        *self = if b as usize <= n {
            Self([b, c, 0])
        } else {
            overflow[b as usize - n - 1]
        };
        Some(a)
    }
}

// Rows are chains of fixed-size blocks. The first word links to
// the previous block's end. A zero end denotes an empty list.
pub struct NeighborBlocks {
    data: Vec<u32>,
    used: usize,
}

impl NeighborBlocks {
    const WIDTH: usize = 16;

    pub fn new(n: usize, entries: usize) -> Self {
        // At most one partially filled block per vertex.
        let mut data = vec![0; (n + entries / (Self::WIDTH - 1)) * Self::WIDTH];
        advise_huge_pages(&mut data);
        Self { data, used: 0 }
    }

    pub fn push(&mut self, end: &mut u32, v: u32) {
        if (*end as usize).is_multiple_of(Self::WIDTH) {
            if self.used == self.data.len() {
                self.data.resize(self.used + Self::WIDTH, 0);
            }
            self.data[self.used] = *end;
            *end = self.used as u32 + 1;
            self.used += Self::WIDTH;
        }
        self.data[*end as usize] = v;
        *end += 1;
    }

    pub fn block(&self, end: &mut u32) -> &[u32] {
        let r = *end as usize;
        let l = (r - 1) & !(Self::WIDTH - 1);
        *end = self.data[l];
        &self.data[l + 1..r]
    }

    pub fn next(&self, end: &mut u32) -> Option<u32> {
        if *end == 0 {
            return None;
        }
        *end -= 1;
        let i = *end as usize;
        if i % Self::WIDTH == 1 {
            *end = self.data[i - 1];
        }
        Some(self.data[i])
    }
}
