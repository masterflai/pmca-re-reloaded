//! `.cube` LUT files (the Adobe/Resolve text format) as Sony's cameras import
//! them: the header, whether the table is complete, and whether a Sony body
//! takes the file.
//!
//! The format is plain text: `#` comments, a few keyword lines (`TITLE`,
//! `LUT_3D_SIZE` or `LUT_1D_SIZE`, `DOMAIN_MIN`/`DOMAIN_MAX`, Resolve's
//! `LUT_3D_INPUT_RANGE`), then one line of three numbers per table entry:
//! `size³` lines for a 3D table, `size` for a 1D one.
//!
//! Sony's Help Guides ("Manage User LUTs") accept a 17- or 33-point 3D cube
//! whose name has at most 63 single-byte alphanumeric characters including
//! `.cube`; the FX5 guide adds a limit of about 1 MB.

use std::fmt;

/// What a `.cube` file says about itself.
#[derive(Debug, Clone, PartialEq)]
pub struct Cube {
    /// The `TITLE` line, if any.
    pub title: Option<String>,
    /// 3 for a 3D table, 1 for a 1D table.
    pub dimensions: u8,
    /// Points per axis.
    pub size: u32,
    /// `DOMAIN_MIN`, as written.
    pub domain_min: Option<String>,
    /// `DOMAIN_MAX`, as written.
    pub domain_max: Option<String>,
    /// The first comment lines, without the `#`.
    pub comments: Vec<String>,
    /// Table lines found.
    pub rows: u64,
    /// Every table line holds three numbers, and there are as many as the size asks for.
    pub complete: bool,
}

/// Why a file is not a `.cube` LUT.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CubeError {
    /// Not text, or no `LUT_3D_SIZE`/`LUT_1D_SIZE` line.
    NotCube,
    /// A size line that is not a usable number.
    BadSize,
}

impl fmt::Display for CubeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CubeError::NotCube => f.write_str("not a .cube LUT"),
            CubeError::BadSize => f.write_str("invalid LUT size"),
        }
    }
}

impl std::error::Error for CubeError {}

/// Points per axis no tool writes beyond; a larger size is a broken file.
const MAX_SIZE: u32 = 256;

/// Comment lines kept for showing.
const MAX_COMMENTS: usize = 5;

/// Longest comment or title kept, in characters.
const MAX_TEXT: usize = 200;

/// Whether `head`, the start of a file, looks like a `.cube` LUT: text whose
/// header names a table size before the first table line.
pub fn looks_like_cube(head: &[u8]) -> bool {
    let Some(text) = text_prefix(head) else { return false };
    for line in text.lines().take(200) {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let keyword = line.split_whitespace().next().unwrap_or_default();
        match keyword {
            "LUT_3D_SIZE" | "LUT_1D_SIZE" => return true,
            "TITLE" | "DOMAIN_MIN" | "DOMAIN_MAX" | "LUT_3D_INPUT_RANGE" | "LUT_1D_INPUT_RANGE" => {
                continue;
            }
            _ => return false,
        }
    }
    false
}

/// Read a whole `.cube` file.
pub fn parse(data: &[u8]) -> Result<Cube, CubeError> {
    let text = std::str::from_utf8(data).map_err(|_| CubeError::NotCube)?;
    let mut cube = Cube {
        title: None,
        dimensions: 0,
        size: 0,
        domain_min: None,
        domain_max: None,
        comments: Vec::new(),
        rows: 0,
        complete: true,
    };
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(comment) = line.strip_prefix('#') {
            let comment = comment.trim();
            if !comment.is_empty() && cube.comments.len() < MAX_COMMENTS {
                cube.comments.push(clip(comment));
            }
            continue;
        }
        let (keyword, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let rest = rest.trim();
        match keyword {
            "TITLE" => cube.title = Some(clip(rest.trim_matches('"'))),
            "LUT_3D_SIZE" => (cube.dimensions, cube.size) = (3, size(rest)?),
            "LUT_1D_SIZE" => (cube.dimensions, cube.size) = (1, size(rest)?),
            "DOMAIN_MIN" => cube.domain_min = Some(clip(rest)),
            "DOMAIN_MAX" => cube.domain_max = Some(clip(rest)),
            "LUT_3D_INPUT_RANGE" | "LUT_1D_INPUT_RANGE" => {}
            _ => {
                cube.rows += 1;
                let numbers: Vec<_> = line.split_whitespace().collect();
                if numbers.len() != 3
                    || numbers.iter().any(|n| !n.parse::<f64>().is_ok_and(f64::is_finite))
                {
                    cube.complete = false;
                }
            }
        }
    }
    if cube.dimensions == 0 {
        return Err(CubeError::NotCube);
    }
    cube.complete &= cube.rows == cube.expected_rows();
    Ok(cube)
}

impl Cube {
    /// The table lines the size asks for.
    pub fn expected_rows(&self) -> u64 {
        let size = u64::from(self.size);
        if self.dimensions == 3 { size * size * size } else { size }
    }

    /// `3D 33` or `1D 1024`, for showing.
    pub fn shape(&self) -> String {
        format!("{}D {}", self.dimensions, self.size)
    }

    /// The camera profile the LUT expects, if its title, comments or file
    /// name say: `S-Log3`, `S-Log2` or `HLG`.
    pub fn input(&self, name: &str) -> Option<&'static str> {
        let mut words = vec![name.to_ascii_lowercase()];
        words.extend(self.title.iter().map(|t| t.to_ascii_lowercase()));
        words.extend(self.comments.iter().map(|c| c.to_ascii_lowercase()));
        let said = |needle: &[&str]| words.iter().any(|w| needle.iter().any(|n| w.contains(n)));
        if said(&["slog3", "s-log3", "s_log3"]) {
            Some("S-Log3")
        } else if said(&["slog2", "s-log2", "s_log2"]) {
            Some("S-Log2")
        } else if said(&["hlg"]) {
            Some("HLG")
        } else {
            None
        }
    }
}

/// What keeps a Sony body from importing a file, by the Help Guides' rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SonyIssue {
    /// A 1D table; the cameras import 3D LUTs only.
    NotThreeD,
    /// Not 17 or 33 points per axis.
    Grid,
    /// The name, `.cube` included, is longer than 63 characters.
    NameTooLong,
    /// The name has a character outside printable ASCII. The Help Guides ask
    /// for letters and digits only, yet an ILCE-7CR imports
    /// `NK_SONY_LUT-ALBA(Sunrise).cube`, `Sony_Preset_The+Quirky+B&W+33x.cube`
    /// and a name with spaces; a name with an `Ä` or an `Ω` it does not list.
    NameCharacters,
    /// The table is incomplete or holds other than numbers.
    Incomplete,
}

impl SonyIssue {
    /// A stable identifier, for messages.
    pub fn id(self) -> &'static str {
        match self {
            SonyIssue::NotThreeD => "not-3d",
            SonyIssue::Grid => "grid",
            SonyIssue::NameTooLong => "name-too-long",
            SonyIssue::NameCharacters => "name-characters",
            SonyIssue::Incomplete => "incomplete",
        }
    }
}

/// The longest name, `.cube` included.
pub const SONY_MAX_NAME: usize = 63;

/// Everything that keeps a Sony body from importing `cube`, stored as `name`;
/// empty when it should import. There is no size limit: an ILCE-7CR imports
/// a 33-point cube of 1.2 MB, and the grid bounds the size anyway.
pub fn sony_issues(cube: &Cube, name: &str) -> Vec<SonyIssue> {
    let mut issues = Vec::new();
    if cube.dimensions != 3 {
        issues.push(SonyIssue::NotThreeD);
    } else if cube.size != 17 && cube.size != 33 {
        issues.push(SonyIssue::Grid);
    }
    if name.chars().count() > SONY_MAX_NAME {
        issues.push(SonyIssue::NameTooLong);
    }
    let stem = name.strip_suffix(".cube").or_else(|| name.strip_suffix(".CUBE")).unwrap_or(name);
    if !stem.chars().all(|c| c == ' ' || c.is_ascii_graphic()) {
        issues.push(SonyIssue::NameCharacters);
    }
    if !cube.complete {
        issues.push(SonyIssue::Incomplete);
    }
    issues
}

/// `name` as a Sony body lists it for import: German umlauts and common
/// accented letters are spelt out in ASCII, anything else outside printable
/// ASCII becomes `_` (spaces stay), and the stem is shortened so the name
/// stays within [`SONY_MAX_NAME`]. A name that already fits is returned as is.
pub fn sony_name(name: &str) -> String {
    let (stem, ext) = match name.rfind('.') {
        Some(dot) => (&name[..dot], &name[dot..]),
        None => (name, ".cube"),
    };
    if stem.chars().all(|c| c == ' ' || c.is_ascii_graphic())
        && name.chars().count() <= SONY_MAX_NAME
    {
        return name.to_string();
    }
    let mut out = String::with_capacity(stem.len());
    for c in stem.chars() {
        let spelt = match c {
            'ä' => "ae",
            'ö' => "oe",
            'ü' => "ue",
            'Ä' => "Ae",
            'Ö' => "Oe",
            'Ü' => "Ue",
            'ß' => "ss",
            'à' | 'á' | 'â' | 'ã' | 'å' => "a",
            'À' | 'Á' | 'Â' | 'Ã' | 'Å' => "A",
            'è' | 'é' | 'ê' | 'ë' => "e",
            'È' | 'É' | 'Ê' | 'Ë' => "E",
            'ì' | 'í' | 'î' | 'ï' => "i",
            'Ì' | 'Í' | 'Î' | 'Ï' => "I",
            'ò' | 'ó' | 'ô' | 'õ' | 'ø' => "o",
            'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ø' => "O",
            'ù' | 'ú' | 'û' => "u",
            'Ù' | 'Ú' | 'Û' => "U",
            'ç' => "c",
            'Ç' => "C",
            'ñ' => "n",
            'Ñ' => "N",
            c if c == ' ' || c.is_ascii_graphic() => {
                out.push(c);
                continue;
            }
            _ => "_",
        };
        // One `_` for a run of replaced characters, as in `Look Ω 1`.
        if spelt == "_" && out.ends_with('_') {
            continue;
        }
        out.push_str(spelt);
    }
    let room = SONY_MAX_NAME.saturating_sub(ext.chars().count());
    let mut stem: String = out.chars().take(room).collect();
    if stem.is_empty() {
        stem.push_str("LUT");
    }
    format!("{stem}{ext}")
}

/// The values of a 3D table, red changing fastest, as the format lists them.
#[derive(Debug, Clone, PartialEq)]
pub struct Table {
    /// Points per axis.
    pub size: u32,
    /// `size³` output colours.
    pub values: Vec<[f32; 3]>,
}

impl Table {
    /// The output for an input colour in `0..=1` per channel (the table's
    /// domain), interpolated between the eight surrounding points.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let n = self.size as usize;
        let last = (n - 1) as f32;
        let mut base = [0usize; 3];
        let mut frac = [0f32; 3];
        for c in 0..3 {
            let x = rgb[c].clamp(0.0, 1.0) * last;
            let i = (x.floor() as usize).min(n - 2);
            base[c] = i;
            frac[c] = x - i as f32;
        }
        let at = |r: usize, g: usize, b: usize| self.values[r + g * n + b * n * n];
        let mut out = [0f32; 3];
        for (dr, wr) in [(0, 1.0 - frac[0]), (1, frac[0])] {
            for (dg, wg) in [(0, 1.0 - frac[1]), (1, frac[1])] {
                for (db, wb) in [(0, 1.0 - frac[2]), (1, frac[2])] {
                    let v = at(base[0] + dr, base[1] + dg, base[2] + db);
                    let w = wr * wg * wb;
                    for c in 0..3 {
                        out[c] += v[c] * w;
                    }
                }
            }
        }
        out
    }

    /// The same table on a `size`-point grid, each point interpolated.
    pub fn resampled(&self, size: u32) -> Table {
        let n = size as usize;
        let step = 1.0 / (n - 1) as f32;
        let mut values = Vec::with_capacity(n * n * n);
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    values.push(self.apply([r as f32 * step, g as f32 * step, b as f32 * step]));
                }
            }
        }
        Table { size, values }
    }
}

/// The table of a complete 3D `.cube` file; `None` for a 1D or broken one.
pub fn table(data: &[u8]) -> Option<Table> {
    let cube = parse(data).ok()?;
    if cube.dimensions != 3 || !cube.complete || cube.size < 2 {
        return None;
    }
    let text = std::str::from_utf8(data).ok()?;
    let mut values = Vec::with_capacity(cube.expected_rows() as usize);
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.starts_with(|c: char| c.is_ascii_alphabetic())
        {
            continue;
        }
        let mut numbers = line.split_whitespace().map(|n| n.parse::<f32>());
        let (Some(Ok(r)), Some(Ok(g)), Some(Ok(b))) =
            (numbers.next(), numbers.next(), numbers.next())
        else {
            return None;
        };
        values.push([r, g, b]);
    }
    (values.len() as u64 == cube.expected_rows()).then_some(Table { size: cube.size, values })
}

/// A `.cube` file of `table`, with `title`, the domain lines of the source
/// (`DOMAIN_MIN`/`DOMAIN_MAX` as written, when given) and comment lines.
pub fn write(
    title: Option<&str>,
    domain: (Option<&str>, Option<&str>),
    comments: &[String],
    table: &Table,
) -> String {
    let mut out = String::with_capacity(table.values.len() * 30 + 256);
    if let Some(title) = title {
        out.push_str(&format!("TITLE \"{}\"\n", title.replace('"', "'")));
    }
    for comment in comments {
        out.push_str(&format!("# {comment}\n"));
    }
    out.push_str(&format!("LUT_3D_SIZE {}\n", table.size));
    if let Some(min) = domain.0 {
        out.push_str(&format!("DOMAIN_MIN {min}\n"));
    }
    if let Some(max) = domain.1 {
        out.push_str(&format!("DOMAIN_MAX {max}\n"));
    }
    for [r, g, b] in &table.values {
        out.push_str(&format!("{r:.6} {g:.6} {b:.6}\n"));
    }
    out
}

/// The grid a Sony body takes for a table of `size` points: 17 and 33 stay,
/// anything else becomes 33.
pub fn sony_grid(size: u32) -> u32 {
    if size == 17 || size == 33 { size } else { 33 }
}

/// How the camera encodes what a LUT expects as input.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    /// Sony S-Log3 (the gamut is not converted; the preview is a sketch).
    SLog3,
    /// Sony S-Log2.
    SLog2,
    /// Hybrid Log-Gamma (BT.2100).
    Hlg,
    /// Display-referred sRGB, for LUTs that grade a finished picture.
    Srgb,
}

impl Encoding {
    /// The encoding a LUT's input profile names; sRGB when it names none.
    pub fn from_input(input: Option<&str>) -> Encoding {
        match input {
            Some("S-Log3") => Encoding::SLog3,
            Some("S-Log2") => Encoding::SLog2,
            Some("HLG") => Encoding::Hlg,
            _ => Encoding::Srgb,
        }
    }

    /// Scene-linear light (0.18 is middle grey) as the camera writes it, 0..1.
    pub fn encode(self, x: f32) -> f32 {
        let x = x.max(0.0);
        let y = match self {
            Encoding::SLog3 => {
                if x >= 0.011_25 {
                    (420.0 + ((x + 0.01) / 0.19).log10() * 261.5) / 1023.0
                } else {
                    (x * (171.210_3 - 95.0) / 0.011_25 + 95.0) / 1023.0
                }
            }
            Encoding::SLog2 => {
                // Sony's S-Log2 curve on reflectance, then to full-range code values.
                let ire =
                    0.432_699 * (155.0 * x / 219.0 / 0.9 + 0.037_584).log10() + 0.616_596 + 0.03;
                (ire * (940.0 - 64.0) + 64.0) / 1023.0
            }
            Encoding::Hlg => {
                // Middle grey to about 26 % of HLG's nominal peak.
                let e = (x / 0.18 * 0.0265).min(1.0);
                if e <= 1.0 / 12.0 {
                    (3.0 * e).sqrt()
                } else {
                    0.178_832_77 * (12.0 * e - 0.284_668_92).ln() + 0.559_910_7
                }
            }
            Encoding::Srgb => srgb_encode((x / 0.18 * 0.214).min(1.0)),
        };
        y.clamp(0.0, 1.0)
    }
}

fn srgb_encode(linear: f32) -> f32 {
    if linear <= 0.003_130_8 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 }
}

fn srgb_decode(encoded: f32) -> f32 {
    if encoded <= 0.040_45 { encoded / 12.92 } else { ((encoded + 0.055) / 1.055).powf(2.4) }
}

/// The 24 fields of the usual colour chart, in sRGB (0–255).
const CHART: [[u8; 3]; 24] = [
    [115, 82, 68],
    [194, 150, 130],
    [98, 122, 157],
    [87, 108, 67],
    [133, 128, 177],
    [103, 189, 170],
    [214, 126, 44],
    [80, 91, 166],
    [193, 90, 99],
    [94, 60, 108],
    [157, 188, 64],
    [224, 163, 46],
    [56, 61, 150],
    [70, 148, 73],
    [175, 54, 60],
    [231, 199, 31],
    [187, 86, 149],
    [8, 133, 161],
    [243, 243, 242],
    [200, 200, 200],
    [160, 160, 160],
    [122, 122, 121],
    [85, 85, 85],
    [52, 52, 52],
];

/// A test picture made up here: a sweep of every hue from dark to bright, a
/// grey step wedge from six stops under to three over middle grey, and the
/// colour chart. Returned as scene-linear light, `width × height` pixels,
/// row by row.
pub fn test_scene(width: usize, height: usize) -> Vec<[f32; 3]> {
    let sweep = height / 2;
    let wedge = height / 6;
    let mut out = Vec::with_capacity(width * height);
    // sRGB 0.214 encodes 18 % grey; the chart is scaled so its grey field sits there.
    let from_display = |c: [f32; 3]| c.map(|v| srgb_decode(v) / 0.214 * 0.18);
    for y in 0..height {
        for x in 0..width {
            let fx = x as f32 / (width - 1).max(1) as f32;
            let pixel = if y < sweep {
                let value = 1.0 - y as f32 / sweep as f32;
                let rgb = hsv(fx, 0.75, value);
                from_display(rgb)
            } else if y < sweep + wedge {
                let stops = -6.0 + fx * 9.0;
                [0.18 * 2f32.powf(stops); 3]
            } else {
                let rows = 4;
                let row =
                    ((y - sweep - wedge) * rows / (height - sweep - wedge).max(1)).min(rows - 1);
                let col = (x * 6 / width).min(5);
                from_display(CHART[row * 6 + col].map(|v| v as f32 / 255.0))
            };
            out.push(pixel);
        }
    }
    out
}

fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let i = (h * 6.0).floor();
    let f = h * 6.0 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - f * s), v * (1.0 - (1.0 - f) * s));
    match i as i32 % 6 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// The test picture as the camera would record it in `encoding` (before) and
/// after `table`, both as 8-bit RGB, row by row.
pub fn preview(
    table: &Table,
    encoding: Encoding,
    width: usize,
    height: usize,
) -> (Vec<u8>, Vec<u8>) {
    let mut before = Vec::with_capacity(width * height * 3);
    let mut after = Vec::with_capacity(width * height * 3);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    for pixel in test_scene(width, height) {
        let input = pixel.map(|v| encoding.encode(v));
        before.extend(input.map(byte));
        after.extend(table.apply(input).map(byte));
    }
    (before, after)
}

fn size(text: &str) -> Result<u32, CubeError> {
    match text.split_whitespace().next().and_then(|n| n.parse::<u32>().ok()) {
        Some(n) if (2..=MAX_SIZE * MAX_SIZE).contains(&n) => Ok(n),
        _ => Err(CubeError::BadSize),
    }
}

fn clip(text: &str) -> String {
    text.chars().take(MAX_TEXT).collect()
}

/// The valid UTF-8 start of `head`; a character cut off at the end does not count.
fn text_prefix(head: &[u8]) -> Option<&str> {
    match std::str::from_utf8(head) {
        Ok(text) => Some(text),
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&head[..e.valid_up_to()]).ok(),
        Err(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube_3d(size: u32, title: &str) -> String {
        let mut text = format!(
            "# Created by test\nTITLE \"{title}\"\nLUT_3D_SIZE {size}\nDOMAIN_MIN 0 0 0\nDOMAIN_MAX 1 1 1\n"
        );
        for _ in 0..size * size * size {
            text.push_str("0.000000 0.500000 1.000000\n");
        }
        text
    }

    #[test]
    fn a_complete_3d_cube_is_read_with_its_header() {
        let text = cube_3d(17, "SLog3 to 709");
        assert!(looks_like_cube(text.as_bytes()));
        let cube = parse(text.as_bytes()).unwrap();
        assert_eq!(cube.title.as_deref(), Some("SLog3 to 709"));
        assert_eq!((cube.dimensions, cube.size, cube.rows), (3, 17, 4913));
        assert!(cube.complete);
        assert_eq!(cube.shape(), "3D 17");
        assert_eq!(cube.domain_max.as_deref(), Some("1 1 1"));
        assert_eq!(cube.comments, ["Created by test"]);
        assert_eq!(cube.input("x.cube"), Some("S-Log3"));
        assert!(sony_issues(&cube, "SLog3_709.cube").is_empty());
        assert!(sony_issues(&cube, "1_SGamut3CineSLog3_To_LC-709.cube").is_empty());
    }

    #[test]
    fn a_short_or_broken_table_is_incomplete() {
        let mut text = cube_3d(17, "x");
        text.truncate(text.len() - 28);
        assert!(!parse(text.as_bytes()).unwrap().complete);
        let broken = cube_3d(17, "x").replacen("0.000000 0.500000 1.000000", "0.0 abc 1.0", 1);
        assert!(!parse(broken.as_bytes()).unwrap().complete);
    }

    #[test]
    fn what_sony_refuses_is_named() {
        let one_d = parse(b"LUT_1D_SIZE 2\n0 0 0\n1 1 1\n").unwrap();
        assert_eq!(sony_issues(&one_d, "a.cube"), [SonyIssue::NotThreeD]);
        let cube65 = Cube { size: 65, ..parse(cube_3d(17, "x").as_bytes()).unwrap() };
        assert_eq!(sony_issues(&cube65, "a.cube"), [SonyIssue::Grid]);
        let fine = parse(cube_3d(17, "x").as_bytes()).unwrap();
        let long = format!("{}.cube", "a".repeat(60));
        assert_eq!(sony_issues(&fine, &long), [SonyIssue::NameTooLong]);
        assert!(sony_issues(&fine, "my lut.cube").is_empty());
        assert!(sony_issues(&fine, "NK_SONY_LUT-ALBA(Sunrise).cube").is_empty());
        assert!(sony_issues(&fine, "Sony_Preset_The+Quirky+B&W+33x.cube").is_empty());
        assert_eq!(sony_issues(&fine, "lutä.cube"), [SonyIssue::NameCharacters]);
    }

    #[test]
    fn a_name_the_camera_skips_is_made_one_it_lists() {
        assert_eq!(
            sony_name("Shot_by_Alice_Sony LUT-FERN.cube"),
            "Shot_by_Alice_Sony LUT-FERN.cube"
        );
        assert_eq!(
            sony_name("Shot_by_Alice_Sony Ä LUT-DAWN.cube"),
            "Shot_by_Alice_Sony Ae LUT-DAWN.cube"
        );
        assert_eq!(
            sony_name("Shot_by_Alice_Sony_LUT-DUSK_Ω.cube"),
            "Shot_by_Alice_Sony_LUT-DUSK_.cube"
        );
        assert_eq!(sony_name("B&W+(1).cube"), "B&W+(1).cube");
        let long = sony_name(&format!("{} x.cube", "a".repeat(70)));
        assert_eq!(long.chars().count(), SONY_MAX_NAME);
        assert!(long.ends_with(".cube"));
        let fine = parse(cube_3d(17, "x").as_bytes()).unwrap();
        assert!(sony_issues(&fine, &sony_name("Größe Ω.cube")).is_empty());
    }

    #[test]
    fn other_text_is_not_a_cube() {
        assert!(!looks_like_cube(b"hello world\nLUT_3D_SIZE 17\n"));
        assert!(!looks_like_cube(&[0xff, 0x00, 0x12]));
        assert_eq!(parse(b"# only a comment\n"), Err(CubeError::NotCube));
        assert_eq!(parse(b"LUT_3D_SIZE many\n"), Err(CubeError::BadSize));
    }

    /// The identity table: every point maps to its own position.
    fn identity(size: u32) -> Table {
        let n = size as usize;
        let s = 1.0 / (n - 1) as f32;
        let mut values = Vec::new();
        for b in 0..n {
            for g in 0..n {
                for r in 0..n {
                    values.push([r as f32 * s, g as f32 * s, b as f32 * s]);
                }
            }
        }
        Table { size, values }
    }

    #[test]
    fn a_65_point_table_becomes_33_points_and_is_read_back() {
        let source = identity(65);
        let small = source.resampled(sony_grid(65));
        assert_eq!(small.size, 33);
        assert_eq!(small.values.len(), 33 * 33 * 33);
        let probe = [0.3, 0.71, 0.05];
        let out = small.apply(probe);
        for c in 0..3 {
            assert!((out[c] - probe[c]).abs() < 1e-4);
        }
        let text = write(Some("Look"), (Some("0 0 0"), Some("1 1 1")), &["from 65".into()], &small);
        let back = table(text.as_bytes()).unwrap();
        assert_eq!(back.size, 33);
        let cube = parse(text.as_bytes()).unwrap();
        assert!(cube.complete && cube.title.as_deref() == Some("Look"));
        assert!(sony_issues(&cube, "Look.cube").is_empty());
        assert_eq!(sony_grid(17), 17);
        assert!(table(b"LUT_1D_SIZE 2\n0 0 0\n1 1 1\n").is_none());
    }

    #[test]
    fn the_preview_runs_the_test_picture_through_the_table() {
        // Middle grey lands where each curve puts it.
        assert!((Encoding::SLog3.encode(0.18) - 420.0 / 1023.0).abs() < 1e-3);
        assert!((Encoding::Srgb.encode(0.18) - 0.5).abs() < 0.02);
        let (before, after) = preview(&identity(17), Encoding::SLog3, 32, 24);
        assert_eq!(before.len(), 32 * 24 * 3);
        // The identity table changes nothing beyond interpolation.
        assert!(before.iter().zip(&after).all(|(a, b)| a.abs_diff(*b) <= 1));
        assert_eq!(Encoding::from_input(Some("S-Log2")), Encoding::SLog2);
        assert_eq!(Encoding::from_input(None), Encoding::Srgb);
    }
}
