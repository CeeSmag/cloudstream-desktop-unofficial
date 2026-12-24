//! How a plugin's web page introduces itself to a site. Plugins choose the name (`User-Agent`) they
//! also use for their own requests, because sites tie a sign-in to it; everything else a browser
//! says about itself has to fit that name.

use serde_json::{json, Value};

/// The browser's name and version as sites are told them.
struct Product {
    brand: &'static str,
    version: String,
}

/// Parameters of the browser's `Emulation.setUserAgentOverride` for this name.
pub fn identity_override(user_agent: &str) -> Value {
    let platform = Platform::of(user_agent);
    let mut identity = json!({
        "userAgent": user_agent,
        "platform": platform.script_name,
    });
    // Other browsers say nothing more about themselves than their name.
    if let (Some(product), Some(all)) = (product_of(user_agent), identity.as_object_mut()) {
        let details = details(&product, &platform, user_agent);
        all.insert("userAgentMetadata".to_owned(), details);
    }
    identity
}

fn details(product: &Product, platform: &Platform, user_agent: &str) -> Value {
    let major = product.version.split('.').next().unwrap_or_default();
    let brands = |version: &str, other: &str| {
        json!([
            {"brand": "Chromium", "version": version},
            {"brand": product.brand, "version": version},
            {"brand": "Not_A Brand", "version": other},
        ])
    };
    let is_mobile = user_agent.contains(" Mobile");
    let is_phone = platform.name == "Android";
    json!({
        "brands": brands(major, "24"),
        "fullVersionList": brands(&product.version, "24.0.0.0"),
        "platform": platform.name,
        "platformVersion": platform.version,
        "architecture": if is_phone { "" } else { "x86" },
        "bitness": if is_phone { "" } else { "64" },
        "model": platform.model,
        "mobile": is_mobile,
        "wow64": false,
    })
}

fn product_of(user_agent: &str) -> Option<Product> {
    let version = |name: &str| {
        let (_, rest) = user_agent.split_once(name)?;
        let version = rest.split(' ').next()?;
        let is_version = version.starts_with(|c: char| c.is_ascii_digit());
        is_version.then(|| version.to_owned())
    };
    let chrome = version("Chrome/")?;
    let brand = if user_agent.contains("; wv)") {
        "Android WebView"
    } else if version("Edg/").is_some() {
        "Microsoft Edge"
    } else {
        "Google Chrome"
    };
    Some(Product {
        brand,
        version: chrome,
    })
}

/// The system a browser's name speaks of.
struct Platform {
    name: &'static str,
    /// `navigator.platform`.
    script_name: &'static str,
    version: String,
    model: String,
}

impl Platform {
    fn of(user_agent: &str) -> Self {
        let system = user_agent
            .split_once('(')
            .and_then(|(_, rest)| rest.split_once(')'))
            .map(|(system, _)| system)
            .unwrap_or_default();
        let plain = |name, script_name, version: &str| Self {
            name,
            script_name,
            version: version.to_owned(),
            model: String::new(),
        };
        if system.contains("Android") {
            Self::android(system)
        } else if system.contains("Windows") {
            plain("Windows", "Win32", "10.0.0")
        } else if system.contains("Mac OS X") {
            plain("macOS", "MacIntel", "14.0.0")
        } else {
            plain("Linux", "Linux x86_64", "")
        }
    }

    /// `Linux; Android 12; Pixel 6 Build/SD1A; wv`
    fn android(system: &str) -> Self {
        let mut parts = system.split(';').map(str::trim);
        let version = parts
            .find_map(|part| part.strip_prefix("Android "))
            .unwrap_or("10");
        let model = parts.next().unwrap_or_default();
        let model = model.split(" Build/").next().unwrap_or_default();
        Self {
            name: "Android",
            script_name: "Linux armv81",
            version: match version.matches('.').count() {
                0 => format!("{version}.0.0"),
                1 => format!("{version}.0"),
                _ => version.to_owned(),
            },
            model: model.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PHONE: &str = "Mozilla/5.0 (Linux; Android 12; Pixel 6) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.6367.82 Mobile Safari/537.36";
    const WEB_VIEW: &str = "Mozilla/5.0 (Linux; Android 8.1; SM-T1 Build/X9; wv) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Chrome/120.0.1.2 Safari/537.36";
    const EDGE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0";
    const FIREFOX: &str = "Mozilla/5.0 (X11; Linux x86_64; rv:130.0) Gecko/20100101 Firefox/130.0";

    #[test]
    fn a_phone_is_a_phone_in_every_detail() {
        let identity = identity_override(PHONE);
        assert_eq!(identity["userAgent"], PHONE);
        assert_eq!(identity["platform"], "Linux armv81");
        let version = |number: &str, other: &str| {
            json!([
                {"brand": "Chromium", "version": number},
                {"brand": "Google Chrome", "version": number},
                {"brand": "Not_A Brand", "version": other},
            ])
        };
        let details = json!({
            "brands": version("124", "24"),
            "fullVersionList": version("124.0.6367.82", "24.0.0.0"),
            "platform": "Android",
            "platformVersion": "12.0.0",
            "architecture": "",
            "bitness": "",
            "model": "Pixel 6",
            "mobile": true,
            "wow64": false,
        });
        assert_eq!(identity["userAgentMetadata"], details);
    }

    #[test]
    fn a_web_view_and_a_tablet_keep_what_they_are() {
        let details = &identity_override(WEB_VIEW)["userAgentMetadata"];
        assert_eq!(details["brands"][1]["brand"], "Android WebView");
        assert_eq!(details["platformVersion"], "8.1.0");
        assert_eq!(details["model"], "SM-T1");
        assert_eq!(details["mobile"], false);
    }

    #[test]
    fn a_desktop_browser_is_one() {
        let identity = identity_override(EDGE);
        let details = &identity["userAgentMetadata"];
        assert_eq!(identity["platform"], "Win32");
        assert_eq!(details["platform"], "Windows");
        assert_eq!(details["brands"][1]["brand"], "Microsoft Edge");
        assert_eq!(
            (&details["bitness"], &details["mobile"]),
            (&json!("64"), &json!(false))
        );
        let mac =
            identity_override("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) Chrome/120.0.0.0");
        assert_eq!(mac["platform"], "MacIntel");
    }

    #[test]
    fn a_browser_without_such_details_gives_none() {
        for name in [FIREFOX, "MyPlugin/1.0", "", "Chrome/ (", "x Chrome/beta"] {
            let identity = identity_override(name);
            assert_eq!(identity["userAgent"], name);
            assert!(identity.get("userAgentMetadata").is_none(), "{name}");
        }
        assert_eq!(identity_override(FIREFOX)["platform"], "Linux x86_64");
    }
}
