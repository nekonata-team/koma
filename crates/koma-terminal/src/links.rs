use libghostty_vt::point::{Coordinate, Point, Space};
use libghostty_vt::screen::{cell, CellContentTag, CellWide};
use libghostty_vt::Terminal;

const MAX_LINK_BYTES: usize = 4096;

pub(crate) fn link_at(term: &Terminal<'_, '_>, point: Point) -> Option<String> {
    let cell = term.grid_ref(point).ok()?;
    let mut coord = term.point_from_grid_ref(cell, Space::Screen).ok()??;
    match cell.cell().ok()?.wide().ok()? {
        CellWide::SpacerTail => coord.x = coord.x.checked_sub(1)?,
        CellWide::SpacerHead => return None,
        _ => {}
    }
    let cell = term.grid_ref(Point::Screen(coord)).ok()?;
    if cell.cell().ok()?.has_hyperlink().ok()? {
        let mut buf = [0; MAX_LINK_BYTES];
        let len = cell.hyperlink_uri(&mut buf).ok()?;
        let url = std::str::from_utf8(buf.get(..len)?).ok()?;
        return is_web_url(url).then(|| url.to_owned());
    }

    let cols = term.cols().ok()?;
    let cell_at = |x, y| term.grid_ref(Point::Screen(Coordinate { x, y })).ok();
    let max_rows = (MAX_LINK_BYTES / usize::from(cols).max(1)).max(1) as u32;
    let mut first = coord.y;
    while first > 0 && cell_at(0, first - 1)?.row().ok()?.is_wrapped().ok()? {
        first -= 1;
        if coord.y - first >= max_rows {
            return None;
        }
    }

    let mut text = String::new();
    let mut offset = 0;
    let mut cluster = ['\0'; 32];
    for y in first..first.saturating_add(max_rows) {
        for x in 0..cols {
            let cell = cell_at(x, y)?;
            let (wide, tag, ch) = cell
                .cell()
                .ok()?
                .get_multi((cell::Wide, cell::ContentTag, cell::Codepoint))
                .ok()?;
            if x == coord.x && y == coord.y {
                offset = text.len();
            }
            if !matches!(wide, CellWide::SpacerHead | CellWide::SpacerTail) {
                if tag == CellContentTag::CodepointGrapheme {
                    let len = cell.graphemes(&mut cluster).ok()?;
                    text.extend(cluster[..len].iter().copied());
                } else {
                    text.push(ch);
                }
            }
        }
        if !cell_at(0, y)?.row().ok()?.is_wrapped().ok()? {
            return plain_url_at(&text, offset).map(str::to_owned);
        }
    }
    None
}

fn delimiter(ch: char) -> bool {
    ch.is_whitespace() || ch.is_control() || matches!(ch, '<' | '>' | '"' | '\'' | '`')
}

fn is_web_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        && rest.starts_with(|ch: char| !matches!(ch, '/' | '?' | '#'))
        && url.len() <= MAX_LINK_BYTES
        && !url.chars().any(delimiter)
}

fn plain_url_at(line: &str, offset: usize) -> Option<&str> {
    let prefix = line.get(..offset)?;
    let start = prefix
        .char_indices()
        .rfind(|(_, ch)| delimiter(*ch))
        .map_or(0, |(index, ch)| index + ch.len_utf8());
    let end = line
        .get(offset..)?
        .find(delimiter)
        .map_or(line.len(), |i| offset + i);
    let token = line.get(start..end)?;
    let scheme = token.find("://")?;
    let head = &token[..scheme];
    let scheme_start = head
        .char_indices()
        .rfind(|(_, ch)| !ch.is_ascii_alphanumeric() && !matches!(ch, '+' | '-' | '.'))
        .map_or(0, |(i, ch)| i + ch.len_utf8());
    let url = token[scheme_start..].trim_end_matches(['.', ',', ';', '!', '?']);
    let mut url = url;
    while let Some((open, close)) = match url.as_bytes().last()? {
        b')' => Some((b'(', b')')),
        b']' => Some((b'[', b']')),
        b'}' => Some((b'{', b'}')),
        _ => None,
    } {
        if url.bytes().filter(|b| *b == close).count() <= url.bytes().filter(|b| *b == open).count()
        {
            break;
        }
        url = &url[..url.len() - 1];
    }
    let start = start + scheme_start;
    (offset >= start && offset < start + url.len() && is_web_url(url)).then_some(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_urls_exclude_surrounding_punctuation() {
        let line = "See (https://example.org/docs(a)?x=1&y=2).";
        assert_eq!(
            plain_url_at(line, 12),
            Some("https://example.org/docs(a)?x=1&y=2")
        );
        assert_eq!(plain_url_at(line, 4), None);
        assert_eq!(plain_url_at(line, line.len() - 2), None);
        assert_eq!(plain_url_at("file:///etc/hosts", 7), None);
    }

    #[test]
    fn terminal_links_follow_cells_and_only_open_web_urls() {
        let mut term = Terminal::new(16, 8).unwrap();
        term.vt_write(b"https://example.org/wrapped\r\n");
        term.vt_write(b"\x1b]8;;https://example.org/target\x1b\\label\x1b]8;;\x1b\\\r\n");
        term.vt_write(b"\x1b]8;;file:///etc/hosts\x1b\\https://foo.org\x1b]8;;\x1b\\");
        let at = |x, y| link_at(&term, Point::Viewport(Coordinate { x, y }));
        assert_eq!(at(1, 0).as_deref(), Some("https://example.org/wrapped"));
        assert_eq!(at(1, 1).as_deref(), Some("https://example.org/wrapped"));
        assert_eq!(at(1, 2).as_deref(), Some("https://example.org/target"));
        assert_eq!(at(1, 3), None);
    }
}
