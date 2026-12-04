//! The `Intl` objects i18next's built-in formatters construct (`NumberFormat`, `DateTimeFormat`,
//! `RelativeTimeFormat`, `ListFormat`), on ICU4X: each reads its options as ECMA-402 does, and
//! where `Intl` throws, [`Intl::format`] returns `None` so the value stays as it is, as i18next
//! leaves it after catching the error.
//!
//! Deviations, each kept as a case in `tests/oracle/formats.json`: `notation` other than `standard`
//! and `compact`, `style: unit`, time zone names, eras, calendars and numbering systems leave the
//! value as it is; a `timeZone` other than UTC or a fixed offset formats in UTC; currency digits
//! come from ISO 4217; ICU4X's CLDR may differ from the one in the JS engine.

use crate::engine::{Formats, Opts};
use crate::lang::canonical;
use crate::resources::js_number;
use fixed_decimal::{Decimal, SignDisplay, SignedRoundingMode, UnsignedRoundingMode};
use icu_datetime::DateTimeFormatter;
use icu_datetime::fieldsets::builder::{DateFields, FieldSetBuilder};
use icu_datetime::options::{Alignment, Length, TimePrecision, YearStyle};
use icu_decimal::options::{DecimalFormatterOptions, GroupingStrategy};
use icu_decimal::{CompactDecimalFormatter, DecimalFormatter};
use icu_experimental::dimension::currency::CurrencyType;
use icu_experimental::dimension::currency::formatter::CurrencyFormatter;
use icu_experimental::dimension::percent::formatter::PercentFormatter;
use icu_experimental::displaynames::DisplayNamesOptions;
use icu_experimental::displaynames::multi::LocaleDisplayNamesFormatter;
use icu_experimental::relativetime::options::Numeric;
use icu_experimental::relativetime::{RelativeTimeFormatter, RelativeTimeFormatterOptions};
use icu_list::ListFormatter;
use icu_list::options::{ListFormatterOptions, ListLength};
use icu_locale_core::Locale;
use icu_locale_core::preferences::extensions::unicode::keywords::HourCycle;
use serde_json::Value;

pub struct Intl;

impl Formats for Intl {
    fn format(&self, name: &str, value: &Value, lng: &str, options: &Opts) -> Option<Value> {
        let locale = locale_of(lng)?;
        let text = match name {
            "number" => number(value, &locale, options, None)?,
            "currency" => number(value, &locale, options, Some("currency"))?,
            "datetime" => datetime(value, &locale, options)?,
            "relativetime" => relative(value, &locale, options)?,
            "list" => list(value, &locale, options)?,
            _ => return None,
        };
        Some(Value::String(text))
    }
}

/// The locale `Intl` resolves a tag to; `None` where the tag is not well formed (a `RangeError`).
/// A language ICU4X has no data for formats as English, the JS engine's usual default.
pub(crate) fn locale_of(lng: &str) -> Option<Locale> {
    let tag = canonical(lng)?;
    let locale = Locale::try_from_str(&tag).ok()?;
    if has_data(&locale) { Some(locale) } else { Locale::try_from_str("en").ok() }
}

fn has_data(locale: &Locale) -> bool {
    KNOWN.contains(&locale.id.language.as_str())
}

/// The languages CLDR's modern and moderate coverage gives number and date data for.
const KNOWN: &[&str] = &[
    "af", "am", "ar", "as", "az", "be", "bg", "bn", "bs", "ca", "cs", "cy", "da", "de", "el", "en", "es", "et", "eu", "fa", "fi", "fil", "fr", "ga",
    "gd", "gl", "gu", "ha", "he", "hi", "hr", "hu", "hy", "id", "ig", "is", "it", "ja", "jv", "ka", "kk", "km", "kn", "ko", "kok", "ky", "lo", "lt",
    "lv", "mk", "ml", "mn", "mr", "ms", "my", "nb", "ne", "nl", "nn", "no", "or", "pa", "pcm", "pl", "ps", "pt", "ro", "ru", "sd", "si", "sk", "sl",
    "so", "sq", "sr", "sv", "sw", "ta", "te", "th", "ti", "tk", "tr", "uk", "ur", "uz", "vi", "yo", "yue", "zh", "zu",
];

/// A language tag's name in `in_lng` (`pt-BR` in `en`: `Brazilian Portuguese`), as `Intl.DisplayNames`
/// gives it; `None` where the tag is not one or has no name.
pub fn language_name(code: &str, in_lng: &str) -> Option<String> {
    let locale = Locale::try_from_str(&canonical(code)?).ok()?;
    let names = LocaleDisplayNamesFormatter::try_new(locale_of(in_lng)?.into(), DisplayNamesOptions::default()).ok()?;
    let name = names.of(&locale).into_owned();
    (name != locale.to_string()).then_some(name)
}

// ── Reading options as ECMA-402's GetOption does ─────────────────────────────────────────────

/// `ToString` of an option value; `None` for a missing one.
pub(crate) fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => js_number(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        Value::Array(a) => a.iter().map(|x| if x.is_null() { String::new() } else { js_string(x) }).collect::<Vec<_>>().join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

/// A string option: `Ok(None)` when missing, `Err` (a `RangeError`) when not one of `allowed`.
fn choice<'a>(o: &Opts, key: &str, allowed: &[&'a str]) -> Result<Option<&'a str>, ()> {
    match o.get(key) {
        None => Ok(None),
        Some(v) => {
            let s = js_string(v);
            allowed.iter().find(|a| **a == s).copied().map(Some).ok_or(())
        }
    }
}

/// A number option in `min..=max`, floored; `Err` when out of range or not a number.
fn whole(o: &Opts, key: &str, min: i16, max: i16) -> Result<Option<i16>, ()> {
    match o.get(key) {
        None => Ok(None),
        Some(v) => {
            let n = to_number(v);
            if n.is_nan() || n < f64::from(min) || n > f64::from(max) {
                return Err(());
            }
            Ok(Some(n.floor() as i16))
        }
    }
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// JavaScript's `ToNumber`.
pub fn to_number(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::Bool(b) => f64::from(u8::from(*b)),
        Value::Null => 0.0,
        Value::String(s) => string_to_number(s),
        Value::Array(a) => match a.as_slice() {
            [] => 0.0,
            [x] if !matches!(x, Value::Object(_) | Value::Array(_)) => string_to_number(&if x.is_null() { String::new() } else { js_string(x) }),
            _ => f64::NAN,
        },
        Value::Object(_) => f64::NAN,
    }
}

fn string_to_number(s: &str) -> f64 {
    let t = s.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    match t {
        "Infinity" | "+Infinity" => return f64::INFINITY,
        "-Infinity" => return f64::NEG_INFINITY,
        _ => {}
    }
    let radix = |prefix: [&str; 2], r: u32| prefix.iter().find_map(|p| t.strip_prefix(p)).map(|d| (d, r));
    if let Some((digits, r)) = radix(["0x", "0X"], 16).or_else(|| radix(["0o", "0O"], 8)).or_else(|| radix(["0b", "0B"], 2)) {
        return if !digits.is_empty() && digits.chars().all(|c| c.is_digit(r)) {
            digits.chars().fold(0.0, |n, c| n * f64::from(r) + f64::from(c.to_digit(r).unwrap_or(0)))
        } else {
            f64::NAN
        };
    }
    let body = t.strip_prefix(['+', '-']).unwrap_or(t);
    let (mantissa, exponent) = body.split_once(['e', 'E']).unwrap_or((body, "0"));
    let exponent = exponent.strip_prefix(['+', '-']).unwrap_or(exponent);
    let digits = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    let (int, frac) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let ok = (!int.is_empty() || !frac.is_empty()) && digits(int) && digits(frac) && !exponent.is_empty() && digits(exponent);
    if ok { t.parse().unwrap_or(f64::NAN) } else { f64::NAN }
}

/// The decimal a double prints as (`1.005`, not its binary expansion), as V8 hands it to ICU.
fn decimal_of(x: f64) -> Option<Decimal> {
    let mut d = Decimal::try_from_str(&format!("{}", x.abs())).ok()?;
    if x.is_sign_negative() {
        d.sign = fixed_decimal::Sign::Negative;
    }
    Some(d)
}

// ── NumberFormat ─────────────────────────────────────────────────────────────────────────────

struct Digits {
    min_int: i16,
    fraction: Option<(i16, i16)>,
    significant: Option<(i16, i16)>,
    mode: SignedRoundingMode,
    strip_if_integer: bool,
}

/// ECMA-402's `SetNumberFormatDigitOptions` with `roundingPriority: "auto"`.
fn digits_of(o: &Opts, min_frac_default: i16, max_frac_default: i16, compact: bool) -> Result<Digits, ()> {
    let min_int = whole(o, "minimumIntegerDigits", 1, 21)?.unwrap_or(1);
    let has_sd = o.contains_key("minimumSignificantDigits") || o.contains_key("maximumSignificantDigits");
    let has_fd = o.contains_key("minimumFractionDigits") || o.contains_key("maximumFractionDigits");
    let significant = if has_sd {
        let min = whole(o, "minimumSignificantDigits", 1, 21)?.unwrap_or(1);
        let max = whole(o, "maximumSignificantDigits", min, 21)?.unwrap_or(21);
        Some((min, max))
    } else {
        None
    };
    let fraction = if has_sd || (!has_fd && compact) {
        None
    } else if has_fd {
        let min = whole(o, "minimumFractionDigits", 0, 100)?;
        let max = whole(o, "maximumFractionDigits", 0, 100)?;
        Some(match (min, max) {
            (None, Some(max)) => (min_frac_default.min(max), max),
            (Some(min), None) => (min, max_frac_default.max(min)),
            (Some(min), Some(max)) if min > max => return Err(()),
            (Some(min), Some(max)) => (min, max),
            (None, None) => (min_frac_default, max_frac_default),
        })
    } else {
        Some((min_frac_default, max_frac_default))
    };
    let mode = match choice(o, "roundingMode", &["ceil", "floor", "expand", "trunc", "halfCeil", "halfFloor", "halfExpand", "halfTrunc", "halfEven"])?
    {
        Some("ceil") => SignedRoundingMode::Ceil,
        Some("floor") => SignedRoundingMode::Floor,
        Some("expand") => SignedRoundingMode::Unsigned(UnsignedRoundingMode::Expand),
        Some("trunc") => SignedRoundingMode::Unsigned(UnsignedRoundingMode::Trunc),
        Some("halfCeil") => SignedRoundingMode::HalfCeil,
        Some("halfFloor") => SignedRoundingMode::HalfFloor,
        Some("halfTrunc") => SignedRoundingMode::Unsigned(UnsignedRoundingMode::HalfTrunc),
        Some("halfEven") => SignedRoundingMode::Unsigned(UnsignedRoundingMode::HalfEven),
        _ => HALF_EXPAND,
    };
    let strip_if_integer = choice(o, "trailingZeroDisplay", &["auto", "stripIfInteger"])? == Some("stripIfInteger");
    Ok(Digits { min_int, fraction, significant, mode, strip_if_integer })
}

const HALF_EXPAND: SignedRoundingMode = SignedRoundingMode::Unsigned(UnsignedRoundingMode::HalfExpand);

fn round(d: &mut Decimal, digits: &Digits) {
    if let Some((min, max)) = digits.significant {
        let top = d.absolute.nonzero_magnitude_start();
        d.round_with_mode(top - max + 1, digits.mode);
        d.absolute.trim_end();
        let top = d.absolute.nonzero_magnitude_start();
        if !(digits.strip_if_integer && d.absolute.nonzero_magnitude_end() >= 0) {
            d.absolute.pad_end(top - min + 1);
        }
    } else if let Some((min, max)) = digits.fraction {
        d.round_with_mode(-max, digits.mode);
        d.absolute.trim_end();
        if !(digits.strip_if_integer && d.absolute.nonzero_magnitude_end() >= 0) {
            d.absolute.pad_end(-min);
        }
    }
    d.absolute.pad_start(digits.min_int);
}

/// ISO 4217's minor units where they are not 2.
fn currency_digits(code: &str) -> i16 {
    match code {
        "BIF" | "CLP" | "DJF" | "GNF" | "ISK" | "JPY" | "KMF" | "KRW" | "PYG" | "RWF" | "UGX" | "UYI" | "VND" | "VUV" | "XAF" | "XOF" | "XPF" => 0,
        "BHD" | "IQD" | "JOD" | "KWD" | "LYD" | "OMR" | "TND" => 3,
        "CLF" | "UYW" => 4,
        _ => 2,
    }
}

pub(crate) fn number(value: &Value, locale: &Locale, o: &Opts, forced_style: Option<&str>) -> Option<String> {
    let style = match forced_style {
        Some(s) => s,
        None => choice(o, "style", &["decimal", "percent", "currency", "unit"]).ok()?.unwrap_or("decimal"),
    };
    let currency = o.get("currency").map(js_string);
    if let Some(c) = &currency
        && !(c.len() == 3 && c.bytes().all(|b| b.is_ascii_alphabetic()))
    {
        return None;
    }
    let currency = currency.map(|c| c.to_ascii_uppercase());
    let display = choice(o, "currencyDisplay", &["code", "symbol", "narrowSymbol", "name"]).ok()?.unwrap_or("symbol");
    choice(o, "currencySign", &["standard", "accounting"]).ok()?;
    if style == "currency" && currency.is_none() {
        return None;
    }
    if style == "unit" {
        return None;
    }
    let notation = choice(o, "notation", &["standard", "scientific", "engineering", "compact"]).ok()?.unwrap_or("standard");
    if matches!(notation, "scientific" | "engineering") {
        return None;
    }
    let compact = notation == "compact";
    let compact_long = choice(o, "compactDisplay", &["short", "long"]).ok()?.unwrap_or("short") == "long";
    let (min_frac, max_frac) = match style {
        "currency" => {
            let d = currency_digits(currency.as_deref().unwrap_or_default());
            (d, d)
        }
        "percent" => (0, 0),
        _ => (0, 3),
    };
    let digits = digits_of(o, min_frac, max_frac, compact).ok()?;
    let grouping = match o.get("useGrouping") {
        None => Some(if compact { GroupingStrategy::Min2 } else { GroupingStrategy::Auto }),
        Some(Value::Bool(true)) => Some(GroupingStrategy::Always),
        Some(v) if !truthy(v) => None,
        Some(v) => match js_string(v).as_str() {
            "always" => Some(GroupingStrategy::Always),
            "min2" => Some(GroupingStrategy::Min2),
            "auto" | "true" | "false" => Some(if compact { GroupingStrategy::Min2 } else { GroupingStrategy::Auto }),
            _ => return None,
        },
    };
    let sign = choice(o, "signDisplay", &["auto", "never", "always", "exceptZero", "negative"]).ok()?.unwrap_or("auto");
    if o.contains_key("roundingPriority") && choice(o, "roundingPriority", &["auto"]).is_err() {
        return None;
    }

    let mut options = DecimalFormatterOptions::default();
    options.grouping_strategy = Some(grouping.unwrap_or(GroupingStrategy::Never));
    let decimal = DecimalFormatter::try_new(locale.into(), options).ok()?;

    let x = to_number(value);
    if !x.is_finite() {
        let text = if x.is_nan() { "NaN".to_string() } else { format!("{}∞", if x < 0.0 { "-" } else { "" }) };
        let mut zero = Decimal::from(0);
        if style == "currency" {
            zero.absolute.pad_end(-currency_digits(currency.as_deref()?));
        }
        let shown = decimal.format(&zero).to_string();
        let whole = match style {
            "percent" => {
                PercentFormatter::try_new_with_decimal_formatter(locale.into(), decimal.clone(), Default::default()).ok()?.format(&zero).to_string()
            }
            "currency" => currency_text(locale, currency.as_deref()?, display, &zero)?,
            _ => shown.clone(),
        };
        return Some(whole.replacen(&shown, &text, 1));
    }
    let mut d = decimal_of(x)?;
    if style == "percent" {
        d.multiply_pow10(2);
    }
    if compact {
        let formatter = if compact_long {
            CompactDecimalFormatter::try_new_long(locale.into(), Default::default())
        } else {
            CompactDecimalFormatter::try_new_short(locale.into(), Default::default())
        }
        .ok()?;
        if digits.fraction.is_some() || digits.significant.is_some() {
            return None;
        }
        apply_sign(&mut d, sign);
        let top = d.absolute.nonzero_magnitude_start();
        let unit = i16::from(formatter.compact_exponent_for_magnitude(top));
        d.round_with_mode(if top - unit >= 1 { unit } else { top - 1 }, digits.mode);
        d.absolute.trim_end();
        return Some(formatter.format(&d).to_string());
    }
    round(&mut d, &digits);
    apply_sign(&mut d, sign);
    Some(match style {
        "percent" => {
            PercentFormatter::try_new_with_decimal_formatter(locale.into(), decimal.clone(), Default::default()).ok()?.format(&d).to_string()
        }
        "currency" => currency_text(locale, currency.as_deref()?, display, &d)?,
        _ => decimal.format(&d).to_string(),
    })
}

fn apply_sign(d: &mut Decimal, sign: &str) {
    d.apply_sign_display(match sign {
        "never" => SignDisplay::Never,
        "always" => SignDisplay::Always,
        "exceptZero" => SignDisplay::ExceptZero,
        "negative" => SignDisplay::Negative,
        _ => SignDisplay::Auto,
    });
}

fn currency_text(locale: &Locale, code: &str, display: &str, d: &Decimal) -> Option<String> {
    let currency = CurrencyType::try_from_str(&code.to_ascii_lowercase()).ok()?;
    let formatter = match display {
        "code" => CurrencyFormatter::try_new_code(locale.into(), currency, Default::default()),
        "narrowSymbol" => CurrencyFormatter::try_new_symbol_narrow(locale.into(), currency, Default::default()),
        "name" => CurrencyFormatter::try_new_name(locale.into(), currency),
        _ => CurrencyFormatter::try_new_symbol(locale.into(), currency, Default::default()),
    }
    .ok()?;
    Some(formatter.format_fixed_decimal(d).to_string())
}

// ── DateTimeFormat ───────────────────────────────────────────────────────────────────────────

/// Days since 1970-01-01 as a proleptic Gregorian date (Howard Hinnant's `civil_from_days`).
fn civil(days: i64) -> (i32, u8, u8) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u8;
    let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
    (year, month, day)
}

/// The epoch milliseconds of noon UTC on a `YYYY-MM-DD` day, the value a date box gives `datetime`.
pub fn noon_of(day: &str) -> Option<f64> {
    let mut parts = day.trim().splitn(3, '-');
    let (y, m, d): (i64, i64, i64) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let (y, m) = if m <= 2 { (y - 1, m + 9) } else { (y, m - 3) };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * m + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    (civil(days).2 == d as u8).then(|| (days * 86_400_000 + 43_200_000) as f64)
}

/// A `timeZone` option as minutes east of UTC; `Err` for one that is not a zone at all.
fn offset_of(o: &Opts) -> Result<i64, ()> {
    let Some(zone) = o.get("timeZone") else { return Ok(0) };
    let zone = js_string(zone);
    if let Some(rest) = zone.strip_prefix(['+', '-']) {
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let (h, m) = rest.split_once(':').unwrap_or((rest.get(..2).unwrap_or(rest), rest.get(2..).unwrap_or("0")));
        let (h, m): (i64, i64) = (h.parse().map_err(|_| ())?, if m.is_empty() { 0 } else { m.parse().map_err(|_| ())? });
        return if h < 24 && m < 60 { Ok(sign * (h * 60 + m)) } else { Err(()) };
    }
    let looks_like_zone = !zone.is_empty() && zone.chars().all(|c| c.is_ascii_alphanumeric() || "/_-+".contains(c));
    if looks_like_zone { Ok(0) } else { Err(()) }
}

pub(crate) fn datetime(value: &Value, locale: &Locale, o: &Opts) -> Option<String> {
    let ms = to_number(value);
    if !ms.is_finite() || ms.abs() > 8.64e15 {
        return None;
    }
    let offset = offset_of(o).ok()?;
    for key in ["calendar", "numberingSystem", "era", "timeZoneName", "fractionalSecondDigits", "dayPeriod"] {
        if o.contains_key(key) {
            return None;
        }
    }
    let weekday = choice(o, "weekday", &["narrow", "short", "long"]).ok()?;
    let year = choice(o, "year", &["2-digit", "numeric"]).ok()?;
    let month = choice(o, "month", &["2-digit", "numeric", "narrow", "short", "long"]).ok()?;
    let day = choice(o, "day", &["2-digit", "numeric"]).ok()?;
    let hour = choice(o, "hour", &["2-digit", "numeric"]).ok()?;
    let minute = choice(o, "minute", &["2-digit", "numeric"]).ok()?;
    let second = choice(o, "second", &["2-digit", "numeric"]).ok()?;
    let hour_cycle = choice(o, "hourCycle", &["h11", "h12", "h23", "h24"]).ok()?;
    let date_style = choice(o, "dateStyle", &["full", "long", "medium", "short"]).ok()?;
    let time_style = choice(o, "timeStyle", &["full", "long", "medium", "short"]).ok()?;
    let components = [weekday, year, month, day, hour, minute, second].iter().any(Option::is_some);
    if components && (date_style.is_some() || time_style.is_some()) {
        return None;
    }

    let mut b = FieldSetBuilder::default();
    if date_style.is_some() || time_style.is_some() {
        if let Some(style) = date_style {
            b.length = Some(match style {
                "full" | "long" => Length::Long,
                "medium" => Length::Medium,
                _ => Length::Short,
            });
            b.date_fields = Some(if style == "full" { DateFields::YMDE } else { DateFields::YMD });
        }
        if let Some(style) = time_style {
            if matches!(style, "full" | "long") {
                return None;
            }
            b.time_precision = Some(if style == "short" { TimePrecision::Minute } else { TimePrecision::Second });
            b.length.get_or_insert(Length::Medium);
        }
    } else {
        let (year, month, day) = if components { (year, month, day) } else { (Some("numeric"), Some("numeric"), Some("numeric")) };
        let fields = (year.is_some(), month.is_some(), day.is_some(), weekday.is_some());
        b.date_fields = match fields {
            (false, false, false, false) => None,
            (false, false, true, false) => Some(DateFields::D),
            (false, true, true, false) => Some(DateFields::MD),
            (true, true, true, false) => Some(DateFields::YMD),
            (false, false, true, true) => Some(DateFields::DE),
            (false, true, true, true) => Some(DateFields::MDE),
            (true, true, true, true) => Some(DateFields::YMDE),
            (false, false, false, true) => Some(DateFields::E),
            (false, true, false, false) => Some(DateFields::M),
            (true, true, false, false) => Some(DateFields::YM),
            (true, false, false, false) => Some(DateFields::Y),
            _ => return None,
        };
        b.length = Some(match (month, weekday) {
            (Some("long"), _) | (None, Some("long")) => Length::Long,
            (Some("short"), _) | (None, Some("short")) => Length::Medium,
            _ => Length::Short,
        });
        if b.date_fields.is_some_and(|f| matches!(f, DateFields::YMD | DateFields::YMDE | DateFields::YM | DateFields::Y)) {
            b.year_style = Some(if year == Some("2-digit") { YearStyle::Auto } else { YearStyle::Full });
        }
        if month == Some("2-digit") || day == Some("2-digit") {
            b.alignment = Some(Alignment::Column);
        }
        b.time_precision = match (hour, minute, second) {
            (None, None, None) => None,
            (Some(_), None, None) => Some(TimePrecision::Hour),
            (Some(_), Some(_), None) => Some(TimePrecision::Minute),
            (Some(_), Some(_), Some(_)) => Some(TimePrecision::Second),
            _ => return None,
        };
    }
    let fields = b.build_composite_datetime().ok()?;

    let mut prefs: icu_datetime::DateTimeFormatterPreferences = locale.into();
    let twelve = o.get("hour12").map(truthy);
    prefs.hour_cycle = match (twelve, hour_cycle) {
        (Some(true), _) => Some(HourCycle::H12),
        (Some(false), _) => Some(HourCycle::H23),
        (None, Some("h11")) => Some(HourCycle::H11),
        (None, Some("h12")) => Some(HourCycle::H12),
        (None, Some("h23" | "h24")) => Some(HourCycle::H23),
        _ => None,
    };
    let formatter = DateTimeFormatter::try_new(prefs, fields).ok()?;

    let local = ms.floor() as i64 + offset * 60_000;
    let (days, of_day) = (local.div_euclid(86_400_000), local.rem_euclid(86_400_000));
    let (y, m, d) = civil(days);
    let date = icu_calendar::Date::try_new_iso(y, m, d).ok()?;
    let secs = of_day / 1000;
    let time = icu_time::Time::try_new((secs / 3600) as u8, (secs / 60 % 60) as u8, (secs % 60) as u8, 0).ok()?;
    Some(formatter.format(&icu_time::DateTime { date, time }).to_string().replace('\u{202f}', " "))
}

// ── RelativeTimeFormat ───────────────────────────────────────────────────────────────────────

fn relative(value: &Value, locale: &Locale, o: &Opts) -> Option<String> {
    let style = choice(o, "style", &["long", "short", "narrow"]).ok()?.unwrap_or("long");
    let numeric = choice(o, "numeric", &["always", "auto"]).ok()?.unwrap_or("always");
    let range = o.get("range").filter(|v| truthy(v)).map_or_else(|| "day".to_string(), js_string);
    let unit = range.strip_suffix('s').unwrap_or(&range);
    let x = to_number(value);
    if !x.is_finite() {
        return None;
    }
    let mut options = RelativeTimeFormatterOptions::default();
    options.numeric = if numeric == "auto" { Numeric::Auto } else { Numeric::Always };
    let p = locale.into();
    macro_rules! pick {
        ($($unit:literal => $long:ident $short:ident $narrow:ident),*) => {
            match (unit, style) {
                $(($unit, "long") => RelativeTimeFormatter::$long(p, options),
                  ($unit, "short") => RelativeTimeFormatter::$short(p, options),
                  ($unit, _) => RelativeTimeFormatter::$narrow(p, options),)*
                _ => return None,
            }
        };
    }
    let formatter = pick!(
        "second" => try_new_long_second try_new_short_second try_new_narrow_second,
        "minute" => try_new_long_minute try_new_short_minute try_new_narrow_minute,
        "hour" => try_new_long_hour try_new_short_hour try_new_narrow_hour,
        "day" => try_new_long_day try_new_short_day try_new_narrow_day,
        "week" => try_new_long_week try_new_short_week try_new_narrow_week,
        "month" => try_new_long_month try_new_short_month try_new_narrow_month,
        "quarter" => try_new_long_quarter try_new_short_quarter try_new_narrow_quarter,
        "year" => try_new_long_year try_new_short_year try_new_narrow_year
    )
    .ok()?;
    let mut d = decimal_of(x)?;
    round(&mut d, &Digits { min_int: 1, fraction: Some((0, 3)), significant: None, mode: HALF_EXPAND, strip_if_integer: false });
    Some(formatter.format(d).to_string())
}

// ── ListFormat ───────────────────────────────────────────────────────────────────────────────

fn list(value: &Value, locale: &Locale, o: &Opts) -> Option<String> {
    let kind = choice(o, "type", &["conjunction", "disjunction", "unit"]).ok()?.unwrap_or("conjunction");
    let style = choice(o, "style", &["long", "short", "narrow"]).ok()?.unwrap_or("long");
    let items: Vec<String> = match value {
        Value::String(s) => s.chars().map(String::from).collect(),
        Value::Array(a) => a.iter().map(|v| v.as_str().map(str::to_owned)).collect::<Option<_>>()?,
        _ => return None,
    };
    let options = ListFormatterOptions::default().with_length(match style {
        "short" => ListLength::Short,
        "narrow" => ListLength::Narrow,
        _ => ListLength::Wide,
    });
    let formatter = match kind {
        "disjunction" => ListFormatter::try_new_or(locale.into(), options),
        "unit" => ListFormatter::try_new_unit(locale.into(), options),
        _ => ListFormatter::try_new_and(locale.into(), options),
    }
    .ok()?;
    Some(formatter.format(items.iter().map(String::as_str)).to_string())
}

#[cfg(test)]
mod tests {
    use super::{civil, language_name, noon_of, string_to_number};

    #[test]
    fn a_day_is_noon_utc() {
        assert_eq!(noon_of("2026-01-02"), Some(1_767_355_200_000.0));
        assert_eq!(noon_of("1970-01-01"), Some(43_200_000.0));
        assert_eq!(noon_of("2026-02-30"), None);
        assert_eq!(noon_of("soon"), None);
    }

    #[test]
    fn languages_are_named_as_intl_display_names_does() {
        for (code, lng, name) in [
            ("de", "de", "Deutsch"),
            ("pt-BR", "en", "Brazilian Portuguese"),
            ("tr", "tr", "Türkçe"),
            ("ru", "ru", "русский"),
            ("zh-Hant", "en", "Traditional Chinese"),
            ("en-IN", "en", "English (India)"),
            ("ar-EG", "ar-EG", "العربية (مصر)"),
        ] {
            assert_eq!(language_name(code, lng).as_deref(), Some(name), "{code} in {lng}");
        }
        assert_eq!(language_name("xx", "en"), None);
        assert_eq!(language_name("not a tag", "en"), None);
    }

    #[test]
    fn days_become_gregorian_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_455), (2026, 1, 2));
        assert_eq!(civil(-1), (1969, 12, 31));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn strings_become_numbers_as_in_javascript() {
        for (s, n) in [("42", 42.0), (" 4.5e1 ", 45.0), ("", 0.0), ("0x1A", 26.0), ("-Infinity", f64::NEG_INFINITY), (".5", 0.5), ("5.", 5.0)] {
            assert_eq!(string_to_number(s), n, "{s:?}");
        }
        for s in ["abc", "1_000", "inf", "NaN", "0x", "1e", "--1", "-0x10"] {
            assert!(string_to_number(s).is_nan(), "{s:?}");
        }
    }
}
