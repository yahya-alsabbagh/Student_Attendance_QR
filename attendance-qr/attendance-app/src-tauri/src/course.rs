//! استيراد ردود الفورم (CSV) وتوزيعها على الشعب، والترفيع، ونقل الطالب.

use crate::excel::*;
use crate::model::*;
use crate::normalize::{clean_display, email_key, name_key};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use umya_spreadsheet::Spreadsheet;

#[derive(Debug, Clone)]
pub struct Resp {
    pub name: String,
    pub email: String,
    pub dept: String,
    pub stage: String,
    pub shift: String,
}

#[derive(Serialize, Debug, Clone)]
pub struct Skipped {
    pub name: String,
    pub email: String,
    pub reason: String,
}

#[derive(Serialize, Debug, Clone)]
pub struct DupName {
    pub name: String,
    pub entries: Vec<DupEntry>,
}

#[derive(Serialize, Debug, Clone)]
pub struct DupEntry {
    pub sheet: String,
    pub email: String,
}

pub type ByRheet = HashMap<String, Vec<(String, String)>>;

fn find_col(headers: &[String], needles: &[&str]) -> Option<usize> {
    headers.iter().position(|h| {
        let l = h.to_lowercase();
        needles.iter().any(|n| l.contains(n))
    })
}

pub fn parse_csv(text: &str) -> Result<Vec<Resp>, String> {
    let text = text.trim_start_matches('\u{feff}');
    let first = text.lines().next().unwrap_or("");
    let delim = if first.matches(';').count() > first.matches(',').count() { b';' } else { b',' };
    let mut rdr = csv::ReaderBuilder::new().delimiter(delim).flexible(true).from_reader(text.as_bytes());
    let headers: Vec<String> = rdr.headers().map_err(|e| format!("ملف CSV غير صالح: {e}"))?.iter().map(|s| s.trim().to_string()).collect();

    let email = find_col(&headers, &["email", "إيميل", "ايميل", "بريد"]).ok_or("لم أجد عمود الإيميل في الملف")?;
    let name = headers
        .iter()
        .enumerate()
        .position(|(i, h)| i != email && (h.contains("الاسم") || h.to_lowercase().contains("name")))
        .ok_or("لم أجد عمود الاسم في الملف")?;
    let dept = find_col(&headers, &["القسم", "department"]).ok_or("لم أجد عمود القسم في الملف")?;
    let stage = find_col(&headers, &["المرحلة", "stage"]).ok_or("لم أجد عمود المرحلة في الملف")?;
    let shift = find_col(&headers, &["الدوام", "shift"]).ok_or("لم أجد عمود الدوام في الملف")?;

    let mut out = Vec::new();
    for rec in rdr.records() {
        let rec = rec.map_err(|e| format!("صف غير صالح: {e}"))?;
        let get = |i: usize| rec.get(i).unwrap_or("").trim().to_string();
        if get(email).is_empty() && get(name).is_empty() {
            continue;
        }
        out.push(Resp { name: clean_display(&get(name)), email: get(email), dept: get(dept), stage: get(stage), shift: get(shift) });
    }
    Ok(out)
}

/// يوزّع الردود على الشعب. المفتاح هو الإيميل، فلا يتكرر طالب.
pub fn assign(settings: &Settings, resps: &[Resp], already: &HashSet<String>) -> (ByRheet, Vec<Skipped>, usize) {
    let mut by: ByRheet = HashMap::new();
    let mut skipped = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut present = 0usize;
    for r in resps {
        let ek = email_key(&r.email);
        if ek.is_empty() || !ek.contains('@') {
            skipped.push(Skipped { name: r.name.clone(), email: r.email.clone(), reason: "إيميل غير صالح".into() });
            continue;
        }
        if already.contains(&ek) {
            present += 1;
            continue;
        }
        if !seen.insert(ek) {
            continue; // رد مكرر في نفس الملف
        }
        let sec = settings
            .sections
            .iter()
            .find(|s| name_key(&s.dept) == name_key(&r.dept) && name_key(&s.stage) == name_key(&r.stage) && name_key(&s.shift) == name_key(&r.shift));
        match sec {
            Some(s) => by.entry(s.sheet.clone()).or_default().push((r.name.clone(), r.email.clone())),
            None => skipped.push(Skipped {
                name: r.name.clone(),
                email: r.email.clone(),
                reason: format!("لا توجد شعبة: {} / {} / {}", r.dept, r.stage, r.shift),
            }),
        }
    }
    for v in by.values_mut() {
        v.sort_by(|a, b| name_key(&a.0).cmp(&name_key(&b.0)));
    }
    (by, skipped, present)
}

/// أسماء رباعية متكررة بإيميلات مختلفة (عبر كل الشعب)
pub fn duplicate_names(book: &Spreadsheet, settings: &Settings) -> Vec<DupName> {
    let mut by = ByRheet::new();
    for sec in &settings.sections {
        let list = read_students(book, settings, &sec.sheet).into_iter().map(|r| (r.name, r.email)).collect();
        by.insert(sec.sheet.clone(), list);
    }
    dup_from_map(&by)
}

pub fn dup_from_map(by: &ByRheet) -> Vec<DupName> {
    let mut map: HashMap<String, Vec<(String, DupEntry)>> = HashMap::new();
    for (sheet, list) in by {
        for (name, email) in list {
            map.entry(name_key(name)).or_default().push((name.clone(), DupEntry { sheet: sheet.clone(), email: email.clone() }));
        }
    }
    let mut out: Vec<DupName> = map
        .into_values()
        .filter(|v| v.len() > 1)
        .map(|v| DupName { name: v[0].0.clone(), entries: v.into_iter().map(|(_, e)| e).collect() })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

pub fn all_emails(book: &Spreadsheet, settings: &Settings) -> HashSet<String> {
    let mut set = HashSet::new();
    for sec in &settings.sections {
        for st in read_students(book, settings, &sec.sheet) {
            set.insert(email_key(&st.email));
        }
    }
    set
}

/// يضيف الطلاب الجدد في نهاية قوائم شعبهم دون المساس بمن سبقهم
pub fn append_students(book: &mut Spreadsheet, settings: &Settings, by: &ByRheet) -> usize {
    let mut added = 0;
    for (sheet, list) in by {
        let layout = settings.layout_for(sheet);
        let mut recs = read_students(book, settings, sheet);
        let old = recs.len() as u32;
        for (n, e) in list {
            recs.push(StudentRec { name: n.clone(), email: e.clone(), marks: vec![] });
            added += 1;
        }
        if let Some(ws) = book.get_sheet_by_name_mut(sheet) {
            write_student_rows(ws, &layout, &recs, old);
        }
    }
    added
}

const STAGES: [&str; 4] = ["الأولى", "الثانية", "الثالثة", "الرابعة"];

fn stage_index(stage: &str) -> Option<usize> {
    STAGES.iter().position(|s| name_key(s) == name_key(stage))
}

/// يقسم الإعدادات إلى ملف لكل مادة: (المادة، إعداداتها). الشعب = ما تُدرَّس فيه المادة فقط.
pub fn split_by_subject(settings: &Settings) -> Vec<(String, Settings)> {
    let mut subjects: Vec<String> = Vec::new();
    for b in &settings.blocks {
        if !subjects.contains(&b.subject) {
            subjects.push(b.subject.clone());
        }
    }
    subjects
        .into_iter()
        .map(|sub| {
            let blocks: Vec<Block> = settings.blocks.iter().filter(|b| b.subject == sub).cloned().collect();
            let sections: Vec<Section> = settings
                .sections
                .iter()
                .filter(|s| blocks.iter().any(|b| b.sections.is_empty() || b.sections.contains(&s.sheet)))
                .cloned()
                .collect();
            (sub, Settings { sections, blocks })
        })
        .collect()
}

fn same_section(a: &Section, b: &Section) -> bool {
    name_key(&a.dept) == name_key(&b.dept) && name_key(&a.stage) == name_key(&b.stage) && name_key(&a.shift) == name_key(&b.shift)
}

/// إضافة شعب جديدة إلى إعدادات ملف مادة موجود. تُضاف الشعبة لكل كتلة (مادة × نوع) موجودة في الملف
/// وتنطبق عليها في `form`. لا تُغيَّر الكتل ولا الشعب القديمة. يعيد الإعدادات الجديدة وأسماء الأوراق المضافة.
pub fn extend_settings(old: &Settings, form: &Settings) -> (Settings, Vec<String>) {
    let mut new = old.clone();
    let mut added: Vec<String> = Vec::new();
    for sec in &form.sections {
        if new.sections.iter().any(|o| o.sheet == sec.sheet || same_section(o, sec)) {
            continue;
        }
        let hits: Vec<usize> = old
            .blocks
            .iter()
            .enumerate()
            .filter(|(_, b)| form.blocks.iter().any(|fb| fb.subject == b.subject && fb.kind == b.kind && form.block_applies(fb, &sec.sheet)))
            .map(|(i, _)| i)
            .collect();
        if hits.is_empty() {
            continue;
        }
        let current: Vec<String> = new.sections.iter().map(|s| s.sheet.clone()).collect();
        for (i, b) in new.blocks.iter_mut().enumerate() {
            if hits.contains(&i) {
                if !b.sections.is_empty() {
                    b.sections.push(sec.sheet.clone());
                }
            } else if b.sections.is_empty() {
                b.sections = current.clone(); // «الكل» صارت قائمة صريحة لا تشمل الشعبة الجديدة
            }
        }
        new.sections.push(sec.clone());
        added.push(sec.sheet.clone());
    }
    (new, added)
}

/// دمج إعدادات عدة ملفات: شعب بلا تكرار + كل الكتل
pub fn merge_settings(all: &[Settings]) -> Settings {
    let mut out = Settings::default();
    for s in all {
        for sec in &s.sections {
            if !out.sections.iter().any(|x| x.sheet == sec.sheet) {
                out.sections.push(sec.clone());
            }
        }
        out.blocks.extend(s.blocks.iter().cloned());
    }
    out
}

/// يضم قوائم الطلاب (شعبة ← طلاب) بلا تكرار الإيميل داخل الشعبة
pub fn union_students(parts: &[ByRheet]) -> ByRheet {
    let mut out = ByRheet::new();
    for p in parts {
        for (sheet, list) in p {
            let e = out.entry(sheet.clone()).or_default();
            for (n, em) in list {
                if !e.iter().any(|(_, x)| email_key(x) == email_key(em)) {
                    e.push((n.clone(), em.clone()));
                }
            }
        }
    }
    out
}

/// ترفيع: طلاب المرحلة (ن-1) في الملف القديم يصيرون في المرحلة (ن) بالقسم والدوام نفسيهما
pub fn promote(old_book: &Spreadsheet, old: &Settings, new: &Settings) -> ByRheet {
    let mut by = ByRheet::new();
    for sec in &old.sections {
        by.insert(sec.sheet.clone(), read_students(old_book, old, &sec.sheet).into_iter().map(|r| (r.name, r.email)).collect());
    }
    promote_map(&by, old, new)
}

pub fn promote_map(old_students: &ByRheet, old: &Settings, new: &Settings) -> ByRheet {
    let mut by: ByRheet = HashMap::new();
    for target in &new.sections {
        let Some(ti) = stage_index(&target.stage) else { continue };
        if ti == 0 {
            continue;
        }
        let source = old.sections.iter().find(|s| {
            name_key(&s.dept) == name_key(&target.dept) && name_key(&s.shift) == name_key(&target.shift) && stage_index(&s.stage) == Some(ti - 1)
        });
        if let Some(src) = source {
            let list = old_students.get(&src.sheet).cloned().unwrap_or_default();
            if !list.is_empty() {
                by.insert(target.sheet.clone(), list);
            }
        }
    }
    by
}

/// ينقل الطالب بسجل حضوره إلى ورقة أخرى. الكتل تُطابَق بالمادة والنوع.
pub fn move_student(book: &mut Spreadsheet, settings: &Settings, email: &str, to_sheet: &str) -> Result<String, String> {
    if settings.section(to_sheet).is_none() {
        return Err("الشعبة الهدف غير موجودة".into());
    }
    let key = email_key(email);
    let from = settings
        .sections
        .iter()
        .find(|s| read_students(book, settings, &s.sheet).iter().any(|r| email_key(&r.email) == key))
        .map(|s| s.sheet.clone())
        .ok_or("الطالب غير موجود في أي شعبة")?;
    if from == to_sheet {
        return Err("الطالب في هذه الشعبة أصلًا".into());
    }
    let from_layout = settings.layout_for(&from);
    let to_layout = settings.layout_for(to_sheet);

    let mut old_list = read_students(book, settings, &from);
    let old_len = old_list.len() as u32;
    let pos = old_list.iter().position(|r| email_key(&r.email) == key).unwrap();
    let mut rec = old_list.remove(pos);

    // أعِد توزيع العلامات حسب كتل الشعبة الجديدة
    let mut marks = Vec::new();
    for tb in &to_layout {
        let src = from_layout.iter().position(|fb| fb.subject == tb.subject && fb.kind == tb.kind);
        let mut m = vec![false; tb.weeks as usize];
        if let Some(si) = src {
            for (w, v) in rec.marks.get(si).cloned().unwrap_or_default().into_iter().enumerate() {
                if w < m.len() {
                    m[w] = v;
                }
            }
        }
        marks.push(m);
    }
    rec.marks = marks;
    let name = rec.name.clone();

    if let Some(ws) = book.get_sheet_by_name_mut(&from) {
        write_student_rows(ws, &from_layout, &old_list, old_len);
    }
    let mut new_list = read_students(book, settings, to_sheet);
    let new_len = new_list.len() as u32;
    new_list.push(rec);
    if let Some(ws) = book.get_sheet_by_name_mut(to_sheet) {
        write_student_rows(ws, &to_layout, &new_list, new_len);
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_gives_one_file_per_subject() {
        let s = Settings::default_course();
        let parts = split_by_subject(&s);
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].0, "أساسيات البرمجة");
        assert_eq!(parts[0].1.blocks.len(), 2); // نظري + مختبر
        assert_eq!(parts[0].1.sections.len(), 8);
        assert_eq!(merge_settings(&parts.iter().map(|p| p.1.clone()).collect::<Vec<_>>()).blocks.len(), 6);
    }

    #[test]
    fn split_limits_sections_to_taught_ones() {
        let mut s = Settings::default_course();
        for b in s.blocks.iter_mut().filter(|b| b.subject == "نظام لينكس") {
            b.sections = vec!["CY-1-ص".into()];
        }
        let parts = split_by_subject(&s);
        let linux = parts.iter().find(|p| p.0 == "نظام لينكس").unwrap();
        assert_eq!(linux.1.sections.len(), 1);
    }

    #[test]
    fn extend_adds_new_section_to_existing_subject() {
        // الملف القديم: لينكس في CY-1-ص فقط
        let mut full = Settings::default_course();
        for b in full.blocks.iter_mut().filter(|b| b.subject == "نظام لينكس") {
            b.sections = vec!["CY-1-ص".into()];
        }
        let old = split_by_subject(&full).into_iter().find(|p| p.0 == "نظام لينكس").unwrap().1;
        assert_eq!(old.sections.len(), 1);
        // النموذج الجديد: لينكس في CY-1-ص و CE-2-ص و CE-2-م
        let mut want = Settings::default_course();
        for b in want.blocks.iter_mut().filter(|b| b.subject == "نظام لينكس") {
            b.sections = vec!["CY-1-ص".into(), "CE-2-ص".into(), "CE-2-م".into()];
        }
        let form = split_by_subject(&want).into_iter().find(|p| p.0 == "نظام لينكس").unwrap().1;
        let (new, added) = extend_settings(&old, &form);
        assert_eq!(added, vec!["CE-2-ص".to_string(), "CE-2-م".to_string()]);
        assert_eq!(new.sections.len(), 3);
        assert!(new.blocks.iter().all(|b| b.sections.contains(&"CE-2-م".to_string())));
        // أعمدة الشعبة القديمة لم تتغير
        assert_eq!(new.layout_for("CY-1-ص").len(), old.layout_for("CY-1-ص").len());
        // لا شيء جديد عند التكرار
        assert!(extend_settings(&new, &form).1.is_empty());
    }

    #[test]
    fn extend_keeps_all_blocks_when_old_means_everything() {
        let old = split_by_subject(&Settings::default_course()).into_iter().find(|p| p.0 == "نظام لينكس").unwrap().1;
        let mut new_form = old.clone();
        new_form.sections.push(Section { sheet: "X-1-ص".into(), dept: "قسم جديد".into(), stage: "الأولى".into(), shift: "صباحي".into() });
        let (new, added) = extend_settings(&old, &new_form);
        assert_eq!(added, vec!["X-1-ص".to_string()]);
        assert_eq!(new.layout_for("X-1-ص").len(), 2);
    }

    const CSV: &str ="\u{feff}الوقت,الإيميل,الاسم الرباعي,القسم,المرحلة,الدوام,حالة الإرسال,عدد مرات الطلب\n\
2026-10-01,Ali@X.com,علي حسين كاظم محمد,الأمن السيبراني,الأولى,صباحي,تم,1\n\
2026-10-01,sara@x.com,سارة أحمد عبد الله,الأمن السيبراني,الأولى,مسائي,تم,1\n\
2026-10-01,ali@x.com,علي حسين كاظم محمد,الأمن السيبراني,الأولى,صباحي,تم,2\n\
2026-10-02,out@x.com,طالب غريب,الذكاء الاصطناعي,الأولى,صباحي,تم,1\n\
2026-10-02,bad,بلا إيميل,الأمن السيبراني,الأولى,صباحي,تم,1\n";

    #[test]
    fn csv_parse_and_assign() {
        let resps = parse_csv(CSV).unwrap();
        assert_eq!(resps.len(), 5);
        let s = Settings::default_course();
        let (by, skipped, _) = assign(&s, &resps, &HashSet::new());
        assert_eq!(by["CY-1-ص"].len(), 1, "الإيميل المكرر لا يدخل مرتين");
        assert_eq!(by["CY-1-م"].len(), 1);
        assert_eq!(skipped.len(), 2); // ذكاء اصطناعي مرحلة أولى + إيميل غير صالح
        assert!(skipped.iter().any(|k| k.reason.contains("لا توجد شعبة")));
    }

    #[test]
    fn existing_students_are_not_added_twice() {
        let resps = parse_csv(CSV).unwrap();
        let s = Settings::default_course();
        let mut already = HashSet::new();
        already.insert("ali@x.com".to_string());
        let (by, _, present) = assign(&s, &resps, &already);
        assert!(!by.contains_key("CY-1-ص"));
        assert!(present >= 1);
    }

    #[test]
    fn move_student_keeps_marks_across_blocks() {
        let s = Settings::default_course();
        let mut st = HashMap::new();
        st.insert("CY-1-ص".to_string(), vec![("أ".to_string(), "a@x.com".to_string()), ("ب".to_string(), "b@x.com".to_string())]);
        let mut book = create_workbook(&s, &st, "t").unwrap();
        let bl = s.layout_for("CY-1-ص")[2].clone();
        book.get_sheet_by_name_mut("CY-1-ص").unwrap().get_cell_mut((bl.week_col(2), FIRST_STUDENT_ROW)).set_value_string(MARK);
        move_student(&mut book, &s, "A@x.com", "CY-1-م").unwrap();
        assert_eq!(read_students(&book, &s, "CY-1-ص").len(), 1);
        let moved = read_students(&book, &s, "CY-1-م");
        assert_eq!(moved.len(), 1);
        assert!(moved[0].marks[2][1], "علامة الأسبوع 2 انتقلت");
        assert!(!moved[0].marks[2][0]);
        assert_eq!(book.get_sheet_by_name("CY-1-ص").unwrap().get_value((COL_EMAIL, FIRST_STUDENT_ROW)), "b@x.com");
        assert_eq!(book.get_sheet_by_name("CY-1-ص").unwrap().get_value((COL_NUM, FIRST_STUDENT_ROW)), "1");
    }

    #[test]
    fn promotion_moves_stage_one_to_two() {
        let s = Settings::default_course();
        let mut st = HashMap::new();
        st.insert("CY-1-ص".to_string(), vec![("أ".to_string(), "a@x.com".to_string())]);
        st.insert("CY-2-ص".to_string(), vec![("قديم".to_string(), "old@x.com".to_string())]);
        let book = create_workbook(&s, &st, "t").unwrap();
        let by = promote(&book, &s, &s);
        assert_eq!(by["CY-2-ص"], vec![("أ".to_string(), "a@x.com".to_string())]);
        assert!(!by.contains_key("CY-1-ص"));
        assert!(!by.contains_key("AI-2-ص")); // لا مرحلة أولى للذكاء الاصطناعي
    }

    #[test]
    fn duplicate_names_reported() {
        let s = Settings::default_course();
        let mut st = HashMap::new();
        st.insert("CY-1-ص".to_string(), vec![("عبد الله علي".to_string(), "a@x.com".to_string())]);
        st.insert("CY-1-م".to_string(), vec![("عبدالله علي".to_string(), "b@x.com".to_string())]);
        let book = create_workbook(&s, &st, "t").unwrap();
        let d = duplicate_names(&book, &s);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].entries.len(), 2);
    }
}
