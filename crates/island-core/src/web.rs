//! Website notifications arrive under the browser's name, with the site's address as one of the text lines.

const BROWSERS: [&str; 8] = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "zen"];

pub fn is_browser(app_id: &str, display: &str) -> bool {
    let words = format!("{app_id} {display}").to_ascii_lowercase();
    words.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| BROWSERS.contains(&w) || w == "edge")
}

/// The host, when a line is nothing but a web address ("web.whatsapp.com", "https://github.com/").
pub fn host_of(line: &str) -> Option<String> {
    let t = line.trim();
    let t = t.strip_prefix("https://").unwrap_or(t);
    let t = t.trim_end_matches('/').to_ascii_lowercase();
    let labels: Vec<&str> = t.split('.').collect();
    let ok_label = |l: &&str| !l.is_empty() && !l.starts_with('-') && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    let tld = labels.last()?;
    (t.len() <= 80 && labels.len() >= 2 && labels.iter().all(ok_label) && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic()))
        .then_some(t)
}

/// Splits the site's line out of a notification's body: `(host, body without that line)`.
pub fn take_origin(body: &str) -> (Option<String>, String) {
    let mut host = None;
    let rest: Vec<&str> = body
        .lines()
        .filter(|l| match (host.is_none(), host_of(l)) {
            (true, Some(h)) => {
                host = Some(h);
                false
            }
            _ => true,
        })
        .collect();
    (host, rest.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browsers_are_recognised_by_whole_words() {
        assert!(is_browser("Chrome", "Google Chrome"));
        assert!(is_browser("MSEdge", "Microsoft Edge"));
        assert!(!is_browser("Spotify.exe", "Spotify"));
        assert!(!is_browser("SearchApp", "Search"));
    }

    #[test]
    fn a_line_that_is_only_an_address_is_the_origin() {
        assert_eq!(take_origin("web.whatsapp.com\nHello"), (Some("web.whatsapp.com".into()), "Hello".into()));
        assert_eq!(take_origin("See you at 3.30").0, None);
        assert_eq!(take_origin("e.g. this").0, None);
        assert_eq!(host_of("192.168.0.1"), None);
    }
}
