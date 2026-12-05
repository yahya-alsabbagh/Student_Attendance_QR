//! توحيد الأسماء والإيميلات (للمقارنة فقط، لا للعرض).

/// حروف لا تؤثر في المقارنة: التشكيل والتطويل وعلامات الاتجاه.
fn is_ignorable(c: char) -> bool {
    matches!(c,
        '\u{064B}'..='\u{065F}' | '\u{0670}' | '\u{06D6}'..='\u{06ED}' // تشكيل
        | '\u{0640}'                                                   // تطويل
        | '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}')
}

fn map_char(c: char) -> char {
    match c {
        'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
        'ى' | 'ی' | 'ئ' => 'ي',
        'ة' | 'ھ' => 'ه',
        'ؤ' => 'و',
        'ک' => 'ك',
        '\u{0660}'..='\u{0669}' => char::from_digit(c as u32 - 0x0660, 10).unwrap(),
        '\u{06F0}'..='\u{06F9}' => char::from_digit(c as u32 - 0x06F0, 10).unwrap(),
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

/// مفتاح مقارنة الاسم: كل المسافات تُحذف، فيتطابق «عبد الله» و«عبدالله».
pub fn name_key(s: &str) -> String {
    s.chars()
        .filter(|c| !is_ignorable(*c) && !c.is_whitespace())
        .map(map_char)
        .collect()
}

/// الاسم للعرض: مسافات زائدة فقط تُزال، والحروف كما هي.
pub fn clean_display(s: &str) -> String {
    s.chars()
        .filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'))
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// الإيميل: بلا مسافات وبأحرف صغيرة.
pub fn email_key(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace() && !is_ignorable(*c))
        .collect::<String>()
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abdullah_variants_match() {
        assert_eq!(name_key("عبد الله"), name_key("عبدالله"));
        assert_eq!(name_key("عبد  الله حسن"), name_key("عبدالله حسن"));
    }

    #[test]
    fn hamza_forms_match() {
        assert_eq!(name_key("أحمد"), name_key("احمد"));
        assert_eq!(name_key("إبراهيم"), name_key("ابراهيم"));
        assert_eq!(name_key("آمنة"), name_key("امنه"));
    }

    #[test]
    fn ya_and_ta_marbuta() {
        assert_eq!(name_key("مصطفى"), name_key("مصطفي"));
        assert_eq!(name_key("فاطمة"), name_key("فاطمه"));
        assert_eq!(name_key("مؤمن"), name_key("مومن"));
        assert_eq!(name_key("رئيس"), name_key("رييس"));
    }

    #[test]
    fn diacritics_and_tatweel_ignored() {
        assert_eq!(name_key("مُحَمَّد"), name_key("محمد"));
        assert_eq!(name_key("محمـــد"), name_key("محمد"));
    }

    #[test]
    fn digits_unified() {
        assert_eq!(name_key("علي ٢"), name_key("علي 2"));
        assert_eq!(name_key("علي ۲"), name_key("علي 2"));
    }

    #[test]
    fn different_names_differ() {
        assert_ne!(name_key("محمد علي حسن حسين"), name_key("محمد علي حسن حسن"));
        assert_ne!(name_key("علي"), name_key("عيلي"));
    }

    #[test]
    fn email_is_trimmed_and_lowercase() {
        assert_eq!(email_key("  Test@Example.COM "), "test@example.com");
    }

    #[test]
    fn display_keeps_letters() {
        assert_eq!(clean_display("  عبد   الله  أحمد "), "عبد الله أحمد");
    }
}
