//! What a browser's Copy Image leaves on the clipboard as HTML: one picture, which the clipboard
//! also holds as pixels, and as text at most the picture's address or its description.

use craft_html::{Lexer, Options, Token, srcset_urls, unescape};

/// HTML longer than this is no copied picture's (one that carries the picture itself aside, which
/// is then read as the page it is).
const MAX_BYTES: usize = 64 << 10;

const OPTIONS: Options<'static> = Options { limits: craft_html::Limits::DEFAULT, drop: &["script", "style", "title", "xml"], raw_text: &[] };

/// Whether any text shows in `html`.
pub fn has_text(html: &str) -> bool {
    Lexer::with(html, OPTIONS).any(|t| matches!(t, Token::Text(t) if !unescape(t).trim().is_empty()))
}

/// Whether `html` is one picture and nothing else, and `text`, the same copy's text, only names it:
/// its address, its description or both.
pub fn is_named_picture(html: &str, text: &str) -> bool {
    if html.len() > MAX_BYTES {
        return false;
    }
    let mut picture = None;
    for token in Lexer::with(html, OPTIONS) {
        match token {
            Token::Start(tag) if tag.name == "img" => {
                if picture.replace(tag).is_some() {
                    return false;
                }
            }
            Token::Text(t) if !unescape(t).trim().is_empty() => return false,
            _ => {}
        }
    }
    let Some(tag) = picture else { return false };
    let attr = |name: &str| tag.attr(name).unwrap_or_default();
    let (src, alt, text) = (attr("src"), attr("alt"), text.trim());
    [src.trim(), alt.trim(), attr("title").trim()].contains(&text)
        || srcset_urls(&attr("srcset")).any(|url| url.trim() == text)
        || text.split_once('\n').is_some_and(|(address, description)| address.trim() == src.trim() && description.trim() == alt.trim())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browsers_copied_picture_is_told_from_a_selection() {
        let url = "https://example.test/a.png";
        let img = format!(r#"<meta charset='utf-8'><img src="{url}" alt="A cat" title="Tip" srcset="big.png 2x">"#);
        for text in [url, "A cat", "Tip", "big.png", "https://example.test/a.png\r\nA cat"] {
            assert!(is_named_picture(&img, text), "{text}");
        }
        assert!(!is_named_picture(&img, "Something else"));
        assert!(!is_named_picture(&format!("<p>Look: {img}</p>"), url), "text beside it");
        assert!(!is_named_picture(&format!("{img}{img}"), url), "two pictures");
        assert!(!is_named_picture("<p>no picture</p>", "no picture"));
        assert!(!is_named_picture("", ""));
        assert!(!is_named_picture(&format!("{img}{}", " ".repeat(MAX_BYTES)), url));
    }

    #[test]
    fn only_shown_text_counts() {
        assert!(has_text("<p><b>x</b></p>") && has_text("a &amp; b"));
        for none in ["", "<img src=x>", "<style>p { color: red }</style><p>&nbsp;\n</p>", "<title>Page</title><table><tr><td></table>"] {
            assert!(!has_text(none), "{none}");
        }
    }
}
