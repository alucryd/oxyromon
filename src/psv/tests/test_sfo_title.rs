use super::*;

#[test]
fn test() {
    // the title among the other entries, and none without one
    assert_eq!(
        sfo_title(&vita::param_sfo(Some("Test Game"))).as_deref(),
        Some("Test Game")
    );
    assert_eq!(sfo_title(&vita::param_sfo(None)), None);
    // what is no PSF, a PSF cut short, and an entry pointing past its end
    assert_eq!(sfo_title(&[0x42; 300]), None);
    let sfo = vita::param_sfo(Some("Test Game"));
    assert_eq!(sfo_title(&sfo[..sfo.len() - 8]), None);
    let mut bad = sfo.clone();
    let last = 0x14 + 3 * 16;
    bad[last + 12..last + 16].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(sfo_title(&bad), None);
    // a count far past what the bytes hold reads only what they hold
    let mut huge = vita::param_sfo(None);
    huge[0x10..0x14].copy_from_slice(&u32::MAX.to_le_bytes());
    assert_eq!(sfo_title(&huge), None);
}
