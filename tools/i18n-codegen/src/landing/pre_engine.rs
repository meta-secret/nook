//! Browser ABI compiled to JavaScript. Rust owns language negotiation and
//! interpolation even when the vault WebAssembly engine is unavailable.
#![no_std]

#[allow(
    dead_code,
    reason = "the native i18n crate also uses the string entry points"
)]
#[path = "../../../../nook-app/nook-platform/nook-i18n/src/language_preference.rs"]
mod language_preference;
use language_preference::AppLocale;

#[link(wasm_import_module = "host")]
unsafe extern "C" {
    fn input_len(index: usize) -> usize;
    fn read_unit(index: usize, offset: usize) -> u16;
    fn append_range(index: usize, start: usize, end: usize);
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}

// The host exposes its JavaScript string arguments as UTF-16 code units. All
// indices passed to read_unit and append_range are within those strings.
fn units(index: usize) -> impl Iterator<Item = u16> {
    (0..unsafe { input_len(index) }).map(move |offset| unsafe { read_unit(index, offset) })
}

fn chars(index: usize) -> impl Iterator<Item = char> {
    char::decode_utf16(units(index)).map(|value| value.unwrap_or(char::REPLACEMENT_CHARACTER))
}

fn locale_index(locale: AppLocale) -> usize {
    match locale {
        AppLocale::English => 0,
        AppLocale::Russian => 1,
        AppLocale::Unsupported => core::arch::wasm32::unreachable(),
    }
}

/// Input zero is the persisted choice, followed by the browser's ordered tags.
#[unsafe(no_mangle)]
pub extern "C" fn landing_locale(count: usize) -> usize {
    let saved = AppLocale::from_stored_chars(chars(0));
    let tags = (1..count).map(|index| AppLocale::from_tag_chars(chars(index)));
    locale_index(AppLocale::preferred(saved, tags))
}

/// The historical startup shell prioritizes any Russian browser language when
/// there is no persisted locale. The main application uses preference order.
#[unsafe(no_mangle)]
pub extern "C" fn startup_locale(count: usize) -> usize {
    let saved = AppLocale::from_stored_chars(chars(0));
    let prefers_russian = || {
        (1..count).any(|index| {
            let mut tag = chars(index);
            matches!(tag.next(), Some('r' | 'R')) && matches!(tag.next(), Some('u' | 'U'))
        })
    };
    locale_index(match saved {
        AppLocale::Unsupported if prefers_russian() => AppLocale::Russian,
        AppLocale::Unsupported => AppLocale::English,
        supported => supported,
    })
}

/// Input zero is a validated template. Remaining inputs alternate placeholder
/// names and values. Insert each value literally, including any braces in it.
#[unsafe(no_mangle)]
pub extern "C" fn interpolate(count: usize) {
    let length = unsafe { input_len(0) };
    let mut text_start = 0;
    let mut cursor = 0;
    while cursor < length {
        if unsafe { read_unit(0, cursor) } != u16::from(b'{') {
            cursor += 1;
            continue;
        }
        unsafe { append_range(0, text_start, cursor) };
        let name_start = cursor + 1;
        let end = (name_start..length)
            .find(|offset| unsafe { read_unit(0, *offset) } == u16::from(b'}'))
            .expect("validated placeholder");
        let value = (1..count)
            .step_by(2)
            .find(|index| {
                units(*index).eq((name_start..end).map(|offset| unsafe { read_unit(0, offset) }))
            })
            .expect("placeholder value")
            + 1;
        unsafe { append_range(value, 0, input_len(value)) };
        cursor = end + 1;
        text_start = cursor;
    }
    unsafe { append_range(0, text_start, length) };
}
