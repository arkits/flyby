//! String helpers from `impulse/src/iutil.c` and `skyhawk/SRC/args.c`
//! (`BiArguments`/`SkArguments` are identical), plus C `atof`/`atoi`.

/// C `isprint` in the "C" locale.
fn is_print(c: u8) -> bool {
    (0x20..=0x7e).contains(&c)
}

/// `BiArguments` / `SkArguments`.  Splits on spaces and tabs; a token that
/// starts with `"` runs to the next `"`.  Trailing non-printable characters
/// are stripped first.
// Mirrors the C tokenizer (start/stop set per branch).
#[allow(clippy::needless_late_init)]
pub fn arguments(src: &str) -> Vec<String> {
    let mut s: &[u8] = src.as_bytes();
    while let Some((&c, rest)) = s.split_first() {
        if c == b' ' || c == b'\t' {
            s = rest;
        } else {
            break;
        }
    }
    let mut end = s.len();
    while end > 0 && !is_print(s[end - 1]) {
        end -= 1;
    }
    let s = &s[..end];

    let mut av = Vec::new();
    let mut i = 0usize;
    while i < s.len() {
        let start;
        let stop;
        if s[i] == b'"' {
            i += 1;
            start = i;
            while i < s.len() && s[i] != b'"' {
                i += 1;
            }
            stop = i;
        } else {
            start = i;
            while i < s.len() && s[i] != b' ' && s[i] != b'\t' {
                i += 1;
            }
            stop = i;
        }
        if i < s.len() {
            i += 1; // the terminator is replaced by NUL and skipped
        }
        while i < s.len() && (s[i] == b' ' || s[i] == b'\t') {
            i += 1;
        }
        av.push(String::from_utf8_lossy(&s[start..stop]).into_owned());
    }
    av
}

/// `BiCommandNumber` / `SkCommandNumber`: prefix match against a command list.
pub fn command_number(input: &str, lst: &[&str]) -> Option<usize> {
    lst.iter().position(|c| input.as_bytes().starts_with(c.as_bytes()))
}

/// `BiCapitalizeString`
pub fn capitalize(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_lowercase() {
                c.to_ascii_uppercase()
            } else {
                c
            }
        })
        .collect()
}

/// C `atof`: parses the longest valid decimal prefix after leading
/// whitespace, returning 0.0 when there is none.
pub fn atof(s: &str) -> f64 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] == b' ' || (b'\t'..=b'\r').contains(&b[i])) {
        i += 1;
    }
    let start = i;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < b.len() && b[i] == b'.' {
        i += 1;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return 0.0;
    }
    let mut end = i;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let exp_start = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp_start {
            end = j;
        }
    }
    let text = &s[start..end];
    let text = text.strip_suffix('.').unwrap_or(text);
    text.parse::<f64>().unwrap_or(0.0)
}

/// C `atoi` (32-bit, wrapping on overflow like the MSVC implementation's
/// accumulator).
pub fn atoi(s: &str) -> i32 {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() && (b[i] == b' ' || (b'\t'..=b'\r').contains(&b[i])) {
        i += 1;
    }
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    let mut v: i32 = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        v = v.wrapping_mul(10).wrapping_add((b[i] - b'0') as i32);
        i += 1;
    }
    if neg {
        v.wrapping_neg()
    } else {
        v
    }
}

/// Argument accessor that mirrors reading `av[i]` where the C code would get
/// a NULL/garbage pointer for a missing argument: missing ones read as "".
pub fn arg(av: &[String], i: usize) -> &str {
    av.get(i).map(|s| s.as_str()).unwrap_or("")
}

/// The string-list mode of `BiGetStringFunc` (`BiSetStringList`).
pub struct LineSource<'a> {
    lines: &'a [String],
    pos: usize,
}

impl<'a> LineSource<'a> {
    pub fn new(lines: &'a [String]) -> Self {
        LineSource { lines, pos: 0 }
    }

    /// `BiGetStringFunc(str,255)` – `strncpy` limits the copy to 255 chars.
    pub fn get(&mut self) -> Option<String> {
        let l = self.lines.get(self.pos)?;
        self.pos += 1;
        Some(truncate(l, 255))
    }

    /// `BiGetStringFunc(buf,128)` as used by `ArInsertPackedObject`.
    pub fn get_n(&mut self, n: usize) -> Option<String> {
        let l = self.lines.get(self.pos)?;
        self.pos += 1;
        Some(truncate(l, n))
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.len() <= n {
        s.to_string()
    } else {
        let mut end = n;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s[..end].to_string()
    }
}

/// `BiInitGetStringFuncEx` / `BiGetStringFuncEx`: like `get`, but a physical
/// line may hold several logical lines separated by `|`.
pub struct LineSourceEx<'a> {
    src: LineSource<'a>,
    buf: Vec<u8>,
    ptr: usize,
}

impl<'a> LineSourceEx<'a> {
    pub fn new(lines: &'a [String]) -> Self {
        LineSourceEx {
            src: LineSource::new(lines),
            buf: Vec::new(),
            ptr: 0,
        }
    }

    pub fn get(&mut self) -> Option<String> {
        if self.ptr >= self.buf.len() {
            let l = self.src.get()?;
            self.buf = l.into_bytes();
            self.ptr = 0;
        }
        let start = self.ptr;
        while self.ptr < self.buf.len() && self.buf[self.ptr] != b'|' {
            self.ptr += 1;
        }
        let out = String::from_utf8_lossy(&self.buf[start..self.ptr]).into_owned();
        if self.ptr < self.buf.len() && self.buf[self.ptr] == b'|' {
            self.ptr += 1;
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_quotes() {
        assert_eq!(arguments("TAG \"\"\r\n"), vec!["TAG".to_string(), "".to_string()]);
        assert_eq!(arguments("  POS 1 2\t3 "), vec!["POS", "1", "2", "3"]);
    }

    #[test]
    fn c_numbers() {
        assert_eq!(atof("4.90"), 4.9);
        assert_eq!(atof("-0.55"), -0.55);
        assert_eq!(atof("12abc"), 12.0);
        assert_eq!(atof("x"), 0.0);
        assert_eq!(atoi("-9624"), -9624);
        assert_eq!(atoi("0.00"), 0);
    }

    #[test]
    fn ex_split() {
        let lines = vec!["A|B".to_string(), "".to_string(), "C".to_string()];
        let mut s = LineSourceEx::new(&lines);
        assert_eq!(s.get().as_deref(), Some("A"));
        assert_eq!(s.get().as_deref(), Some("B"));
        assert_eq!(s.get().as_deref(), Some(""));
        assert_eq!(s.get().as_deref(), Some("C"));
        assert_eq!(s.get(), None);
    }
}
