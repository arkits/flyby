//! The data the screensaver embeds (`flyby2_s/data.c`), extracted verbatim by
//! `tools/extract_original.py`.  Copyright Soji Yamakawa; see
//! `assets/LICENSE-FLYBY2`.

pub const AIRPORT: &str = include_str!("../assets/screensaver/AIRPORT.txt");

/// `LoadEmbeddedFile()` order.  Note that the hangar is in the aircraft list
/// and the tower is not, exactly as in the original.
pub const AIRCRAFT: [(&str, &str); 25] = [
    ("A6", include_str!("../assets/screensaver/A6.txt")),
    ("ANGELS", include_str!("../assets/screensaver/ANGELS.txt")),
    ("AV8B", include_str!("../assets/screensaver/AV8B.txt")),
    ("EA6B", include_str!("../assets/screensaver/EA6B.txt")),
    ("F1", include_str!("../assets/screensaver/F1.txt")),
    ("F117A", include_str!("../assets/screensaver/F117A.txt")),
    ("F14SPRD", include_str!("../assets/screensaver/F14SPRD.txt")),
    ("F14SWBK", include_str!("../assets/screensaver/F14SWBK.txt")),
    ("F15", include_str!("../assets/screensaver/F15.txt")),
    ("F16", include_str!("../assets/screensaver/F16.txt")),
    ("F18", include_str!("../assets/screensaver/F18.txt")),
    ("F86BLUE", include_str!("../assets/screensaver/F86BLUE.txt")),
    ("HANGER", include_str!("../assets/screensaver/HANGER.txt")),
    ("MIG21", include_str!("../assets/screensaver/MIG21.txt")),
    ("MIG23SPD", include_str!("../assets/screensaver/MIG23SPD.txt")),
    ("MIG23WBK", include_str!("../assets/screensaver/MIG23WBK.txt")),
    ("MRG2000", include_str!("../assets/screensaver/MRG2000.txt")),
    ("SU27", include_str!("../assets/screensaver/SU27.txt")),
    ("T2BLUE", include_str!("../assets/screensaver/T2BLUE.txt")),
    ("T400", include_str!("../assets/screensaver/T400.txt")),
    ("T4BLUE", include_str!("../assets/screensaver/T4BLUE.txt")),
    ("THUNDER", include_str!("../assets/screensaver/THUNDER.txt")),
    ("TU160SPD", include_str!("../assets/screensaver/TU160SPD.txt")),
    ("TU160WBK", include_str!("../assets/screensaver/TU160WBK.txt")),
    ("VIGGEN", include_str!("../assets/screensaver/VIGGEN.txt")),
];

/// One C string per line, in order (empty strings preserved).
pub fn lines(text: &str) -> Vec<String> {
    let mut v: Vec<String> = text.split('\n').map(|s| s.to_string()).collect();
    if v.last().map(|s| s.is_empty()).unwrap_or(false) {
        v.pop();
    }
    v
}
