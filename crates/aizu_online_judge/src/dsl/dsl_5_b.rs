use competitive::prelude::*;

#[verify::aizu_online_judge("DSL_5_B")]
pub fn dsl_5_b(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(n, xyxy: [(BoundedInt<usize, 999>, BoundedInt<usize, 999>, BoundedInt<usize, 1_000>, BoundedInt<usize, 1_000>); iter n]);
    let mut acc = vec![vec![0; 1001]; 1001];
    for (x1, y1, x2, y2) in xyxy {
        acc[x1][y1] += 1;
        acc[x2][y1] -= 1;
        acc[x1][y2] -= 1;
        acc[x2][y2] += 1;
    }
    for a in acc.iter_mut() {
        for j in 0..1000 {
            a[j + 1] += a[j];
        }
    }
    for i in 0..1000 {
        let [a, b] = acc.get_disjoint_mut([i + 1, i]).unwrap();
        for (a, b) in a.iter_mut().zip(b) {
            *a += *b;
        }
    }
    pp!(acc
        .into_iter()
        .map(|acc| acc.into_iter().max().unwrap_or_default())
        .max()
        .unwrap_or_default());
}
