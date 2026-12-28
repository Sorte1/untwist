use oxc_span::Span;

pub(super) struct Chains {
    first: Vec<Option<u32>>,
    next: Vec<Option<u32>>,
}

impl Chains {
    pub(super) fn of(slots: usize, items: impl Iterator<Item = Option<usize>>) -> Self {
        let mut first = vec![None; slots];
        let next = items
            .zip(0..)
            .map(|(slot, index)| first[slot?].replace(index))
            .collect();
        Self { first, next }
    }

    pub(super) fn at(&self, slot: usize) -> impl Iterator<Item = usize> + '_ {
        let first = self.first.get(slot).copied().flatten();
        std::iter::successors(first, |index| self.next[*index as usize]).map(|index| index as usize)
    }
}

pub(super) struct Starts {
    sorted: Vec<u32>,
    next: usize,
}

impl Starts {
    pub(super) fn of(starts: impl Iterator<Item = u32>) -> Self {
        let mut sorted: Vec<u32> = starts.collect();
        sorted.sort_unstable();
        Self { sorted, next: 0 }
    }

    pub(super) fn any_within(&mut self, span: Span) -> bool {
        if self.next > 0 && self.sorted[self.next - 1] >= span.start {
            self.next = self.sorted.partition_point(|start| *start < span.start);
        }
        while self.start().is_some_and(|start| start < span.start) {
            self.next += 1;
        }
        self.start().is_some_and(|start| start < span.end)
    }

    fn start(&self) -> Option<u32> {
        self.sorted.get(self.next).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chains_list_every_item_of_a_slot() {
        let chains = Chains::of(3, [Some(2), None, Some(0), Some(2)].into_iter());
        assert_eq!(chains.at(2).collect::<Vec<_>>(), [3, 0]);
        assert_eq!(chains.at(0).collect::<Vec<_>>(), [2]);
        assert_eq!(chains.at(1).count() + chains.at(9).count(), 0);
    }

    #[test]
    fn starts_answer_the_same_in_any_order() {
        let sorted = [3, 3, 8, 20];
        let mut starts = Starts::of([20, 3, 8, 3].into_iter());
        for (from, to) in [
            (0, 3),
            (0, 4),
            (4, 9),
            (9, 20),
            (20, 21),
            (21, 30),
            (3, 4),
            (8, 9),
            (0, 30),
        ] {
            let expected = sorted.iter().any(|start| (from..to).contains(start));
            assert_eq!(
                starts.any_within(Span::new(from, to)),
                expected,
                "{from}..{to}"
            );
        }
    }
}
