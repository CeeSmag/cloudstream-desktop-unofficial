//! Which country's flag stands for a language: a port of the official app's
//! `SubtitleHelper.lang2country`. A language whose code is already its country (`es`, `fr`)
//! is not listed; the flag rule tries the code itself.

/// Language (or region) code, lowercase -> ISO 3166-1 alpha-2 country. When a code is listed
/// twice the later entry wins, as in the official map.
#[rustfmt::skip]
pub(crate) const LANGUAGE_COUNTRIES: &[(&str, &str)] = &[
    ("419", "ES"), ("aa", "ET"), ("af", "ZA"), ("agq", "CM"), ("ajp", "SY"), ("ak", "GH"),
    ("am", "ET"), ("an", "ES"), ("apc", "SY"), ("ar", "AE"), ("arg", "ES"), ("ars", "SA"),
    ("as", "IN"), ("asa", "TZ"), ("av", "RU"), ("ay", "BO"), ("azb", "AZ"), ("bas", "CM"),
    ("be", "BY"), ("bem", "ZM"), ("bez", "IT"), ("bm", "ML"), ("bn", "BD"), ("bo", "CN"),
    ("br", "FR"), ("brx", "IN"), ("bs", "BA"), ("ca", "ES"), ("cgg", "UG"), ("chr", "US"),
    ("ckb", "IQ"), ("cnr", "ME"), ("cs", "CZ"), ("cy", "GB"), ("da", "DK"), ("dav", "KE"),
    ("dje", "NE"), ("dua", "CM"), ("dyo", "SN"), ("dz", "BT"), ("ea", "ES"), ("ebu", "KE"),
    ("ee", "GH"), ("el", "GR"), ("en", "GB"), ("et", "EE"), ("eu", "ES"), ("ewo", "CM"),
    ("ex", "ES"), ("ext", "ES"), ("fa", "IR"), ("ff", "CN"), ("fil", "PH"), ("fj", "FJ"),
    ("ga", "IE"), ("gd", "GB"), ("gl", "ES"), ("gn", "PY"), ("gsw", "CH"), ("gu", "IN"),
    ("guz", "KE"), ("gv", "GB"), ("ha", "NG"), ("haw", "US"), ("he", "IL"), ("hi", "IN"),
    ("hy", "AM"), ("ig", "NG"), ("ii", "CN"), ("in", "ID"), ("ita", "IT"), ("iw", "IL"),
    ("ja", "JP"), ("jmc", "TZ"), ("jv", "ID"), ("jvn", "ID"), ("ka", "GE"), ("kab", "DZ"),
    ("kam", "KE"), ("kde", "TZ"), ("kea", "CV"), ("kg", "CD"), ("khq", "ML"), ("ki", "KE"),
    ("kk", "KZ"), ("kl", "GL"), ("kln", "KE"), ("km", "KH"), ("kn", "IN"), ("ko", "KR"),
    ("kok", "IN"), ("kr", "TD"), ("ks", "IN"), ("ksb", "TZ"), ("ksf", "CM"), ("ku", "IQ"),
    ("kw", "GB"), ("ky", "KG"), ("la", "IT"), ("lag", "TZ"), ("lat", "IT"), ("lat", "LV"),
    ("lb", "LU"), ("lg", "UG"), ("ln", "CG"), ("lo", "LA"), ("ltz", "LU"), ("lu", "CD"),
    ("luo", "KE"), ("luy", "KE"), ("ma", "IN"), ("mas", "TZ"), ("mer", "KE"), ("mfe", "MU"),
    ("mgh", "MZ"), ("ml", "IN"), ("mni", "IN"), ("mr", "IN"), ("ms", "MY"), ("mua", "CM"),
    ("my", "MM"), ("naq", "NA"), ("nb", "NO"), ("nd", "ZW"), ("ne", "NP"), ("nmg", "CM"),
    ("nn", "NO"), ("nr", "ZA"), ("nus", "SD"), ("nv", "US"), ("ny", "MW"), ("nyn", "UG"),
    ("oc", "ES"), ("oci", "ES"), ("om", "ET"), ("or", "IN"), ("pa", "IN"), ("pa", "PK"),
    ("pan", "IN"), ("pb", "BR"), ("pm", "MZ"), ("por", "PT"), ("pr", "AF"), ("prs", "AF"),
    ("ps", "AF"), ("qu", "PE"), ("que", "PE"), ("rm", "CH"), ("rn", "BI"), ("rof", "TZ"),
    ("rwk", "TZ"), ("sa", "IN"), ("san", "IN"), ("saq", "KE"), ("sat", "IN"), ("sbp", "TZ"),
    ("sd", "PK"), ("sdn", "PK"), ("se", "NO"), ("seh", "MZ"), ("ses", "ML"), ("sg", "CF"),
    ("shi", "MA"), ("si", "LK"), ("sl", "SI"), ("sm", "WS"), ("smo", "WS"), ("sn", "ZW"),
    ("sp", "ES"), ("sq", "AL"), ("sr", "RS"), ("st", "LS"), ("su", "ID"), ("sv", "SE"),
    ("sw", "TZ"), ("swc", "CD"), ("ta", "IN"), ("tat", "RU"), ("tdt", "TL"), ("te", "IN"),
    ("teo", "UG"), ("tg", "TJ"), ("tgk", "TJ"), ("ti", "ET"), ("tk", "TM"), ("tl", "PH"),
    ("tm-td", "TL"), ("tn", "ZA"), ("ts", "ZA"), ("tso", "ZA"), ("tt", "RU"), ("tuk", "TM"),
    ("twq", "NE"), ("tzm", "MA"), ("uk", "UA"), ("ur", "PK"), ("vai", "LR"), ("vi", "VN"),
    ("vun", "TZ"), ("wo", "SN"), ("xh", "ZA"), ("xho", "ZA"), ("xog", "UG"), ("yav", "CM"),
    ("yo", "NG"), ("yue", "CN"), ("za", "CN"), ("zh-hans", "CN"), ("zh-hant", "TW"), ("zh", "CN"),
    ("zha", "CN"), ("zu", "ZA"),
];
