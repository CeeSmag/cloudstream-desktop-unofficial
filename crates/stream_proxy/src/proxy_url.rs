//! The addresses the player is given: `http://127.0.0.1:<port>/s/<token>/<id>.<extension>`.
//!
//! The address carries no part of the real URL (a signed link would end up in the player's log);
//! `<id>` is a number the session maps back to it.

/// The first path segment of every proxied address.
const ROUTE: &str = "s";
/// Second path segment for a DASH template expansion (`/s/<token>/t/<id>/<args...>.<ext>`).
const TEMPLATE_ROUTE: &str = "t";

/// Which entry of a session a request points to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ProxiedRoute {
    /// Static registered URL (`/s/<token>/<id>.<ext>`).
    Static { id: usize },
    /// Expanded DASH `SegmentTemplate` (`/s/<token>/t/<id>/<arg0>/.../<argN>.<ext>`).
    Template { id: usize, args: Vec<String> },
}

/// Where a request points inside the proxy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProxiedPath {
    pub(crate) token: String,
    pub(crate) route: ProxiedRoute,
}

impl ProxiedPath {
    pub(crate) fn id(&self) -> usize {
        match &self.route {
            ProxiedRoute::Static { id } | ProxiedRoute::Template { id, .. } => *id,
        }
    }
}

/// The address the player opens for entry `id` of the session `token`.
pub(crate) fn proxied_url(port: u16, token: &str, id: usize, extension: &str) -> String {
    format!("http://127.0.0.1:{port}/{ROUTE}/{token}/{id}.{extension}")
}

/// Reads the path of a request (a query string is ignored); `None` for anything else.
pub(crate) fn parse_path(target: &str) -> Option<ProxiedPath> {
    let path = target.split('?').next()?;
    let mut parts = path.strip_prefix('/')?.split('/');
    if parts.next()? != ROUTE {
        return None;
    }
    let token = parts.next().filter(|token| is_token(token))?.to_owned();
    let third = parts.next()?;
    if third == TEMPLATE_ROUTE {
        return parse_template_route(token, parts);
    }
    let (id, extension) = third.split_once('.')?;
    let id = id.parse().ok()?;
    if parts.next().is_some() || !is_extension(extension) {
        return None;
    }
    Some(ProxiedPath {
        token,
        route: ProxiedRoute::Static { id },
    })
}

fn parse_template_route<'a>(
    token: String,
    mut parts: impl Iterator<Item = &'a str>,
) -> Option<ProxiedPath> {
    let id: usize = parts.next()?.parse().ok()?;
    let rest: Vec<&str> = parts.collect();
    let (last, prefix) = rest.split_last()?;
    let (last_arg, extension) = last.rsplit_once('.')?;
    if !is_extension(extension) {
        return None;
    }
    let mut args = Vec::with_capacity(rest.len());
    for seg in prefix {
        if seg.is_empty() || *seg == "." || *seg == ".." {
            return None;
        }
        args.push((*seg).to_owned());
    }
    if last_arg.is_empty() || last_arg == "." || last_arg == ".." {
        return None;
    }
    args.push(last_arg.to_owned());
    Some(ProxiedPath {
        token,
        route: ProxiedRoute::Template { id, args },
    })
}

fn is_extension(extension: &str) -> bool {
    !extension.is_empty() && extension.chars().all(|c| c.is_ascii_alphanumeric())
}

fn is_token(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_path_reads_back_what_proxied_url_wrote() {
        let url = proxied_url(5000, "abc123", 42, "ts");
        assert_eq!(url, "http://127.0.0.1:5000/s/abc123/42.ts");
        let path = url
            .strip_prefix("http://127.0.0.1:5000")
            .expect("the prefix");
        assert_eq!(
            parse_path(path),
            Some(ProxiedPath {
                token: "abc123".to_owned(),
                route: ProxiedRoute::Static { id: 42 },
            })
        );
    }

    #[test]
    fn parse_path_parses_dash_template_routes() {
        assert_eq!(
            parse_path("/s/ab12/t/5/v1080/00042.m4s"),
            Some(ProxiedPath {
                token: "ab12".to_owned(),
                route: ProxiedRoute::Template {
                    id: 5,
                    args: vec!["v1080".to_owned(), "00042".to_owned()],
                },
            })
        );
        assert_eq!(parse_path("/s/ab12/t/5/../00042.m4s"), None);
        assert_eq!(parse_path("/s/ab12/t/5/.m4s"), None);
    }

    #[test]
    fn parse_path_ignores_a_query_string() {
        assert_eq!(
            parse_path("/s/ab/7.m3u8?x=1").map(|path| path.id()),
            Some(7)
        );
    }

    #[test]
    fn parse_path_rejects_other_routes_and_malformed_paths() {
        for target in [
            "/",
            "/s",
            "/s/ab",
            "/s/ab/",
            "/s/ab/x.ts",
            "/s/ab/1",
            "/s/ab/1.ts/more",
            "/s//1.ts",
            "/s/zz/1.ts",
            "/other/ab/1.ts",
            "s/ab/1.ts",
            "/s/ab/-1.ts",
            "/s/ab/1.t s",
            "/s/ab/../1.ts",
        ] {
            assert_eq!(parse_path(target), None, "{target:?}");
        }
    }

    #[test]
    fn parse_path_rejects_an_id_too_big_for_a_number() {
        assert_eq!(parse_path("/s/ab/99999999999999999999999999.ts"), None);
    }
}
