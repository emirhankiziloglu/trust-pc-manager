//! Colours as text, their names and the list of picked ones. Formats, formulas and names follow the Color Picker of
//! Microsoft PowerToys (MIT), so both write a colour the same way.

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize, Serializer};

use crate::util::{data_dir, write_atomic};
use crate::{Error, Result};

/// `#rrggbb` outside this program.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "String", try_from = "String")]
pub struct Rgb(pub u8, pub u8, pub u8);

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

impl From<Rgb> for String {
    fn from(c: Rgb) -> Self {
        c.to_string()
    }
}

impl TryFrom<String> for Rgb {
    type Error = Error;
    fn try_from(s: String) -> Result<Self> {
        let hex = s.strip_prefix('#').filter(|h| h.len() == 6 && h.bytes().all(|b| b.is_ascii_hexdigit()));
        let v = hex.and_then(|h| u32::from_str_radix(h, 16).ok()).ok_or_else(|| Error::Invalid(s.clone()))?;
        Ok(Self((v >> 16) as u8, (v >> 8) as u8, v as u8))
    }
}

/// One way to write a colour, such as `rgb(%Re, %Gr, %Bl)`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Format {
    pub name: String,
    pub template: String,
    /// Listed in the editor.
    pub shown: bool,
}

pub fn default_formats() -> Vec<Format> {
    [
        ("HEX", "%Rex%Grx%Blx"),
        ("RGB", "rgb(%Re, %Gr, %Bl)"),
        ("HSL", "hsl(%Hu, %Sl%, %Ll%)"),
        ("HSV", "hsv(%Hu, %Sb%, %Va%)"),
        ("CMYK", "cmyk(%Cy%, %Ma%, %Ye%, %Bk%)"),
        ("HSB", "hsb(%Hu, %Sb%, %Br%)"),
        ("HSI", "hsi(%Hu, %Si%, %In%)"),
        ("HWB", "hwb(%Hu, %Wh%, %Bn%)"),
        ("NCol", "%Hn, %Wh%, %Bn%"),
        ("CIEXYZ", "XYZ(%Xv, %Yv, %Zv)"),
        ("CIELAB", "CIELab(%Lc, %Ca, %Cb)"),
        ("Oklab", "oklab(%Lo, %Oa, %Ob)"),
        ("Oklch", "oklch(%Lo, %Oc, %Oh)"),
        ("VEC4", "(%Reff, %Grff, %Blff, 1f)"),
        ("Decimal", "%Dv"),
        ("HEX Int", "0xFF%ReX%GrX%BlX"),
    ]
    .into_iter()
    .enumerate()
    .map(|(i, (name, template))| Format { name: name.into(), template: template.into(), shown: i < 3 })
    .collect()
}

/// Fills in a template. What is not a known parameter stays as it is.
pub fn write(c: Rgb, template: &str, turkish: bool) -> String {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if let ['%', a, b, ..] = chars[i..] {
            let how = chars.get(i + 3).copied().filter(|m| "bhHxXfFpis".contains(*m));
            if let Some(text) = value(c, a, b, how, turkish) {
                out += &text;
                i += 3 + usize::from(how.is_some());
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn value(c: Rgb, a: char, b: char, how: Option<char>, turkish: bool) -> Option<String> {
    let Rgb(r, g, bl) = c;
    let percent = |v: f64| whole(v * 100.0);
    let short = |v: f64| if how == Some('i') { whole(v) } else { decimals(v, 2) };
    Some(match (a, b) {
        ('R', 'e') => byte(r, how),
        ('G', 'r') => byte(g, how),
        ('B', 'l') => byte(bl, how),
        ('A', 'l') => byte(255, how),
        ('C', 'y') => percent(cmyk(c)[0]),
        ('M', 'a') => percent(cmyk(c)[1]),
        ('Y', 'e') => percent(cmyk(c)[2]),
        ('B', 'k') => percent(cmyk(c)[3]),
        ('H', 'u') => whole(hue(c)),
        ('H', 'n') => natural_hue(c),
        ('S', 'l') => percent(hsl(c).0),
        ('L', 'l') => percent(hsl(c).1),
        ('S', 'b') => percent(if span(c).1 == 0.0 { 0.0 } else { (span(c).1 - span(c).0) / span(c).1 }),
        ('B', 'r') | ('V', 'a') => percent(span(c).1),
        ('S', 'i') => percent(hsi(c).0),
        ('I', 'n') => percent(hsi(c).1),
        ('W', 'h') => percent(span(c).0),
        ('B', 'n') => percent(1.0 - span(c).1),
        ('L', 'c') => short(lab(c)[0]),
        ('C', 'a') => short(lab(c)[1]),
        ('C', 'b') => short(lab(c)[2]),
        ('L', 'o') => decimals(oklab(c)[0], 2),
        ('O', 'a') => decimals(oklab(c)[1], 2),
        ('O', 'b') => decimals(oklab(c)[2], 2),
        ('O', 'c') => decimals(oklch(c).0, 2),
        ('O', 'h') => decimals(oklch(c).1, 2),
        ('X', 'v') => decimals(xyz(c)[0] * 100.0, 4),
        ('Y', 'v') => decimals(xyz(c)[1] * 100.0, 4),
        ('Z', 'v') => decimals(xyz(c)[2] * 100.0, 4),
        // Blue first, as in Windows' own COLORREF.
        ('D', 'v') => (u32::from(r) | u32::from(g) << 8 | u32::from(bl) << 16).to_string(),
        ('D', 'r') => (u32::from(r) << 16 | u32::from(g) << 8 | u32::from(bl)).to_string(),
        ('N', 'a') => name(c, turkish).into(),
        _ => return None,
    })
}

fn byte(v: u8, how: Option<char>) -> String {
    let share = || decimals(f64::from(v) / 255.0, 2);
    match how {
        Some('h') => format!("{:x}", v / 16),
        Some('H') => format!("{:X}", v / 16),
        Some('x') => format!("{v:02x}"),
        Some('X') => format!("{v:02X}"),
        Some('f') => share(),
        Some('F') => share().strip_prefix("0.").map_or_else(share, |s| format!(".{s}")),
        _ => v.to_string(),
    }
}

/// Adding zero turns -0 into 0.
fn decimals(v: f64, n: i32) -> String {
    let unit = 10f64.powi(n);
    ((v * unit).round_ties_even() / unit + 0.0).to_string()
}

fn whole(v: f64) -> String {
    decimals(v, 0)
}

fn shares(c: Rgb) -> [f64; 3] {
    [c.0, c.1, c.2].map(|v| f64::from(v) / 255.0)
}

/// Smallest and largest channel.
fn span(c: Rgb) -> (f64, f64) {
    let [r, g, b] = shares(c);
    (r.min(g).min(b), r.max(g).max(b))
}

/// In degrees, 0 for greys.
fn hue(c: Rgb) -> f64 {
    let ([r, g, b], (min, max)) = (shares(c), span(c));
    if min == max {
        return 0.0;
    }
    let sixth = if r == max {
        (g - b) / (max - min)
    } else if g == max {
        2.0 + (b - r) / (max - min)
    } else {
        4.0 + (r - g) / (max - min)
    };
    (sixth * 60.0).rem_euclid(360.0)
}

/// Saturation and lightness.
fn hsl(c: Rgb) -> (f64, f64) {
    let (min, max) = span(c);
    let sum = min + max;
    let s = if min == max { 0.0 } else { (max - min) / if sum <= 1.0 { sum } else { 2.0 - sum } };
    (s, sum / 2.0)
}

/// Saturation and intensity.
fn hsi(c: Rgb) -> (f64, f64) {
    let i = shares(c).iter().sum::<f64>() / 3.0;
    if i == 0.0 { (0.0, 0.0) } else { (1.0 - span(c).0 / i, i) }
}

fn cmyk(c: Rgb) -> [f64; 4] {
    let max = span(c).1;
    if max == 0.0 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    let [r, g, b] = shares(c).map(|v| (max - v) / max);
    [r, g, b, 1.0 - max]
}

fn natural_hue(c: Rgb) -> String {
    let h = hue(c);
    let sector = (h / 60.0) as usize;
    format!("{}{}", ["R", "Y", "G", "C", "B", "M"][sector.min(5)], whole((h - sector as f64 * 60.0) / 0.6))
}

fn linear(c: Rgb) -> [f64; 3] {
    shares(c).map(|v| if v > 0.04045 { ((v + 0.055) / 1.055).powf(2.4) } else { v / 12.92 })
}

fn times(m: [[f64; 3]; 3], [x, y, z]: [f64; 3]) -> [f64; 3] {
    m.map(|[a, b, c]| a * x + b * y + c * z)
}

fn xyz(c: Rgb) -> [f64; 3] {
    let m = [
        [0.4123907992659595, 0.35758433938387796, 0.1804807884018343],
        [0.21263900587151036, 0.7151686787677559, 0.07219231536073372],
        [0.01933081871559185, 0.11919477979462599, 0.9505321522496606],
    ];
    times(m, linear(c))
}

/// White is D65.
fn lab(c: Rgb) -> [f64; 3] {
    let d = 6.0f64 / 29.0;
    let f = |t: f64| if t > d.powi(3) { t.cbrt() } else { t / (3.0 * d * d) + 16.0 / 116.0 };
    let [x, y, z] = xyz(c);
    let (fx, fy, fz) = (f(x / 0.9504559270516717), f(y), f(z / 1.0890577507598784));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn oklab(c: Rgb) -> [f64; 3] {
    let cones = [[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]];
    let mix = [[0.2104542553, 0.7936177850, -0.0040720468], [1.9779984951, -2.4285922050, 0.4505937099], [0.0259040371, 0.7827717662, -0.8086757660]];
    times(mix, times(cones, linear(c)).map(f64::cbrt))
}

/// Chroma and hue.
fn oklch(c: Rgb) -> (f64, f64) {
    let [_, a, b] = oklab(c);
    let chroma = a.hypot(b);
    (chroma, if chroma < 0.0005 { 0.0 } else { b.atan2(a).to_degrees().rem_euclid(360.0) })
}

type Name = (&'static str, &'static str);

/// What people call the colour, in Turkish or English.
pub fn name(c: Rgb, turkish: bool) -> &'static str {
    let (s, l) = hsl(c);
    let (h, s, l) = (hue(c) / 360.0 * 255.0, s * 255.0, l * 255.0);
    let (tr, en) = if l > 240.0 {
        ("Beyaz", "White")
    } else if l < 20.0 {
        ("Siyah", "Black")
    } else if s <= 20.0 {
        if l > 170.0 {
            ("Açık gri", "Light gray")
        } else if l > 100.0 {
            ("Gri", "Gray")
        } else {
            ("Koyu gri", "Dark gray")
        }
    } else {
        hue_name(h, s, l)
    };
    if turkish { tr } else { en }
}

fn hue_name(h: f64, s: f64, l: f64) -> Name {
    // The duller a colour, the coarser the names. Pairs are a row of `NAMES`, counted from 1, and the hue it ends at.
    let limits: &[(usize, u16)] = if s <= 75.0 {
        &[(1, 8), (4, 44), (8, 63), (11, 122), (13, 134), (18, 166), (19, 176), (20, 241), (22, 256)]
    } else if s <= 115.0 {
        &[(2, 10), (4, 32), (5, 46), (9, 61), (11, 106), (13, 136), (14, 144), (18, 158), (19, 166), (20, 241), (23, 256)]
    } else if s <= 150.0 {
        &[(2, 8), (5, 39), (6, 46), (10, 71), (11, 120), (13, 131), (14, 144), (17, 163), (19, 177), (20, 211), (21, 249), (23, 256)]
    } else if s <= 240.0 {
        &[(2, 11), (3, 26), (6, 38), (7, 45), (10, 56), (11, 100), (12, 121), (13, 129), (15, 140), (17, 180), (20, 224), (21, 241), (23, 256)]
    } else {
        &[(2, 13), (3, 27), (6, 36), (7, 45), (10, 59), (11, 118), (13, 127), (14, 136), (15, 142), (17, 185), (20, 216), (21, 239), (23, 256)]
    };
    let row = limits.iter().find(|(_, end)| h < f64::from(*end)).map_or(23, |(row, _)| *row);
    let (low, high, light, middle, dark) = NAMES[row - 1];
    if l > high {
        light
    } else if l < low {
        dark
    } else {
        middle
    }
}

const BROWN: Name = ("Kahverengi", "Brown");
const TAN: Name = ("Ten rengi", "Tan");
const CORAL: Name = ("Mercan", "Coral");
const ROSE: Name = ("Gül", "Rose");
const RED: Name = ("Kırmızı", "Red");
const DARK_RED: Name = ("Koyu kırmızı", "Dark red");
const LIGHT_YELLOW: Name = ("Açık sarı", "Light yellow");
const DARK_YELLOW: Name = ("Koyu sarı", "Dark yellow");
const OLIVE: Name = ("Zeytin yeşili", "Olive green");
const LIGHT_GREEN: Name = ("Açık yeşil", "Light green");
const GREEN: Name = ("Yeşil", "Green");
const DARK_GREEN: Name = ("Koyu yeşil", "Dark green");
const AQUA: Name = ("Su yeşili", "Aqua");
const DARK_TEAL: Name = ("Koyu camgöbeği", "Dark teal");
const PALE_BLUE: Name = ("Soluk mavi", "Pale blue");
const DARK_BLUE: Name = ("Koyu mavi", "Dark blue");
const BLUE_GRAY: Name = ("Mavi gri", "Blue gray");
const INDIGO: Name = ("Çivit mavisi", "Indigo");
const PINK: Name = ("Pembe", "Pink");

/// Below the first lightness the dark name counts, above the second the light one.
const NAMES: [(f64, f64, Name, Name, Name); 23] = [
    (130.0, 170.0, CORAL, CORAL, BROWN),
    (100.0, 170.0, ROSE, RED, DARK_RED),
    (115.0, 170.0, ("Açık turuncu", "Light orange"), ("Turuncu", "Orange"), BROWN),
    (100.0, 155.0, TAN, BROWN, BROWN),
    (100.0, 170.0, TAN, TAN, BROWN),
    (100.0, 170.0, LIGHT_YELLOW, ("Altın", "Gold"), DARK_YELLOW),
    (110.0, 170.0, LIGHT_YELLOW, ("Sarı", "Yellow"), DARK_YELLOW),
    (75.0, 170.0, TAN, OLIVE, BROWN),
    (100.0, 170.0, LIGHT_GREEN, OLIVE, DARK_GREEN),
    (90.0, 115.0, ("Limon yeşili", "Lime"), GREEN, DARK_GREEN),
    (100.0, 170.0, LIGHT_GREEN, GREEN, DARK_GREEN),
    (100.0, 170.0, LIGHT_GREEN, ("Parlak yeşil", "Bright green"), DARK_GREEN),
    (100.0, 170.0, AQUA, ("Camgöbeği", "Teal"), DARK_TEAL),
    (100.0, 170.0, ("Gök mavisi", "Sky blue"), AQUA, DARK_TEAL),
    (80.0, 170.0, ("Açık turkuaz", "Light turquoise"), ("Turkuaz", "Turquoise"), DARK_TEAL),
    (100.0, 170.0, PALE_BLUE, PALE_BLUE, DARK_BLUE),
    (100.0, 170.0, ("Açık mavi", "Light blue"), ("Mavi", "Blue"), DARK_BLUE),
    (100.0, 170.0, ("Buz mavisi", "Ice blue"), BLUE_GRAY, BLUE_GRAY),
    (100.0, 150.0, ("Cezayir menekşesi", "Periwinkle"), INDIGO, INDIGO),
    (100.0, 150.0, ("Lavanta", "Lavender"), ("Mor", "Purple"), ("Koyu mor", "Dark purple")),
    (100.0, 170.0, PINK, PINK, ("Mürdüm", "Plum")),
    (100.0, 140.0, TAN, BROWN, BROWN),
    (100.0, 165.0, ROSE, RED, DARK_RED),
];

/// The picked colours, the newest first, each once.
pub struct History(PathBuf);

/// Two windows may change the file at once.
static CHANGING: Mutex<()> = Mutex::new(());

impl Default for History {
    fn default() -> Self {
        Self(data_dir().join("color-history.json"))
    }
}

impl History {
    pub const LIMIT: usize = 20;

    pub fn list(&self) -> Vec<Rgb> {
        std::fs::read(&self.0).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn add(&self, c: Rgb) -> Result<Vec<Rgb>> {
        self.change(|all| {
            all.retain(|x| *x != c);
            all.insert(0, c);
            all.truncate(Self::LIMIT);
        })
    }

    pub fn remove(&self, gone: &[Rgb]) -> Result<Vec<Rgb>> {
        self.change(|all| all.retain(|c| !gone.contains(c)))
    }

    fn change(&self, f: impl FnOnce(&mut Vec<Rgb>)) -> Result<Vec<Rgb>> {
        let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
        let mut all = self.list();
        f(&mut all);
        write_atomic(&self.0, &serde_json::to_vec(&all)?)?;
        Ok(all)
    }
}

/// A JSON object that keeps its order.
struct Object<V>(Vec<(String, V)>);

impl<V: Serialize> Serialize for Object<V> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.collect_map(self.0.iter().map(|(k, v)| (k, v)))
    }
}

/// Writes colours to a `.txt` or `.json` file, one group per colour or per format.
pub fn export(colors: &[Rgb], formats: &[Format], by_format: bool, turkish: bool, file: &Path) -> Result<()> {
    let text = |c: Rgb, f: &Format| {
        let text = write(c, &f.template, turkish);
        if f.name == "HEX" && !text.starts_with('#') { format!("#{text}") } else { text }
    };
    let colors: Vec<(String, Rgb)> = colors.iter().enumerate().map(|(i, c)| (format!("color{}", i + 1), *c)).collect();
    let groups: Vec<(String, Object<String>)> = if by_format {
        formats.iter().map(|f| (f.name.clone(), Object(colors.iter().map(|(n, c)| (n.clone(), text(*c, f))).collect()))).collect()
    } else {
        colors.iter().map(|(n, c)| (n.clone(), Object(formats.iter().map(|f| (f.name.clone(), text(*c, f))).collect()))).collect()
    };
    let kind = file.extension().unwrap_or_default().to_ascii_lowercase();
    let out = if kind == "json" {
        serde_json::to_string_pretty(&Object(groups))?
    } else if kind == "txt" {
        let line = |(name, all): &(String, Object<String>)| {
            let all: String = all.0.iter().map(|(k, v)| format!(";{k} {v}")).collect();
            format!("{name}{all}\r\n")
        };
        groups.iter().map(line).collect()
    } else {
        return Err(Error::Invalid(file.display().to_string()));
    };
    write_atomic(file, out.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(c: Rgb) -> Vec<String> {
        default_formats().iter().map(|f| write(c, &f.template, false)).collect()
    }

    #[test]
    fn every_format_of_a_colour() {
        assert_eq!(
            all(Rgb(255, 128, 0)),
            [
                "ff8000", "rgb(255, 128, 0)", "hsl(30, 100%, 50%)", "hsv(30, 100%, 100%)", "cmyk(0%, 50%, 100%, 0%)", "hsb(30, 100%, 100%)",
                "hsi(30, 100%, 50%)", "hwb(30, 0%, 0%)", "R50, 0%, 0%", "XYZ(48.9579, 36.7016, 4.506)", "CIELab(67.05, 42.82, 74.02)",
                "oklab(0.73, 0.11, 0.15)", "oklch(0.73, 0.19, 52.98)", "(1f, 0.5f, 0f, 1f)", "33023", "0xFFFF8000",
            ]
        );
    }

    #[test]
    fn black_white_and_grey_have_no_hue() {
        let black = all(Rgb(0, 0, 0));
        assert_eq!((black[2].as_str(), black[4].as_str(), black[10].as_str()), ("hsl(0, 0%, 0%)", "cmyk(0%, 0%, 0%, 100%)", "CIELab(0, 0, 0)"));
        let white = all(Rgb(255, 255, 255));
        assert_eq!((white[2].as_str(), white[7].as_str(), white[10].as_str()), ("hsl(0, 0%, 100%)", "hwb(0, 100%, 0%)", "CIELab(100, 0, 0)"));
        assert!(white[12].starts_with("oklch(1, 0, 0"));
    }

    #[test]
    fn templates_keep_what_they_do_not_know() {
        let c = Rgb(0x0A, 0xB0, 0xFF);
        assert_eq!(write(c, "#%ReX%GrX%BlX 100% %Zz ğ%", false), "#0AB0FF 100% %Zz ğ%");
        assert_eq!(write(c, "%Reh%GrH %ReF %BlF %Dr %Na", true), "0B .04 1 700671 Turkuaz");
    }

    #[test]
    fn colours_have_names() {
        let en = |r, g, b| name(Rgb(r, g, b), false);
        assert_eq!([en(255, 0, 0), en(255, 128, 0), en(255, 255, 0), en(0, 128, 0), en(0, 0, 255)], ["Red", "Orange", "Yellow", "Dark green", "Blue"]);
        assert_eq!([en(255, 255, 255), en(0, 0, 0), en(128, 128, 128)], ["White", "Black", "Gray"]);
        assert_eq!(name(Rgb(255, 0, 0), true), "Kırmızı");
    }

    #[test]
    fn colours_are_read_strictly() {
        assert_eq!(Rgb::try_from("#0aB0ff".to_string()), Ok(Rgb(0x0A, 0xB0, 0xFF)));
        for bad in ["0ab0ff", "#0ab", "#+ab0ff", "#0ab0fğ"] {
            assert!(Rgb::try_from(bad.to_string()).is_err());
        }
    }

    #[test]
    fn a_colour_is_kept_once_and_the_oldest_leaves() {
        let dir = tempfile::tempdir().unwrap();
        let h = History(dir.path().join("h.json"));
        for i in 0..25 {
            h.add(Rgb(i, 0, 0)).unwrap();
        }
        let list = h.add(Rgb(10, 0, 0)).unwrap();
        assert_eq!((list.len(), list[0], list[1]), (20, Rgb(10, 0, 0), Rgb(24, 0, 0)));
        assert_eq!(h.remove(&[Rgb(10, 0, 0)]).unwrap().len(), 19);
        assert_eq!(h.list()[0], Rgb(24, 0, 0));
    }

    #[test]
    fn exports_keep_their_order() {
        let dir = tempfile::tempdir().unwrap();
        let formats = &default_formats()[..2];
        let colors = [Rgb(1, 2, 3), Rgb(255, 0, 0)];
        let read = |name: &str, by_format| {
            let file = dir.path().join(name);
            export(&colors, formats, by_format, false, &file).unwrap();
            std::fs::read_to_string(file).unwrap()
        };
        assert_eq!(read("a.txt", false), "color1;HEX #010203;RGB rgb(1, 2, 3)\r\ncolor2;HEX #ff0000;RGB rgb(255, 0, 0)\r\n");
        assert_eq!(read("b.txt", true).lines().next(), Some("HEX;color1 #010203;color2 #ff0000"));
        assert!(read("c.json", false).starts_with("{\n  \"color1\": {\n    \"HEX\": \"#010203\""));
        assert!(export(&colors, formats, false, false, &dir.path().join("a.exe")).is_err());
    }
}
