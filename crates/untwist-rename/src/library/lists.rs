use std::sync::Arc;

#[derive(Clone)]
struct Part {
    text: Arc<str>,
    lines: Arc<[(u32, u32)]>,
    first: u32,
    base: u32,
}

#[derive(Clone, Default)]
pub(super) struct Lists {
    parts: Vec<Part>,
    len: u32,
}

fn decimal(token: &[u8]) -> Option<u32> {
    let digits = token.strip_prefix(b"+").unwrap_or(token);
    if digits.is_empty() {
        return None;
    }
    digits.iter().try_fold(0u32, |value, &byte| {
        let digit = byte.checked_sub(b'0').filter(|digit| *digit < 10)?;
        value.checked_mul(10)?.checked_add(u32::from(digit))
    })
}

pub(super) fn number(text: &str) -> Option<u32> {
    decimal(text.as_bytes())
}

fn ids(line: &str) -> impl Iterator<Item = u32> + '_ {
    line.as_bytes()
        .split(|&byte| byte == b' ')
        .filter_map(decimal)
}

impl Lists {
    pub(super) fn owned(lists: &[Vec<u32>]) -> Self {
        let lines: Vec<String> = lists
            .iter()
            .map(|list| {
                list.iter()
                    .map(u32::to_string)
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect();
        let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
        Self::from_lines(&refs)
    }

    pub(super) fn from_lines(lines: &[&str]) -> Self {
        if lines.is_empty() {
            return Self::default();
        }
        let mut text = String::with_capacity(lines.iter().map(|line| line.len() + 1).sum());
        let mut ranges = Vec::with_capacity(lines.len());
        for line in lines {
            let start = text.len() as u32;
            text.push_str(line);
            ranges.push((start, text.len() as u32));
            text.push('\n');
        }
        let len = u32::try_from(ranges.len()).unwrap_or(u32::MAX);
        Self {
            parts: vec![Part {
                text: Arc::from(text),
                lines: Arc::from(ranges),
                first: 0,
                base: 0,
            }],
            len,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.len as usize
    }

    pub(super) fn get(&self, list: u32) -> Option<Vec<u32>> {
        if list >= self.len {
            return None;
        }
        let at = self.parts.partition_point(|part| part.first <= list) - 1;
        let part = &self.parts[at];
        let (start, end) = *part.lines.get((list - part.first) as usize)?;
        let line = part.text.get(start as usize..end as usize)?;
        Some(ids(line).map(|id| id.saturating_add(part.base)).collect())
    }

    pub(super) fn append(&mut self, other: Lists, string_base: u32) {
        let list_base = self.len;
        for part in other.parts {
            self.parts.push(Part {
                first: part.first + list_base,
                base: part.base + string_base,
                ..part
            });
        }
        self.len += other.len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_read_like_str_parse() {
        for line in [
            "",
            "1 2 3",
            " 7  8 ",
            "+4 -1 x 09",
            "4294967295 4294967296",
            "+ ++1 1+",
        ] {
            let slow: Vec<u32> = line.split(' ').filter_map(|id| id.parse().ok()).collect();
            assert_eq!(ids(line).collect::<Vec<_>>(), slow, "{line:?}");
        }
    }

    #[test]
    fn appended_lists_add_the_string_base_when_read() {
        let mut lists = Lists::owned(&[vec![1, 2], vec![]]);
        lists.append(Lists::from_lines(&["0 3", "5"]), 10);
        lists.append(Lists::default(), 99);
        lists.append(Lists::owned(&[vec![4]]), 20);
        let read: Vec<Option<Vec<u32>>> = (0..6).map(|list| lists.get(list)).collect();
        assert_eq!(
            read,
            [
                Some(vec![1, 2]),
                Some(vec![]),
                Some(vec![10, 13]),
                Some(vec![15]),
                Some(vec![24]),
                None
            ]
        );
        assert_eq!(lists.len(), 5);
    }
}
