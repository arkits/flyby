use flyby2::assets;
use flyby2::impulse::field::Field;
use flyby2::impulse::srf::Srf;

#[test]
fn all_embedded_data_loads() {
    let fld = Field::load_from_lines(&assets::lines(assets::AIRPORT)).expect("airport field");
    assert_eq!(fld.pc2.len(), 2, "runway pictures");
    assert_eq!(fld.plt.len(), 2, "signal boards");
    assert_eq!(fld.srf.len(), 4, "hangars + tower");
    assert_eq!(fld.ter.len(), 1, "terrain");
    assert_eq!(fld.rgn.len(), 2, "runway regions");
    assert_eq!((fld.sky.r, fld.sky.g, fld.sky.b), (0, 128, 255));
    assert_eq!((fld.gnd.r, fld.gnd.g, fld.gnd.b), (128, 128, 0));
    for (name, text) in assets::AIRCRAFT.iter() {
        let s = Srf::load_from_lines(&assets::lines(text)).unwrap_or_else(|| panic!("{name} failed"));
        assert!(!s.v.is_empty() && !s.p.is_empty(), "{name} empty");
    }
}
