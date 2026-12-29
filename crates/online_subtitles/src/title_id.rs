//! Ids of titles, checked so they are safe to put in an address.

/// Whose numbering an id belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum IdService {
    /// IMDb, `tt` and digits.
    Imdb,
    /// TheMovieDB; films and series are numbered apart.
    Tmdb,
    /// MyAnimeList; every season of a series has its own number.
    Mal,
}

/// The id of a title in one service. Only well-formed ids can be made, so nothing a provider sends
/// can smuggle anything else into an address.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct TitleId {
    service: IdService,
    text: String,
}

fn is_number(text: &str) -> bool {
    (1..=10).contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit())
}

impl TitleId {
    /// An IMDb id: `tt` and 5 to 12 digits.
    pub fn imdb(text: &str) -> Option<Self> {
        let text = text.trim();
        let digits = text.strip_prefix("tt")?;
        let is_id =
            (5..=12).contains(&digits.len()) && digits.bytes().all(|byte| byte.is_ascii_digit());
        is_id.then(|| Self::new(IdService::Imdb, text))
    }

    /// A TheMovieDB id: 1 to 10 digits.
    pub fn tmdb(text: &str) -> Option<Self> {
        let text = text.trim();
        is_number(text).then(|| Self::new(IdService::Tmdb, text))
    }

    /// A MyAnimeList id: 1 to 10 digits.
    pub fn mal(text: &str) -> Option<Self> {
        let text = text.trim();
        is_number(text).then(|| Self::new(IdService::Mal, text))
    }

    fn new(service: IdService, text: &str) -> Self {
        Self {
            service,
            text: text.to_owned(),
        }
    }

    pub(crate) fn service(&self) -> IdService {
        self.service
    }

    pub(crate) fn text(&self) -> &str {
        &self.text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_id_well_formed_ids_are_kept() {
        assert_eq!(
            TitleId::imdb(" tt1234567 ").map(|id| id.text),
            Some("tt1234567".into())
        );
        assert_eq!(TitleId::tmdb("42").map(|id| id.text), Some("42".into()));
        assert_eq!(
            TitleId::mal("21").map(|id| id.service),
            Some(IdService::Mal)
        );
    }

    #[test]
    fn title_id_anything_that_could_change_an_address_is_refused() {
        for text in [
            "",
            "tt",
            "tt12",
            "1234567",
            "tt12345678901234",
            "tt123456/../get",
            "tt1234567?ai=only",
            "tt١٢٣٤٥٦٧",
        ] {
            assert_eq!(TitleId::imdb(text), None, "{text}");
        }
        for text in ["", "-1", "1/season/2", "12345678901", "4 2", "٤٢", "0x10"] {
            assert_eq!(TitleId::tmdb(text), None, "{text}");
            assert_eq!(TitleId::mal(text), None, "{text}");
        }
    }
}
