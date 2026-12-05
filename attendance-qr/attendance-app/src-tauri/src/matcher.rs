//! مطابقة الطالب مع نص الـ QR (القسم 9 من الملف المرجعي).

use crate::normalize::{clean_display, email_key, name_key};
use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
pub struct StudentEntry {
    pub sheet: String,
    pub name: String,
    pub email: String,
    #[serde(skip)]
    pub email_key: String,
    #[serde(skip)]
    pub name_key: String,
}

impl StudentEntry {
    pub fn new(sheet: &str, name: &str, email: &str) -> Self {
        StudentEntry {
            sheet: sheet.to_string(),
            name: clean_display(name),
            email: email.trim().to_string(),
            email_key: email_key(email),
            name_key: name_key(name),
        }
    }
}

/// محتوى الـ QR: «الاسم|الإيميل» (الأكواد القديمة) أو «الاسم|الإيميل|القسم|المرحلة|الدوام» (الجديدة)
#[derive(Debug, Clone, Default)]
pub struct QrInfo {
    pub name: String,
    pub email: String,
    pub dept: Option<String>,
    pub stage: Option<String>,
    pub shift: Option<String>,
}

pub fn parse_qr_ext(text: &str) -> Option<QrInfo> {
    let parts: Vec<&str> = text.split('|').collect();
    if parts.len() < 2 {
        return None;
    }
    let name = clean_display(parts[0]);
    let email = parts[1].trim().to_string();
    if name.is_empty() && email.is_empty() {
        return None;
    }
    let opt = |i: usize| parts.get(i).map(|v| clean_display(v)).filter(|v| !v.is_empty());
    Some(QrInfo { name, email, dept: opt(2), stage: opt(3), shift: opt(4) })
}

const STAGE_NAMES: [&str; 4] = ["الأولى", "الثانية", "الثالثة", "الرابعة"];

/// الكود المختصر يحمل: أول كلمة من القسم، رقم المرحلة، حرف الدوام. نقبل الصيغة الكاملة أيضًا.
pub fn token_matches(full: &str, token: &str) -> bool {
    let (f, t) = (name_key(full), name_key(token));
    !t.is_empty() && (f == t || f.starts_with(&t))
}

pub fn stage_matches(full: &str, token: &str) -> bool {
    if let Ok(n) = token.trim().parse::<usize>() {
        return n >= 1 && n <= STAGE_NAMES.len() && name_key(full) == name_key(STAGE_NAMES[n - 1]);
    }
    name_key(full) == name_key(token)
}

/// نص الـ QR المختصر: الاسم|الإيميل|أول كلمة من القسم|رقم المرحلة|حرف الدوام (مطابق لـ qrText في Apps Script)
pub fn qr_text(name: &str, email: &str, dept: &str, stage: &str, shift: &str) -> String {
    let dept_word = dept.split_whitespace().next().unwrap_or("");
    let stage_no = STAGE_NAMES.iter().position(|s| name_key(s) == name_key(stage)).map(|i| (i + 1).to_string()).unwrap_or_else(|| stage.to_string());
    let shift_letter: String = shift.trim().chars().take(1).collect();
    format!("{name}|{email}|{dept_word}|{stage_no}|{shift_letter}")
}

/// الاسم والإيميل فقط (للتوافق)
pub fn parse_qr(text: &str) -> Option<(String, String)> {
    parse_qr_ext(text).map(|q| (q.name, q.email))
}

#[derive(Debug)]
pub enum MatchResult {
    Found(StudentEntry),
    OtherSection(StudentEntry),
    NotFound,
}

fn pick<'a, F: Fn(&StudentEntry) -> bool>(
    index: &'a [StudentEntry],
    in_scope: &dyn Fn(&str) -> bool,
    pred: F,
    want_in_scope: bool,
) -> Option<&'a StudentEntry> {
    let hits: Vec<&StudentEntry> = index
        .iter()
        .filter(|s| in_scope(&s.sheet) == want_in_scope && pred(s))
        .collect();
    // أكثر من مرشح مختلف بالتطابق نفسه: لا نخمّن
    if hits.len() == 1 {
        Some(hits[0])
    } else {
        None
    }
}

pub fn match_student(index: &[StudentEntry], ticked: &[String], name: &str, email: &str) -> MatchResult {
    let in_scope = |sheet: &str| ticked.iter().any(|t| t == sheet);
    let ek = email_key(email);
    let nk = name_key(name);

    // 1) الإيميل في الشعب المؤشَّرة
    if !ek.is_empty() {
        if let Some(s) = pick(index, &in_scope, |s| s.email_key == ek, true) {
            return MatchResult::Found(s.clone());
        }
    }
    // 2) الإيميل معروف في شعبة أخرى: هو الحاسم، فلا نلجأ للاسم (قد يتشابه مع طالب آخر)
    if !ek.is_empty() {
        if let Some(s) = pick(index, &in_scope, |s| s.email_key == ek, false) {
            return MatchResult::OtherSection(s.clone());
        }
    }
    // 3) الإيميل غير معروف: الاسم المطبَّع في الشعب المؤشَّرة ثم في غيرها
    if !nk.is_empty() {
        if let Some(s) = pick(index, &in_scope, |s| s.name_key == nk, true) {
            return MatchResult::Found(s.clone());
        }
        if let Some(s) = pick(index, &in_scope, |s| s.name_key == nk, false) {
            return MatchResult::OtherSection(s.clone());
        }
    }
    MatchResult::NotFound
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idx() -> Vec<StudentEntry> {
        vec![
            StudentEntry::new("A", "عبد الله أحمد حسن علي", "abd@x.com"),
            StudentEntry::new("A", "مصطفى كريم جاسم محمد", "mus@x.com"),
            StudentEntry::new("B", "فاطمة حيدر هادي صالح", "fat@x.com"),
            StudentEntry::new("A", "علي حسين علي حسين", "ali1@x.com"),
            StudentEntry::new("A", "علي حسين علي حسين", "ali2@x.com"),
        ]
    }
    fn t(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parse_requires_pipe() {
        assert!(parse_qr("بدون فاصل").is_none());
        let (n, e) = parse_qr("محمد علي|a@b.com").unwrap();
        assert_eq!((n.as_str(), e.as_str()), ("محمد علي", "a@b.com"));
    }

    #[test]
    fn parse_new_and_old_formats() {
        let old = parse_qr_ext("محمد علي|a@b.com").unwrap();
        assert!(old.shift.is_none() && old.dept.is_none());
        let new = parse_qr_ext("محمد علي حسن حسين|a@b.com|الأمن السيبراني|الأولى|مسائي").unwrap();
        assert_eq!(new.dept.as_deref(), Some("الأمن السيبراني"));
        assert_eq!(new.stage.as_deref(), Some("الأولى"));
        assert_eq!(new.shift.as_deref(), Some("مسائي"));
        assert_eq!(parse_qr("محمد|a@b.com|x|y|z").unwrap().1, "a@b.com");
    }

    #[test]
    fn qr_text_matches_apps_script_format() {
        assert_eq!(qr_text("محمد علي حسن حسين", "a@b.com", "هندسة تقنيات الحاسوب", "الثانية", "مسائي"), "محمد علي حسن حسين|a@b.com|هندسة|2|م");
        let q = parse_qr_ext(&qr_text("محمد علي حسن حسين", "a@b.com", "الأمن السيبراني", "الأولى", "صباحي")).unwrap();
        assert_eq!(q.email, "a@b.com");
        assert!(stage_matches("الأولى", q.stage.as_deref().unwrap()));
    }

    #[test]
    fn compact_tokens_match_full_names() {
        assert!(token_matches("هندسة تقنيات الحاسوب", "هندسة"));
        assert!(token_matches("الأمن السيبراني", "الامن"));
        assert!(token_matches("مسائي", "م"));
        assert!(token_matches("صباحي", "ص"));
        assert!(!token_matches("صباحي", "م"));
        assert!(stage_matches("الثانية", "2"));
        assert!(stage_matches("الأولى", "الأولى"));
        assert!(!stage_matches("الأولى", "2"));
    }

    #[test]
    fn match_by_email_case_insensitive() {
        let r = match_student(&idx(), &t(&["A"]), "اسم مختلف", " MUS@X.com ");
        assert!(matches!(r, MatchResult::Found(s) if s.name.starts_with("مصطفى")));
    }

    #[test]
    fn fallback_to_normalized_name() {
        let r = match_student(&idx(), &t(&["A"]), "عبدالله احمد حسن علي", "other@x.com");
        assert!(matches!(r, MatchResult::Found(s) if s.email == "abd@x.com"));
    }

    #[test]
    fn other_section_is_reported_not_recorded() {
        let r = match_student(&idx(), &t(&["A"]), "فاطمة حيدر هادي صالح", "fat@x.com");
        assert!(matches!(r, MatchResult::OtherSection(s) if s.sheet == "B"));
    }

    #[test]
    fn known_email_in_other_section_beats_same_name_in_ticked() {
        // طالبان بالاسم نفسه في شعبتين، والكود لمن إيميله في الشعبة غير المؤشَّرة
        let idx = vec![
            StudentEntry::new("A", "علي حسين", "a1@x.com"),
            StudentEntry::new("B", "علي حسين", "b1@x.com"),
        ];
        let r = match_student(&idx, &t(&["A"]), "علي حسين", "b1@x.com");
        assert!(matches!(r, MatchResult::OtherSection(s) if s.sheet == "B"));
    }

    #[test]
    fn unknown_is_not_found() {
        let r = match_student(&idx(), &t(&["A", "B"]), "شخص غريب", "z@z.com");
        assert!(matches!(r, MatchResult::NotFound));
    }

    #[test]
    fn ambiguous_name_is_not_guessed() {
        let r = match_student(&idx(), &t(&["A"]), "علي حسين علي حسين", "unknown@x.com");
        assert!(matches!(r, MatchResult::NotFound));
    }

    #[test]
    fn same_name_resolved_by_email() {
        let r = match_student(&idx(), &t(&["A"]), "علي حسين علي حسين", "ali2@x.com");
        assert!(matches!(r, MatchResult::Found(s) if s.email == "ali2@x.com"));
    }
}
