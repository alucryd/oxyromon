use super::*;

#[test]
fn a_delta_patches_a_file_in_place() {
    let img = card(1, FILES, 0xFF, false);
    let dir = tempfile::tempdir().unwrap();
    let (source, target) = (dir.path().join("source"), dir.path().join("target"));
    std::fs::write(&source, [5; 0x900]).unwrap();
    let mut patched = vec![5; 0x900];
    patched[0x100..0x180].fill(6);
    patched.extend_from_slice(&[7; 0x300]);
    std::fs::write(&target, &patched).unwrap();
    crate::delta::generate(&source, &target, &dir.path().join("v.flux"), &mut |_| {}).unwrap();
    let ops = "[[ops]]\ndelta = \"data/snd/en/voice.sdat\"\nfile = \"v.flux\"";
    let out = build(&[&img], ops, Some(dir.path())).unwrap();
    let mut want = files(&img);
    want.insert("data/snd/en/voice.sdat".into(), patched);
    assert_eq!(files(&out), want);
}
