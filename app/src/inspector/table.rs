//! The first rows of a file that is a table: values with commas or tabs between
//! them, a list of flat objects in JSON, or a database of SQLite.
use super::*;
use std::io::{self, Read as _};

mod sqlite;

/// Nobody reads on for longer in a preview.
const ROWS: usize = 500;
const COLUMNS: usize = 64;
/// How much of a file is read for them.
const BYTES: usize = 1 << 20;
/// Letters kept of a value, and how many a column gets at most.
const LONG: usize = 200;
const WIDE: usize = 36;
/// A database in an archive has to come out of it to be read.
const PACKED: u64 = 256 << 20;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    Words,
    Number,
    /// There is no value, which is not the same as an empty one.
    Nothing,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Cell {
    pub text: SharedString,
    pub sort: Sort,
}
impl Cell {
    fn new(text: &str, sort: Sort) -> Self {
        // One line, however many the value has.
        let mut kept = String::with_capacity(text.len().min(LONG));
        for (n, c) in text.chars().enumerate() {
            if n == LONG {
                kept.push('…');
                break;
            }
            match c {
                '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => kept.push('\u{FFFD}'),
                c if c.is_control() => kept.push(' '),
                c => kept.push(c),
            }
        }
        Self {
            text: kept.into(),
            sort,
        }
    }
    fn nothing() -> Self {
        Self::new("", Sort::Nothing)
    }
    /// What has no types of its own is a number if it looks like one.
    fn guess(text: &str) -> Self {
        let digits = text.trim();
        let number = digits.starts_with(|c: char| c.is_ascii_digit() || "+-.".contains(c))
            && digits.ends_with(|c: char| c.is_ascii_digit() || c == '.')
            && digits.parse::<f64>().is_ok();
        Self::new(text, if number { Sort::Number } else { Sort::Words })
    }
}
#[derive(Default)]
pub struct Table {
    pub heads: Vec<SharedString>,
    pub rows: Vec<Vec<Cell>>,
    /// Letters across, for each column.
    pub widths: Vec<usize>,
    /// Whether each column holds only numbers (and empty cells), for right alignment.
    pub numbers: Vec<bool>,
    /// There are more rows or columns than these.
    pub more: bool,
    /// All the tables of a database, and which of them this is.
    pub names: Vec<String>,
    pub chosen: usize,
    /// A database has written something apart, which may not be in here.
    pub behind: bool,
}
impl Table {
    fn new(heads: Vec<String>, mut rows: Vec<Vec<Cell>>, mut more: bool) -> Self {
        more |= rows.len() > ROWS || heads.len() > COLUMNS;
        rows.truncate(ROWS);
        let count = heads.len().min(COLUMNS);
        for row in &mut rows {
            row.resize_with(count, Cell::nothing)
        }
        let heads: Vec<_> = heads
            .iter()
            .take(count)
            .map(|h| Cell::new(h, Sort::Words).text)
            .collect();
        let long = |text: &SharedString| text.chars().count();
        let widths = heads
            .iter()
            .enumerate()
            .map(|(n, head)| {
                let cells = rows.iter().map(|row| long(&row[n].text));
                cells.chain([long(head)]).max().unwrap_or(0).clamp(4, WIDE)
            })
            .collect();
        let numbers = (0..heads.len())
            .map(|n| {
                let mut some = false;
                for row in &rows {
                    match row[n].sort {
                        Sort::Words => return false,
                        Sort::Number => some = true,
                        Sort::Nothing => {}
                    }
                }
                some
            })
            .collect();
        Self {
            heads,
            rows,
            widths,
            numbers,
            more,
            ..Default::default()
        }
    }
}
/// Result of attempting to parse a file as a table, keeping already-read bytes
/// so the inspector can fall back to text decoding without reading twice.
pub enum Read {
    Table(Table),
    Bytes(Vec<u8>, bool),
    Error(io::Error),
    None,
}
/// Reads the disk: never call it on the main thread. `wanted` is the table of a
/// database someone chose. Nothing for a file that is no table.
#[cfg_attr(not(test), allow(dead_code))]
pub fn read(path: &Path, wanted: Option<&str>, stop: &archive::Stop) -> Option<Table> {
    match read_or_bytes(path, wanted, stop) {
        Read::Table(table) => Some(table),
        _ => None,
    }
}
/// Like `read`, but returns already-read `(bytes, cut)` or an archive error so
/// callers avoid reopening or re-decompressing the file for text fallback.
pub fn read_or_bytes(path: &Path, wanted: Option<&str>, stop: &archive::Stop) -> Read {
    let kind = platform::extension(&name(path)).to_ascii_lowercase();
    let packed = archive::is_within(path);
    match kind.as_str() {
        "csv" | "tsv" | "tab" => {
            let loaded = if packed {
                archive::head(path, BYTES, stop)
            } else {
                beginning(path, BYTES)
            };
            let (bytes, cut) = match loaded {
                Ok(v) => v,
                Err(e) => return Read::Error(e),
            };
            if let Some(text) = text::decode(&bytes, cut)
                && let Some(table) = separated(&text, (kind != "csv").then_some('\t'), cut)
            {
                return Read::Table(table);
            }
            Read::Bytes(bytes, cut)
        }
        "json" => {
            let loaded = if packed {
                archive::head(path, BYTES, stop)
            } else {
                read_json_disk(path)
            };
            let (bytes, cut) = match loaded {
                Ok(v) => v,
                Err(e) => return Read::Error(e),
            };
            if let Some(table) = objects(&bytes) {
                return Read::Table(table);
            }
            Read::Bytes(bytes, cut)
        }
        "sqlite" | "sqlite3" | "db" | "db3" => {
            let there = if packed {
                if let Some(cached) = archive::brought_out(path, stop) {
                    match beginning(&cached, 16) {
                        Ok((bytes, _)) if bytes.starts_with(b"SQLite format 3\0") => cached,
                        _ => return Read::None,
                    }
                } else {
                    match archive::head(path, 16, stop) {
                        Ok((bytes, _)) if bytes.starts_with(b"SQLite format 3\0") => {
                            let files = vec![path.to_owned()];
                            match archive::bring_out(files, PACKED, stop).0.pop() {
                                Some(path) => path,
                                // Confirmed binary SQLite header; skip redundant text decompression.
                                None => return Read::Bytes(bytes, true),
                            }
                        }
                        Ok(_) => return Read::None,
                        Err(e) => return Read::Error(e),
                    }
                }
            } else {
                match beginning(path, 16) {
                    Ok((bytes, _)) if bytes.starts_with(b"SQLite format 3\0") => path.to_owned(),
                    _ => return Read::None,
                }
            };
            match sqlite::read(&there, wanted, stop) {
                Some(table) => Read::Table(table),
                None if packed => Read::Bytes(b"SQLite format 3\0".to_vec(), true),
                None => Read::None,
            }
        }
        _ => Read::None,
    }
}
/// For on-disk JSON, inspect the first non-whitespace byte (after optional UTF-8 BOM)
/// within the 64 KiB text-preview window before reading up to 1 MiB.
fn read_json_disk(path: &Path) -> io::Result<(Vec<u8>, bool)> {
    use std::os::unix::fs::OpenOptionsExt;
    const PEEK: usize = 64 << 10;
    let _unnoticed = found_core::sys::Unnoticed::new();
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        // Opening a pipe would wait for its other end.
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = vec![];
    (&mut file).take(PEEK as u64 + 1).read_to_end(&mut bytes)?;
    let trimmed = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
    let starts_array = matches!(
        trimmed.iter().find(|b| !b.is_ascii_whitespace()),
        Some(b'[')
    );
    if !starts_array {
        let cut = bytes.len() > PEEK;
        bytes.truncate(PEEK);
        return Ok((bytes, cut));
    }
    if bytes.len() > PEEK {
        let more = (BYTES - bytes.len() + 1) as u64;
        file.take(more).read_to_end(&mut bytes)?;
    }
    let cut = bytes.len() > BYTES;
    bytes.truncate(BYTES);
    Ok((bytes, cut))
}
fn beginning(path: &Path, most: usize) -> io::Result<(Vec<u8>, bool)> {
    use std::os::unix::fs::OpenOptionsExt;
    let _unnoticed = found_core::sys::Unnoticed::new();
    let file = std::fs::OpenOptions::new()
        .read(true)
        // Opening a pipe would wait for its other end.
        .custom_flags(libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = vec![];
    file.take(most as u64 + 1).read_to_end(&mut bytes)?;
    let cut = bytes.len() > most;
    bytes.truncate(most);
    Ok((bytes, cut))
}

/// Which sign is between the values: the one the first line has most of.
fn between(text: &str) -> char {
    let line = text.lines().next().unwrap_or_default();
    let mut quoted = false;
    let mut counts = [(',', 0), (';', 0), ('\t', 0), ('|', 0)];
    for c in line.chars() {
        quoted ^= c == '"';
        if !quoted && let Some((_, n)) = counts.iter_mut().find(|(sign, _)| *sign == c) {
            *n += 1
        }
    }
    let most = counts.iter().rev().max_by_key(|(_, n)| *n);
    most.map_or(',', |(sign, _)| *sign)
}
/// Lines of values. One in quotes can have anything in it, even new lines.
fn lines(text: &str, sign: char, most: usize) -> (Vec<Vec<String>>, bool) {
    let mut lines: Vec<Vec<String>> = vec![];
    let mut line: Vec<String> = vec![];
    let mut value = String::new();
    let mut quoted = false;
    let mut all = text.chars().peekable();
    while let Some(c) = all.next() {
        match c {
            '"' if quoted && all.peek() == Some(&'"') => {
                all.next();
                value.push('"')
            }
            '"' if quoted => quoted = false,
            // Only at the start; elsewhere it is one like any other.
            '"' if value.is_empty() => quoted = true,
            c if quoted => value.push(c),
            c if c == sign => line.push(std::mem::take(&mut value)),
            '\r' if all.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                line.push(std::mem::take(&mut value));
                let line = std::mem::take(&mut line);
                if line.len() > 1 || !line[0].is_empty() {
                    lines.push(line)
                }
                if lines.len() >= most {
                    return (lines, all.peek().is_some());
                }
            }
            c => value.push(c),
        }
    }
    if !value.is_empty() || !line.is_empty() {
        line.push(value);
        lines.push(line)
    }
    (lines, false)
}
fn separated(text: &str, sign: Option<char>, cut: bool) -> Option<Table> {
    let sign = sign.unwrap_or_else(|| between(text));
    let (mut all, more) = lines(text, sign, ROWS + 2);
    // Where reading stopped there is only a part of a line.
    if cut && !more && all.len() > 1 {
        all.pop();
    }
    let count = all.iter().map(Vec::len).max()?;
    if count < 2 {
        return None;
    }
    let named = all[0]
        .iter()
        .all(|v| Cell::guess(v).sort == Sort::Words && !v.trim().is_empty());
    let mut heads = if named { all.remove(0) } else { vec![] };
    // A column without a name has at least its number.
    heads.extend((heads.len()..count).map(|n| (n + 1).to_string()));
    let rows = all
        .iter()
        .map(|line| line.iter().take(COLUMNS).map(|v| Cell::guess(v)).collect())
        .collect();
    Some(Table::new(heads, rows, more || cut))
}

/// A flat JSON scalar value, converted straight into a `Cell` and rejecting
/// nested arrays/objects immediately on the first nested token.
struct Flat(Cell);
impl<'de> serde::Deserialize<'de> for Flat {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Scalar;
        impl<'de> serde::de::Visitor<'de> for Scalar {
            type Value = Flat;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a flat value")
            }
            fn visit_unit<E>(self) -> Result<Flat, E> {
                Ok(Flat(Cell::nothing()))
            }
            fn visit_bool<E>(self, v: bool) -> Result<Flat, E> {
                Ok(Flat(Cell::new(
                    if v { "true" } else { "false" },
                    Sort::Words,
                )))
            }
            fn visit_i64<E>(self, v: i64) -> Result<Flat, E> {
                Ok(Flat(Cell::new(&v.to_string(), Sort::Number)))
            }
            fn visit_u64<E>(self, v: u64) -> Result<Flat, E> {
                Ok(Flat(Cell::new(&v.to_string(), Sort::Number)))
            }
            fn visit_f64<E>(self, v: f64) -> Result<Flat, E> {
                Ok(Flat(Cell::new(&v.to_string(), Sort::Number)))
            }
            fn visit_str<E>(self, v: &str) -> Result<Flat, E> {
                Ok(Flat(Cell::new(v, Sort::Words)))
            }
        }
        from.deserialize_any(Scalar)
    }
}
/// An object with its flat values in the order they are written.
struct Object(Vec<(String, Flat)>);
impl<'de> serde::Deserialize<'de> for Object {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        struct Pairs;
        impl<'de> serde::de::Visitor<'de> for Pairs {
            type Value = Object;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Object, A::Error> {
                let mut all = vec![];
                while let Some(pair) = map.next_entry()? {
                    all.push(pair)
                }
                Ok(Object(all))
            }
        }
        from.deserialize_map(Pairs)
    }
}
/// A list of objects without others in them. What comes after the first rows,
/// or after where reading stopped, isn't looked at.
fn objects(bytes: &[u8]) -> Option<Table> {
    struct Rows<'a>(&'a mut Vec<Object>);
    impl<'de> serde::de::Visitor<'de> for Rows<'_> {
        type Value = ();
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("a list")
        }
        fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
            while self.0.len() <= ROWS
                && let Some(one) = list.next_element()?
            {
                self.0.push(one)
            }
            Ok(())
        }
    }
    use serde::Deserializer;
    let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if !matches!(bytes.iter().find(|b| !b.is_ascii_whitespace()), Some(b'[')) {
        return None;
    }
    let mut rows = vec![];
    let mut from = serde_json::Deserializer::from_slice(bytes);
    let read = from.deserialize_seq(Rows(&mut rows));
    // Cut short it is still a list. Anything else that is wrong with it is
    // better seen as text.
    let more = match read {
        Ok(()) => false,
        Err(e) if e.is_eof() => true,
        // More of them than are shown.
        Err(_) if rows.len() > ROWS => true,
        Err(_) => return None,
    };
    if rows.is_empty() {
        return None;
    }
    let mut heads: Vec<String> = vec![];
    let mut places: HashMap<String, usize> = HashMap::new();
    for (key, _) in rows.iter().flat_map(|row| &row.0) {
        if !places.contains_key(key) {
            places.insert(key.clone(), heads.len());
            heads.push(key.clone())
        }
    }
    if heads.is_empty() {
        return None;
    }
    let cols = heads.len().min(COLUMNS);
    let rows = rows
        .into_iter()
        .map(|row| {
            let mut cells = vec![Cell::nothing(); cols];
            for (key, value) in row.0 {
                if let Some(cell) = cells.get_mut(places[&key]) {
                    *cell = value.0;
                }
            }
            cells
        })
        .collect();
    Some(Table::new(heads, rows, more))
}

/// Binary-searches the visible column range (with 1-column overscan on each side)
/// given cumulative column x-offsets `offsets` of length `columns + 1`.
fn visible_columns(offsets: &[f32], scroll_left: f32, viewport_width: f32) -> std::ops::Range<usize> {
    let count = offsets.len().saturating_sub(1);
    if count == 0 {
        return 0..0;
    }
    let scroll_left = scroll_left.max(0.);
    let scroll_right = scroll_left + viewport_width.max(0.);
    let first = offsets[1..].partition_point(|&right| right <= scroll_left);
    let last = offsets[..count].partition_point(|&left| left < scroll_right);
    let start = first.min(count).saturating_sub(1);
    let end = (last + 1).min(count);
    start.min(end)..end
}

impl Browser {
    pub(super) fn table_view(
        &self,
        i: usize,
        table: &Arc<Table>,
        place: Place,
        width: f32,
        cx: &mut Cx,
    ) -> Div {
        let t = look();
        let size = match place {
            Place::Panel => 10.5,
            Place::Column => 11.5 * self.settings.zoom.max(1.),
        };
        let height = (size * 1.9).round();
        // Every letter of Menlo is this wide.
        let letter = size * 0.602;
        let gap = 16.;
        let widths: Vec<_> = table
            .widths
            .iter()
            .map(|n| (*n as f32 * letter).ceil() + gap)
            .collect();
        let mut offsets = Vec::with_capacity(widths.len() + 1);
        offsets.push(0.0f32);
        for &w in &widths {
            offsets.push(offsets.last().copied().unwrap_or(0.) + w);
        }
        // Few columns share the room there is.
        let whole = offsets.last().copied().unwrap_or(0.);
        let line_width = whole.max(width - 2.);
        let handle = &self.details[i].scroll;
        let aside = handle.0.borrow().base_handle.offset().x;
        let cols = visible_columns(&offsets, -f32::from(aside), width);
        let leading = offsets.get(cols.start).copied().unwrap_or(0.);
        let make_cell = move |w: f32| {
            div()
                .w(px(w))
                .flex_shrink_0()
                .px(px(gap / 2.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
        };
        let heads = cols.clone().map(|n| {
            make_cell(widths[n])
                .when(table.numbers[n], |d| d.text_right())
                .child(table.heads[n].clone())
        });
        let heads = row()
            .absolute()
            .top_0()
            .left(aside)
            .h(px(height))
            .w(px(line_width))
            .font_weight(FontWeight::BOLD)
            .children((leading > 0.).then(|| div().w(px(leading)).flex_shrink_0()))
            .children(heads);
        let count = table.rows.len();
        let end = table.more;
        let shown = table.clone();
        let list = uniform_list(
            ("table", i),
            count + usize::from(end),
            move |range, _, _| {
                let t = look();
                range
                    .map(|j| {
                        let line = row().h(px(height)).w(px(line_width)).flex_shrink_0();
                        let Some(cells) = shown.rows.get(j) else {
                            return line.px(px(gap / 2.)).text_color(t.soft).child("⋯");
                        };
                        let line = line.border_t_1().border_color(t.line);
                        line.children((leading > 0.).then(|| div().w(px(leading)).flex_shrink_0()))
                            .children(cols.clone().map(|n| {
                                let c = &cells[n];
                                let nothing = c.sort == Sort::Nothing;
                                make_cell(widths[n])
                                    .when(shown.numbers[n], |d| d.text_right())
                                    .when(nothing, |d| d.text_color(t.faint))
                                    .child(if nothing {
                                        "–".into()
                                    } else {
                                        c.text.clone()
                                    })
                            }))
                    })
                    .collect::<Vec<_>>()
            },
        )
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(handle)
        .size_full();
        // Short ones only take what they need.
        let tall = (count + usize::from(end) + 1) as f32 * height;
        let sheet = col()
            .id(("table-room", i))
            .role(Role::Document)
            .aria_label(tr("Contents"))
            .w_full()
            .h(px(tall))
            .max_h_full()
            .min_h_0()
            .rounded(theme::round(6.))
            .overflow_hidden()
            .bg(t.button)
            .font_family(theme::MONO)
            .text_size(px(size))
            .child(
                div()
                    .relative()
                    .flex_shrink_0()
                    .h(px(height))
                    .w_full()
                    .overflow_hidden()
                    .child(heads),
            )
            .child(div().flex_1().min_h_0().child(self.scrolled(
                ("table-bar", i),
                list,
                handle,
                cx,
            )));
        let names = (table.names.len() > 1).then(|| {
            let table = table.clone();
            let choices = move |_: &Browser| {
                let chosen = table.chosen;
                table
                    .names
                    .iter()
                    .enumerate()
                    .map(|(n, name)| {
                        let to = name.clone();
                        settings::choice(name.clone(), n == chosen, move |app, _, cx| {
                            app.pick_table(i, to, cx)
                        })
                    })
                    .collect()
            };
            row()
                .flex_shrink_0()
                .text_size(px(12.))
                .child(settings::menu_button("table-name", choices, self, cx))
        });
        let behind = table.behind.then(|| {
            div()
                .flex_shrink_0()
                .text_size(px(11.))
                .text_color(t.soft)
                .child(tr(
                    "Newer changes may still be in its -wal file, which is not shown.",
                ))
        });
        col()
            .size_full()
            .gap(px(8.))
            .children(names)
            .child(sheet)
            .children(behind)
    }
    fn pick_table(&mut self, i: usize, name: String, cx: &mut Cx) {
        let d = &mut self.details[i];
        if let Some(path) = d.path.clone() {
            d.picked = Some((path, name));
            // It is read again as if it had just been chosen.
            (d.stamp, d.subject) = (None, 0);
            d.scroll = Default::default();
            cx.notify()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn shown(table: &Table) -> Vec<String> {
        let line = |row: &Vec<Cell>| {
            let cells: Vec<_> = row.iter().map(|c| c.text.as_ref()).collect();
            cells.join("|")
        };
        table.rows.iter().map(line).collect()
    }
    fn heads(table: &Table) -> Vec<&str> {
        table.heads.iter().map(|h| h.as_ref()).collect()
    }
    #[::core::prelude::v1::test]
    fn values_with_commas_become_columns() {
        let text =
            "name,age,note\r\n\"Ana, María\",31,\"said \"\"hi\"\"\nand left\"\r\n\r\nLuis,,x,y";
        let table = separated(text, None, false).unwrap();
        assert_eq!(heads(&table), ["name", "age", "note", "4"]);
        assert_eq!(
            shown(&table),
            ["Ana, María|31|said \"hi\" and left|", "Luis||x|y"]
        );
        assert_eq!(table.rows[0][1].sort, Sort::Number);
        assert_eq!(table.rows[1][1].sort, Sort::Words);
        assert_eq!(table.rows[0][3].sort, Sort::Nothing);
        assert!(!table.more);
        // Another sign, and no names.
        let table = separated("1;2,5;a\n3;4,5;b\n", None, false).unwrap();
        assert_eq!(heads(&table), ["1", "2", "3"]);
        assert_eq!(shown(&table), ["1|2,5|a", "3|4,5|b"]);
        assert!(separated("only words\nin lines\n", None, false).is_none());
        assert!(separated("", None, false).is_none());
    }
    #[::core::prelude::v1::test]
    fn only_the_first_rows_are_kept_and_none_that_was_cut() {
        let long = "a,b\n".to_owned() + &"1,2\n".repeat(ROWS + 40);
        let table = separated(&long, None, false).unwrap();
        assert_eq!((table.rows.len(), table.more), (ROWS, true));
        let table = separated("a,b\n1,2\n3", None, true).unwrap();
        assert_eq!((shown(&table), table.more), (vec!["1|2".into()], true));
        let wide = vec!["x"; COLUMNS + 9].join(",");
        let table = separated(&wide, None, false).unwrap();
        assert_eq!((table.heads.len(), table.more), (COLUMNS, true));
        let cell = Cell::new(&"ñ".repeat(9000), Sort::Words);
        assert_eq!(cell.text.chars().count(), LONG + 1);
    }
    #[::core::prelude::v1::test]
    fn a_list_of_flat_objects_is_a_table() {
        let text =
            br#"[{"id": 2, "name": "b", "ok": true}, {"name": null, "extra": 1.5, "id": 10}]"#;
        let table = objects(text).unwrap();
        assert_eq!(heads(&table), ["id", "name", "ok", "extra"]);
        assert_eq!(shown(&table), ["2|b|true|", "10|||1.5"]);
        assert_eq!(table.rows[1][1].sort, Sort::Nothing);
        for other in [
            r#"{"a": 1}"#,
            r#"[1, 2]"#,
            r#"[{"a": [1]}]"#,
            r#"[{"a": {"b": 1}}]"#,
            r#"[]"#,
            r#"[{}]"#,
            r#"[{"a": 1}, oops]"#,
            r#"[{"a": 1}, 5]"#,
            "",
        ] {
            assert!(objects(other.as_bytes()).is_none(), "{other}")
        }
        // Where reading stopped the rest is still worth seeing.
        let table = objects(br#"[{"a": 1}, {"a": 2}, {"a": "#).unwrap();
        assert_eq!((shown(&table).len(), table.more), (2, true));
        let many = format!("[{}{{\"a\": 1}}]", "{\"a\": 1},".repeat(ROWS + 5));
        let table = objects(many.as_bytes()).unwrap();
        assert_eq!((table.rows.len(), table.more), (ROWS, true));
        assert_eq!(table.numbers, [true]);
    }
    #[::core::prelude::v1::test]
    fn visible_columns_and_json_fallback_work() {
        let offsets = [0., 100., 200., 300., 400., 500.];
        assert_eq!(visible_columns(&offsets, 0., 150.), 0..3);
        assert_eq!(visible_columns(&offsets, 200., 150.), 1..5);
        assert_eq!(visible_columns(&offsets, 450., 150.), 3..5);
        assert_eq!(visible_columns(&[0.], 0., 100.), 0..0);
        // Precomputed number-column alignment flags (including JSON null as Nothing).
        let table = separated("name,score,mix\nAna,10,1\nLuis,20,x\n", None, false).unwrap();
        assert_eq!(table.numbers, [false, true, false]);
        let json_tbl =
            objects(br#"[{"name": "Ana", "score": 10}, {"name": "Luis", "score": null}]"#).unwrap();
        assert_eq!(json_tbl.numbers, [false, true]);
        // Non-array on-disk JSON returns Read::Bytes capped at 64 KiB without reading 1 MiB.
        let dir = std::env::temp_dir().join(format!("found-table-opt-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let big_obj = dir.join("obj.json");
        let payload = format!("{{\"k\": \"{}\"}}", "x".repeat(200 << 10));
        std::fs::write(&big_obj, &payload).unwrap();
        match read_or_bytes(&big_obj, None, &archive::Stop::default()) {
            Read::Bytes(bytes, cut) => {
                assert!(cut);
                assert_eq!(bytes.len(), 64 << 10);
                assert!(text::from_bytes(&bytes, cut, &big_obj, &[]).is_some());
            }
            _ => panic!("expected Read::Bytes fallback for non-array JSON"),
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
