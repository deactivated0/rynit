const ABSENT: u16 = u16::MAX;

/// A min-heap with one slot per unit and no per-deadline tree-node allocation.
///
/// The compiled graph is capped below `u16::MAX` units, so heap positions fit
/// in two bytes. Callers keep the authoritative deadline in the unit state;
/// this index only makes replacement and cancellation logarithmic.
pub(super) struct DeadlineQueue {
    heap: Vec<(u64, usize)>,
    positions: Vec<u16>,
}

impl DeadlineQueue {
    pub(super) fn new(unit_count: usize) -> Self {
        Self {
            heap: Vec::new(),
            positions: vec![ABSENT; unit_count],
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.heap.is_empty()
    }

    pub(super) fn peek(&self) -> Option<(u64, usize)> {
        self.heap.first().copied()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (u64, usize)> + '_ {
        self.heap.iter().copied()
    }

    pub(super) fn clear(&mut self) {
        self.heap.clear();
        self.positions.fill(ABSENT);
    }

    pub(super) fn reset(&mut self, unit_count: usize) {
        self.clear();
        self.positions.resize(unit_count, ABSENT);
    }

    pub(super) fn insert(&mut self, at: u64, id: usize) -> bool {
        let Some(position) = self.positions.get(id).copied() else {
            return false;
        };
        if position == ABSENT {
            let Ok(position) = u16::try_from(self.heap.len()) else {
                return false;
            };
            self.heap.push((at, id));
            self.positions[id] = position;
            self.sift_up(usize::from(position));
        } else {
            let position = usize::from(position);
            // The ID is unchanged, so only the deadline decides which side
            // of the heap can become unordered.
            let previous = self.heap[position].0;
            self.heap[position].0 = at;
            match at.cmp(&previous) {
                std::cmp::Ordering::Less => {
                    self.sift_up(position);
                }
                std::cmp::Ordering::Greater => self.sift_down(position),
                std::cmp::Ordering::Equal => {}
            }
        }
        true
    }

    pub(super) fn remove(&mut self, id: usize) -> Option<u64> {
        let position = usize::from(*self.positions.get(id)?);
        if position == usize::from(ABSENT) {
            return None;
        }
        let removed = *self.heap.get(position)?;
        let last = self.heap.pop()?;
        self.positions[id] = ABSENT;
        if position < self.heap.len() {
            self.heap[position] = last;
            self.positions[last.1] = position as u16;
            // A replacement smaller than its parent can only violate the
            // upward edge; otherwise only its children can be out of order.
            if position > 0 && self.heap[position] < self.heap[(position - 1) / 2] {
                self.sift_up(position);
            } else {
                self.sift_down(position);
            }
        }
        Some(removed.0)
    }

    pub(super) fn pop_first(&mut self) -> Option<(u64, usize)> {
        let (at, id) = self.peek()?;
        self.remove(id)?;
        Some((at, id))
    }

    fn swap(&mut self, left: usize, right: usize) {
        self.heap.swap(left, right);
        self.positions[self.heap[left].1] = left as u16;
        self.positions[self.heap[right].1] = right as u16;
    }

    fn sift_up(&mut self, mut position: usize) -> usize {
        while position > 0 {
            let parent = (position - 1) / 2;
            if self.heap[parent] <= self.heap[position] {
                break;
            }
            self.swap(parent, position);
            position = parent;
        }
        position
    }

    fn sift_down(&mut self, mut position: usize) {
        loop {
            let left = position * 2 + 1;
            let Some(left_entry) = self.heap.get(left) else {
                break;
            };
            let right = left + 1;
            let child = if self
                .heap
                .get(right)
                .is_some_and(|right_entry| right_entry < left_entry)
            {
                right
            } else {
                left
            };
            if self.heap[position] <= self.heap[child] {
                break;
            }
            self.swap(position, child);
            position = child;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::DeadlineQueue;
    use std::collections::BTreeSet;

    fn at(base: u64, millis: u64) -> u64 {
        base + millis
    }

    fn assert_valid(queue: &DeadlineQueue, expected: &BTreeSet<(u64, usize)>) {
        assert_eq!(
            queue.heap.iter().copied().collect::<BTreeSet<_>>(),
            *expected
        );
        assert_eq!(queue.peek(), expected.first().copied());
        for (position, &(_, id)) in queue.heap.iter().enumerate() {
            assert_eq!(queue.positions[id], position as u16);
            if position > 0 {
                assert!(queue.heap[(position - 1) / 2] <= queue.heap[position]);
            }
        }
        for (id, &position) in queue.positions.iter().enumerate() {
            assert_eq!(
                position == u16::MAX,
                !expected.iter().any(|entry| entry.1 == id)
            );
        }
    }

    #[test]
    fn orders_ties_and_replaces_each_units_deadline() {
        let base = 1_000;
        let mut queue = DeadlineQueue::new(130);
        assert!(queue.insert(at(base, 8), 64));
        assert!(queue.insert(at(base, 4), 129));
        assert!(queue.insert(at(base, 4), 0));
        assert_eq!(queue.peek(), Some((at(base, 4), 0)));
        assert_eq!(queue.remove(64), Some(at(base, 8)));
        assert!(queue.insert(at(base, 2), 129));
        assert_eq!(queue.pop_first(), Some((at(base, 2), 129)));
        assert_eq!(queue.pop_first(), Some((at(base, 4), 0)));
        assert_eq!(queue.pop_first(), None);
    }

    #[test]
    fn rejects_out_of_range_unit_ids_without_mutating_queue() {
        let base = 1_000;
        let mut queue = DeadlineQueue::new(1);
        assert!(!queue.insert(at(base, 1), 1));
        assert_eq!(queue.peek(), None);
        assert_eq!(queue.remove(1), None);
    }

    #[test]
    fn indexed_heap_matches_ordered_set_under_replacements_and_removals() {
        let base = 1_000;
        let mut queue = DeadlineQueue::new(128);
        let mut expected = BTreeSet::<(u64, usize)>::new();
        let mut seed = 0x5eed_cafe_u64;
        for step in 0..20_000 {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            let id = ((seed >> 24) as usize) & 127;
            match seed & 3 {
                0 | 1 => {
                    let when = at(base, ((seed >> 32) & 255) + step % 7);
                    if let Some(old) = expected.iter().find(|entry| entry.1 == id).copied() {
                        expected.remove(&old);
                    }
                    assert!(queue.insert(when, id));
                    expected.insert((when, id));
                }
                2 => {
                    let old = expected.iter().find(|entry| entry.1 == id).copied();
                    if let Some(old) = old {
                        expected.remove(&old);
                        assert_eq!(queue.remove(id), Some(old.0));
                    } else {
                        assert_eq!(queue.remove(id), None);
                    }
                }
                _ => {
                    let old = expected.pop_first();
                    assert_eq!(queue.pop_first(), old);
                }
            }
            assert_valid(&queue, &expected);
        }
    }
}
