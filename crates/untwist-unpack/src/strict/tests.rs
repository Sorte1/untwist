use oxc_span::Span;

use super::Regions;

const ROUNDS: u64 = 4_000;
const QUERIES: usize = 24;
const MOST_REGIONS: u32 = 12;
const FURTHEST: u32 = 24;

struct Random(u64);

impl Random {
    fn below(&mut self, limit: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % u64::from(limit)) as u32
    }

    fn span(&mut self) -> Span {
        let start = self.below(FURTHEST);
        Span::new(start, start + self.below(FURTHEST - start + 1))
    }

    fn adjacent(&mut self) -> Vec<Span> {
        let mut start = 0;
        (0..self.below(MOST_REGIONS))
            .map(|_| {
                let end = start + self.below(4);
                let span = Span::new(start, end);
                start = end;
                span
            })
            .collect()
    }

    fn nested(&mut self) -> Vec<Span> {
        let (mut start, mut end) = (0, FURTHEST);
        (0..self.below(MOST_REGIONS))
            .map(|_| {
                let span = Span::new(start, end);
                start += self.below(3).min(end - start);
                end -= self.below(3).min(end - start);
                span
            })
            .collect()
    }

    fn overlapping(&mut self) -> Vec<Span> {
        (0..self.below(MOST_REGIONS)).map(|_| self.span()).collect()
    }

    fn regions(&mut self) -> Vec<Span> {
        match self.below(4) {
            0 => self.adjacent(),
            1 => self.nested(),
            2 => self.overlapping(),
            _ => {
                let mut mixed = self.overlapping();
                mixed.extend(self.nested());
                mixed.extend(self.adjacent());
                mixed
            }
        }
    }

    fn query(&mut self, regions: &[Span]) -> Span {
        if regions.is_empty() || self.below(2) == 0 {
            return self.span();
        }
        regions[self.below(regions.len() as u32) as usize]
    }
}

fn any_other_contains(regions: &[Span], span: Span) -> bool {
    regions
        .iter()
        .any(|region| region.contains_inclusive(span) && *region != span)
}

#[test]
fn the_sorted_lookup_answers_like_a_scan_of_every_region() {
    let mut answers = [0u32; 2];
    for seed in 1..=ROUNDS {
        let mut random = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15));
        let spans = random.regions();
        let regions = Regions::within(spans.clone());
        assert_eq!(regions.is_empty(), spans.is_empty());
        for _ in 0..QUERIES {
            let span = random.query(&spans);
            let expected = any_other_contains(&spans, span);
            assert_eq!(
                regions.encloses(span),
                expected,
                "{span:?} in {spans:?}, seed {seed}"
            );
            answers[usize::from(expected)] += 1;
        }
    }
    assert!(answers.iter().all(|count| *count > 10_000), "{answers:?}");
}

#[test]
fn a_whole_program_encloses_a_statement_of_its_own_length() {
    let span = Span::new(0, 9);
    assert!(Regions::Whole(span).encloses(span));
    assert!(!Regions::within(vec![span]).encloses(span));
}
