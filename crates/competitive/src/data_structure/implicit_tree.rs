use super::binary_search_tree::{BstDataMutRef, BstRoot, BstSpec, node::WithNoParent};

#[allow(dead_code)] // The shared snippet is also checked without either tree.
pub fn iter<'a, S, D>(
    root: &'a mut Option<BstRoot<S>>,
    len: usize,
) -> impl DoubleEndedIterator<Item = &'a D>
where
    D: 'a,
    S: BstSpec<Data = D, Parent = WithNoParent<D>>,
{
    let mut values = Vec::with_capacity(len);
    let mut stack = Vec::new();
    let mut cur = root.as_ref().map(|root| root.node);
    loop {
        while let Some(node) = cur {
            // SAFETY: root keeps every node alive. Propagation touches only
            // the current subtree, before any data in it is borrowed.
            S::top_down(unsafe { BstDataMutRef::new_unchecked(node) });
            let node = unsafe { node.as_ref() };
            stack.push((&node.data, node.child[1]));
            cur = node.child[0];
        }
        let Some((data, right)) = stack.pop() else {
            break;
        };
        values.push(data);
        cur = right;
    }
    values.into_iter()
}
