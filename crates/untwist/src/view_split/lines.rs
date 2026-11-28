pub(super) struct Lines {
    starts: Vec<usize>,
    len: usize,
}

impl Lines {
    pub(super) fn of(code: &str) -> Self {
        let mut starts = vec![0];
        starts.extend(
            code.bytes()
                .enumerate()
                .filter(|(_, byte)| *byte == b'\n')
                .map(|(at, _)| at + 1)
                .filter(|&start| start < code.len()),
        );
        Lines {
            starts,
            len: code.len(),
        }
    }

    pub(super) fn count(&self) -> usize {
        self.starts.len()
    }

    pub(super) fn line_of(&self, byte: usize) -> usize {
        self.starts
            .partition_point(|&start| start <= byte)
            .saturating_sub(1)
    }

    pub(super) fn byte_of(&self, line: usize) -> usize {
        self.starts.get(line).copied().unwrap_or(self.len)
    }
}

#[cfg(test)]
mod tests {
    use super::Lines;

    #[test]
    fn a_trailing_newline_does_not_start_a_line() {
        let lines = Lines::of("a\nb\n");
        assert_eq!(lines.count(), 2);
        assert_eq!(lines.line_of(2), 1);
        assert_eq!(lines.byte_of(1), 2);
        assert_eq!(lines.byte_of(2), 4);
    }

    #[test]
    fn the_last_line_may_lack_a_newline() {
        let lines = Lines::of("a\nbc");
        assert_eq!(lines.count(), 2);
        assert_eq!(lines.line_of(3), 1);
        assert_eq!(lines.byte_of(2), 4);
    }
}
