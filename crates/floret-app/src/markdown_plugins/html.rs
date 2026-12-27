//! The little that Floret has to know itself about HTML in a note. `TextView` draws it.

use std::iter;
use std::ops::Range;

use floret_core::markdown::excerpt;

/// `<name …>`, `</name>`, or a comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Tag {
    pub range: Range<usize>,
    pub is_end: bool,
    /// Nothing in a comment.
    name: Range<usize>,
}

impl Tag {
    pub fn is(&self, name: &str, html: &str) -> bool {
        html[self.name.clone()].eq_ignore_ascii_case(name)
    }

    /// Whether it has the attribute `name`, whatever its value is.
    pub fn has(&self, name: &str, html: &str) -> bool {
        attributes(html, self).any(|(at, _)| html[at].eq_ignore_ascii_case(name))
    }
}

/// The tags in a piece of HTML, in their order.
pub(super) fn tags(html: &str) -> impl Iterator<Item = Tag> {
    let mut from = 0;
    iter::from_fn(move || {
        loop {
            let start = from + html[from..].find('<')?;
            let behind = &html[start + 1..];
            if let Some(comment) = behind.strip_prefix("!--") {
                let len = comment.find("-->").map(|len| len + "<!---->".len());
                from = len.map_or(html.len(), |len| start + len);
                return Some(Tag {
                    range: start..from,
                    is_end: false,
                    name: start..start,
                });
            }
            let is_end = behind.starts_with('/');
            let name_start = start + 1 + usize::from(is_end);
            let name = &html[name_start..];
            if !name.starts_with(|c: char| c.is_ascii_alphabetic()) {
                // Only a sign, as in `1 < 2`.
                from = start + 1;
                continue;
            }
            let is_other = |c: char| !c.is_ascii_alphanumeric() && c != '-';
            let name_end = name_start + name.find(is_other).unwrap_or(name.len());
            from = end_of_tag(html, name_end);
            return Some(Tag {
                range: start..from,
                is_end,
                name: name_start..name_end,
            });
        }
    })
}

/// Right behind the `>` of a tag. One in quotes does not count.
fn end_of_tag(html: &str, from: usize) -> usize {
    let mut quote = None;
    for (at, byte) in html.bytes().enumerate().skip(from) {
        match quote {
            Some(open) if open == byte => quote = None,
            Some(_) => {}
            None => match byte {
                b'>' => return at + 1,
                b'"' | b'\'' => quote = Some(byte),
                _ => {}
            },
        }
    }
    html.len()
}

/// Where the names of the attributes of a tag are, and their values.
fn attributes(html: &str, tag: &Tag) -> impl Iterator<Item = (Range<usize>, Option<Range<usize>>)> {
    let bytes = &html.as_bytes()[..tag.range.end];
    // Where the bytes end that are like this, from `at` on.
    let behind = move |at: usize, is_one: fn(&u8) -> bool| {
        at + bytes[at..].iter().take_while(|byte| is_one(byte)).count()
    };
    let mut at = tag.name.end;
    iter::from_fn(move || {
        at = behind(at, |byte| byte.is_ascii_whitespace() || *byte == b'/');
        let start = at;
        at = behind(at, |byte| {
            !byte.is_ascii_whitespace() && !matches!(byte, b'=' | b'/' | b'>')
        });
        let name = start..at;
        if name.is_empty() {
            return None;
        }
        let sign = behind(at, u8::is_ascii_whitespace);
        if bytes.get(sign) != Some(&b'=') {
            return Some((name, None));
        }
        at = behind(sign + 1, u8::is_ascii_whitespace);
        let value = match bytes.get(at) {
            Some(quote @ (b'"' | b'\'')) => {
                let start = at + 1;
                let len = bytes[start..].iter().position(|byte| byte == quote);
                let end = len.map_or(bytes.len(), |len| start + len);
                at = (end + 1).min(bytes.len());
                start..end
            }
            _ => {
                let start = at;
                at = behind(at, |byte| !byte.is_ascii_whitespace() && *byte != b'>');
                start..at
            }
        };
        Some((name, Some(value)))
    })
}

/// Where the addresses of the images in a piece of HTML are.
pub(super) fn image_sources(html: &str) -> Vec<Range<usize>> {
    let images = tags(html).filter(|tag| tag.is("img", html));
    images
        .filter_map(|image| {
            let (_, source) = attributes(html, &image)
                .find(|(name, _)| html[name.clone()].eq_ignore_ascii_case("src"))?;
            source
        })
        .collect()
}

/// Whether there is nothing in a piece of a note but space, and what stands in front of the
/// lines of a quote.
pub(super) fn is_blank(text: &str) -> bool {
    text.chars().all(|c| c.is_whitespace() || c == '>')
}

/// Whether there is anything to see in a piece of HTML.
pub(super) fn is_visible(html: &str) -> bool {
    let mut from = 0;
    for tag in tags(html) {
        let is_drawn = ["img", "hr"].iter().any(|name| tag.is(name, html));
        if is_drawn || !is_blank(&html[from..tag.range.start]) {
            return true;
        }
        from = tag.range.end;
    }
    !is_blank(&html[from..])
}

/// What there is to read in a piece of HTML, on one line.
pub(super) fn text_of(html: &str) -> String {
    let mut text = String::new();
    let mut from = 0;
    for tag in tags(html) {
        text.push_str(&html[from..tag.range.start]);
        from = tag.range.end;
    }
    text.push_str(&html[from..]);

    // Characters such as `&amp;` are written the same way in Markdown, which can read them.
    // Nothing else there is meant as Markdown. With a letter in front of it, nothing that
    // only counts at the start of a line does.
    let mut markdown = String::from("x");
    for line in text.lines() {
        markdown.push(' ');
        for c in line.trim_start_matches([' ', '\t', '>']).chars() {
            if c.is_ascii_punctuation() && !matches!(c, '&' | '#' | ';') {
                markdown.push('\\');
            }
            markdown.push(c);
        }
    }
    let text = excerpt(&markdown, usize::MAX);
    text.trim_start_matches('x').trim_start().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_found_with_their_attributes() {
        let html = "<!-- <b> --> 1 < 2 <Details class='a > b' open><br/></details ><a";
        let found: Vec<_> = tags(html)
            .map(|tag| (&html[tag.range.clone()], tag.is_end))
            .collect();
        assert_eq!(
            found,
            [
                ("<!-- <b> -->", false),
                ("<Details class='a > b' open>", false),
                ("<br/>", false),
                ("</details >", true),
                ("<a", false),
            ]
        );
        let details = tags(html).nth(1).expect("found");
        assert!(details.is("details", html) && !details.is("detail", html));
        for (tag, is_open) in [
            ("<details open>", true),
            ("<details\n  OPEN='' class=x>", true),
            ("<details class=\"now open\">", false),
            ("<details data-open=1 title=open>", false),
            ("<details>", false),
        ] {
            let details = tags(tag).next().expect("found");
            assert_eq!(details.has("open", tag), is_open, "{tag}");
        }
    }

    #[test]
    fn images_say_where_they_come_from() {
        let html = "<p title='src=no'><img alt=\"src='x'\" src = \"a b.png\"/><IMG SRC=c/d.png>\
                    <img data-src='no'><img src='open";
        let sources: Vec<_> = image_sources(html)
            .into_iter()
            .map(|at| &html[at])
            .collect();
        assert_eq!(sources, ["a b.png", "c/d.png", "open"]);
    }

    #[test]
    fn the_text_is_what_there_is_to_read() {
        for (html, text) in [
            ("Title", "Title"),
            (" <b>Bold</b> and\n> <i>more</i> ", "Bold and more"),
            ("a &amp; b &lt;c&gt; &#8482;", "a & b <c> ™"),
            ("**1.** `x` _y_ #z \\", "**1.** `x` _y_ #z \\"),
            ("x xx", "x xx"),
            ("<img src='a.png'>", ""),
            ("", ""),
        ] {
            assert_eq!(text_of(html), text, "{html}");
        }
    }

    #[test]
    fn tags_alone_are_nothing_to_see() {
        for html in ["", "\n> ", "<p>", "</p>\n<br><!-- no -->"] {
            assert!(!is_visible(html), "{html}");
        }
        for html in [
            "a",
            "<p>a",
            "<b></b>a<b>",
            "<p><img src='a.png'></p>",
            "<hr>",
        ] {
            assert!(is_visible(html), "{html}");
        }
    }
}
