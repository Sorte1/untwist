use std::cell::Cell;
use std::panic::catch_unwind;

thread_local! {
    static DROPS: Cell<u32> = const { Cell::new(0) };
}

struct CountsDrops;

impl Drop for CountsDrops {
    fn drop(&mut self) {
        DROPS.set(DROPS.get() + 1);
    }
}

fn doubled(value: u32) -> u32 {
    let _held = CountsDrops;
    if value > 9 {
        std::panic::panic_any(value);
    }
    value * 2
}

#[no_mangle]
pub extern "C" fn doubled_or_payload(value: u32) -> u32 {
    match catch_unwind(|| doubled(value)) {
        Ok(result) => result,
        Err(payload) => 1000 + payload.downcast_ref::<u32>().copied().unwrap_or(0),
    }
}

#[no_mangle]
pub extern "C" fn drops() -> u32 {
    DROPS.get()
}
