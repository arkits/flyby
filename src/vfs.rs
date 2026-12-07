//! A minimal read-only filesystem standing in for the directory the
//! standalone `FLYBY2.exe` runs in.  Windows file names are case-insensitive
//! and the data refers to `airport.fld`, `a6.srf`, ... while the files are
//! upper case, so lookups ignore case.

/// The data files shipped next to `FLYBY2.exe` (`FLYBY2/binary`), copied by
/// `tools/extract_original.py`.  Copyright Soji Yamakawa; see
/// `assets/LICENSE-FLYBY2`.
pub const STANDALONE_FILES: &[(&str, &str)] = &[
    ("A6.SRF", include_str!("../assets/standalone/A6.SRF")),
    ("AIRPORT.FLD", include_str!("../assets/standalone/AIRPORT.FLD")),
    ("ANGELS.SRF", include_str!("../assets/standalone/ANGELS.SRF")),
    ("AV8B.SRF", include_str!("../assets/standalone/AV8B.SRF")),
    ("EA6B.SRF", include_str!("../assets/standalone/EA6B.SRF")),
    ("F1.SRF", include_str!("../assets/standalone/F1.SRF")),
    ("F117A.SRF", include_str!("../assets/standalone/F117A.SRF")),
    ("F14SPRD.SRF", include_str!("../assets/standalone/F14SPRD.SRF")),
    ("F14SWBK.SRF", include_str!("../assets/standalone/F14SWBK.SRF")),
    ("F15.SRF", include_str!("../assets/standalone/F15.SRF")),
    ("F16.SRF", include_str!("../assets/standalone/F16.SRF")),
    ("F18.SRF", include_str!("../assets/standalone/F18.SRF")),
    ("F86BLUE.SRF", include_str!("../assets/standalone/F86BLUE.SRF")),
    ("FLYBY.INF", include_str!("../assets/standalone/FLYBY.INF")),
    ("HANGER.SRF", include_str!("../assets/standalone/HANGER.SRF")),
    ("MIG21.SRF", include_str!("../assets/standalone/MIG21.SRF")),
    ("MIG23SPD.SRF", include_str!("../assets/standalone/MIG23SPD.SRF")),
    ("MIG23WBK.SRF", include_str!("../assets/standalone/MIG23WBK.SRF")),
    ("MRG2000.SRF", include_str!("../assets/standalone/MRG2000.SRF")),
    ("RUNWAY.PC2", include_str!("../assets/standalone/RUNWAY.PC2")),
    ("SAMPLE.TER", include_str!("../assets/standalone/SAMPLE.TER")),
    ("SIGNAL.PC2", include_str!("../assets/standalone/SIGNAL.PC2")),
    ("SU27.SRF", include_str!("../assets/standalone/SU27.SRF")),
    ("T2BLUE.SRF", include_str!("../assets/standalone/T2BLUE.SRF")),
    ("T400.SRF", include_str!("../assets/standalone/T400.SRF")),
    ("T4BLUE.SRF", include_str!("../assets/standalone/T4BLUE.SRF")),
    ("THUNDER.SRF", include_str!("../assets/standalone/THUNDER.SRF")),
    ("TOWER.SRF", include_str!("../assets/standalone/TOWER.SRF")),
    ("TU160SPD.SRF", include_str!("../assets/standalone/TU160SPD.SRF")),
    ("TU160WBK.SRF", include_str!("../assets/standalone/TU160WBK.SRF")),
    ("VIGGEN.SRF", include_str!("../assets/standalone/VIGGEN.SRF")),
];

pub struct Vfs {
    files: Vec<(String, String)>,
}

impl Vfs {
    pub fn new() -> Self {
        Vfs { files: Vec::new() }
    }

    /// The shipped data set.
    pub fn standalone() -> Self {
        let mut v = Vfs::new();
        for (n, t) in STANDALONE_FILES {
            v.insert(n, t);
        }
        v
    }

    /// Add or replace a file.
    pub fn insert(&mut self, name: &str, text: &str) {
        let key = normalize(name);
        self.files.retain(|(k, _)| *k != key);
        self.files.push((key, text.to_string()));
    }

    pub fn read(&self, name: &str) -> Option<&str> {
        let key = normalize(name);
        self.files.iter().find(|(k, _)| *k == key).map(|(_, t)| t.as_str())
    }

    /// The lines `fgets` would return (newline removed; lines longer than
    /// 254 characters are split exactly as `fgets(str,255,fp)` splits them).
    pub fn lines(&self, name: &str) -> Option<Vec<String>> {
        let text = self.read(name)?;
        let mut out = Vec::new();
        for line in text.split_inclusive('\n') {
            let mut rest = line;
            while rest.len() > 254 {
                let mut cut = 254;
                while !rest.is_char_boundary(cut) {
                    cut -= 1;
                }
                out.push(rest[..cut].to_string());
                rest = &rest[cut..];
            }
            out.push(rest.trim_end_matches('\n').to_string());
        }
        Some(out)
    }
}

impl Default for Vfs {
    fn default() -> Self {
        Self::new()
    }
}

fn normalize(name: &str) -> String {
    let n = constrain_file_name(name).to_ascii_lowercase();
    n.trim_start_matches("./").to_string()
}

/// `BiConstrainFileName` (Win32): `\\` and drive-less `:` become `/`.
pub fn constrain_file_name(org: &str) -> String {
    if org.starts_with("\\\\") {
        return org.to_string();
    }
    org.chars()
        .enumerate()
        .map(|(i, c)| if (i != 1 && c == ':') || c == '\\' { '/' } else { c })
        .collect()
}

/// `BiSeparatePathFile`: (directory including the trailing separator, file).
pub fn separate_path_file(org: &str) -> (String, String) {
    let b = org.as_bytes();
    let mut cut = if b.len() > 1 && b[1] == b':' { 2 } else { 0 };
    for (i, &c) in b.iter().enumerate().skip(cut) {
        if c == b'\\' || c == b'/' || c == b':' {
            cut = i + 1;
        }
    }
    (org[..cut].to_string(), org[cut..].to_string())
}
