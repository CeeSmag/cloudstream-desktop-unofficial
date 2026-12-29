//! Makes names comparable: providers write them in Arabic or without accents, with "watch" and
//! "translated" around them, with the year and the season inside.

/// Words Arabic providers put before a name ("film", "series", "anime", "watch" ...).
const BEFORE_NAME: [&str; 10] = [
    "فيلم",
    "مسلسل",
    "انمي",
    "كرتون",
    "برنامج",
    "مشاهده",
    "تحميل",
    "المسلسل",
    "الفيلم",
    "الانمي",
];
/// Words they put behind it ("translated", "dubbed", "complete", "online", "all episodes" ...).
const BEHIND_NAME: [&str; 14] = [
    "مترجم",
    "مترجمه",
    "مدبلج",
    "مدبلجه",
    "كامل",
    "كامله",
    "اون",
    "لاين",
    "اونلاين",
    "hd",
    "جميع",
    "الحلقات",
    "حلقات",
    "للعربيه",
];
const ORDINALS: [&str; 10] = [
    "الاول",
    "الثاني",
    "الثالث",
    "الرابع",
    "الخامس",
    "السادس",
    "السابع",
    "الثامن",
    "التاسع",
    "العاشر",
];
/// The first year films were made; a smaller number is no year.
const FIRST_YEAR: i32 = 1890;
/// The last number read as a year.
const LAST_YEAR: i32 = 2035;
/// The most characters of a name that are sent to a site.
const MAX_NAME_CHARS: usize = 80;

/// A provider's name taken apart.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CleanName {
    /// The name itself, in the provider's spelling.
    pub(crate) name: String,
    /// The year, from the provider or else from the name.
    pub(crate) year: Option<i32>,
    /// The season the name tells.
    pub(crate) season: Option<u32>,
}

/// Takes the name of a title out of what a provider calls it.
pub(crate) fn clean_name(raw: &str, year: Option<i32>) -> CleanName {
    let (without_brackets, bracketed_year) = without_bracketed_parts(raw);
    let mut words: Vec<&str> = without_brackets.split_whitespace().collect();
    let before = words.len();
    while words
        .first()
        .is_some_and(|word| is_one_of(word, &BEFORE_NAME))
        && words.len() > 1
    {
        words.remove(0);
    }
    drop_behind(&mut words);
    let has_provider_words = words.len() < before;
    let season = take_season(&mut words);
    drop_behind(&mut words);
    let year = year.or(bracketed_year).filter(|year| is_year(*year));
    // "Sample Film 2010": the year goes when it is the known one, or stood among provider's words.
    let trailing = words.last().and_then(|word| word.parse::<i32>().ok());
    let trailing = trailing.filter(|number| is_year(*number) && words.len() > 1);
    let is_the_year =
        trailing.is_some() && (trailing == year || (year.is_none() && has_provider_words));
    if is_the_year {
        words.pop();
    }
    CleanName {
        name: words.join(" ").chars().take(MAX_NAME_CHARS).collect(),
        year: year.or(trailing.filter(|_| is_the_year)),
        season,
    }
}

fn is_year(number: i32) -> bool {
    (FIRST_YEAR..=LAST_YEAR).contains(&number)
}

fn is_one_of(word: &str, wanted: &[&str]) -> bool {
    let folded = folded(word);
    wanted.iter().any(|one| *one == folded)
}

fn drop_behind(words: &mut Vec<&str>) {
    while words
        .last()
        .is_some_and(|word| is_one_of(word, &BEHIND_NAME))
        && words.len() > 1
    {
        words.pop();
    }
}

/// `raw` without "(…)" and "[…]", and the year one of them held.
fn without_bracketed_parts(raw: &str) -> (String, Option<i32>) {
    let (mut kept, mut inside) = (String::new(), String::new());
    let (mut depth, mut year) = (0_u32, None);
    for c in raw.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' if depth > 0 => {
                depth -= 1;
                year = year.or(inside.trim().parse().ok().filter(|number| is_year(*number)));
                inside.clear();
                kept.push(' ');
            }
            _ if depth > 0 => inside.push(c),
            _ => kept.push(c),
        }
    }
    if kept.trim().is_empty() {
        // The whole name stands in brackets, or one was never closed.
        return (raw.replace(['(', ')', '[', ']'], " "), year);
    }
    (kept, year)
}

/// Takes "Season 2", "2nd Season" or "الموسم الثاني" and what follows it out of the name.
fn take_season(words: &mut Vec<&str>) -> Option<u32> {
    let at = words
        .iter()
        .skip(1)
        .position(|word| matches!(folded(word).as_str(), "season" | "الموسم"))?
        + 1;
    if let Some(season) = words.get(at + 1).and_then(|word| season_number(word)) {
        words.truncate(at);
        return Some(season);
    }
    let season = words.get(at - 1).and_then(|word| ordinal_number(word))?;
    (at > 1).then(|| {
        words.truncate(at - 1);
        season
    })
}

fn season_number(word: &str) -> Option<u32> {
    let folded = folded(word);
    let ordinal = ORDINALS.iter().position(|one| *one == folded);
    ordinal
        .and_then(|at| u32::try_from(at + 1).ok())
        .or_else(|| {
            folded
                .parse()
                .ok()
                .filter(|number| (1..100).contains(number))
        })
}

/// "2nd", "3rd", "4th".
fn ordinal_number(word: &str) -> Option<u32> {
    let folded = folded(word);
    ["st", "nd", "rd", "th"]
        .iter()
        .find_map(|ending| folded.strip_suffix(ending))
        .and_then(|number| number.parse().ok())
        .filter(|number| (1..100).contains(number))
}

/// Whether two names are the same but for spelling: case, accents, punctuation, spaces, the forms
/// of an Arabic letter and vowel marks.
pub(crate) fn is_same_name(one: &str, other: &str) -> bool {
    let one = folded(&one.replace('&', "and"));
    !one.is_empty() && one == folded(&other.replace('&', "and"))
}

/// The letters and digits of `text` in one spelling, without anything between them.
fn folded(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric() && !is_vowel_mark(*c))
        .map(plain_letter)
        .collect()
}

/// Arabic vowel marks and the stretching line, which many writers leave out.
fn is_vowel_mark(c: char) -> bool {
    matches!(c, '\u{640}' | '\u{64B}'..='\u{65F}' | '\u{670}')
}

/// One letter for all forms of it that writers mix up.
fn plain_letter(c: char) -> char {
    match c {
        'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
        'ى' | 'ی' | 'ئ' => 'ي',
        'ة' | 'ە' => 'ه',
        'ک' => 'ك',
        'ؤ' => 'و',
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' => 'i',
        'ł' => 'l',
        'ñ' | 'ń' | 'ň' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' => 'o',
        'ř' => 'r',
        'ś' | 'ş' | 'š' | 'ș' => 's',
        'ţ' | 'ť' | 'ț' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        other => other,
    }
}

#[cfg(test)]
#[path = "title_name_tests.rs"]
mod tests;
