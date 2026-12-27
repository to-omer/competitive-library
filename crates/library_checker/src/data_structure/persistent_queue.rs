use competitive::data_structure::PersistentQueue;
use competitive::prelude::*;

#[verify::library_checker("persistent_queue", include("PersistentQueue"), huge_pages)]
pub fn persistent_queue(reader: impl Read, writer: impl Write) {
    prepare_io!(reader, writer);
    sc!(q);
    let mut queue = PersistentQueue::with_capacity(q);
    let mut versions = Vec::with_capacity(q + 1);
    versions.push(queue.base());
    for _ in 0..q {
        sc!(t: BoundedInt<usize, 1>, k: BoundedInt<i32, 499_998>);
        let version = versions[(k + 1) as usize];
        let next = if t == 0 {
            sc!(x: u32);
            queue.push(version, x)
        } else {
            let (value, next) = queue.pop(version).unwrap();
            pp!(value);
            next
        };
        versions.push(next);
    }
}
