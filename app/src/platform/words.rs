//! Dates and sizes as this Mac writes them.
use super::*;
use objc2::rc::autoreleasepool;
use objc2_foundation::{
    NSByteCountFormatter, NSByteCountFormatterCountStyle, NSDate, NSDateFormatter,
    NSDateFormatterStyle, NSLocale,
};
use std::cell::RefCell;

const STYLES: usize = 5;
/// A sixth of a formatter's cost is building it, the rest is what it prints:
/// remember both. Neighbors in a folder often share the minute they changed.
struct Dates {
    formatters: [Retained<NSDateFormatter>; STYLES],
    day: i64,
    printed: HashMap<(i64, usize), SharedString>,
}
thread_local! {
    static DATES: RefCell<Option<Dates>> = const { RefCell::new(None) };
    static SIZES: RefCell<HashMap<u64, SharedString>> = RefCell::default();
}
fn formatters() -> [Retained<NSDateFormatter>; STYLES] {
    std::array::from_fn(|style| {
        let f = NSDateFormatter::new();
        f.setTimeStyle(NSDateFormatterStyle::ShortStyle);
        match style {
            0 => {
                f.setDateStyle(NSDateFormatterStyle::MediumStyle);
                f.setDoesRelativeDateFormatting(true)
            }
            1 => f.setDateStyle(NSDateFormatterStyle::ShortStyle),
            2 => f.setDateStyle(NSDateFormatterStyle::MediumStyle),
            // Digits in this order are a standard, not a matter of language.
            3 => {
                f.setLocale(Some(&NSLocale::localeWithLocaleIdentifier(
                    &NSString::from_str("en_US_POSIX"),
                )));
                f.setDateFormat(Some(&NSString::from_str("yyyy-MM-dd HH:mm")))
            }
            _ => {
                f.setTimeStyle(NSDateFormatterStyle::NoStyle);
                f.setDateStyle(NSDateFormatterStyle::ShortStyle)
            }
        }
        f
    })
}
/// `style`: 0 relative, 1 short, 2 long, 3 sortable, 4 the day alone.
pub fn date(ms: i64, style: usize) -> SharedString {
    // Not every archive says when something in it was changed.
    if ms == i64::MIN {
        return "–".into();
    }
    let minute = ms.div_euclid(60_000);
    let day = if style == 0 {
        Some(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs() as i64 / 900),
        )
    } else {
        None
    };
    DATES.with_borrow_mut(|dates| {
        let dates = dates.get_or_insert_with(|| Dates {
            formatters: formatters(),
            day: day.unwrap_or_else(|| {
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_secs() as i64 / 900)
            }),
            printed: HashMap::new(),
        });
        // "Today" stops being true, so relative dates expire every quarter hour.
        if day.is_some_and(|d| dates.day != d) || dates.printed.len() > 20_000 {
            if let Some(d) = day {
                dates.day = d;
            }
            dates.printed.clear()
        }
        if let Some(text) = dates.printed.get(&(minute, style)) {
            return text.clone();
        }
        let text: SharedString = autoreleasepool(|_| {
            let date = NSDate::dateWithTimeIntervalSince1970(ms as f64 / 1000.);
            dates.formatters[style].stringFromDate(&date).to_string()
        })
        .into();
        dates.printed.insert((minute, style), text.clone());
        text
    })
}
/// Asking takes long enough to matter when every icon of a frame does it.
pub fn bytes(n: Option<u64>) -> SharedString {
    let Some(n) = n else { return "–".into() };
    SIZES.with_borrow_mut(|sizes| {
        if sizes.len() > 20_000 {
            sizes.clear()
        }
        let print = || {
            autoreleasepool(|_| {
                NSByteCountFormatter::stringFromByteCount_countStyle(
                    n.min(i64::MAX as u64) as i64,
                    NSByteCountFormatterCountStyle::File,
                )
                .to_string()
            })
        };
        sizes.entry(n).or_insert_with(|| print().into()).clone()
    })
}
pub fn size_text(n: Option<u64>, estimated: bool) -> SharedString {
    let text = bytes(n);
    if estimated && n.is_some() {
        format!("> {text}").into()
    } else {
        text
    }
}
pub fn language() -> String {
    #[cfg(feature = "snapshots")]
    if let Ok(language) = std::env::var("FOUND_SNAP_LANG") {
        return language;
    }
    autoreleasepool(|_| {
        NSLocale::preferredLanguages()
            .firstObject()
            .map(|s| s.to_string())
            .unwrap_or_default()
    })
}
