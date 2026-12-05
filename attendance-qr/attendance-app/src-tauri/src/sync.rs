//! تطبيق ما في التخزين المحلي على ملف Excel (الكتابة والعكس).
//! الدالة نقية: تأخذ الكتاب والإعدادات والعمليات المعلّقة، وتُرجع ما نجح.

use crate::excel::*;
use crate::model::*;
use crate::normalize::email_key;
use crate::store::{Extra, Scan, Session};
use umya_spreadsheet::{Spreadsheet, Worksheet};

pub struct SyncInput {
    pub sessions: Vec<Session>,
    pub scans: Vec<Scan>,
    pub extras: Vec<Extra>,
}

#[derive(Default, Debug)]
pub struct SyncOutput {
    pub held_written: Vec<String>,
    pub held_reverted: Vec<String>,
    pub scans_written: Vec<i64>,
    pub scans_reverted: Vec<i64>,
    pub extras_written: Vec<i64>,
    pub errors: Vec<String>,
}

pub fn find_row(ws: &Worksheet, email: &str) -> Option<u32> {
    let key = email_key(email);
    if key.is_empty() {
        return None;
    }
    let hi = ws.get_highest_row();
    (FIRST_STUDENT_ROW..=hi).find(|r| email_key(&ws.get_value((COL_EMAIL, *r))) == key)
}

fn last_student_row(ws: &Worksheet) -> u32 {
    let hi = ws.get_highest_row();
    let mut last = FIRST_STUDENT_ROW - 1;
    for r in FIRST_STUDENT_ROW..=hi {
        if !ws.get_value((COL_NAME, r)).trim().is_empty() || !ws.get_value((COL_EMAIL, r)).trim().is_empty() {
            last = r;
        }
    }
    last
}

fn status_label(s: &str) -> &'static str {
    match s {
        "manual" => "يدوي",
        "other_section" => "من شعبة أخرى",
        _ => "عادي",
    }
}

fn find_in_col(ws: &Worksheet, col: u32, value: &str) -> Option<u32> {
    let hi = ws.get_highest_row();
    (2..=hi).find(|r| ws.get_value((col, *r)) == value)
}

fn next_row(ws: &Worksheet) -> u32 {
    ws.get_highest_row() + 1
}

pub fn run(book: &mut Spreadsheet, settings: &Settings, input: &SyncInput) -> SyncOutput {
    let mut out = SyncOutput::default();

    // 1) طلاب أُضيفوا أثناء المحاضرة
    for ex in input.extras.iter().filter(|e| !e.written) {
        let layout = settings.layout_for(&ex.sheet);
        let Some(ws) = book.get_sheet_by_name_mut(&ex.sheet) else {
            out.errors.push(format!("ورقة «{}» غير موجودة", ex.sheet));
            continue;
        };
        if find_row(ws, &ex.email).is_none() {
            let row = last_student_row(ws) + 1;
            let num = row - FIRST_STUDENT_ROW + 1;
            write_student_row(ws, &layout, row, num, &StudentRec { name: ex.name.clone(), email: ex.email.clone(), marks: vec![] });
        }
        out.extras_written.push(ex.id);
    }

    // 2) علامة «عُقدت» والتاريخ
    for s in &input.sessions {
        let apply = (s.status == "active" || s.status == "ended") && !s.held_written;
        let revert = s.status == "deleted" && s.held_written;
        if !apply && !revert {
            continue;
        }
        let mut ok = true;
        for sheet in &s.sheets {
            let layout = settings.layout_for(sheet);
            let Some(bl) = Settings::find_block(&layout, &s.subject, &s.kind) else {
                out.errors.push(format!("المادة «{} – {}» غير مدرَّسة في «{}»", s.subject, s.kind, sheet));
                ok = false;
                continue;
            };
            if s.week == 0 || s.week > bl.weeks {
                out.errors.push(format!("الأسبوع {} خارج حدود «{}»", s.week, bl.title()));
                ok = false;
                continue;
            }
            let col = bl.week_col(s.week);
            if revert {
                // لا نمسح إن كانت جلسة أخرى حية لنفس الكتلة والأسبوع
                let other = input.sessions.iter().any(|o| {
                    o.id != s.id && o.status != "deleted" && o.subject == s.subject && o.kind == s.kind && o.week == s.week && o.sheets.contains(sheet)
                });
                if other {
                    continue;
                }
            }
            let Some(ws) = book.get_sheet_by_name_mut(sheet) else {
                out.errors.push(format!("ورقة «{sheet}» غير موجودة"));
                ok = false;
                continue;
            };
            if apply {
                ws.get_cell_mut((col, ROW_HELD)).set_value_number(1);
                ws.get_cell_mut((col, ROW_DATE)).set_value_string(s.date.clone());
            } else {
                ws.get_cell_mut((col, ROW_HELD)).set_blank();
                ws.get_cell_mut((col, ROW_DATE)).set_blank();
            }
        }
        if ok {
            if apply {
                out.held_written.push(s.id.clone());
            } else {
                out.held_reverted.push(s.id.clone());
            }
        }
    }

    // 3) المسحات
    for sc in &input.scans {
        let Some(sess) = input.sessions.iter().find(|s| s.id == sc.session_id) else { continue };
        let (date, time) = sc.scanned_at.split_once('T').unwrap_or((&sc.scanned_at, ""));

        match &sc.sheet {
            None => {
                // مسح بلا صاحب
                if !sc.cancelled && sc.written == 0 {
                    if let Some(ws) = book.get_sheet_by_name_mut(UNMATCHED_SHEET) {
                        // إعادة الكتابة لا تكرّر سطرًا موجودًا
                        if find_in_col(ws, UNM_SCAN_ID_COL, &sc.id.to_string()).is_some() {
                            out.scans_written.push(sc.id);
                            continue;
                        }
                        let r = next_row(ws);
                        ws.get_cell_mut((1, r)).set_value_string(sc.raw.clone());
                        ws.get_cell_mut((2, r)).set_value_string(date);
                        ws.get_cell_mut((3, r)).set_value_string(time);
                        ws.get_cell_mut((4, r)).set_value_string(sc.session_id.clone());
                        ws.get_cell_mut((5, r)).set_value_string(sess.subject.clone());
                        ws.get_cell_mut((UNM_STATUS_COL, r)).set_value_string("بانتظار المعالجة");
                        ws.get_cell_mut((UNM_SCAN_ID_COL, r)).set_value_number(sc.id as f64);
                        out.scans_written.push(sc.id);
                    }
                } else if sc.cancelled && sc.written == 1 {
                    if let Some(ws) = book.get_sheet_by_name_mut(UNMATCHED_SHEET) {
                        if let Some(r) = find_in_col(ws, UNM_SCAN_ID_COL, &sc.id.to_string()) {
                            ws.get_cell_mut((UNM_STATUS_COL, r)).set_value_string("عولج");
                        }
                    }
                    out.scans_reverted.push(sc.id);
                }
            }
            Some(sheet) => {
                let layout = settings.layout_for(sheet);
                let Some(bl) = Settings::find_block(&layout, &sess.subject, &sess.kind).cloned() else {
                    if !sc.cancelled && sc.written == 0 {
                        out.errors.push(format!("المادة «{} – {}» غير مدرَّسة في «{}»", sess.subject, sess.kind, sheet));
                    }
                    continue;
                };
                if sess.week == 0 || sess.week > bl.weeks {
                    continue;
                }
                let col = bl.week_col(sess.week);
                if !sc.cancelled && sc.written == 0 {
                    let Some(ws) = book.get_sheet_by_name_mut(sheet) else {
                        out.errors.push(format!("ورقة «{sheet}» غير موجودة"));
                        continue;
                    };
                    let Some(row) = find_row(ws, &sc.email_file) else {
                        out.errors.push(format!("الطالب «{}» غير موجود في «{}»", sc.name_file, sheet));
                        continue;
                    };
                    ws.get_cell_mut((col, row)).set_value_string(MARK);
                    let log = book.get_sheet_by_name_mut(LOG_SHEET);
                    // إعادة الكتابة لا تكرّر سطر السجل
                    if let Some(ws) = log.filter(|ws| find_in_col(ws, LOG_SCAN_ID_COL, &sc.id.to_string()).is_none()) {
                        let r = next_row(ws);
                        let vals: [String; 12] = [
                            sc.session_id.clone(),
                            sc.name_file.clone(),
                            sc.name_qr.clone(),
                            sc.email_file.clone(),
                            sheet.clone(),
                            sess.subject.clone(),
                            sess.kind.clone(),
                            sess.week.to_string(),
                            date.to_string(),
                            time.to_string(),
                            status_label(&sc.status).to_string(),
                            sc.id.to_string(),
                        ];
                        for (i, v) in vals.iter().enumerate() {
                            ws.get_cell_mut((i as u32 + 1, r)).set_value_string(v.clone());
                        }
                    }
                    out.scans_written.push(sc.id);
                } else if sc.cancelled && sc.written == 1 {
                    // لا نمسح العلامة إن وُجد مسح حي آخر لنفس الطالب والكتلة والأسبوع
                    let still = input.scans.iter().any(|o| {
                        o.id != sc.id
                            && !o.cancelled
                            && o.written == 1
                            && o.sheet.as_deref() == Some(sheet.as_str())
                            && email_key(&o.email_file) == email_key(&sc.email_file)
                            && input.sessions.iter().any(|s2| s2.id == o.session_id && s2.subject == sess.subject && s2.kind == sess.kind && s2.week == sess.week)
                    });
                    if !still {
                        if let Some(ws) = book.get_sheet_by_name_mut(sheet) {
                            if let Some(row) = find_row(ws, &sc.email_file) {
                                ws.get_cell_mut((col, row)).set_blank();
                            }
                        }
                    }
                    if let Some(ws) = book.get_sheet_by_name_mut(LOG_SHEET) {
                        if let Some(r) = find_in_col(ws, LOG_SCAN_ID_COL, &sc.id.to_string()) {
                            ws.get_cell_mut((LOG_STATUS_COL, r)).set_value_string("ملغى");
                        }
                    }
                    out.scans_reverted.push(sc.id);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn fixture() -> (Spreadsheet, Settings) {
        let s = Settings::default_course();
        let mut st = HashMap::new();
        st.insert("CY-1-ص".to_string(), vec![("عبد الله أحمد".to_string(), "a@x.com".to_string()), ("مصطفى كريم".to_string(), "m@x.com".to_string())]);
        st.insert("CY-1-م".to_string(), vec![("فاطمة حيدر".to_string(), "f@x.com".to_string())]);
        (create_workbook(&s, &st, "تجربة").unwrap(), s)
    }

    fn session(id: &str, sheets: &[&str], week: u32) -> Session {
        Session {
            id: id.into(),
            course_path: "c".into(),
            created_at: "2026-10-19T10:00:00".into(),
            date: "2026-10-19".into(),
            week,
            subject: "نظام لينكس".into(),
            kind: "نظري".into(),
            sheets: sheets.iter().map(|s| s.to_string()).collect(),
            status: "active".into(),
            held_written: false,
        }
    }

    fn scan(id: i64, sid: &str, sheet: Option<&str>, email: &str) -> Scan {
        Scan {
            id,
            session_id: sid.into(),
            raw: format!("اسم|{email}"),
            name_qr: "اسم".into(),
            email_qr: email.into(),
            sheet: sheet.map(|s| s.to_string()),
            name_file: "اسم".into(),
            email_file: email.into(),
            status: if sheet.is_some() { "normal".into() } else { "unmatched".into() },
            scanned_at: "2026-10-19T10:05:00".into(),
            cancelled: false,
            written: 0,
        }
    }

    fn cell(book: &Spreadsheet, sheet: &str, col: u32, row: u32) -> String {
        book.get_sheet_by_name(sheet).unwrap().get_value((col, row))
    }

    #[test]
    fn merged_session_writes_to_both_sheets_and_marks_held() {
        let (mut book, s) = fixture();
        let sess = session("S1", &["CY-1-ص", "CY-1-م"], 3);
        let input = SyncInput { sessions: vec![sess], scans: vec![scan(1, "S1", Some("CY-1-ص"), "A@x.com"), scan(2, "S1", Some("CY-1-م"), "f@x.com")], extras: vec![] };
        let o = run(&mut book, &s, &input);
        assert!(o.errors.is_empty(), "{:?}", o.errors);
        // كتلة «نظام لينكس – نظري» هي الثالثة في الترتيب (index 2)
        let bl = &s.layout_for("CY-1-ص")[2];
        let col = bl.week_col(3);
        assert_eq!(cell(&book, "CY-1-ص", col, ROW_HELD), "1");
        assert_eq!(cell(&book, "CY-1-ص", col, ROW_DATE), "2026-10-19");
        assert_eq!(cell(&book, "CY-1-ص", col, FIRST_STUDENT_ROW), MARK);
        assert_eq!(cell(&book, "CY-1-ص", col, FIRST_STUDENT_ROW + 1), "");
        assert_eq!(cell(&book, "CY-1-م", col, FIRST_STUDENT_ROW), MARK);
        // الكتلة المجاورة (مختبر) لم تتأثر، والنظري الأسبوع 2 لم يتأثر
        let lab = &s.layout_for("CY-1-ص")[3];
        assert_eq!(cell(&book, "CY-1-ص", lab.week_col(3), ROW_HELD), "");
        assert_eq!(cell(&book, "CY-1-ص", bl.week_col(2), FIRST_STUDENT_ROW), "");
        assert_eq!(cell(&book, LOG_SHEET, 2, 2).len() > 0, true);
        assert_eq!(o.scans_written, vec![1, 2]);
        assert_eq!(o.held_written, vec!["S1".to_string()]);
    }

    #[test]
    fn cancel_then_revert_clears_mark_and_flags_log() {
        let (mut book, s) = fixture();
        let sess = session("S1", &["CY-1-ص"], 1);
        let mut sc = scan(1, "S1", Some("CY-1-ص"), "m@x.com");
        run(&mut book, &s, &SyncInput { sessions: vec![sess.clone()], scans: vec![sc.clone()], extras: vec![] });
        sc.written = 1;
        sc.cancelled = true;
        let mut sess2 = sess.clone();
        sess2.held_written = true;
        let o = run(&mut book, &s, &SyncInput { sessions: vec![sess2], scans: vec![sc], extras: vec![] });
        let bl = &s.layout_for("CY-1-ص")[2];
        assert_eq!(cell(&book, "CY-1-ص", bl.week_col(1), FIRST_STUDENT_ROW + 1), "");
        assert_eq!(cell(&book, LOG_SHEET, LOG_STATUS_COL, 2), "ملغى");
        assert_eq!(o.scans_reverted, vec![1]);
    }

    #[test]
    fn rewrite_restores_deleted_mark_without_duplicating_log() {
        let (mut book, s) = fixture();
        let sess = session("S1", &["CY-1-ص"], 1);
        let input = SyncInput { sessions: vec![sess], scans: vec![scan(1, "S1", Some("CY-1-ص"), "m@x.com"), scan(2, "S1", None, "zzz@x.com")], extras: vec![] };
        run(&mut book, &s, &input);
        let bl = &s.layout_for("CY-1-ص")[2];
        let (col, row) = (bl.week_col(1), FIRST_STUDENT_ROW + 1);
        // المستخدم يمسح ✓ يدويًا ثم يختار «إعادة كتابة» (كل شيء يعود «لم يُكتب»)
        book.get_sheet_by_name_mut("CY-1-ص").unwrap().get_cell_mut((col, row)).set_blank();
        let o = run(&mut book, &s, &input);
        assert_eq!(cell(&book, "CY-1-ص", col, row), MARK);
        assert_eq!(o.scans_written, vec![1, 2]);
        assert_eq!(cell(&book, LOG_SHEET, 1, 3), "", "لا سطر سجل مكرر");
        assert_eq!(cell(&book, UNMATCHED_SHEET, 1, 3), "", "لا سطر غير مطابَق مكرر");
    }

    #[test]
    fn deleted_session_clears_held_and_date() {
        let (mut book, s) = fixture();
        let sess = session("S1", &["CY-1-ص"], 2);
        run(&mut book, &s, &SyncInput { sessions: vec![sess.clone()], scans: vec![], extras: vec![] });
        let mut del = sess;
        del.status = "deleted".into();
        del.held_written = true;
        let o = run(&mut book, &s, &SyncInput { sessions: vec![del], scans: vec![], extras: vec![] });
        let bl = &s.layout_for("CY-1-ص")[2];
        assert_eq!(cell(&book, "CY-1-ص", bl.week_col(2), ROW_HELD), "");
        assert_eq!(cell(&book, "CY-1-ص", bl.week_col(2), ROW_DATE), "");
        assert_eq!(o.held_reverted, vec!["S1".to_string()]);
    }

    #[test]
    fn unmatched_goes_to_its_sheet_and_extras_add_a_row() {
        let (mut book, s) = fixture();
        let sess = session("S1", &["CY-1-ص"], 1);
        let ex = Extra { id: 7, course_path: "c".into(), sheet: "CY-1-ص".into(), name: "طالب جديد".into(), email: "n@x.com".into(), written: false, done_files: vec![] };
        let o = run(&mut book, &s, &SyncInput { sessions: vec![sess], scans: vec![scan(5, "S1", None, "zzz@x.com")], extras: vec![ex] });
        assert_eq!(cell(&book, UNMATCHED_SHEET, 1, 2), "اسم|zzz@x.com");
        assert_eq!(cell(&book, "CY-1-ص", COL_EMAIL, FIRST_STUDENT_ROW + 2), "n@x.com");
        assert_eq!(cell(&book, "CY-1-ص", COL_NUM, FIRST_STUDENT_ROW + 2), "3");
        assert_eq!(o.extras_written, vec![7]);
    }

    #[test]
    fn absence_formula_counts_held_minus_present() {
        let (mut book, s) = fixture();
        // ثلاث محاضرات عُقدت، حضر الطالب الأول اثنتين
        let mut sessions = vec![];
        let mut scans = vec![];
        for w in 1..=3u32 {
            sessions.push(session(&format!("S{w}"), &["CY-1-ص"], w));
            if w != 2 {
                scans.push(scan(w as i64, &format!("S{w}"), Some("CY-1-ص"), "a@x.com"));
            }
        }
        run(&mut book, &s, &SyncInput { sessions, scans, extras: vec![] });
        let bl = &s.layout_for("CY-1-ص")[2];
        let ws = book.get_sheet_by_name("CY-1-ص").unwrap();
        let f = ws.get_cell((bl.absence_col, FIRST_STUDENT_ROW)).unwrap().get_formula().to_string();
        let c0 = col_letter(bl.first_col);
        let c1 = col_letter(bl.last_week_col());
        assert_eq!(f, format!("SUM({c0}$4:{c1}$4)-COUNTIF({c0}6:{c1}6,\"✓\")"));
    }
}
