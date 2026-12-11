const WORD: usize = core::mem::size_of::<u64>();

unsafe fn equal_prefix(a: *const u8, b: *const u8, n: usize) -> usize {
    let mut at = 0;
    while at + WORD <= n {
        let left = unsafe { a.add(at).cast::<u64>().read_unaligned() };
        let right = unsafe { b.add(at).cast::<u64>().read_unaligned() };
        if left != right {
            break;
        }
        at += WORD;
    }
    at
}

unsafe fn compare_from(a: *const u8, b: *const u8, mut at: usize, n: usize) -> i32 {
    while at < n {
        let left = unsafe { *a.add(at) };
        let right = unsafe { *b.add(at) };
        if left != right {
            return i32::from(left) - i32::from(right);
        }
        at += 1;
    }
    0
}

unsafe fn compare(a: *const u8, b: *const u8, n: usize) -> i32 {
    unsafe { compare_from(a, b, equal_prefix(a, b, n), n) }
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
unsafe extern "C" fn memcmp(
    a: *const core::ffi::c_void,
    b: *const core::ffi::c_void,
    n: usize,
) -> core::ffi::c_int {
    unsafe { compare(a.cast(), b.cast(), n) }
}

#[cfg(target_arch = "wasm32")]
#[unsafe(no_mangle)]
unsafe extern "C" fn bcmp(
    a: *const core::ffi::c_void,
    b: *const core::ffi::c_void,
    n: usize,
) -> core::ffi::c_int {
    unsafe { compare(a.cast(), b.cast(), n) }
}

#[cfg(test)]
mod tests {
    use super::compare;

    fn sign(value: i32) -> i32 {
        value.signum()
    }

    fn expected(a: &[u8], b: &[u8]) -> i32 {
        match a.cmp(b) {
            core::cmp::Ordering::Less => -1,
            core::cmp::Ordering::Equal => 0,
            core::cmp::Ordering::Greater => 1,
        }
    }

    #[test]
    fn agrees_with_slice_order_at_every_length_and_offset() {
        let base: Vec<u8> = (0..40u8).map(|byte| byte.wrapping_mul(37)).collect();
        for n in 0..base.len() {
            for flip in 0..=n {
                let mut other = base.clone();
                if flip < n {
                    other[flip] ^= 0x80;
                }
                let (a, b) = (&base[..n], &other[..n]);
                let got = unsafe { compare(a.as_ptr(), b.as_ptr(), n) };
                assert_eq!(sign(got), expected(a, b), "n={n} flip={flip}");
                let swapped = unsafe { compare(b.as_ptr(), a.as_ptr(), n) };
                assert_eq!(sign(swapped), expected(b, a), "n={n} flip={flip}");
                let equal = unsafe { compare(a.as_ptr(), b.as_ptr(), n) } == 0;
                assert_eq!(equal, a == b, "n={n} flip={flip}");
            }
        }
    }

    #[test]
    fn unaligned_inputs_compare_by_bytes() {
        let bytes: Vec<u8> = (0..64u8).collect();
        let shifted: Vec<u8> = (0..64u8).collect();
        for start in 0..8 {
            let n = 30;
            let a = &bytes[start..start + n];
            let b = &shifted[start..start + n];
            assert_eq!(unsafe { compare(a.as_ptr(), b.as_ptr(), n) }, 0);
        }
    }
}
