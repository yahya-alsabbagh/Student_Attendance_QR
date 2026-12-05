//! الشعب والمواد وتخطيط أوراق الشعب. لا شيء ثابت هنا سوى القيم الافتراضية لكورس جديد.

use serde::{Deserialize, Serialize};

pub const ROW_TITLE: u32 = 1;
pub const ROW_BLOCK: u32 = 2;
pub const ROW_DATE: u32 = 3;
pub const ROW_HELD: u32 = 4;
pub const ROW_WEEKS: u32 = 5;
pub const FIRST_STUDENT_ROW: u32 = 6;
pub const MAX_STUDENT_ROW: u32 = 400; // نطاق التنسيق الشرطي
pub const COL_NUM: u32 = 1;
pub const COL_NAME: u32 = 2;
pub const COL_EMAIL: u32 = 3;
pub const FIRST_BLOCK_COL: u32 = 4;
pub const MARK: &str = "✓";

pub const SETTINGS_SHEET: &str = "الإعدادات";
pub const LOG_SHEET: &str = "السجل";
pub const UNMATCHED_SHEET: &str = "غير مطابَق";
/// أول صف في جدولي الشعب والكتل داخل ورقة الإعدادات
pub const SETTINGS_FIRST_ROW: u32 = 4;
/// عمود «الحد المسموح للغياب» في ورقة الإعدادات (I)
pub const SETTINGS_MAX_ABSENCE_COL: &str = "I";

pub const KIND_THEORY: &str = "نظري";
pub const KIND_LAB: &str = "مختبر";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Section {
    pub sheet: String,
    pub dept: String,
    pub stage: String,
    pub shift: String,
}

impl Section {
    pub fn label(&self) -> String {
        format!("{} – {} – {}", self.dept, self.stage, self.shift)
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Block {
    pub subject: String,
    pub kind: String,
    pub weeks: u32,
    pub max_absence: u32,
    /// أسماء أوراق الشعب. فارغة تعني كل الشعب.
    pub sections: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub sections: Vec<Section>,
    pub blocks: Vec<Block>,
}

/// موضع كتلة (مادة × نوع) داخل ورقة شعبة
#[derive(Clone, Debug)]
pub struct BlockLayout {
    pub global_idx: usize,
    pub subject: String,
    pub kind: String,
    pub weeks: u32,
    pub first_col: u32,   // عمود الأسبوع 1
    pub absence_col: u32,
    pub pct_col: u32,
}

impl BlockLayout {
    pub fn week_col(&self, week: u32) -> u32 {
        self.first_col + week - 1
    }
    pub fn last_week_col(&self) -> u32 {
        self.first_col + self.weeks - 1
    }
    pub fn title(&self) -> String {
        format!("{} – {}", self.subject, self.kind)
    }
}

impl Settings {
    pub fn section(&self, sheet: &str) -> Option<&Section> {
        self.sections.iter().find(|s| s.sheet == sheet)
    }

    pub fn block_applies(&self, b: &Block, sheet: &str) -> bool {
        b.sections.is_empty() || b.sections.iter().any(|s| s == "الكل" || s == sheet)
    }

    pub fn layout_for(&self, sheet: &str) -> Vec<BlockLayout> {
        let mut col = FIRST_BLOCK_COL;
        let mut out = Vec::new();
        for (i, b) in self.blocks.iter().enumerate() {
            if !self.block_applies(b, sheet) {
                continue;
            }
            out.push(BlockLayout {
                global_idx: i,
                subject: b.subject.clone(),
                kind: b.kind.clone(),
                weeks: b.weeks,
                first_col: col,
                absence_col: col + b.weeks,
                pct_col: col + b.weeks + 1,
            });
            col += b.weeks + 2;
        }
        out
    }

    pub fn find_block<'a>(layout: &'a [BlockLayout], subject: &str, kind: &str) -> Option<&'a BlockLayout> {
        layout.iter().find(|b| b.subject == subject && b.kind == kind)
    }

    /// المواد المتاحة في مجموعة شعب (لشاشة الإعداد): (مادة، نوع)
    pub fn blocks_common(&self, sheets: &[String]) -> Vec<&Block> {
        self.blocks
            .iter()
            .filter(|b| sheets.iter().any(|s| self.block_applies(b, s)))
            .collect()
    }

    /// القيم الافتراضية لكورس جديد حسب الملف المرجعي
    pub fn default_course() -> Settings {
        let mk = |sheet: &str, dept: &str, stage: &str, shift: &str| Section {
            sheet: sheet.into(),
            dept: dept.into(),
            stage: stage.into(),
            shift: shift.into(),
        };
        let sections = vec![
            mk("AI-2-ص", "الذكاء الاصطناعي", "الثانية", "صباحي"),
            mk("AI-2-م", "الذكاء الاصطناعي", "الثانية", "مسائي"),
            mk("CY-1-ص", "الأمن السيبراني", "الأولى", "صباحي"),
            mk("CY-1-م", "الأمن السيبراني", "الأولى", "مسائي"),
            mk("CY-2-ص", "الأمن السيبراني", "الثانية", "صباحي"),
            mk("CY-2-م", "الأمن السيبراني", "الثانية", "مسائي"),
            mk("CE-2-ص", "هندسة تقنيات الحاسوب", "الثانية", "صباحي"),
            mk("CE-2-م", "هندسة تقنيات الحاسوب", "الثانية", "مسائي"),
        ];
        let mut blocks = Vec::new();
        for subject in ["أساسيات البرمجة", "نظام لينكس", "البرمجة الكيانية (OOP)"] {
            for kind in [KIND_THEORY, KIND_LAB] {
                blocks.push(Block {
                    subject: subject.into(),
                    kind: kind.into(),
                    weeks: 15,
                    max_absence: 4,
                    sections: vec![],
                });
            }
        }
        Settings { sections, blocks }
    }

    /// تحقق من صلاحية الإعدادات قبل بناء ملف (أسماء الأوراق وحدودها)
    pub fn validate(&self) -> Result<(), String> {
        if self.sections.is_empty() {
            return Err("لا توجد شعب في الإعدادات".into());
        }
        let reserved = [SETTINGS_SHEET, LOG_SHEET, UNMATCHED_SHEET];
        for (i, s) in self.sections.iter().enumerate() {
            let n = s.sheet.trim();
            if n.is_empty() {
                return Err("اسم ورقة شعبة فارغ".into());
            }
            if n.chars().count() > 31 {
                return Err(format!("اسم الورقة «{n}» أطول من 31 حرفًا"));
            }
            if n.chars().any(|c| "/\\?*[]:".contains(c)) {
                return Err(format!("اسم الورقة «{n}» فيه محرف ممنوع في Excel"));
            }
            if reserved.contains(&n) {
                return Err(format!("اسم الورقة «{n}» محجوز"));
            }
            if self.sections.iter().skip(i + 1).any(|o| o.sheet == s.sheet) {
                return Err(format!("اسم الورقة «{n}» مكرر"));
            }
        }
        for b in &self.blocks {
            if b.weeks == 0 || b.weeks > 40 {
                return Err(format!("عدد أسابيع «{}» غير صالح", b.subject));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_has_8_sections_6_blocks() {
        let s = Settings::default_course();
        assert_eq!(s.sections.len(), 8);
        assert_eq!(s.blocks.len(), 6);
        assert!(s.validate().is_ok());
    }

    #[test]
    fn layout_columns_do_not_overlap() {
        let s = Settings::default_course();
        let l = s.layout_for("AI-2-ص");
        assert_eq!(l.len(), 6);
        assert_eq!(l[0].first_col, 4);
        assert_eq!(l[0].absence_col, 19);
        assert_eq!(l[1].first_col, 21);
    }

    #[test]
    fn limited_block_only_in_its_sections() {
        let mut s = Settings::default_course();
        s.blocks[0].sections = vec!["CY-1-ص".into()];
        assert_eq!(s.layout_for("AI-2-ص").len(), 5);
        assert_eq!(s.layout_for("CY-1-ص").len(), 6);
    }
}
