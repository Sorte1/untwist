use miniz_oxide::inflate::core::inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;

use super::super::audit;

const GZIP_HEADER: usize = 10;
const GZIP_TRAILER: usize = 8;
const SIZE_BYTES: usize = 4;
const DEFLATE_MAX_RATIO: usize = 1032;

pub fn inflate_with_limit(data: &[u8], limit: usize) -> Option<String> {
    let body = data.get(GZIP_HEADER..data.len().checked_sub(GZIP_TRAILER)?)?;
    let raw = inflate_body(body, first_size(data, body.len(), limit), limit);
    if audit::auditing_tables() {
        let old = miniz_oxide::inflate::decompress_to_vec_with_limit(body, limit).ok();
        audit::check_inflated(raw == old);
    }
    String::from_utf8(raw?).ok()
}

fn first_size(data: &[u8], body: usize, limit: usize) -> usize {
    let stated = data
        .get(data.len() - SIZE_BYTES..)
        .and_then(|size| <[u8; SIZE_BYTES]>::try_from(size).ok())
        .map_or(0, |size| u32::from_le_bytes(size) as usize);
    let believable = stated <= limit && stated <= body.saturating_mul(DEFLATE_MAX_RATIO);
    match stated {
        1.. if believable => stated,
        _ => body.saturating_mul(2).min(limit),
    }
}

fn inflate_body(mut input: &[u8], size: usize, limit: usize) -> Option<Vec<u8>> {
    let mut out = vec![0; size];
    let mut decompressor = Box::<DecompressorOxide>::default();
    let mut at = 0;
    loop {
        let flags = TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
        let (status, used, written) = decompress(&mut decompressor, input, &mut out, at, flags);
        at += written;
        match status {
            TINFLStatus::Done => {
                out.truncate(at);
                return Some(out);
            }
            TINFLStatus::HasMoreOutput if out.len() < limit => {
                input = input.get(used..)?;
                out.resize(out.len().saturating_mul(2).min(limit), 0);
            }
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::table::INFLATED_LIMIT;

    fn gzip(raw: &[u8], stated: u32) -> Vec<u8> {
        let mut data = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 0xff];
        data.extend(miniz_oxide::deflate::compress_to_vec(raw, 6));
        data.extend([0; 4]);
        data.extend(stated.to_le_bytes());
        data
    }

    fn growing(data: &[u8], limit: usize) -> Option<String> {
        let body = data.get(GZIP_HEADER..data.len().checked_sub(GZIP_TRAILER)?)?;
        let raw = miniz_oxide::inflate::decompress_to_vec_with_limit(body, limit).ok()?;
        String::from_utf8(raw).ok()
    }

    #[test]
    fn a_stated_size_inflates_the_same_as_the_growing_buffer_whatever_it_says() {
        let text: String = (0..5000).map(|n| format!("{n:x}\t")).collect();
        let raw = text.as_bytes();
        let real = raw.len() as u32;
        let stated = [0, 1, real / 3, real - 1, real, real + 1, real * 4, u32::MAX];
        let limits = [
            0,
            1,
            raw.len() - 1,
            raw.len(),
            raw.len() + 1,
            INFLATED_LIMIT,
        ];
        for size in stated {
            for limit in limits {
                let data = gzip(raw, size);
                assert_eq!(
                    inflate_with_limit(&data, limit),
                    growing(&data, limit),
                    "{size} {limit}"
                );
            }
        }
    }

    #[test]
    fn broken_gzip_refuses_the_same_as_the_growing_buffer() {
        let good = gzip(b"abc abc abc abc", 15);
        let cases = [
            Vec::new(),
            good[..17].to_vec(),
            good[..18].to_vec(),
            good[..good.len() - 9].to_vec(),
            [&good[..12], &[0xff; 6], &good[18..]].concat(),
            gzip(&[0xff, 0xfe], 2),
        ];
        for data in &cases {
            assert_eq!(
                inflate_with_limit(data, INFLATED_LIMIT),
                growing(data, INFLATED_LIMIT)
            );
        }
    }

    #[test]
    fn an_unbelievable_stated_size_starts_from_the_body() {
        let data = gzip(b"tiny", u32::try_from(INFLATED_LIMIT).unwrap_or(u32::MAX));
        let body = data.len() - GZIP_HEADER - GZIP_TRAILER;
        assert_eq!(first_size(&data, body, INFLATED_LIMIT), body * 2);
        assert_eq!(first_size(&gzip(b"tiny", 4), body, INFLATED_LIMIT), 4);
    }
}
