//! إنشاء ملف الكورس والكتابة فيه (umya-spreadsheet) + معالجة لاحقة للـ XML
//! لما لا تدعمه الحزمة: اتجاه الورقة RTL وتجميع الأعمدة (Group).

use crate::model::*;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::Path;
use umya_spreadsheet::helper::coordinate::string_from_column_index;
use umya_spreadsheet::*;

pub(crate) const NAVY: &str = "FF1C2B5A";
pub(crate) const GOLD: &str = "FFB8862B";
pub(crate) const GOLD_DARK: &str = "FF7A5C12";
pub(crate) const PALE: &str = "FFEEF1F7";
pub(crate) const PALE_GOLD: &str = "FFF7EFDC";
pub(crate) const GRID: &str = "FFBFC5D2";
pub(crate) const WHITE: &str = "FFFFFFFF";
pub(crate) const INK: &str = "FF1F2937";

#[derive(Clone, Debug, Default)]
pub struct StudentRec {
    pub name: String,
    pub email: String,
    /// علامات الحضور لكل كتلة (بترتيب التخطيط) ولكل أسبوع
    pub marks: Vec<Vec<bool>>,
}

pub fn col_letter(c: u32) -> String {
    string_from_column_index(&c)
}

// ───────────────────────── التنسيق ─────────────────────────

pub(crate) fn style(ws: &mut Worksheet, col: u32, row: u32, bold: bool, fg: &str, bg: Option<&str>, center: bool, border: bool) {
    let st = ws.get_style_mut((col, row));
    st.get_font_mut().set_name("Segoe UI");
    st.get_font_mut().set_size(11.0);
    st.get_font_mut().set_bold(bold);
    st.get_font_mut().get_color_mut().set_argb(fg);
    if let Some(b) = bg {
        st.set_background_color(b);
    }
    let al = st.get_alignment_mut();
    al.set_horizontal(if center { HorizontalAlignmentValues::Center } else { HorizontalAlignmentValues::Right });
    al.set_vertical(VerticalAlignmentValues::Center);
    if border {
        let b = st.get_borders_mut();
        side(b.get_left_mut());
        side(b.get_right_mut());
        side(b.get_top_mut());
        side(b.get_bottom_mut());
    }
}

fn side(b: &mut Border) {
    b.set_border_style(Border::BORDER_THIN);
    b.get_color_mut().set_argb(GRID);
}

pub(crate) fn tab(argb: &str) -> Color {
    let mut c = Color::default();
    c.set_argb(argb);
    c
}

pub(crate) fn put(ws: &mut Worksheet, col: u32, row: u32, text: &str) {
    ws.get_cell_mut((col, row)).set_value_string(text);
}

fn kind_color(kind: &str) -> &'static str {
    if kind == KIND_LAB { GOLD_DARK } else { NAVY }
}

// ───────────────────────── إنشاء الملف ─────────────────────────

pub fn create_workbook(settings: &Settings, students: &HashMap<String, Vec<(String, String)>>, course_title: &str) -> Result<Spreadsheet, String> {
    settings.validate()?;
    let mut book = new_file_empty_worksheet();
    for sec in &settings.sections {
        let ws = book.new_sheet(sec.sheet.clone()).map_err(|e| e.to_string())?;
        let layout = settings.layout_for(&sec.sheet);
        build_section_header(ws, sec, &layout, settings, course_title);
        let recs: Vec<StudentRec> = students
            .get(&sec.sheet)
            .map(|v| v.iter().map(|(n, e)| StudentRec { name: n.clone(), email: e.clone(), marks: vec![] }).collect())
            .unwrap_or_default();
        write_student_rows(ws, &layout, &recs, 0);
    }
    let ws = book.new_sheet(SETTINGS_SHEET).map_err(|e| e.to_string())?;
    build_settings_sheet(ws, settings);
    let ws = book.new_sheet(LOG_SHEET).map_err(|e| e.to_string())?;
    build_log_sheet(ws);
    let ws = book.new_sheet(UNMATCHED_SHEET).map_err(|e| e.to_string())?;
    build_unmatched_sheet(ws);
    book.set_active_sheet(0);
    Ok(book)
}

/// يضيف أوراق شعب جديدة إلى ملف مادة موجود (قبل ورقة الإعدادات) ويحدّث ورقة الإعدادات.
/// `settings` هي الإعدادات الجديدة (الشعب القديمة + الجديدة). لا تُمَسّ الأوراق القديمة.
pub fn add_sections(book: &mut Spreadsheet, settings: &Settings, sheets: &[String], students: &HashMap<String, Vec<(String, String)>>) -> Result<(), String> {
    let title = settings
        .sections
        .iter()
        .find_map(|s| book.get_sheet_by_name(&s.sheet))
        .map(|ws| ws.get_value((1, ROW_TITLE)))
        .map(|t| t.split(" — ").next().unwrap_or("").to_string())
        .unwrap_or_default();
    for name in sheets {
        let sec = settings.section(name).ok_or("شعبة غير معروفة")?.clone();
        let ws = book.new_sheet(name.clone()).map_err(|e| e.to_string())?;
        let layout = settings.layout_for(name);
        build_section_header(ws, &sec, &layout, settings, &title);
        let recs: Vec<StudentRec> = students
            .get(name)
            .map(|v| v.iter().map(|(n, e)| StudentRec { name: n.clone(), email: e.clone(), marks: vec![] }).collect())
            .unwrap_or_default();
        write_student_rows(ws, &layout, &recs, 0);
        // الورقة الجديدة تُنقل من آخر الملف إلى ما قبل ورقة الإعدادات
        let coll = book.get_sheet_collection_mut();
        let last = coll.len() - 1;
        let pos = coll.iter().position(|w| w.get_name() == SETTINGS_SHEET).unwrap_or(last);
        let w = coll.remove(last);
        coll.insert(pos, w);
    }
    if let Some(ws) = book.get_sheet_by_name_mut(SETTINGS_SHEET) {
        build_settings_sheet(ws, settings);
    }
    Ok(())
}

fn last_col(layout: &[BlockLayout]) -> u32 {
    layout.last().map(|b| b.pct_col).unwrap_or(COL_EMAIL)
}

fn build_section_header(ws: &mut Worksheet, sec: &Section, layout: &[BlockLayout], settings: &Settings, course_title: &str) {
    let lc = last_col(layout);
    // عنوان الورقة
    put(ws, 1, ROW_TITLE, &format!("{course_title} — {}", sec.label()));
    for c in 1..=lc {
        style(ws, c, ROW_TITLE, true, WHITE, Some(NAVY), false, false);
    }
    ws.add_merge_cells(format!("A{r}:{}{r}", col_letter(lc), r = ROW_TITLE));
    ws.get_style_mut((1, ROW_TITLE)).get_font_mut().set_size(14.0);
    ws.get_row_dimension_mut(&ROW_TITLE).set_height(26.0);

    // رؤوس الأعمدة الثلاثة الأولى
    put(ws, COL_NUM, ROW_WEEKS, "الرقم");
    put(ws, COL_NAME, ROW_WEEKS, "الاسم الرباعي");
    put(ws, COL_EMAIL, ROW_WEEKS, "الإيميل");
    for c in 1..=3 {
        for r in ROW_BLOCK..=ROW_WEEKS {
            style(ws, c, r, true, WHITE, Some(NAVY), true, true);
        }
    }
    put(ws, COL_NAME, ROW_DATE, "التاريخ");
    put(ws, COL_NAME, ROW_HELD, "عُقدت");
    ws.add_merge_cells(format!("A{}:C{}", ROW_BLOCK, ROW_BLOCK));
    put(ws, 1, ROW_BLOCK, "الطالب");

    ws.get_column_dimension_mut("A").set_width(6.0);
    ws.get_column_dimension_mut("B").set_width(34.0);
    ws.get_column_dimension_mut("C").set_width(28.0);

    for (i, bl) in layout.iter().enumerate() {
        let color = kind_color(&bl.kind);
        let first = bl.first_col;
        // عنوان الكتلة
        put(ws, first, ROW_BLOCK, &bl.title());
        for c in first..=bl.pct_col {
            style(ws, c, ROW_BLOCK, true, WHITE, Some(color), true, true);
        }
        ws.add_merge_cells(format!("{}{r}:{}{r}", col_letter(first), col_letter(bl.pct_col), r = ROW_BLOCK));
        // التاريخ و«عُقدت» وأرقام الأسابيع
        for w in 1..=bl.weeks {
            let c = bl.week_col(w);
            put(ws, c, ROW_WEEKS, &w.to_string());
            style(ws, c, ROW_DATE, false, INK, Some(PALE), true, true);
            style(ws, c, ROW_HELD, true, INK, Some(PALE_GOLD), true, true);
            style(ws, c, ROW_WEEKS, true, WHITE, Some(color), true, true);
            ws.get_column_dimension_by_number_mut(&c).set_width(6.5);
            // التاريخ عمودي كي يتسع العمود الضيق
            ws.get_style_mut((c, ROW_DATE)).get_alignment_mut().set_text_rotation(90);
        }
        ws.get_row_dimension_mut(&ROW_DATE).set_height(62.0);
        put(ws, bl.absence_col, ROW_WEEKS, "الغياب");
        put(ws, bl.pct_col, ROW_WEEKS, "النسبة");
        for c in [bl.absence_col, bl.pct_col] {
            for r in ROW_DATE..=ROW_HELD {
                style(ws, c, r, false, INK, Some(PALE), true, true);
            }
            style(ws, c, ROW_WEEKS, true, WHITE, Some(color), true, true);
        }
        ws.get_column_dimension_by_number_mut(&bl.absence_col).set_width(9.0);
        ws.get_column_dimension_by_number_mut(&bl.pct_col).set_width(9.0);

        // تلوين الغياب عند تجاوز الحد المسموح (من ورقة الإعدادات)
        let abs = col_letter(bl.absence_col);
        let range = format!("{abs}{}:{abs}{}", FIRST_STUDENT_ROW, MAX_STUDENT_ROW);
        let mut rule = ConditionalFormattingRule::default();
        rule.set_type(ConditionalFormatValues::CellIs);
        rule.set_operator(ConditionalFormattingOperatorValues::GreaterThan);
        rule.set_priority(i as i32 + 1);
        let mut f = Formula::default();
        f.set_string_value(format!("'{}'!${}${}", SETTINGS_SHEET, SETTINGS_MAX_ABSENCE_COL, SETTINGS_FIRST_ROW as usize + bl.global_idx));
        rule.set_formula(f);
        let mut st = Style::default();
        st.set_background_color("FFF8D7DA");
        st.get_font_mut().get_color_mut().set_argb("FF9B1C1C");
        st.get_font_mut().set_bold(true);
        rule.set_style(st);
        let mut cf = ConditionalFormatting::default();
        cf.get_sequence_of_references_mut().set_sqref(range);
        cf.add_conditional_collection(rule);
        ws.add_conditional_formatting_collection(cf);
    }
    let _ = settings;
    ws.get_sheet_format_properties_mut().set_outline_level_column(1);
    ws.set_tab_color(tab(GOLD));

    // تجميد العناوين والأعمدة الثلاثة الأولى
    let mut pane = Pane::default();
    pane.set_horizontal_split(3.0); // أعمدة
    pane.set_vertical_split(5.0); // صفوف
    pane.get_top_left_cell_mut().set_coordinate("D6");
    pane.set_active_pane(PaneValues::BottomRight);
    pane.set_state(PaneStateValues::Frozen);
    let views = ws.get_sheet_views_mut().get_sheet_view_list_mut();
    if views.is_empty() {
        views.push(SheetView::default());
    }
    views[0].set_pane(pane);
}

/// كتابة الصفوف من أول صف طلاب. `old_rows` عدد الصفوف القديمة ليُزال الفائض.
pub fn write_student_rows(ws: &mut Worksheet, layout: &[BlockLayout], students: &[StudentRec], old_rows: u32) {
    for (i, st) in students.iter().enumerate() {
        write_student_row(ws, layout, FIRST_STUDENT_ROW + i as u32, i as u32 + 1, st);
    }
    let new_rows = students.len() as u32;
    if old_rows > new_rows {
        let first_extra = FIRST_STUDENT_ROW + new_rows;
        ws.remove_row(&first_extra, &(old_rows - new_rows));
    }
}

pub fn write_student_row(ws: &mut Worksheet, layout: &[BlockLayout], row: u32, num: u32, st: &StudentRec) {
    ws.get_cell_mut((COL_NUM, row)).set_value_number(num);
    put(ws, COL_NAME, row, &st.name);
    put(ws, COL_EMAIL, row, &st.email);
    style(ws, COL_NUM, row, false, INK, None, true, true);
    style(ws, COL_NAME, row, false, INK, None, false, true);
    style(ws, COL_EMAIL, row, false, INK, None, false, true);
    ws.get_style_mut((COL_EMAIL, row)).get_alignment_mut().set_horizontal(HorizontalAlignmentValues::Left);
    for (bi, bl) in layout.iter().enumerate() {
        for w in 1..=bl.weeks {
            let c = bl.week_col(w);
            let marked = st.marks.get(bi).and_then(|m| m.get(w as usize - 1)).copied().unwrap_or(false);
            let cell = ws.get_cell_mut((c, row));
            if marked {
                cell.set_value_string(MARK);
            } else {
                cell.set_blank();
            }
            style(ws, c, row, false, "FF1B6B3A", None, true, true);
        }
        let first = col_letter(bl.first_col);
        let last = col_letter(bl.last_week_col());
        let held = format!("SUM({first}${ROW_HELD}:{last}${ROW_HELD})");
        let present = format!("COUNTIF({first}{row}:{last}{row},\"{MARK}\")");
        ws.get_cell_mut((bl.absence_col, row)).set_formula(format!("{held}-{present}"));
        ws.get_cell_mut((bl.pct_col, row))
            .set_formula(format!("IF({held}=0,\"\",{present}/{held})"));
        style(ws, bl.absence_col, row, true, INK, None, true, true);
        style(ws, bl.pct_col, row, false, INK, None, true, true);
        ws.get_style_mut((bl.pct_col, row)).get_number_format_mut().set_format_code("0%");
    }
}

fn build_settings_sheet(ws: &mut Worksheet, s: &Settings) {
    put(ws, 1, 1, "إعدادات الكورس");
    ws.get_style_mut((1, 1)).get_font_mut().set_bold(true);
    ws.get_style_mut((1, 1)).get_font_mut().set_size(14.0);
    put(ws, 1, 2, "حد الغياب المسموح يمكن تعديله هنا. عدد الأسابيع لا يُغيَّر بعد إنشاء الملف.");

    for (i, h) in ["اسم الورقة", "القسم", "المرحلة", "الدوام"].iter().enumerate() {
        put(ws, i as u32 + 1, SETTINGS_FIRST_ROW - 1, h);
        style(ws, i as u32 + 1, SETTINGS_FIRST_ROW - 1, true, WHITE, Some(NAVY), true, true);
    }
    for (r, sec) in s.sections.iter().enumerate() {
        let row = SETTINGS_FIRST_ROW + r as u32;
        for (c, v) in [&sec.sheet, &sec.dept, &sec.stage, &sec.shift].iter().enumerate() {
            put(ws, c as u32 + 1, row, v);
            style(ws, c as u32 + 1, row, false, INK, None, false, true);
        }
    }
    for (i, h) in ["المادة", "النوع", "عدد الأسابيع", "الحد المسموح للغياب", "الشعب (الكل أو أسماء أوراق مفصولة بـ ،)"].iter().enumerate() {
        put(ws, i as u32 + 6, SETTINGS_FIRST_ROW - 1, h);
        style(ws, i as u32 + 6, SETTINGS_FIRST_ROW - 1, true, WHITE, Some(NAVY), true, true);
    }
    for (r, b) in s.blocks.iter().enumerate() {
        let row = SETTINGS_FIRST_ROW + r as u32;
        put(ws, 6, row, &b.subject);
        put(ws, 7, row, &b.kind);
        ws.get_cell_mut((8, row)).set_value_number(b.weeks);
        ws.get_cell_mut((9, row)).set_value_number(b.max_absence);
        put(ws, 10, row, &if b.sections.is_empty() { "الكل".to_string() } else { b.sections.join("،") });
        for c in 6..=10 {
            style(ws, c, row, false, INK, None, c != 6 && c != 10, true);
        }
    }
    for (c, w) in [(1, 14.0), (2, 26.0), (3, 12.0), (4, 12.0), (5, 4.0), (6, 28.0), (7, 10.0), (8, 14.0), (9, 20.0), (10, 40.0)] {
        ws.get_column_dimension_by_number_mut(&c).set_width(w);
    }
}

pub fn read_settings(book: &Spreadsheet) -> Result<Settings, String> {
    let ws = book.get_sheet_by_name(SETTINGS_SHEET).ok_or("ورقة الإعدادات غير موجودة")?;
    let mut sections = Vec::new();
    let mut r = SETTINGS_FIRST_ROW;
    loop {
        let sheet = ws.get_value((1, r)).trim().to_string();
        if sheet.is_empty() {
            break;
        }
        sections.push(Section {
            sheet,
            dept: ws.get_value((2, r)).trim().to_string(),
            stage: ws.get_value((3, r)).trim().to_string(),
            shift: ws.get_value((4, r)).trim().to_string(),
        });
        r += 1;
    }
    let mut blocks = Vec::new();
    r = SETTINGS_FIRST_ROW;
    loop {
        let subject = ws.get_value((6, r)).trim().to_string();
        if subject.is_empty() {
            break;
        }
        let num = |c: u32, d: u32| ws.get_value((c, r)).trim().parse::<f64>().map(|v| v as u32).unwrap_or(d);
        let secs: Vec<String> = ws
            .get_value((10, r))
            .split(|c| c == '،' || c == ',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty() && s != "الكل")
            .collect();
        blocks.push(Block { subject, kind: ws.get_value((7, r)).trim().to_string(), weeks: num(8, 15), max_absence: num(9, 4), sections: secs });
        r += 1;
    }
    Ok(Settings { sections, blocks })
}

const LOG_HEADERS: [&str; 12] = [
    "معرّف الجلسة", "الاسم (من الملف)", "الاسم المقروء من QR", "الإيميل", "الشعبة", "المادة", "النوع", "الأسبوع", "التاريخ", "وقت الدخول", "الحالة", "معرّف المسح",
];
pub const LOG_STATUS_COL: u32 = 11;
pub const LOG_SCAN_ID_COL: u32 = 12;
const UNMATCHED_HEADERS: [&str; 7] = ["نص الـ QR", "التاريخ", "وقت المسح", "معرّف الجلسة", "المادة", "الحالة", "معرّف المسح"];
pub const UNM_STATUS_COL: u32 = 6;
pub const UNM_SCAN_ID_COL: u32 = 7;

fn header_row(ws: &mut Worksheet, heads: &[&str]) {
    for (i, h) in heads.iter().enumerate() {
        put(ws, i as u32 + 1, 1, h);
        style(ws, i as u32 + 1, 1, true, WHITE, Some(NAVY), true, true);
        ws.get_column_dimension_by_number_mut(&(i as u32 + 1)).set_width(22.0);
    }
    ws.set_tab_color(tab(NAVY));
}

fn build_log_sheet(ws: &mut Worksheet) {
    header_row(ws, &LOG_HEADERS);
}
fn build_unmatched_sheet(ws: &mut Worksheet) {
    header_row(ws, &UNMATCHED_HEADERS);
    ws.get_column_dimension_by_number_mut(&1).set_width(46.0);
}

// ───────────────────────── القراءة ─────────────────────────

pub fn open(path: &Path) -> Result<Spreadsheet, String> {
    reader::xlsx::read(path).map_err(|e| format!("تعذّر فتح الملف: {e}"))
}

pub fn sheet_last_row(ws: &Worksheet) -> u32 {
    let mut last = FIRST_STUDENT_ROW - 1;
    let hi = ws.get_highest_row();
    for r in FIRST_STUDENT_ROW..=hi {
        if !ws.get_value((COL_NAME, r)).trim().is_empty() || !ws.get_value((COL_EMAIL, r)).trim().is_empty() {
            last = r;
        }
    }
    last
}

pub fn read_students(book: &Spreadsheet, settings: &Settings, sheet: &str) -> Vec<StudentRec> {
    let Some(ws) = book.get_sheet_by_name(sheet) else { return vec![] };
    let layout = settings.layout_for(sheet);
    let last = sheet_last_row(ws);
    let mut out = Vec::new();
    for r in FIRST_STUDENT_ROW..=last {
        let name = ws.get_value((COL_NAME, r)).trim().to_string();
        let email = ws.get_value((COL_EMAIL, r)).trim().to_string();
        if name.is_empty() && email.is_empty() {
            continue;
        }
        let marks = layout
            .iter()
            .map(|bl| (1..=bl.weeks).map(|w| ws.get_value((bl.week_col(w), r)).trim() == MARK).collect())
            .collect();
        out.push(StudentRec { name, email, marks });
    }
    out
}

/// الأسابيع المعلَّمة «عُقدت» في كتلة: (رقم الأسبوع)
pub fn read_held_weeks(book: &Spreadsheet, settings: &Settings, sheet: &str, subject: &str, kind: &str) -> Vec<u32> {
    let layout = settings.layout_for(sheet);
    let Some(bl) = Settings::find_block(&layout, subject, kind) else { return vec![] };
    let Some(ws) = book.get_sheet_by_name(sheet) else { return vec![] };
    (1..=bl.weeks).filter(|w| ws.get_value((bl.week_col(*w), ROW_HELD)).trim() == "1").collect()
}

// ───────────────────────── الحفظ + معالجة XML ─────────────────────────

/// يكتب إلى ملف مؤقت ثم يستبدل الأصل (لا يبقى نصف ملف لو انقطع الحفظ).
pub fn save(book: &Spreadsheet, path: &Path, settings: &Settings) -> Result<(), String> {
    save_with(book, path, &|sheet: &str| {
        if settings.section(sheet).is_some() {
            settings.layout_for(sheet).iter().map(|b| (b.first_col, b.last_week_col())).collect()
        } else {
            vec![]
        }
    })
}

/// حفظ مع تحديد نطاقات الأعمدة القابلة للطي لكل ورقة
pub fn save_with(book: &Spreadsheet, path: &Path, groups_for: &dyn Fn(&str) -> Vec<(u32, u32)>) -> Result<(), String> {
    let tmp = path.with_extension("xlsx.tmp");
    writer::xlsx::write(book, &tmp).map_err(|e| format!("تعذّر الحفظ: {e}"))?;
    let names: Vec<String> = book.get_sheet_collection().iter().map(|s| s.get_name().to_string()).collect();
    patch_xlsx(&tmp, &names, groups_for).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("تعذّر ضبط اتجاه الورقة: {e}")
    })?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("تعذّر استبدال الملف: {e}")
    })
}

fn patch_sheet_xml(xml: &str, groups: &[(u32, u32)]) -> String {
    let mut out = if xml.contains("rightToLeft=") {
        xml.to_string()
    } else {
        xml.replacen("<sheetView ", "<sheetView rightToLeft=\"1\" ", 1)
    };
    if !groups.is_empty() {
        out = patch_cols(&out, groups);
    }
    out
}

/// يضيف outlineLevel="1" لكل عنصر <col> داخل نطاقات الأسابيع.
fn patch_cols(xml: &str, groups: &[(u32, u32)]) -> String {
    let mut out = String::with_capacity(xml.len() + 1024);
    let mut rest = xml;
    while let Some(pos) = rest.find("<col ") {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let end = tail.find('>').unwrap_or(tail.len() - 1);
        let tag = &tail[..=end];
        let attr = |name: &str| -> Option<u32> {
            let key = format!("{name}=\"");
            let s = tag.find(&key)? + key.len();
            let e = tag[s..].find('"')?;
            tag[s..s + e].parse().ok()
        };
        let (min, max) = (attr("min").unwrap_or(0), attr("max").unwrap_or(0));
        let inside = groups.iter().any(|(a, b)| min >= *a && max <= *b);
        if inside && !tag.contains("outlineLevel") {
            let patched = tag.replacen("<col ", "<col outlineLevel=\"1\" ", 1);
            out.push_str(&patched);
        } else {
            out.push_str(tag);
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

fn patch_xlsx(path: &Path, names: &[String], groups_for: &dyn Fn(&str) -> Vec<(u32, u32)>) -> Result<(), String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path).and_then(|mut f| f.read_to_end(&mut bytes)).map_err(|e| e.to_string())?;
    let mut zin = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    {
        let mut zout = zip::ZipWriter::new(std::io::Cursor::new(&mut out));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for i in 0..zin.len() {
            let mut f = zin.by_index(i).map_err(|e| e.to_string())?;
            let name = f.name().to_string();
            let mut data = Vec::new();
            f.read_to_end(&mut data).map_err(|e| e.to_string())?;
            if let Some(idx) = name.strip_prefix("xl/worksheets/sheet").and_then(|s| s.strip_suffix(".xml")).and_then(|s| s.parse::<usize>().ok()) {
                if let Some(sheet_name) = names.get(idx - 1) {
                    let groups = groups_for(sheet_name);
                    let xml = String::from_utf8(data).map_err(|e| e.to_string())?;
                    data = patch_sheet_xml(&xml, &groups).into_bytes();
                }
            }
            zout.start_file(name, opts).map_err(|e| e.to_string())?;
            zout.write_all(&data).map_err(|e| e.to_string())?;
        }
        zout.finish().map_err(|e| e.to_string())?;
    }
    std::fs::write(path, out).map_err(|e| e.to_string())
}

#[derive(Debug, PartialEq, Clone)]
pub enum FileState {
    Ok,
    /// الملف غير موجود (حُذف أو نُقل)
    Missing,
    /// مفتوح في Excel أو برنامج آخر (خطأ مشاركة ويندوز 32/33)
    Locked,
    /// سبب آخر: للقراءة فقط أو لا صلاحية
    Unwritable(String),
}

/// Excel يمنع الكتابة على الملف المفتوح؛ نفرّق بينه وبين الملف المفقود وغيره.
pub fn file_state(path: &Path) -> FileState {
    if !path.exists() {
        return FileState::Missing;
    }
    match std::fs::OpenOptions::new().write(true).open(path) {
        Ok(_) => FileState::Ok,
        Err(e) => match e.raw_os_error() {
            Some(32) | Some(33) => FileState::Locked,
            _ => FileState::Unwritable(e.to_string()),
        },
    }
}

pub fn is_locked(path: &Path) -> bool {
    file_state(path) == FileState::Locked
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("attq_{}_{}", std::process::id(), name))
    }

    #[test]
    fn file_state_missing_and_ok() {
        let p = tmp("state.xlsx");
        assert_eq!(file_state(&p), FileState::Missing);
        std::fs::write(&p, b"x").unwrap();
        assert_eq!(file_state(&p), FileState::Ok);
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn col_patch_adds_outline_only_to_week_columns() {
        let xml = r#"<cols><col min="1" max="1" width="6"/><col min="4" max="4" width="6.5"/><col min="19" max="19" width="9"/></cols>"#;
        let out = patch_cols(xml, &[(4, 18)]);
        assert!(out.contains(r#"<col outlineLevel="1" min="4""#));
        assert!(!out.contains(r#"<col outlineLevel="1" min="1""#));
        assert!(!out.contains(r#"<col outlineLevel="1" min="19""#));
    }

    #[test]
    fn roundtrip_keeps_structure() {
        let s = Settings::default_course();
        let mut st = HashMap::new();
        st.insert("AI-2-ص".to_string(), vec![("عبد الله أحمد".to_string(), "a@x.com".to_string()), ("مصطفى كريم".to_string(), "m@x.com".to_string())]);
        let book = create_workbook(&s, &st, "حضور 2026-2027 كورس 1").unwrap();
        let p = tmp("rt.xlsx");
        save(&book, &p, &s).unwrap();

        // إعادة فتح وتعديل وحفظ مرة ثانية (هذا ما يحدث عند كل مزامنة)
        let mut b2 = open(&p).unwrap();
        let s2 = read_settings(&b2).unwrap();
        assert_eq!(s2, s);
        {
            let ws = b2.get_sheet_by_name_mut("AI-2-ص").unwrap();
            let bl = s2.layout_for("AI-2-ص");
            ws.get_cell_mut((bl[0].week_col(1), FIRST_STUDENT_ROW)).set_value_string(MARK);
            ws.get_cell_mut((bl[0].week_col(1), ROW_HELD)).set_value_number(1);
        }
        save(&b2, &p, &s2).unwrap();

        let b3 = open(&p).unwrap();
        let ws = b3.get_sheet_by_name("AI-2-ص").unwrap();
        assert_eq!(ws.get_conditional_formatting_collection().len(), 6, "التنسيق الشرطي");
        assert!(ws.get_merge_cells().len() >= 7, "الدمج");
        let recs = read_students(&b3, &s2, "AI-2-ص");
        assert_eq!(recs.len(), 2);
        assert!(recs[0].marks[0][0]);
        assert!(!recs[1].marks[0][0]);
        let f = ws.get_cell((19, FIRST_STUDENT_ROW)).unwrap().get_formula().to_string();
        assert!(f.contains("COUNTIF"), "المعادلة: {f}");

        // فحص XML الخام
        let file = std::fs::File::open(&p).unwrap();
        let mut z = zip::ZipArchive::new(file).unwrap();
        let mut xml = String::new();
        z.by_name("xl/worksheets/sheet1.xml").unwrap().read_to_string(&mut xml).unwrap();
        assert!(xml.contains("rightToLeft=\"1\""), "RTL");
        assert!(xml.contains("outlineLevel=\"1\""), "Group");
        assert!(xml.contains("conditionalFormatting"), "CF");
        assert!(xml.contains("state=\"frozen\""), "تجميد");
        assert!(xml.contains("xSplit=\"3\"") && xml.contains("ySplit=\"5\""), "موضع التجميد");
        let mut styles = String::new();
        z.by_name("xl/styles.xml").unwrap().read_to_string(&mut styles).unwrap();
        let dxf = styles.find("<dxfs").map(|i| styles[i..].chars().take(400).collect::<String>()).unwrap_or_default();
        assert!(dxf.contains("F8D7DA"), "نمط التنسيق الشرطي: {dxf}");
        let _ = std::fs::remove_file(&p);
    }
}
