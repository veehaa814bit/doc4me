#[test]
fn date_picture_bounds_match_engine_acceptance() {
    assert!(doc4me_engine::cmd::insert::valid_date_picture("'Day 'dd/MM/yyyy"));
    assert!(!doc4me_engine::cmd::insert::valid_date_picture(""));
    assert!(!doc4me_engine::cmd::insert::valid_date_picture(&"x".repeat(121)));
    assert!(!doc4me_engine::cmd::insert::valid_date_picture("bad\\picture"));
    assert!(!doc4me_engine::cmd::insert::valid_date_picture("bad\"picture"));
}
