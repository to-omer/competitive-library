/// A leaf-oriented AVL tree with a relaxed height bound.
/// An edge is twice the node index plus a bit indicating reversed traversal.
/// Joining two trees reuses a detached branch.
pub trait AvlRope {
    const BALANCE: u32;

    fn height(&self, edge: u32) -> u32;
    fn children(&mut self, edge: u32) -> [u32; 2];
    fn branch(&mut self, id: u32, left: u32, right: u32) -> u32;

    fn join(&mut self, id: u32, left: u32, right: u32) -> u32 {
        if self.height(left) > self.height(right) + Self::BALANCE {
            let [a, b] = self.children(left);
            let tail = self.join(id, b, right);
            return self.balance(left >> 1, a, tail);
        }
        if self.height(right) > self.height(left) + Self::BALANCE {
            let [a, b] = self.children(right);
            let head = self.join(id, left, a);
            return self.balance(right >> 1, head, b);
        }
        self.branch(id, left, right)
    }

    /// The height difference may exceed the limit by at most one.
    fn balance(&mut self, id: u32, left: u32, right: u32) -> u32 {
        if self.height(left) > self.height(right) + Self::BALANCE {
            let [a, b] = self.children(left);
            if self.height(a) >= self.height(b) {
                let tail = self.branch(id, b, right);
                return self.branch(left >> 1, a, tail);
            }
            let [c, d] = self.children(b);
            let head = self.branch(left >> 1, a, c);
            let tail = self.branch(id, d, right);
            return self.branch(b >> 1, head, tail);
        }
        if self.height(right) > self.height(left) + Self::BALANCE {
            let [a, b] = self.children(right);
            if self.height(b) >= self.height(a) {
                let head = self.branch(id, left, a);
                return self.branch(right >> 1, head, b);
            }
            let [c, d] = self.children(a);
            let head = self.branch(id, left, c);
            let tail = self.branch(right >> 1, d, b);
            return self.branch(a >> 1, head, tail);
        }
        self.branch(id, left, right)
    }
}
