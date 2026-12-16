/// Also compiled into the SDK. Check arithmetic before constructing WDDM timings.
#[unsafe(no_mangle)]
pub extern "C" fn lite_valid_mode(w: u32, h: u32, hz: u32) -> bool {
    (640..=4096).contains(&w)
        && (480..=4096).contains(&h)
        && (24..=120).contains(&hz)
        && w * h <= 8_847_360
        && w * h * hz <= 530_841_600
}
#[test]
fn limits() {
    assert!(lite_valid_mode(1728, 972, 60));
    assert!(lite_valid_mode(4096, 2160, 60));
    assert!(!lite_valid_mode(4096, 2160, 120));
    assert!(!lite_valid_mode(4096, 4096, 60));
    assert!(!lite_valid_mode(u32::MAX, 1, u32::MAX));
}
