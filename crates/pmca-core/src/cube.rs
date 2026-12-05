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
}
