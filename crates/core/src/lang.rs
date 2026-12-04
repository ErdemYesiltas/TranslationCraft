//! Language codes the way i18next handles them (its `LanguageUtil`): the code it looks a file up by
//! (`pt-pt` → `pt-PT`), the script and language parts, and the hierarchy a language resolves
//! through (`pt-BR` → `pt` → `fallbackLng`).

use crate::options::FallbackLng;
use icu_locale_core::Locale;

/// `Intl.getCanonicalLocales(code)[0]`, or `None` where it throws. Alias canonicalization
/// (`iw` → `he`) is not done.
pub fn canonical(code: &str) -> Option<String> {
    if code.is_empty() || code.contains('_') {
        return None;
    }
    Locale::try_from_str(code).ok().map(|l| l.to_string())
}

/// i18next's `formatLanguageCode` with its default options (`cleanCode` and `lowerCaseLng` unset).
pub fn format_code(code: &str) -> String {
    let has_subtags = code.contains('-');
    match canonical(code) {
        Some(c) if has_subtags || c.eq_ignore_ascii_case(code) => c,
        Some(_) => code.to_lowercase(),
        None => code.to_string(),
    }
}

fn cleaned(code: &str) -> String {
    code.replace('_', "-")
}

/// i18next's `getScriptPartFromCode`: `zh-Hant-TW` → `zh-Hant`; `None` for two parts or fewer.
pub fn script_part(code: &str) -> Option<String> {
    let code = cleaned(code);
    let mut p: Vec<&str> = code.split('-').collect();
    if p.len() <= 2 {
        return None;
    }
    p.pop();
    if p.last().is_some_and(|x| x.eq_ignore_ascii_case("x")) {
        return None;
    }
    Some(format_code(&p.join("-")))
}

/// i18next's `getLanguagePartFromCode`: `pt-BR` → `pt`.
pub fn language_part(code: &str) -> String {
    let code = cleaned(code);
    match code.split_once('-') {
        Some((first, _)) => format_code(first),
        None => code,
    }
}

/// i18next's `getFallbackCodes`.
pub fn fallback_codes(fallbacks: Option<&FallbackLng>, code: &str) -> Vec<String> {
    match fallbacks {
        None => Vec::new(),
        Some(FallbackLng::List(l)) => l.clone(),
        Some(FallbackLng::ByCode(by)) => {
            let get = |k: &str| by.iter().find(|(c, _)| c == k).map(|(_, l)| l.clone());
            get(code)
                .or_else(|| script_part(code).and_then(|s| get(&s)))
                .or_else(|| get(&format_code(code)))
                .or_else(|| get(&language_part(code)))
                .or_else(|| get("default"))
                .unwrap_or_default()
        }
    }
}

/// i18next's `toResolveHierarchy` with `load: 'all'` and no `supportedLngs`: the codes a key is looked
/// up in, in order.
pub fn resolve_hierarchy(code: &str, fallbacks: Option<&FallbackLng>) -> Vec<String> {
    let mut codes: Vec<String> = Vec::new();
    let add = |c: Option<String>, codes: &mut Vec<String>| {
        if let Some(c) = c.filter(|c| !c.is_empty()) {
            codes.push(c);
        }
    };
    if code.contains('-') || code.contains('_') {
        add(Some(format_code(code)), &mut codes);
        add(script_part(code), &mut codes);
        add(Some(language_part(code)), &mut codes);
    } else {
        add(Some(format_code(code)), &mut codes);
    }
    for fc in fallback_codes(fallbacks, code) {
        let f = format_code(&fc);
        if !codes.contains(&f) {
            add(Some(f), &mut codes);
        }
    }
    codes
}

/// ISO 639-1 codes, their deprecated aliases, and the three-letter codes CLDR names.
const LANGUAGES: &str = "aa ab ae af ak am an ar as av ay az ba be bg bh bi bm bn bo br bs ca ce ch co cr cs cu cv cy da de dv dz ee el en eo es et eu fa ff fi fj fo fr fy ga gd gl gn gu gv ha he hi ho hr ht hu hy hz ia id ie ig ii ik io is it iu ja jv ka kg ki kj kk kl km kn ko kr ks ku kv kw ky la lb lg li ln lo lt lu lv mg mh mi mk ml mn mr ms mt my na nb nd ne ng nl nn no nr nv ny oc oj om or os pa pi pl ps pt qu rm rn ro ru rw sa sc sd se sg si sk sl sm sn so sq sr ss st su sv sw ta te tg th ti tk tl tn to tr ts tt tw ty ug uk ur uz ve vi vo wa wo xh yi yo za zh zu \
iw in ji jw mo sh \
ace ach ada ady afh agq ain akk ale alt ang anp arc arn arp arw asa ast awa bal ban bas bax bbj bej bem bez bfd bgn bho bik bin bkm bla bra brx bss bua bug bum byn byv cad car cay cch ccp ceb cgg chb chg chk chm chn cho chp chr chy ckb cop crh crs csb dak dar dav del den dgr din dje doi dsb dtp dua dum dyo dyu dzg ebu efi egy eka elx enm ewo fan fat fil fon frm fro frr frs fur gaa gay gba gez gil gmh goh gon gor got grb grc gsw guz gwi hai haw hil hit hmn hnj hsb hup iba ibb ilo inh jbo jgo jmc jpr jrb kaa kab kac kaj kam kaw kbd kbl kcg kde kea kfo kgp kha kho khq kkj kln kmb kok kos kpe krc krl kru ksb ksf ksh kum kut lad lag lah lam lez lkt lmo lol loz lrc lua lui lun luo lus luy mad maf mag mai mak man mas mde mdf mdr men mer mfe mga mgh mgo mic min mnc mni moh mos mua mus mwl mwr mye myv mzn nap naq nds new nia niu nmg nnh nog non nqo nso nus nwc nym nyn nyo nzi osa ota pag pal pam pap pau pcm peo phn pon prg pro quc raj rap rar rof rom rup rwk sad sah sam saq sas sat sba sbp scn sco sel seh sga shi shn shu sid sma smj smn sms snk sog srn srr ssy suk sus sux swb syc syr szl tem teo ter tet tig tiv tkl tlh tli tmh tog tok tpi tsi tum tvl twq tyv tzm udm uga umb vai vot vun wae wal war was wbp wuu xal xog yao yap yav ybb yrl yue zap zbl zgh zun zza";

fn known_language(lang: &str) -> bool {
    LANGUAGES.split_whitespace().any(|l| l == lang)
}

/// A language tag a translation file can be named by (`pt-BR`, `zh_Hant`, `pt-pt`), not `app`, `ui`
/// or `common`: the pattern `[a-z]{2,3}([-_][A-Za-z0-9]{2,8})*`, a valid tag, and a known language.
pub fn is_language(code: &str) -> bool {
    let mut parts = code.split(['-', '_']);
    let Some(first) = parts.next() else { return false };
    let pattern = (2..=3).contains(&first.len())
        && first.bytes().all(|b| b.is_ascii_lowercase())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()));
    pattern && canonical(&code.replace('_', "-")).is_some() && known_language(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_format_as_i18next_does() {
        assert_eq!(format_code("pt-pt"), "pt-PT");
        assert_eq!(format_code("zh-hant-tw"), "zh-Hant-TW");
        assert_eq!(format_code("EN"), "en");
        assert_eq!(format_code("pt_BR"), "pt_BR");
        assert_eq!(format_code("dev"), "dev");
    }

    #[test]
    fn hierarchy_goes_specific_to_general_then_fallbacks() {
        let f = FallbackLng::List(vec!["en".into()]);
        assert_eq!(resolve_hierarchy("zh-Hant-TW", Some(&f)), ["zh-Hant-TW", "zh-Hant", "zh", "en"]);
        assert_eq!(resolve_hierarchy("pt_BR", Some(&f)), ["pt_BR", "pt", "en"]);
        assert_eq!(resolve_hierarchy("en", Some(&f)), ["en"]);
        let by = FallbackLng::ByCode(vec![("pt-BR".into(), vec!["pt".into(), "es".into()]), ("default".into(), vec!["en".into()])]);
        assert_eq!(resolve_hierarchy("pt-BR", Some(&by)), ["pt-BR", "pt", "es"]);
        assert_eq!(resolve_hierarchy("de", Some(&by)), ["de", "en"]);
    }

    #[test]
    fn languages_are_told_from_other_words() {
        for yes in ["en", "pt-BR", "zh_Hant", "pt-pt", "fil", "tr"] {
            assert!(is_language(yes), "{yes}");
        }
        for no in ["app", "ui", "common", "EN", "e", "en-", "json", "src"] {
            assert!(!is_language(no), "{no}");
        }
    }
}
