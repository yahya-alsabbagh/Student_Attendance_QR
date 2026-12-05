//! ملف الدرجات لكل مادة: كوزات ومشاركات وملاحظات وامتحانان، بجانب أسماء الطلاب.
//! البرنامج لا يكتب في هذا الملف إلا بإضافة صفوف جديدة في آخره؛ لا يعيد كتابة صف موجود،
//! فلا يضيع شيء مما تكتبه بيدك.

use crate::excel::{self, col_letter, put, style, tab, GOLD, INK, NAVY, PALE, PALE_GOLD, WHITE};
use crate::model::Section;
use crate::normalize::email_key;
use std::collections::HashMap;
use std::path::Path;
use umya_spreadsheet::*;

pub const FIRST_ROW: u32 = 4; // أول صف طالب
pub const QUIZZES: u32 = 15;
pub const PARTICIPATIONS: u32 = 15;
const Q_FIRST: u32 = 4;
const Q_SUM: u32 = Q_FIRST + QUIZZES; // 19
const P_FIRST: u32 = Q_SUM + 1; // 20
const P_SUM: u32 = P_FIRST + PARTICIPATIONS; // 35
const NOTES: u32 = P_SUM + 1; // 36
const MID: u32 = NOTES + 1; // 37
const FINAL: u32 = MID + 1; // 38

/// اسم ملف الدرجات المقابل لملف حضور: «حضور_…» ← «درجات_…»
pub fn grades_file_name(attendance_name: &str) -> String {
    match attendance_name.strip_prefix("حضور_") {
        Some(rest) => format!("درجات_{rest}"),
        None => format!("درجات_{attendance_name}"),
    }
}

/// مجلد ملفات الدرجات: مجلد فرعي داخل مجلد الكورس (فلا تختلط بملفات الحضور)
pub fn grades_dir(course_path: &str) -> std::path::PathBuf {
    let p = Path::new(course_path);
    if p.is_file() {
        p.parent().unwrap_or(p).join("الدرجات")
    } else {
        p.join("الدرجات")
    }
}

fn sum_formula(first: u32, last: u32, row: u32) -> String {
    let (a, b) = (col_letter(first), col_letter(last));
    format!("IF(COUNT({a}{row}:{b}{row})=0,\"\",SUM({a}{row}:{b}{row}))")
}

fn header_cell(ws: &mut Worksheet, col: u32, row: u32, text: &str, bg: &str) {
    put(ws, col, row, text);
    style(ws, col, row, true, WHITE, Some(bg), true, true);
}

fn build_sheet(ws: &mut Worksheet, title: &str) {
    // العنوان
    put(ws, 1, 1, title);
    for c in 1..=FINAL {
        style(ws, c, 1, true, WHITE, Some(NAVY), false, false);
    }
    ws.get_style_mut((1, 1)).get_font_mut().set_size(14.0);
    ws.add_merge_cells(format!("A1:{}1", col_letter(FINAL)));
    ws.get_row_dimension_mut(&1).set_height(26.0);

    // المجموعات (صف 2) والعناوين (صف 3)
    for c in 1..=3 {
        header_cell(ws, c, 2, "", NAVY);
    }
    put(ws, 1, 2, "الطالب");
    ws.add_merge_cells("A2:C2");
    header_cell(ws, 1, 3, "الرقم", NAVY);
    header_cell(ws, 2, 3, "الاسم الرباعي", NAVY);
    header_cell(ws, 3, 3, "الإيميل", NAVY);

    let gold_dark = "FF7A5C12";
    for c in Q_FIRST..=Q_SUM {
        header_cell(ws, c, 2, "", NAVY);
    }
    put(ws, Q_FIRST, 2, "الكوزات");
    ws.add_merge_cells(format!("{}2:{}2", col_letter(Q_FIRST), col_letter(Q_SUM)));
    for i in 0..QUIZZES {
        header_cell(ws, Q_FIRST + i, 3, &(i + 1).to_string(), NAVY);
    }
    header_cell(ws, Q_SUM, 3, "المجموع", NAVY);

    for c in P_FIRST..=P_SUM {
        header_cell(ws, c, 2, "", gold_dark);
    }
    put(ws, P_FIRST, 2, "المشاركات");
    ws.add_merge_cells(format!("{}2:{}2", col_letter(P_FIRST), col_letter(P_SUM)));
    for i in 0..PARTICIPATIONS {
        header_cell(ws, P_FIRST + i, 3, &(i + 1).to_string(), gold_dark);
    }
    header_cell(ws, P_SUM, 3, "المجموع", gold_dark);

    for (c, t) in [(NOTES, "ملاحظات"), (MID, "الامتحان النصفي"), (FINAL, "الامتحان النهائي")] {
        header_cell(ws, c, 2, t, NAVY);
        header_cell(ws, c, 3, "", NAVY);
        ws.add_merge_cells(format!("{0}2:{0}3", col_letter(c)));
    }

    for c in 1..=FINAL {
        let w = match c {
            1 => 6.0,
            2 => 34.0,
            3 => 28.0,
            NOTES => 42.0,
            MID | FINAL => 19.0,
            Q_SUM | P_SUM => 10.0,
            _ => 6.5,
        };
        ws.get_column_dimension_by_number_mut(&c).set_width(w);
    }
    ws.get_row_dimension_mut(&3).set_height(22.0);
    ws.get_sheet_format_properties_mut().set_outline_level_column(1);
    ws.set_tab_color(tab(GOLD));

    // تجميد العناوين والأعمدة الثلاثة الأولى
    let mut pane = Pane::default();
    pane.set_horizontal_split(3.0);
    pane.set_vertical_split(3.0);
    pane.get_top_left_cell_mut().set_coordinate("D4");
    pane.set_active_pane(PaneValues::BottomRight);
    pane.set_state(PaneStateValues::Frozen);
    let views = ws.get_sheet_views_mut().get_sheet_view_list_mut();
    if views.is_empty() {
        views.push(SheetView::default());
    }
    views[0].set_pane(pane);
}

/// صف طالب: الرقم والاسم والإيميل ومعادلتا المجموع. باقي الخلايا فارغة لك.
fn write_row(ws: &mut Worksheet, row: u32, num: u32, name: &str, email: &str) {
    ws.get_cell_mut((1, row)).set_value_number(num);
    put(ws, 2, row, name);
    put(ws, 3, row, email);
    style(ws, 1, row, false, INK, None, true, true);
    style(ws, 2, row, false, INK, None, false, true);
    style(ws, 3, row, false, INK, None, false, true);
    ws.get_style_mut((3, row)).get_alignment_mut().set_horizontal(HorizontalAlignmentValues::Left);
    for c in Q_FIRST..Q_SUM {
        style(ws, c, row, false, INK, None, true, true);
    }
    for c in P_FIRST..P_SUM {
        style(ws, c, row, false, INK, None, true, true);
    }
    ws.get_cell_mut((Q_SUM, row)).set_formula(sum_formula(Q_FIRST, Q_SUM - 1, row));
    ws.get_cell_mut((P_SUM, row)).set_formula(sum_formula(P_FIRST, P_SUM - 1, row));
    style(ws, Q_SUM, row, true, INK, Some(PALE), true, true);
    style(ws, P_SUM, row, true, INK, Some(PALE_GOLD), true, true);
    style(ws, NOTES, row, false, INK, None, false, true);
    ws.get_style_mut((NOTES, row)).get_alignment_mut().set_wrap_text(true);
    style(ws, MID, row, false, INK, None, true, true);
    style(ws, FINAL, row, false, INK, None, true, true);
}

fn last_row(ws: &Worksheet) -> u32 {
    let mut last = FIRST_ROW - 1;
    for r in FIRST_ROW..=ws.get_highest_row() {
        if !ws.get_value((2, r)).trim().is_empty() || !ws.get_value((3, r)).trim().is_empty() {
            last = r;
        }
    }
    last
}

/// قائمة الطلاب (اسم، إيميل) في ورقة
pub fn read_roster(book: &Spreadsheet, sheet: &str) -> Vec<(String, String)> {
    let Some(ws) = book.get_sheet_by_name(sheet) else { return vec![] };
    (FIRST_ROW..=last_row(ws))
        .map(|r| (ws.get_value((2, r)).trim().to_string(), ws.get_value((3, r)).trim().to_string()))
        .filter(|(n, e)| !n.is_empty() || !e.is_empty())
        .collect()
}

pub fn create_workbook(sections: &[Section], students: &HashMap<String, Vec<(String, String)>>, course_title: &str) -> Result<Spreadsheet, String> {
    let mut book = new_file_empty_worksheet();
    for sec in sections {
        let ws = book.new_sheet(sec.sheet.clone()).map_err(|e| e.to_string())?;
        build_sheet(ws, &format!("{course_title} — {}", sec.label()));
        for (i, (n, e)) in students.get(&sec.sheet).map(|v| v.as_slice()).unwrap_or(&[]).iter().enumerate() {
            write_row(ws, FIRST_ROW + i as u32, i as u32 + 1, n, e);
        }
    }
    if sections.is_empty() {
        return Err("لا توجد شعب لهذه المادة".into());
    }
    book.set_active_sheet(0);
    Ok(book)
}

/// ورقة شعبة جديدة في ملف درجات موجود (لا تُمَس الأوراق القديمة)
pub fn add_sheet(book: &mut Spreadsheet, sec: &Section, students: &[(String, String)], course_title: &str) -> Result<(), String> {
    let ws = book.new_sheet(sec.sheet.clone()).map_err(|e| e.to_string())?;
    build_sheet(ws, &format!("{course_title} — {}", sec.label()));
    for (i, (n, e)) in students.iter().enumerate() {
        write_row(ws, FIRST_ROW + i as u32, i as u32 + 1, n, e);
    }
    Ok(())
}

/// يضيف في آخر الورقة من لم يكن فيها (بالإيميل). لا يمسّ أي صف موجود. يعيد عدد المضافين.
pub fn append_new(book: &mut Spreadsheet, sheet: &str, wanted: &[(String, String)]) -> usize {
    let Some(ws) = book.get_sheet_by_name_mut(sheet) else { return 0 };
    let have: std::collections::HashSet<String> = (FIRST_ROW..=last_row(ws)).map(|r| email_key(&ws.get_value((3, r)))).collect();
    let mut row = last_row(ws) + 1;
    let mut added = 0;
    for (n, e) in wanted {
        if have.contains(&email_key(e)) {
            continue;
        }
        write_row(ws, row, row - FIRST_ROW + 1, n, e);
        row += 1;
        added += 1;
    }
    added
}

fn groups(_sheet: &str) -> Vec<(u32, u32)> {
    vec![(Q_FIRST, Q_SUM - 1), (P_FIRST, P_SUM - 1)]
}

pub fn save(book: &Spreadsheet, path: &Path) -> Result<(), String> {
    excel::save_with(book, path, &groups)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sec(sheet: &str) -> Section {
        Section { sheet: sheet.into(), dept: "الأمن السيبراني".into(), stage: "الأولى".into(), shift: "صباحي".into() }
    }

    #[test]
    fn file_names_map_from_attendance() {
        assert_eq!(grades_file_name("حضور_نظام لينكس_2026-2027_كورس1.xlsx"), "درجات_نظام لينكس_2026-2027_كورس1.xlsx");
        assert_eq!(grades_file_name("حضور_2026-2027_كورس1.xlsx"), "درجات_2026-2027_كورس1.xlsx");
    }

    #[test]
    fn typed_values_survive_append_and_resave() {
        let mut st = HashMap::new();
        st.insert("A".to_string(), vec![("عبد الله أحمد".to_string(), "a@x.com".to_string()), ("مصطفى كريم".to_string(), "m@x.com".to_string())]);
        let book = create_workbook(&[sec("A")], &st, "درجات").unwrap();
        let p = std::env::temp_dir().join(format!("attq_gr_{}.xlsx", std::process::id()));
        save(&book, &p).unwrap();

        // المستخدم يكتب درجات وملاحظة في Excel
        let mut b2 = excel::open(&p).unwrap();
        {
            let ws = b2.get_sheet_by_name_mut("A").unwrap();
            ws.get_cell_mut((Q_FIRST, FIRST_ROW)).set_value_number(1);
            ws.get_cell_mut((Q_FIRST + 1, FIRST_ROW)).set_value_number(0.5);
            ws.get_cell_mut((P_FIRST, FIRST_ROW + 1)).set_value_number(0.25);
            ws.get_cell_mut((NOTES, FIRST_ROW + 1)).set_value_string("ملاحظة مهمة");
            ws.get_cell_mut((MID, FIRST_ROW)).set_value_number(18);
        }
        save(&b2, &p).unwrap();

        // البرنامج يضيف طالبًا جديدًا (ومن كان موجودًا لا يتكرر)
        let mut b3 = excel::open(&p).unwrap();
        let wanted = vec![("مصطفى كريم".to_string(), "M@x.com".to_string()), ("زينب علي".to_string(), "z@x.com".to_string())];
        assert_eq!(append_new(&mut b3, "A", &wanted), 1);
        assert_eq!(append_new(&mut b3, "A", &wanted), 0, "لا تكرار عند التكرار");
        save(&b3, &p).unwrap();

        let b4 = excel::open(&p).unwrap();
        let ws = b4.get_sheet_by_name("A").unwrap();
        assert_eq!(ws.get_value((Q_FIRST, FIRST_ROW)), "1");
        assert_eq!(ws.get_value((Q_FIRST + 1, FIRST_ROW)), "0.5");
        assert_eq!(ws.get_value((P_FIRST, FIRST_ROW + 1)), "0.25");
        assert_eq!(ws.get_value((NOTES, FIRST_ROW + 1)), "ملاحظة مهمة");
        assert_eq!(ws.get_value((MID, FIRST_ROW)), "18");
        assert_eq!(read_roster(&b4, "A").len(), 3);
        assert_eq!(ws.get_value((1, FIRST_ROW + 2)), "3");
        assert_eq!(ws.get_value((2, FIRST_ROW + 2)), "زينب علي");
        assert!(ws.get_cell((Q_SUM, FIRST_ROW + 2)).unwrap().get_formula().contains("SUM"));
        let _ = std::fs::remove_file(&p);
    }
}
