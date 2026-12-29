use super::{HeavyLightDecomposition, ReRooting};

impl<T> ReRooting<T> {
    /// The component rooted at `v` when the tree is rooted at `root`.
    /// Build `hld` and the rerooting from the same rooted tree.
    pub fn subtree(&self, hld: &HeavyLightDecomposition, v: usize, root: usize) -> &T {
        if v == root {
            self.all(v)
        } else if hld.is_ancestor(v, root) {
            self.sides(hld.jump(v, root, 1).unwrap()).1
        } else {
            self.sides(v).0
        }
    }
}
