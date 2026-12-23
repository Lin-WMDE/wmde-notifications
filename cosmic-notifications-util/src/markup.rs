use cosmic::{
    cosmic_theme,
    iced::core::text::Span,
    iced::font::{Style, Weight},
};

// Handle break lines, etc. in the future
// Used only in `parse_html` function
fn _prepare_html(text: &str) -> String {
    let text = text
        // handle break lines
        .replace("<br>", "\n")
        .replace("<br/>", "\n")
        .replace("<br />", "\n");

    text.to_owned()
}

// Sanitize only tags allowed by Freedesktop Notification Specifications
// https://specifications.freedesktop.org/notification/1.2/markup.html
// TODO: impl <img> tag handling
fn sanitize_html(tags: &[String], content: &str) -> Span<'static> {
    // `Font::default()` is the fallback family, whatever font the theme has.
    let mut font = cosmic::font::default();
    let mut span = Span::new(content.to_owned());

    for tag in tags {
        match tag.as_str() {
            "b" => font.weight = Weight::Bold,
            "i" => font.style = Style::Italic,
            "u" => span = span.underline(true),
            "a" => {
                let theme = cosmic_theme::Theme::preferred_theme();
                span = span.underline(true).color(theme.accent_text_color());
            }
            _ => {}
        }
    }

    span.font(font)
}

/// Puts the characters back that a sender has to escape in marked up text. Anything that is no
/// entity stays as it is: not every sender escapes a lone ampersand.
fn unescape(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        plain.push_str(&rest[..start]);
        rest = &rest[start..];
        let entity = rest
            .find(';')
            .and_then(|end| Some((entity(&rest[1..end])?, end)));
        let (char, end) = entity.unwrap_or(('&', 0));
        plain.push(char);
        rest = &rest[end + 1..];
    }
    plain.push_str(rest);
    plain
}

/// The entities of XML, which are all that the markup of notifications has.
fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok()?)
        }
    }
}

fn _handle_recursive(
    handle: &tl::NodeHandle,
    parser: &tl::Parser,
    tags: &mut Vec<String>,
    buffer: &mut Vec<Span<'static>>,
) {
    if let Some(node) = handle.get(parser) {
        match node {
            tl::Node::Tag(tag) => {
                let tag_name = tag.name().as_utf8_str();
                tags.push(tag_name.into_owned());

                tag.children().top().iter().for_each(|t| {
                    _handle_recursive(t, parser, tags, buffer);
                });

                tags.pop();
            }
            tl::Node::Raw(bytes) => {
                buffer.push(sanitize_html(tags, &unescape(&bytes.as_utf8_str())));
            }
            _ => {}
        }
    }
}

pub fn html_to_spans(text: &str) -> Vec<Span<'static>> {
    let mut buffer = Vec::new();
    let html = _prepare_html(text);
    let dom = tl::parse(&html, tl::ParserOptions::default());

    if let Ok(vdom) = dom {
        let parser = vdom.parser();
        let elements = vdom.children();
        let mut tags = Vec::new();

        for node_handle in elements {
            _handle_recursive(node_handle, parser, &mut tags, &mut buffer);
        }
    }

    buffer
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(text: &str) -> String {
        html_to_spans(text)
            .iter()
            .map(|span| span.text.as_ref())
            .collect()
    }

    #[test]
    fn escaped_characters_are_shown_as_themselves() {
        assert_eq!(plain("1 &lt; 2 &amp;&amp; 3 &gt; 2"), "1 < 2 && 3 > 2");
        assert_eq!(
            plain("&quot;it&apos;s&quot; &#39;&#x2F;&#39;"),
            "\"it's\" '/'"
        );
        // Unescaped once only.
        assert_eq!(plain("&amp;lt;"), "&lt;");
        // An escaped tag is text and not a tag.
        let spans = html_to_spans("&lt;b&gt;no&lt;/b&gt;");
        assert_eq!(spans.len(), 1);
        assert_eq!(spans[0].text, "<b>no</b>");
    }

    #[test]
    fn what_is_no_entity_stays() {
        for text in [
            "Tom & Jerry",
            "a&b;c",
            "&",
            "&#xD800;",
            "&;",
            "1 & 2 &nosuch; 3",
        ] {
            assert_eq!(plain(text), text);
        }
    }

    #[test]
    fn tags_are_kept_apart_from_the_text() {
        let spans = html_to_spans("one <b>two &amp; three</b>");
        assert_eq!(spans.len(), 2);
        assert_eq!(spans[1].text, "two & three");
        assert_eq!(spans[1].font.map(|font| font.weight), Some(Weight::Bold));
    }

    #[test]
    fn text_is_in_the_font_of_the_theme() {
        let family = cosmic::font::default().family;
        for span in html_to_spans("one <b>two</b> <i>three</i>") {
            assert_eq!(span.font.map(|font| font.family), Some(family));
        }
    }
}
