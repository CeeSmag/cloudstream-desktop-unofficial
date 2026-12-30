//! One subtitle file a site offers.

/// A subtitle file on a site, as the site describes it. Nothing of it is trusted for reading the
/// file; it only decides which files are offered first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OnlineFile {
    /// Where to download it; also names the file (two answers give the same address for it).
    pub address: String,
    /// The release it was made for, such as `Sample.Film.2010.1080p.BluRay.x264-GROUP`; may be empty.
    pub release: String,
    /// When its last line ends, in seconds; `None` when the site does not say.
    pub length_s: Option<u32>,
    /// How many lines it has.
    pub lines: u32,
    /// Pictures a second it was timed for, in thousandths, when the uploader said.
    pub fps_milli: Option<u32>,
    /// Describes sounds too.
    pub hearing_impaired: bool,
    /// Written or translated by a program, as far as the site knows.
    pub machine_made: bool,
    /// The site has to turn it into a form the app reads, which does not work for every file.
    pub is_converted: bool,
    /// Where its form of the language is spoken, when the site keeps several ("Brazil").
    pub region: Option<&'static str>,
}
