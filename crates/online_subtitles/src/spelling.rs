//! Makes names comparable: other writers leave out accents and vowel marks, join or split words and
//! mix up the forms of an Arabic letter.

/// Whether two names are the same but for spelling: case, accents, punctuation, spaces, the forms
/// of an Arabic letter and vowel marks.
pub(crate) fn is_same_name(one: &str, other: &str) -> bool {
    let one = folded(&one.replace('&', "and"));
    !one.is_empty() && one == folded(&other.replace('&', "and"))
}

/// The letters and digits of `text` in one spelling, without anything between them.
pub(crate) fn folded(text: &str) -> String {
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

/// `text` with the digits Arabic and Persian writers use as 0 to 9.
pub(crate) fn with_plain_digits(text: &str) -> String {
    text.chars().map(plain_digit).collect()
}

fn plain_digit(c: char) -> char {
    let value = match c {
        '\u{660}'..='\u{669}' => u32::from(c) - 0x660,
        '\u{6F0}'..='\u{6F9}' => u32::from(c) - 0x6F0,
        _ => return c,
    };
    char::from_digit(value, 10).unwrap_or(c)
}

/// One letter for all forms of it that writers mix up.
fn plain_letter(c: char) -> char {
    match plain_digit(c) {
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

/// The words of `text`, each in one spelling; "and" for "&".
pub(crate) fn folded_words(text: &str) -> Vec<String> {
    text.replace('&', " and ")
        .split(|c: char| !c.is_alphanumeric() && !is_vowel_mark(c))
        .map(folded)
        .filter(|word| !word.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_same_name_spelling_does_not_matter() {
        assert!(is_same_name("Kuruluş: Örnek", "kurulus ornek"));
        assert!(is_same_name("Spider-Sample", "Spidersample"));
        assert!(is_same_name("Tom & Sample", "Tom and Sample"));
        assert!(is_same_name("لعبة المثال", "لعبه المثّال"));
        assert!(is_same_name("کفرناحوم", "كفرناحوم"));
        assert!(is_same_name("أحمد", "احمد"));
        assert!(is_same_name("المثال ٢", "المثال 2"));
        assert!(is_same_name("مثال ۷", "مثال 7"));
    }

    #[test]
    fn is_same_name_other_titles_are_other_titles() {
        assert!(!is_same_name("Sample Film", "Sample Film 2"));
        assert!(!is_same_name("Sample Film", "The Sample Film"));
        assert!(!is_same_name("", ""));
        assert!(!is_same_name("!!!", "???"));
    }

    #[test]
    fn folded_words_are_split_at_everything_but_letters_and_digits() {
        assert_eq!(
            folded_words("Örnek: Film-2 (UHD)"),
            ["ornek", "film", "2", "uhd"]
        );
        assert_eq!(folded_words("Tom&Sample"), ["tom", "and", "sample"]);
        assert_eq!(folded_words("المثّال الكبير"), ["المثال", "الكبير"]);
        assert!(folded_words(" – ").is_empty());
    }
}
