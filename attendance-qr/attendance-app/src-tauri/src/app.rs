//! حالة البرنامج وأوامر Tauri (IPC) التي تستدعيها الواجهة.

use crate::course::{self, DupName, Skipped};
use crate::excel;
use crate::matcher::{qr_text, match_student, parse_qr, parse_qr_ext, stage_matches, token_matches, MatchResult, QrInfo, StudentEntry};
use crate::model::*;
use crate::normalize::{clean_display, email_key, name_key};
use crate::store::{Scan, Session, Store};
use crate::{backup, grades, sync};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

const KV_COURSE: &str = "course_path";

/// ملف مادة داخل الكورس
#[derive(Clone, Serialize)]
pub struct CourseFileInfo {
    pub path: String,
    pub name: String,
    pub subjects: Vec<String>,
    #[serde(skip)]
    pub settings: Settings,
}

/// الكورس المفتوح: مجلد فيه ملف Excel لكل مادة (أو ملف واحد قديم)
pub struct Loaded {
    pub path: String,
    pub files: Vec<CourseFileInfo>,
    /// دمج إعدادات كل الملفات
    pub settings: Settings,
    pub students: Vec<StudentEntry>,
}

pub struct AppState {
    pub store: Mutex<Store>,
    pub root: PathBuf,
    pub loaded: Mutex<Option<Loaded>>,
    pub sync_lock: Mutex<()>,
}

/// ملفات الكورس: كل xlsx في المجلد، أو الملف نفسه إن كان المسار ملفًا
pub fn course_files(path: &str) -> Vec<PathBuf> {
    let p = Path::new(path);
    if p.is_file() {
        return vec![p.to_path_buf()];
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(p)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|f| {
                    let n = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    n.ends_with(".xlsx") && !n.starts_with("~$")
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

fn subjects_of(s: &Settings) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for b in &s.blocks {
        if !v.contains(&b.subject) {
            v.push(b.subject.clone());
        }
    }
    v
}

fn file_for_subject<'a>(files: &'a [CourseFileInfo], subject: &str) -> Option<&'a CourseFileInfo> {
    files.iter().find(|f| f.subjects.iter().any(|s| s == subject))
}

fn file_name_of(p: &Path) -> String {
    p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string()
}

impl AppState {
    pub fn new(root: PathBuf) -> Result<AppState, String> {
        std::fs::create_dir_all(root.join("الكورسات")).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(root.join("Backup")).map_err(|e| e.to_string())?;
        let store = Store::open(&root.join("data").join("attendance.db"))?;
        let st = AppState { store: Mutex::new(store), root, loaded: Mutex::new(None), sync_lock: Mutex::new(()) };
        // أعِد فتح آخر كورس تلقائيًا
        let last = st.store.lock().unwrap().kv_get(KV_COURSE);
        if let Some(p) = last {
            if Path::new(&p).exists() {
                let _ = st.load_course(&p);
            }
        }
        Ok(st)
    }

    fn courses_dir(&self) -> PathBuf {
        self.root.join("الكورسات")
    }
    fn backup_dir(&self) -> PathBuf {
        self.root.join("Backup")
    }

    fn build_loaded(&self, path: &str) -> Result<Loaded, String> {
        let paths = course_files(path);
        if paths.is_empty() {
            return Err("المجلد لا يحتوي ملفات حضور (xlsx)".into());
        }
        let mut files = Vec::new();
        let mut parts = Vec::new();
        for fp in &paths {
            let book = excel::open(fp)?;
            let settings = excel::read_settings(&book)?;
            let mut by = course::ByRheet::new();
            for sec in &settings.sections {
                by.insert(sec.sheet.clone(), excel::read_students(&book, &settings, &sec.sheet).into_iter().map(|r| (r.name, r.email)).collect());
            }
            parts.push(by);
            files.push(CourseFileInfo { path: fp.display().to_string(), name: file_name_of(fp), subjects: subjects_of(&settings), settings });
        }
        let merged = course::merge_settings(&files.iter().map(|f| f.settings.clone()).collect::<Vec<_>>());
        let union = course::union_students(&parts);
        let mut students = Vec::new();
        for sec in &merged.sections {
            for (n, e) in union.get(&sec.sheet).cloned().unwrap_or_default() {
                students.push(StudentEntry::new(&sec.sheet, &n, &e));
            }
        }
        // طلاب أُضيفوا أثناء محاضرة ولم تُكتب كل الملفات بعد
        for ex in self.store.lock().unwrap().extras(path, true) {
            if !students.iter().any(|s| s.email_key == email_key(&ex.email)) {
                students.push(StudentEntry::new(&ex.sheet, &ex.name, &ex.email));
            }
        }
        Ok(Loaded { path: path.to_string(), files, settings: merged, students })
    }

    pub fn load_course(&self, path: &str) -> Result<(), String> {
        let l = self.build_loaded(path)?;
        *self.loaded.lock().unwrap() = Some(l);
        self.store.lock().unwrap().kv_set(KV_COURSE, path)?;
        Ok(())
    }

    fn with_loaded<T>(&self, f: impl FnOnce(&Loaded) -> Result<T, String>) -> Result<T, String> {
        let g = self.loaded.lock().unwrap();
        let l = g.as_ref().ok_or("لم يُفتح ملف كورس بعد")?;
        f(l)
    }

    fn course_path(&self) -> Result<String, String> {
        self.with_loaded(|l| Ok(l.path.clone()))
    }

    fn course_files_info(&self) -> Result<Vec<CourseFileInfo>, String> {
        self.with_loaded(|l| Ok(l.files.clone()))
    }
}

/// عدد العناصر المعلّقة (كتابة أو عكس) في كل ملفات الكورس
fn pending_total(store: &Store, l: &Loaded) -> i64 {
    let mut n = store.pending_count(&l.path);
    for ex in store.extras(&l.path, true) {
        for f in &l.files {
            if f.settings.section(&ex.sheet).is_some() && !ex.done_files.contains(&f.name) {
                n += 1;
            }
        }
    }
    n
}

fn now_iso() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn run_blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> impl std::future::Future<Output = Result<T, String>> {
    async move { tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string()) }
}

// ───────────────────────── عروض للواجهة ─────────────────────────

#[derive(Serialize, Clone)]
pub struct SectionView {
    pub sheet: String,
    pub label: String,
    pub count: usize,
}

#[derive(Serialize, Clone)]
pub struct SessionView {
    pub id: String,
    pub date: String,
    pub week: u32,
    pub subject: String,
    pub kind: String,
    pub sheets: Vec<SectionView>,
    pub status: String,
    pub present: usize,
}

#[derive(Serialize)]
pub struct RecentScan {
    pub id: i64,
    pub name: String,
    pub sheet_label: String,
    pub time: String,
    pub status: String,
}

#[derive(Serialize)]
pub struct SessionState {
    pub session: SessionView,
    pub recent: Vec<RecentScan>,
    pub unmatched: usize,
}

fn section_label(l: &Loaded, sheet: &str) -> String {
    l.settings.section(sheet).map(|s| s.label()).unwrap_or_else(|| sheet.to_string())
}

fn present_count(scans: &[Scan]) -> usize {
    let mut set = HashSet::new();
    for s in scans.iter().filter(|s| !s.cancelled && s.sheet.is_some()) {
        set.insert((s.sheet.clone(), email_key(&s.email_file)));
    }
    set.len()
}

fn session_view(l: &Loaded, store: &Store, s: &Session) -> SessionView {
    let scans = store.session_scans(&s.id);
    SessionView {
        id: s.id.clone(),
        date: s.date.clone(),
        week: s.week,
        subject: s.subject.clone(),
        kind: s.kind.clone(),
        sheets: s
            .sheets
            .iter()
            .map(|sh| SectionView { sheet: sh.clone(), label: section_label(l, sh), count: l.students.iter().filter(|e| &e.sheet == sh).count() })
            .collect(),
        status: s.status.clone(),
        present: present_count(&scans),
    }
}

#[derive(Serialize)]
pub struct CourseInfo {
    pub path: String,
    pub name: String,
    pub files: Vec<CourseFileInfo>,
    pub settings: Settings,
    pub sections: Vec<SectionView>,
}

fn course_info(l: &Loaded) -> CourseInfo {
    CourseInfo {
        path: l.path.clone(),
        name: file_name_of(Path::new(&l.path)),
        files: l.files.clone(),
        settings: l.settings.clone(),
        sections: l
            .settings
            .sections
            .iter()
            .map(|s| SectionView { sheet: s.sheet.clone(), label: s.label(), count: l.students.iter().filter(|e| e.sheet == s.sheet).count() })
            .collect(),
    }
}

// ───────────────────────── أوامر عامة ─────────────────────────

#[derive(Serialize)]
pub struct AppInfo {
    pub root: String,
    pub courses_dir: String,
    pub backup_dir: String,
    pub course: Option<CourseInfo>,
    pub active_sessions: Vec<SessionView>,
    pub pending: i64,
}

#[tauri::command]
pub fn app_info(st: State<AppState>) -> AppInfo {
    refresh_if_files_changed(&st);
    let g = st.loaded.lock().unwrap();
    let store = st.store.lock().unwrap();
    let (course, active, pending) = match g.as_ref() {
        Some(l) => {
            let act = store.sessions_where("status='active'", &l.path).iter().map(|s| session_view(l, &store, s)).collect();
            (Some(course_info(l)), act, pending_total(&store, l))
        }
        None => (None, vec![], 0),
    };
    AppInfo {
        root: st.root.display().to_string(),
        courses_dir: st.courses_dir().display().to_string(),
        backup_dir: st.backup_dir().display().to_string(),
        course,
        active_sessions: active,
        pending,
    }
}

/// إن حُذف ملف الكورس أو أُضيف ملف خارج البرنامج: نحدّث الكورس (إلا أثناء محاضرة جارية فلا نمسّه)
fn refresh_if_files_changed(st: &AppState) {
    let (path, names) = {
        let g = st.loaded.lock().unwrap();
        match g.as_ref() {
            Some(l) => (l.path.clone(), l.files.iter().map(|f| f.name.clone()).collect::<Vec<_>>()),
            None => return,
        }
    };
    let now: Vec<String> = course_files(&path).iter().map(|p| file_name_of(p)).collect();
    let mut a = names.clone();
    a.sort();
    let mut b = now.clone();
    b.sort();
    if a == b {
        return;
    }
    // لا نغيّر قائمة الملفات ما دامت هناك جلسة جارية أو بيانات تنتظر الكتابة (قد يعود الملف المفقود)
    let busy = {
        let store = st.store.lock().unwrap();
        !store.sessions_where("status='active'", &path).is_empty() || store.pending_count(&path) > 0 || !store.extras(&path, true).is_empty()
    };
    if busy {
        return;
    }
    if now.is_empty() {
        *st.loaded.lock().unwrap() = None; // الكورس كله اختفى
    } else if let Ok(l) = st.build_loaded(&path) {
        *st.loaded.lock().unwrap() = Some(l);
    }
}

#[derive(Serialize)]
pub struct CourseFile {
    pub name: String,
    pub path: String,
}

#[tauri::command]
pub fn list_courses(st: State<AppState>) -> Vec<CourseFile> {
    let mut v: Vec<(std::time::SystemTime, CourseFile)> = std::fs::read_dir(st.courses_dir())
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    if n.starts_with("~$") {
                        return false;
                    }
                    if e.path().is_dir() {
                        !course_files(&e.path().display().to_string()).is_empty()
                    } else {
                        n.ends_with(".xlsx") // ملف قديم منفرد
                    }
                })
                .map(|e| {
                    let t = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH);
                    (t, CourseFile { name: e.file_name().to_string_lossy().to_string(), path: e.path().display().to_string() })
                })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|x| x.1).collect()
}

#[tauri::command]
pub async fn open_course(st: State<'_, AppState>, path: String) -> Result<CourseInfo, String> {
    st.load_course(&path)?;
    st.with_loaded(|l| Ok(course_info(l)))
}

#[tauri::command]
pub async fn pick_course_file(app: AppHandle) -> Option<String> {
    use tauri_plugin_dialog::DialogExt;
    run_blocking(move || app.dialog().file().blocking_pick_folder().map(|f| f.to_string())).await.ok().flatten()
}

#[tauri::command]
pub fn default_settings() -> Settings {
    Settings::default_course()
}

#[tauri::command]
pub async fn settings_from_file(path: String) -> Result<Settings, String> {
    run_blocking(move || -> Result<Settings, String> {
        let mut all = Vec::new();
        for fp in course_files(&path) {
            all.push(excel::read_settings(&excel::open(&fp)?)?);
        }
        if all.is_empty() {
            return Err("لا توجد ملفات في الكورس".into());
        }
        Ok(course::merge_settings(&all))
    })
    .await?
}

/// إعدادات صغيرة تحفظها الواجهة (مثل رابط الفورم)
#[tauri::command]
pub fn get_pref(st: State<AppState>, key: String) -> Option<String> {
    st.store.lock().unwrap().kv_get(&format!("pref_{key}")).filter(|v| !v.is_empty())
}

#[tauri::command]
pub fn set_pref(st: State<AppState>, key: String, value: String) -> Result<(), String> {
    st.store.lock().unwrap().kv_set(&format!("pref_{key}"), &value)
}

#[tauri::command]
pub fn reveal_path(app: AppHandle, path: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_path(path, None::<&str>).map_err(|e| e.to_string())
}

// ───────────────────────── إنشاء الكورس والاستيراد ─────────────────────────

#[derive(Deserialize)]
pub struct CreateParams {
    pub year: String,
    pub number: String,
    pub settings: Settings,
    pub csv_text: Option<String>,
    /// ترفيع: مسار الملف القديم
    pub promote_from: Option<String>,
}

#[derive(Serialize)]
pub struct ImportReport {
    pub path: String,
    pub added: usize,
    pub already_present: usize,
    pub skipped: Vec<Skipped>,
    pub duplicate_names: Vec<DupName>,
    pub per_section: Vec<SectionView>,
    /// طلاب أُضيفوا تلقائيًا إلى ملفات الدرجات
    pub grades_added: usize,
    /// ملفات درجات لم تُحدَّث لأنها مفتوحة في Excel
    pub grades_locked: Vec<String>,
    /// true: أُضيفت الشعب/المواد إلى كورس موجود بدل إنشاء كورس جديد
    pub merged: bool,
    pub notes: Vec<String>,
}

fn safe_file_part(s: &str) -> String {
    s.chars().filter(|c| !"/\\?*[]:<>|\"".contains(*c)).collect::<String>().trim().to_string()
}

fn counts_view(settings: &Settings, by: &course::ByRheet) -> Vec<SectionView> {
    settings
        .sections
        .iter()
        .map(|s| SectionView { sheet: s.sheet.clone(), label: s.label(), count: by.get(&s.sheet).map(|v| v.len()).unwrap_or(0) })
        .collect()
}

/// قراءة طلاب كل ملفات مجلد ودمجهم (للترفيع)
fn read_dir_students(path: &str) -> Result<(Settings, course::ByRheet), String> {
    let mut sets = Vec::new();
    let mut parts = Vec::new();
    for fp in course_files(path) {
        let book = excel::open(&fp)?;
        let settings = excel::read_settings(&book)?;
        let mut by = course::ByRheet::new();
        for sec in &settings.sections {
            by.insert(sec.sheet.clone(), excel::read_students(&book, &settings, &sec.sheet).into_iter().map(|r| (r.name, r.email)).collect());
        }
        sets.push(settings);
        parts.push(by);
    }
    if sets.is_empty() {
        return Err("الكورس القديم لا يحتوي ملفات".into());
    }
    Ok((course::merge_settings(&sets), course::union_students(&parts)))
}

#[tauri::command]
pub async fn create_course(st: State<'_, AppState>, p: CreateParams) -> Result<ImportReport, String> {
    let root = st.courses_dir();
    let backup_dir = st.backup_dir();
    let report = run_blocking(move || -> Result<ImportReport, String> {
        let year = safe_file_part(&p.year);
        let num = safe_file_part(&p.number);
        if year.is_empty() || num.is_empty() {
            return Err("اكتب السنة الدراسية ورقم الكورس".into());
        }
        p.settings.validate()?;
        if p.settings.blocks.is_empty() {
            return Err("أضف مادة واحدة على الأقل".into());
        }
        let dir = root.join(format!("{year}_كورس{num}"));
        let merging = !course_files(&dir.display().to_string()).is_empty();
        let mut by = course::ByRheet::new();
        let mut skipped = vec![];
        if let Some(old) = &p.promote_from {
            let (os, old_by) = read_dir_students(old)?;
            by = course::promote_map(&old_by, &os, &p.settings);
        }
        if let Some(csv) = p.csv_text.as_deref().filter(|c| !c.trim().is_empty()) {
            let resps = course::parse_csv(csv)?;
            let already: HashSet<String> = by.values().flatten().map(|(_, e)| email_key(e)).collect();
            let (extra, sk, _) = course::assign(&p.settings, &resps, &already);
            for (sheet, list) in extra {
                by.entry(sheet).or_default().extend(list);
            }
            skipped = sk;
        }
        if merging {
            return merge_into_course(&dir, &year, &num, &p.settings, by, skipped, &backup_dir);
        }
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        // ملف مستقل لكل مادة
        for (subject, fs) in course::split_by_subject(&p.settings) {
            let mut by_file = course::ByRheet::new();
            for sec in &fs.sections {
                if let Some(v) = by.get(&sec.sheet) {
                    by_file.insert(sec.sheet.clone(), v.clone());
                }
            }
            let title = format!("حضور {year} – الكورس {num} – {subject}");
            let book = excel::create_workbook(&fs, &by_file, &title)?;
            let file_name = format!("حضور_{}_{year}_كورس{num}.xlsx", safe_file_part(&subject));
            excel::save(&book, &dir.join(&file_name), &fs)?;
            // ملف الدرجات المقابل في المجلد الفرعي «الدرجات»
            let gdir = grades::grades_dir(&dir.display().to_string());
            std::fs::create_dir_all(&gdir).map_err(|e| e.to_string())?;
            let gbook = grades::create_workbook(&fs.sections, &by_file, &format!("درجات {year} – الكورس {num} – {subject}"))?;
            grades::save(&gbook, &gdir.join(grades::grades_file_name(&file_name)))?;
        }
        Ok(ImportReport {
            path: dir.display().to_string(),
            added: by.values().map(|v| v.len()).sum(),
            already_present: 0,
            skipped,
            duplicate_names: course::dup_from_map(&by),
            per_section: counts_view(&p.settings, &by),
            grades_added: 0,
            grades_locked: vec![],
            merged: false,
            notes: vec![],
        })
    })
    .await??;
    st.load_course(&report.path)?;
    Ok(report)
}

/// الكورس موجود: نضيف إليه الشعب الجديدة (لمواد موجودة) أو ملفات المواد الجديدة، ولا نمسّ ما فيه
fn merge_into_course(dir: &Path, year: &str, num: &str, form: &Settings, by: course::ByRheet, skipped: Vec<Skipped>, backup_dir: &Path) -> Result<ImportReport, String> {
    let dir_s = dir.display().to_string();
    let mut files: Vec<(PathBuf, umya_spreadsheet::Spreadsheet, Settings)> = Vec::new();
    for fp in course_files(&dir_s) {
        match excel::file_state(&fp) {
            excel::FileState::Ok => {}
            excel::FileState::Locked => return Err(format!("أغلق ملف Excel «{}» ثم أعد المحاولة", file_name_of(&fp))),
            excel::FileState::Missing => continue,
            excel::FileState::Unwritable(e) => return Err(format!("لا أستطيع الكتابة في «{}»: {e}", file_name_of(&fp))),
        }
        let book = excel::open(&fp)?;
        let settings = excel::read_settings(&book)?;
        files.push((fp, book, settings));
    }
    // طلاب الكورس الحاليون (من كل الملفات) لتُملأ بهم الشعب الجديدة
    let existing = course::union_students(&files.iter().map(|(_, b, s)| roster_of(b, s)).collect::<Vec<_>>());
    let students_for = |sheets: &[String]| -> course::ByRheet {
        let mut m = course::ByRheet::new();
        for sh in sheets {
            let mut v = existing.get(sh).cloned().unwrap_or_default();
            for (n, e) in by.get(sh).cloned().unwrap_or_default() {
                if !v.iter().any(|(_, x)| email_key(x) == email_key(&e)) {
                    v.push((n, e));
                }
            }
            m.insert(sh.clone(), v);
        }
        m
    };
    let gdir = grades::grades_dir(&dir_s);
    let mut notes: Vec<String> = Vec::new();
    let mut new_students = 0usize;
    let mut touched = 0usize;

    for (subject, fs) in course::split_by_subject(form) {
        let idx = files.iter().position(|(_, _, s)| s.blocks.iter().any(|b| b.subject == subject));
        match idx {
            Some(i) => {
                let (path, book, old) = &mut files[i];
                let (new_settings, added) = course::extend_settings(old, &fs);
                if added.is_empty() {
                    notes.push(format!("«{subject}»: لا توجد شعب جديدة لإضافتها (موجودة مسبقًا أو لا تُدرَّس فيها هذه المادة)"));
                    continue;
                }
                let stu = students_for(&added);
                backup::backup(path, backup_dir).ok();
                excel::add_sections(book, &new_settings, &added, &stu)?;
                excel::save(book, path, &new_settings)?;
                new_students += added.iter().map(|a| by.get(a).map(|v| v.len()).unwrap_or(0)).sum::<usize>();
                // ورقة الدرجات المقابلة (إن وُجد ملف الدرجات)
                let gpath = gdir.join(grades::grades_file_name(&file_name_of(path)));
                if gpath.exists() {
                    match excel::file_state(&gpath) {
                        excel::FileState::Ok => {
                            let mut gb = excel::open(&gpath)?;
                            for a in &added {
                                if let Some(sec) = new_settings.section(a) {
                                    grades::add_sheet(&mut gb, sec, stu.get(a).map(|v| v.as_slice()).unwrap_or(&[]), &format!("درجات {year} – الكورس {num} – {subject}"))?;
                                }
                            }
                            grades::save(&gb, &gpath)?;
                        }
                        _ => notes.push(format!("ملف الدرجات «{}» مفتوح أو غير قابل للكتابة؛ أغلقه وأضف الشعب الجديدة إليه لاحقًا", file_name_of(&gpath))),
                    }
                }
                let labels: Vec<String> = added.iter().filter_map(|a| new_settings.section(a)).map(|s| s.label()).collect();
                notes.push(format!("«{subject}»: أُضيفت الشعب {}", labels.join("، ")));
                touched += 1;
                *old = new_settings;
            }
            None => {
                let sheets: Vec<String> = fs.sections.iter().map(|s| s.sheet.clone()).collect();
                let by_file = students_for(&sheets);
                let title = format!("حضور {year} – الكورس {num} – {subject}");
                let book = excel::create_workbook(&fs, &by_file, &title)?;
                let file_name = format!("حضور_{}_{year}_كورس{num}.xlsx", safe_file_part(&subject));
                excel::save(&book, &dir.join(&file_name), &fs)?;
                std::fs::create_dir_all(&gdir).map_err(|e| e.to_string())?;
                let gbook = grades::create_workbook(&fs.sections, &by_file, &format!("درجات {year} – الكورس {num} – {subject}"))?;
                grades::save(&gbook, &gdir.join(grades::grades_file_name(&file_name)))?;
                new_students += sheets.iter().map(|a| by.get(a).map(|v| v.len()).unwrap_or(0)).sum::<usize>();
                notes.push(format!("«{subject}»: أُنشئ له ملف جديد"));
                touched += 1;
            }
        }
    }
    if touched == 0 {
        return Err("لا جديد لإضافته: كل الشعب والمواد المحدّدة موجودة في الكورس".into());
    }
    Ok(ImportReport {
        path: dir_s,
        added: new_students,
        already_present: 0,
        skipped,
        duplicate_names: vec![],
        per_section: counts_view(form, &by),
        grades_added: 0,
        grades_locked: vec![],
        merged: true,
        notes,
    })
}

fn lock_check(files: &[CourseFileInfo]) -> Result<(), String> {
    let mut locked = Vec::new();
    for f in files {
        match excel::file_state(Path::new(&f.path)) {
            excel::FileState::Ok => {}
            excel::FileState::Locked => locked.push(f.name.clone()),
            excel::FileState::Missing => {
                return Err(format!("الملف «{}» غير موجود (حُذف أو نُقل). استعده من مجلد Backup أو أنشئ الكورس من جديد", f.name));
            }
            excel::FileState::Unwritable(e) => return Err(format!("لا أستطيع الكتابة في «{}»: {e}", f.name)),
        }
    }
    if locked.is_empty() {
        Ok(())
    } else {
        Err(format!("أغلق ملفات Excel المفتوحة ثم أعد المحاولة: {}", locked.join("، ")))
    }
}

#[tauri::command]
pub async fn import_responses(st: State<'_, AppState>, csv_text: String) -> Result<ImportReport, String> {
    let path = st.course_path()?;
    let files = st.course_files_info()?;
    lock_check(&files)?;
    let backup_dir = st.backup_dir();
    let p2 = path.clone();
    let report = run_blocking(move || -> Result<ImportReport, String> {
        let resps = course::parse_csv(&csv_text)?;
        let mut books = Vec::new();
        for f in &files {
            let book = excel::open(Path::new(&f.path))?;
            let settings = excel::read_settings(&book)?;
            books.push((f.clone(), book, settings));
        }
        let merged = course::merge_settings(&books.iter().map(|b| b.2.clone()).collect::<Vec<_>>());
        // الردود التي لا شعبة لها في أي ملف + الموجودون مسبقًا
        let mut union_before = Vec::new();
        for (_, book, settings) in &books {
            let mut by = course::ByRheet::new();
            for sec in &settings.sections {
                by.insert(sec.sheet.clone(), excel::read_students(book, settings, &sec.sheet).into_iter().map(|r| (r.name, r.email)).collect());
            }
            union_before.push(by);
        }
        let union = course::union_students(&union_before);
        let known: HashSet<String> = union.values().flatten().map(|(_, e)| email_key(e)).collect();
        let (new_by, skipped, present) = course::assign(&merged, &resps, &known);
        let added: usize = new_by.values().map(|v| v.len()).sum();
        // كل ملف يأخذ ما ينقصه (فيُصلَح أي ملف تأخر عن غيره أيضًا)
        let mut after = Vec::new();
        for (f, book, settings) in books.iter_mut() {
            let already = course::all_emails(book, settings);
            let (by, _, _) = course::assign(settings, &resps, &already);
            let n = course::append_students(book, settings, &by);
            if n > 0 {
                backup::backup(Path::new(&f.path), &backup_dir).ok();
                excel::save(book, Path::new(&f.path), settings)?;
            }
            let mut cur = course::ByRheet::new();
            for sec in &settings.sections {
                cur.insert(sec.sheet.clone(), excel::read_students(book, settings, &sec.sheet).into_iter().map(|r| (r.name, r.email)).collect());
            }
            after.push(cur);
        }
        let all_after = course::union_students(&after);
        let g = append_grades_inner(&p2, &files);
        Ok(ImportReport {
            path: p2,
            added,
            already_present: present,
            skipped,
            duplicate_names: course::dup_from_map(&all_after),
            per_section: counts_view(&merged, &new_by),
            grades_added: g.added,
            grades_locked: g.locked,
            merged: false,
            notes: vec![],
        })
    })
    .await??;
    st.load_course(&report.path)?;
    Ok(report)
}

#[tauri::command]
pub fn search_students(st: State<AppState>, query: String, session_id: Option<String>) -> Result<Vec<StudentEntry>, String> {
    let sheets: Option<Vec<String>> = match session_id {
        Some(id) => st.store.lock().unwrap().get_session(&id).map(|s| s.sheets),
        None => None,
    };
    let qk = crate::normalize::name_key(&query);
    let qe = email_key(&query);
    st.with_loaded(|l| {
        Ok(l.students
            .iter()
            .filter(|s| sheets.as_ref().map(|v| v.contains(&s.sheet)).unwrap_or(true))
            .filter(|s| qk.is_empty() || s.name_key.contains(&qk) || s.email_key.contains(&qe))
            .take(40)
            .cloned()
            .collect())
    })
}

#[tauri::command]
pub async fn move_student(st: State<'_, AppState>, email: String, to_sheet: String) -> Result<String, String> {
    let path = st.course_path()?;
    let files = st.course_files_info()?;
    lock_check(&files)?;
    // اكتب المعلّق أولًا كي لا يضيع شيء عند نقل الصف
    sync_now_inner(&st)?;
    let backup_dir = st.backup_dir();
    let em = email.clone();
    let ts = to_sheet.clone();
    let name = run_blocking(move || -> Result<String, String> {
        let key = email_key(&em);
        let mut work = Vec::new();
        for f in &files {
            let book = excel::open(Path::new(&f.path))?;
            let settings = excel::read_settings(&book)?;
            let has = settings.sections.iter().any(|s| excel::read_students(&book, &settings, &s.sheet).iter().any(|r| email_key(&r.email) == key));
            if has {
                if settings.section(&ts).is_none() {
                    return Err(format!("الشعبة الهدف غير موجودة في ملف «{}»", f.name));
                }
                work.push((f.clone(), book, settings));
            }
        }
        if work.is_empty() {
            return Err("الطالب غير موجود في أي ملف".into());
        }
        // نعدّل كل الملفات في الذاكرة أولًا، فإن فشل أحدها لا يُحفظ شيء
        let mut name = String::new();
        for (_, book, settings) in work.iter_mut() {
            name = course::move_student(book, settings, &em, &ts)?;
        }
        for (f, book, settings) in &work {
            backup::backup(Path::new(&f.path), &backup_dir).ok();
            excel::save(book, Path::new(&f.path), settings)?;
        }
        Ok(name)
    })
    .await??;
    {
        let store = st.store.lock().unwrap();
        store.move_scans_sheet(&email, &to_sheet)?;
        store.move_extra_sheet(&path, &email, &to_sheet)?;
    }
    st.load_course(&path)?;
    // الطالب المنقول يظهر في ورقته الجديدة بملفات الدرجات (إضافة فقط) مع تنبيه لنقل صفه القديم يدويًا
    if let Ok(files) = st.course_files_info() {
        let p3 = path.clone();
        let _ = run_blocking(move || append_grades_inner(&p3, &files)).await;
    }
    Ok(name)
}

// ───────────────────────── المحاضرة ─────────────────────────

#[derive(Deserialize)]
pub struct StartParams {
    pub date: String,
    pub week: u32,
    pub subject: String,
    pub kind: String,
    pub sheets: Vec<String>,
}

#[tauri::command]
pub fn suggest_week(st: State<AppState>, subject: String, kind: String) -> Result<u32, String> {
    let path = st.course_path()?;
    Ok(st.store.lock().unwrap().max_week(&path, &subject, &kind) + 1)
}

/// تحقق مشترك قبل بدء محاضرة (بالكاميرا أو من ورقة)
fn check_start(l: &Loaded, p: &StartParams) -> Result<(), String> {
    if p.sheets.is_empty() {
        return Err("اختر شعبة واحدة على الأقل".into());
    }
    if file_for_subject(&l.files, &p.subject).is_none() {
        return Err(format!("لا يوجد ملف للمادة «{}» في هذا الكورس", p.subject));
    }
    for sh in &p.sheets {
        let layout = l.settings.layout_for(sh);
        let bl = Settings::find_block(&layout, &p.subject, &p.kind).ok_or(format!("المادة «{} – {}» غير مدرَّسة في «{}»", p.subject, p.kind, sh))?;
        if p.week == 0 || p.week > bl.weeks {
            return Err(format!("رقم الأسبوع يجب أن يكون بين 1 و{}", bl.weeks));
        }
    }
    Ok(())
}

fn find_clash(store: &Store, path: &str, p: &StartParams) -> Option<Session> {
    store
        .sessions_where("status IN ('active','ended')", path)
        .into_iter()
        .find(|o| o.subject == p.subject && o.kind == p.kind && o.week == p.week && o.sheets.iter().any(|s| p.sheets.contains(s)))
}

/// سطر في «سجل المحاضرات»
#[derive(Serialize)]
pub struct SessionRow {
    pub id: String,
    pub date: String,
    pub week: u32,
    pub subject: String,
    pub kind: String,
    pub sheets: Vec<String>,
    pub status: String,
    pub present: usize,
    pub unmatched: usize,
    /// كل ما فيها مكتوب في Excel
    pub synced: bool,
}

fn session_row(l: &Loaded, store: &Store, s: &Session) -> SessionRow {
    let scans = store.session_scans(&s.id);
    SessionRow {
        id: s.id.clone(),
        date: s.date.clone(),
        week: s.week,
        subject: s.subject.clone(),
        kind: s.kind.clone(),
        sheets: s.sheets.iter().map(|sh| section_label(l, sh)).collect(),
        status: s.status.clone(),
        present: present_count(&scans),
        unmatched: scans.iter().filter(|x| !x.cancelled && x.sheet.is_none()).count(),
        synced: s.held_written && !scans.iter().any(scan_pending),
    }
}

/// المحاضرة المسجّلة مسبقًا التي تتعارض مع ما يريد المستخدم بدءه (إن وُجدت)
#[tauri::command]
pub fn session_clash(st: State<AppState>, p: StartParams) -> Result<Option<SessionRow>, String> {
    let path = st.course_path()?;
    st.with_loaded(|l| {
        let store = st.store.lock().unwrap();
        Ok(find_clash(&store, &path, &p).map(|s| session_row(l, &store, &s)))
    })
}

#[tauri::command]
pub fn list_sessions(st: State<AppState>) -> Result<Vec<SessionRow>, String> {
    let path = st.course_path()?;
    st.with_loaded(|l| {
        let store = st.store.lock().unwrap();
        let mut v: Vec<SessionRow> = store.sessions_where("status IN ('active','ended')", &path).iter().map(|s| session_row(l, &store, s)).collect();
        v.reverse(); // الأحدث أولًا
        Ok(v)
    })
}

/// إعادة فتح محاضرة (حتى المنتهية منذ أيام) لإضافة من فاته التسجيل
#[tauri::command]
pub fn reopen_session(st: State<AppState>, session_id: String) -> Result<SessionView, String> {
    st.with_loaded(|l| {
        let store = st.store.lock().unwrap();
        let s = store.get_session(&session_id).ok_or("الجلسة غير موجودة")?;
        if s.status == "deleted" {
            return Err("هذه الجلسة محذوفة".into());
        }
        if s.status == "ended" {
            store.set_session_status(&session_id, "active")?;
        }
        let s = store.get_session(&session_id).ok_or("الجلسة غير موجودة")?;
        Ok(session_view(l, &store, &s))
    })
}

/// إعادة كتابة محاضرة في Excel من قاعدة البرنامج (بعد تعديل الملف يدويًا مثلًا)
#[tauri::command]
pub fn rewrite_session(st: State<AppState>, session_id: String) -> Result<(), String> {
    let store = st.store.lock().unwrap();
    let s = store.get_session(&session_id).ok_or("الجلسة غير موجودة")?;
    if s.status == "deleted" {
        return Err("هذه الجلسة محذوفة".into());
    }
    store.reset_session_written(&session_id)
}

/// حذف كل محاضرات الكورس (لتنظيف التجارب)؛ تُزال علامات Excel في المزامنة التالية
#[tauri::command]
pub fn delete_all_sessions(st: State<AppState>) -> Result<usize, String> {
    let path = st.course_path()?;
    let store = st.store.lock().unwrap();
    let all = store.sessions_where("status IN ('active','ended')", &path);
    for s in &all {
        store.cancel_session_scans(&s.id)?;
        store.set_session_status(&s.id, "deleted")?;
    }
    Ok(all.len())
}

/// كل طلاب الشعب المحدّدة (لشاشة التأشير من ورقة)
#[tauri::command]
pub fn list_students(st: State<AppState>, sheets: Vec<String>) -> Result<Vec<StudentEntry>, String> {
    st.with_loaded(|l| Ok(l.students.iter().filter(|s| sheets.contains(&s.sheet)).cloned().collect()))
}

#[derive(Deserialize)]
pub struct PaperEntry {
    pub sheet: String,
    pub email: String,
}

/// حضور أُخذ على ورقة: محاضرة منتهية فيها من أشّرتَهم حاضرين (تُكتب في Excel بالمزامنة التالية)
#[tauri::command]
pub fn paper_session(st: State<AppState>, p: StartParams, present: Vec<PaperEntry>) -> Result<SessionRow, String> {
    let path = st.course_path()?;
    if present.is_empty() {
        return Err("أشّر طالبًا واحدًا على الأقل".into());
    }
    st.with_loaded(|l| {
        check_start(l, &p)?;
        let store = st.store.lock().unwrap();
        if find_clash(&store, &path, &p).is_some() {
            return Err("هذه المحاضرة مسجّلة مسبقًا لنفس الشعبة والأسبوع".into());
        }
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
        let s = Session {
            id: format!("S-{stamp}-{:04x}", nanos & 0xffff),
            course_path: path.clone(),
            created_at: now_iso(),
            date: p.date.clone(),
            week: p.week,
            subject: p.subject.clone(),
            kind: p.kind.clone(),
            sheets: p.sheets.clone(),
            status: "ended".into(),
            held_written: false,
        };
        store.insert_session(&s)?;
        for e in &present {
            if !p.sheets.contains(&e.sheet) {
                continue;
            }
            let ek = email_key(&e.email);
            if let Some(stu) = l.students.iter().find(|x| x.sheet == e.sheet && x.email_key == ek) {
                record_matched(l, &store, &s, stu, "", "", "", "manual", None)?;
            }
        }
        Ok(session_row(l, &store, &s))
    })
}

#[tauri::command]
pub fn start_session(st: State<AppState>, p: StartParams) -> Result<SessionView, String> {
    let path = st.course_path()?;
    if p.sheets.is_empty() {
        return Err("اختر شعبة واحدة على الأقل".into());
    }
    st.with_loaded(|l| {
        check_start(l, &p)?;
        let store = st.store.lock().unwrap();
        // لا تُفتح جلستان لنفس المادة والأسبوع والشعبة (الواجهة تعرض الخيارات عبر session_clash)
        if find_clash(&store, &path, &p).is_some() {
            return Err("هذه المحاضرة مسجّلة مسبقًا لنفس الشعبة والأسبوع. افتح «سجل المحاضرات» لمتابعتها أو حذفها".into());
        }
        let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S");
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
        let s = Session {
            id: format!("S-{stamp}-{:04x}", nanos & 0xffff),
            course_path: path.clone(),
            created_at: now_iso(),
            date: p.date.clone(),
            week: p.week,
            subject: p.subject.clone(),
            kind: p.kind.clone(),
            sheets: p.sheets.clone(),
            status: "active".into(),
            held_written: false,
        };
        store.insert_session(&s)?;
        Ok(session_view(l, &store, &s))
    })
}

#[derive(Serialize)]
#[serde(tag = "kind")]
pub enum ScanOutcome {
    Invalid,
    Recorded { name: String, sheet_label: String, shift: String, note: Option<String>, scan_id: i64, present: usize },
    Duplicate { name: String, shift: String },
    OtherSection { name: String, email: String, sheet: String, sheet_label: String, shift: String },
    /// qr_sheet/qr_label: الشعبة التي يدّعيها الكود (إن كانت معروفة في الكورس)
    NotFound { name_qr: String, email_qr: String, scan_id: i64, qr_sheet: Option<String>, qr_label: Option<String> },
}

fn active_session(store: &Store, id: &str) -> Result<Session, String> {
    let s = store.get_session(id).ok_or("الجلسة غير موجودة")?;
    if s.status != "active" {
        return Err("الجلسة منتهية".into());
    }
    Ok(s)
}

fn is_dup(scans: &[Scan], sheet: &str, ek: &str) -> bool {
    scans.iter().any(|s| !s.cancelled && s.sheet.as_deref() == Some(sheet) && email_key(&s.email_file) == ek)
}

fn shift_of(l: &Loaded, sheet: &str) -> String {
    l.settings.section(sheet).map(|s| s.shift.clone()).unwrap_or_default()
}

/// الشعبة التي يدّعيها الكود (قسم + مرحلة + دوام)
fn section_from_qr<'a>(l: &'a Loaded, q: &QrInfo) -> Option<&'a Section> {
    let (d, st, sh) = (q.dept.as_deref()?, q.stage.as_deref()?, q.shift.as_deref()?);
    let hits: Vec<&Section> = l.settings.sections.iter().filter(|s| token_matches(&s.dept, d) && stage_matches(&s.stage, st) && token_matches(&s.shift, sh)).collect();
    if hits.len() == 1 { Some(hits[0]) } else { None }
}

/// تنبيه إن اختلف دوام الكود عن دوام الطالب في ملفك (الملف هو المرجع)
fn shift_mismatch(l: &Loaded, e: &StudentEntry, q: &QrInfo) -> Option<String> {
    let qs = q.shift.as_deref()?;
    let real = l.settings.section(&e.sheet)?;
    if !token_matches(&real.shift, qs) {
        // نعرض الاسم الكامل للدوام بدل الحرف المختصر
        let shown = l.settings.sections.iter().map(|s| s.shift.clone()).find(|f| token_matches(f, qs)).unwrap_or_else(|| qs.to_string());
        Some(format!("الكود مسجّل بدوام «{shown}» وهو في ملفك «{}»", real.shift))
    } else {
        None
    }
}

fn record_matched(l: &Loaded, store: &Store, sess: &Session, e: &StudentEntry, name_qr: &str, email_qr: &str, raw: &str, status: &str, note: Option<String>) -> Result<ScanOutcome, String> {
    let scans = store.session_scans(&sess.id);
    if is_dup(&scans, &e.sheet, &e.email_key) {
        return Ok(ScanOutcome::Duplicate { name: e.name.clone(), shift: shift_of(l, &e.sheet) });
    }
    let id = store.insert_scan(&Scan {
        id: 0,
        session_id: sess.id.clone(),
        raw: raw.to_string(),
        name_qr: name_qr.to_string(),
        email_qr: email_qr.to_string(),
        sheet: Some(e.sheet.clone()),
        name_file: e.name.clone(),
        email_file: e.email.clone(),
        status: status.to_string(),
        scanned_at: now_iso(),
        cancelled: false,
        written: 0,
    })?;
    let present = present_count(&store.session_scans(&sess.id));
    Ok(ScanOutcome::Recorded { name: e.name.clone(), sheet_label: section_label(l, &e.sheet), shift: shift_of(l, &e.sheet), note, scan_id: id, present })
}

#[tauri::command]
pub fn record_scan(st: State<AppState>, session_id: String, text: String) -> Result<ScanOutcome, String> {
    st.with_loaded(|l| {
        let store = st.store.lock().unwrap();
        let sess = active_session(&store, &session_id)?;
        let Some(q) = parse_qr_ext(&text) else { return Ok(ScanOutcome::Invalid) };
        let (name, email) = (q.name.clone(), q.email.clone());
        match match_student(&l.students, &sess.sheets, &name, &email) {
            MatchResult::Found(e) => {
                let note = shift_mismatch(l, &e, &q);
                record_matched(l, &store, &sess, &e, &name, &email, &text, "normal", note)
            }
            MatchResult::OtherSection(e) => Ok(ScanOutcome::OtherSection {
                name: e.name.clone(),
                email: e.email.clone(),
                sheet: e.sheet.clone(),
                sheet_label: section_label(l, &e.sheet),
                shift: shift_of(l, &e.sheet),
            }),
            MatchResult::NotFound => {
                let scans = store.session_scans(&sess.id);
                let qs = section_from_qr(l, &q).map(|s| (s.sheet.clone(), s.label()));
                if let Some(old) = scans.iter().find(|s| !s.cancelled && s.sheet.is_none() && s.raw == text) {
                    return Ok(ScanOutcome::NotFound { name_qr: name, email_qr: email, scan_id: old.id, qr_sheet: qs.as_ref().map(|x| x.0.clone()), qr_label: qs.map(|x| x.1) });
                }
                let id = store.insert_scan(&Scan {
                    id: 0,
                    session_id: sess.id.clone(),
                    raw: text.clone(),
                    name_qr: name.clone(),
                    email_qr: email.clone(),
                    sheet: None,
                    name_file: String::new(),
                    email_file: String::new(),
                    status: "unmatched".into(),
                    scanned_at: now_iso(),
                    cancelled: false,
                    written: 0,
                })?;
                Ok(ScanOutcome::NotFound { name_qr: name, email_qr: email, scan_id: id, qr_sheet: qs.as_ref().map(|x| x.0.clone()), qr_label: qs.map(|x| x.1) })
            }
        }
    })
}

#[tauri::command]
pub fn confirm_other_section(st: State<AppState>, session_id: String, email: String, sheet: String, raw: String) -> Result<ScanOutcome, String> {
    st.with_loaded(|l| {
        let store = st.store.lock().unwrap();
        let mut sess = active_session(&store, &session_id)?;
        let ek = email_key(&email);
        let entry = l.students.iter().find(|s| s.sheet == sheet && s.email_key == ek).ok_or("الطالب غير موجود")?.clone();
        let layout = l.settings.layout_for(&sheet);
        if Settings::find_block(&layout, &sess.subject, &sess.kind).is_none() {
            return Err(format!("المادة «{} – {}» غير مدرَّسة في شعبة «{}»", sess.subject, sess.kind, section_label(l, &sheet)));
        }
        if !sess.sheets.contains(&sheet) {
            sess.sheets.push(sheet.clone());
            store.set_session_sheets(&sess.id, &sess.sheets)?;
        }
        let (n, e) = parse_qr(&raw).unwrap_or_default();
        record_matched(l, &store, &sess, &entry, &n, &e, &raw, "other_section", None)
    })
}

#[tauri::command]
pub fn add_unmatched(st: State<AppState>, session_id: String, scan_id: i64, sheet: String) -> Result<ScanOutcome, String> {
    let path = st.course_path()?;
    let outcome = {
        let mut g = st.loaded.lock().unwrap();
        let l = g.as_mut().ok_or("لم يُفتح كورس")?;
        let store = st.store.lock().unwrap();
        let sess = active_session(&store, &session_id)?;
        if !sess.sheets.contains(&sheet) {
            return Err("الشعبة ليست ضمن هذه المحاضرة".into());
        }
        let sc = store.get_scan(scan_id).ok_or("المسح غير موجود")?;
        if sc.session_id != sess.id || sc.sheet.is_some() || sc.cancelled {
            return Err("هذا المسح لا يمكن إضافته".into());
        }
        let name = clean_display(&sc.name_qr);
        let email = sc.email_qr.trim().to_string();
        if name.is_empty() || !email.contains('@') {
            return Err("الكود لا يحتوي اسمًا وإيميلًا صالحين".into());
        }
        if l.students.iter().any(|s| s.email_key == email_key(&email)) {
            return Err("هذا الإيميل موجود في شعبة أخرى. سجّله من الإضافة اليدوية".into());
        }
        store.insert_extra(&path, &sheet, &name, &email)?;
        store.cancel_scan(scan_id)?;
        let entry = StudentEntry::new(&sheet, &name, &email);
        let o = record_matched(l, &store, &sess, &entry, &name, &email, &sc.raw, "manual", None)?;
        l.students.push(entry);
        o
    };
    Ok(outcome)
}

// ───────────────────────── إصدار كود لطالب بلا فورم ─────────────────────────

#[derive(Serialize)]
pub struct IssuedCode {
    pub name: String,
    pub email: String,
    /// الإيميل مولَّد تلقائيًا (الطالب لا يملك إيميلًا)
    pub fake_email: bool,
    pub sheet_label: String,
    pub text: String,
    /// صورة PNG للكود
    pub png: Vec<u8>,
    pub path: String,
    pub folder: String,
}

fn png_of(text: &str) -> Result<Vec<u8>, String> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).map_err(|e| format!("تعذّر توليد الكود: {e}"))?;
    let img = code.render::<image::Luma<u8>>().module_dimensions(10, 10).quiet_zone(true).build();
    let mut out = Vec::new();
    image::DynamicImage::ImageLuma8(img)
        .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// يضيف الطالب إلى الكورس (يُكتب في ملفات Excel بالمزامنة) ويولّد صورة كوده. بلا إيميل: يُولَّد إيميل وهمي.
#[tauri::command]
pub fn issue_student(st: State<AppState>, name: String, email: Option<String>, sheet: String) -> Result<IssuedCode, String> {
    let path = st.course_path()?;
    let dir = st.root.join("أكواد");
    let mut g = st.loaded.lock().unwrap();
    let l = g.as_mut().ok_or("لم يُفتح كورس")?;
    let name = clean_display(&name);
    if name.split_whitespace().count() < 2 {
        return Err("اكتب اسم الطالب (الرباعي)".into());
    }
    let sec = l.settings.section(&sheet).ok_or("اختر الشعبة")?.clone();
    let given = email.map(|e| e.trim().to_string()).filter(|e| !e.is_empty());
    let (email, fake) = match given {
        Some(e) => {
            if !e.contains('@') || e.contains(' ') || e.contains('|') {
                return Err("الإيميل غير صالح".into());
            }
            (e, false)
        }
        None => {
            let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            (format!("manual-{:x}@local.invalid", nanos & 0xffff_ffff_ffff), true)
        }
    };
    if let Some(old) = l.students.iter().find(|s| s.email_key == email_key(&email)) {
        return Err(format!("هذا الإيميل موجود مسبقًا للطالب «{}»", old.name));
    }
    let text = qr_text(&name, &email, &sec.dept, &sec.stage, &sec.shift);
    let png = png_of(&text)?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{}.png", safe_file_part(&name)));
    // الاسم نفسه مرتين: لا نستبدل صورة موجودة
    let file = if file.exists() { dir.join(format!("{}_{}.png", safe_file_part(&name), chrono::Local::now().format("%H%M%S"))) } else { file };
    std::fs::write(&file, &png).map_err(|e| e.to_string())?;
    {
        let store = st.store.lock().unwrap();
        store.insert_extra(&path, &sheet, &name, &email)?;
    }
    l.students.push(StudentEntry::new(&sheet, &name, &email));
    Ok(IssuedCode {
        name,
        email,
        fake_email: fake,
        sheet_label: sec.label(),
        text,
        png,
        path: file.display().to_string(),
        folder: dir.display().to_string(),
    })
}

#[tauri::command]
pub fn manual_add(st: State<AppState>, session_id: String, sheet: String, email: String) -> Result<ScanOutcome, String> {
    st.with_loaded(|l| {
        let store = st.store.lock().unwrap();
        let sess = active_session(&store, &session_id)?;
        let ek = email_key(&email);
        let e = l.students.iter().find(|s| s.sheet == sheet && s.email_key == ek).ok_or("الطالب غير موجود")?.clone();
        if !sess.sheets.contains(&sheet) {
            return Err("شعبة الطالب ليست ضمن هذه المحاضرة".into());
        }
        record_matched(l, &store, &sess, &e, "", "", "", "manual", None)
    })
}

#[derive(Serialize)]
pub struct UndoResult {
    pub name: String,
}

#[tauri::command]
pub fn undo_last(st: State<AppState>, session_id: String) -> Result<UndoResult, String> {
    let store = st.store.lock().unwrap();
    active_session(&store, &session_id)?;
    let last = store.session_scans(&session_id).into_iter().rev().find(|s| !s.cancelled).ok_or("لا يوجد مسح للتراجع عنه")?;
    store.cancel_scan(last.id)?;
    let name = if last.sheet.is_some() { last.name_file } else { last.name_qr };
    Ok(UndoResult { name })
}

#[tauri::command]
pub fn session_state(st: State<AppState>, session_id: String) -> Result<SessionState, String> {
    st.with_loaded(|l| {
        let store = st.store.lock().unwrap();
        let s = store.get_session(&session_id).ok_or("الجلسة غير موجودة")?;
        let scans = store.session_scans(&session_id);
        let recent = scans
            .iter()
            .rev()
            .filter(|x| !x.cancelled)
            .take(12)
            .map(|x| RecentScan {
                id: x.id,
                name: if x.sheet.is_some() { x.name_file.clone() } else { x.name_qr.clone() },
                sheet_label: x.sheet.as_ref().map(|sh| section_label(l, sh)).unwrap_or_default(),
                time: x.scanned_at.split('T').nth(1).unwrap_or("").to_string(),
                status: x.status.clone(),
            })
            .collect();
        let unmatched = scans.iter().filter(|x| !x.cancelled && x.sheet.is_none()).count();
        Ok(SessionState { session: session_view(l, &store, &s), recent, unmatched })
    })
}

#[tauri::command]
pub fn delete_session(st: State<AppState>, session_id: String) -> Result<(), String> {
    let store = st.store.lock().unwrap();
    store.get_session(&session_id).ok_or("الجلسة غير موجودة")?;
    store.cancel_session_scans(&session_id)?;
    store.set_session_status(&session_id, "deleted")
}

// ───────────────────────── المزامنة مع Excel ─────────────────────────

#[derive(Serialize, Default, Clone)]
pub struct SyncStatus {
    pub ok: bool,
    pub locked: bool,
    pub pending: i64,
    pub errors: Vec<String>,
    pub wrote: bool,
}

fn session_pending(s: &Session) -> bool {
    ((s.status == "active" || s.status == "ended") && !s.held_written) || (s.status == "deleted" && s.held_written)
}

fn scan_pending(s: &Scan) -> bool {
    (!s.cancelled && s.written == 0) || (s.cancelled && s.written == 1)
}

fn sync_now_inner(st: &AppState) -> Result<SyncStatus, String> {
    let _g = st.sync_lock.lock().unwrap();
    refresh_if_files_changed(st);
    let path = st.course_path()?;
    let files = st.course_files_info()?;
    let total_pending = |st: &AppState| -> i64 { st.with_loaded(|l| Ok(pending_total(&st.store.lock().unwrap(), l))).unwrap_or(0) };
    if total_pending(st) == 0 {
        return Ok(SyncStatus { ok: true, ..Default::default() });
    }
    let (all_sessions, all_scans, all_extras) = {
        let store = st.store.lock().unwrap();
        (store.sessions_where("1=1", &path), store.scans_for_course(&path), store.extras(&path, true))
    };
    let mut locked = false;
    let mut errors: Vec<String> = Vec::new();
    let mut wrote_any = false;

    for f in &files {
        let sessions: Vec<Session> = all_sessions
            .iter()
            .filter(|s| file_for_subject(&files, &s.subject).map(|x| x.name == f.name).unwrap_or(false))
            .cloned()
            .collect();
        let ids: HashSet<&str> = sessions.iter().map(|s| s.id.as_str()).collect();
        let scans: Vec<Scan> = all_scans.iter().filter(|s| ids.contains(s.session_id.as_str())).cloned().collect();
        let extras: Vec<_> = all_extras
            .iter()
            .filter(|e| f.settings.section(&e.sheet).is_some() && !e.done_files.contains(&f.name))
            .cloned()
            .map(|mut e| {
                e.written = false;
                e
            })
            .collect();
        let has_work = sessions.iter().any(session_pending) || scans.iter().any(scan_pending) || !extras.is_empty();
        if !has_work {
            continue;
        }
        let p = Path::new(&f.path);
        match excel::file_state(p) {
            excel::FileState::Ok => {}
            excel::FileState::Locked => {
                locked = true;
                continue;
            }
            excel::FileState::Missing => {
                errors.push(format!("الملف «{}» غير موجود (حُذف أو نُقل). استعده من مجلد Backup", f.name));
                continue;
            }
            excel::FileState::Unwritable(e) => {
                errors.push(format!("لا أستطيع الكتابة في «{}»: {e}", f.name));
                continue;
            }
        }
        let mut book = excel::open(p)?;
        let settings = excel::read_settings(&book)?;
        let out = sync::run(&mut book, &settings, &sync::SyncInput { sessions, scans, extras });
        errors.extend(out.errors.iter().map(|e| format!("{}: {e}", f.name)));
        let wrote = !(out.held_written.is_empty() && out.held_reverted.is_empty() && out.scans_written.is_empty() && out.scans_reverted.is_empty() && out.extras_written.is_empty());
        if wrote {
            excel::save(&book, p, &settings)?;
            wrote_any = true;
            // لا نعلّم شيئًا منجزًا إلا بعد نجاح الحفظ
            let store = st.store.lock().unwrap();
            for id in &out.held_written {
                store.set_held_written(id, true)?;
            }
            for id in &out.held_reverted {
                store.set_held_written(id, false)?;
            }
            for id in &out.scans_written {
                store.set_scan_written(*id, 1)?;
            }
            for id in &out.scans_reverted {
                store.set_scan_written(*id, 2)?;
            }
            for id in &out.extras_written {
                store.mark_extra_done(*id, &f.name)?;
            }
        }
    }
    let pending = total_pending(st);
    Ok(SyncStatus { ok: errors.is_empty() && !locked, locked, pending, errors, wrote: wrote_any })
}

#[tauri::command]
pub async fn sync_now(st: State<'_, AppState>) -> Result<SyncStatus, String> {
    let s: &AppState = &st;
    // لا نستطيع نقل State إلى خيط آخر، والعملية سريعة نسبيًا
    sync_now_inner(s)
}

#[derive(Serialize)]
pub struct SectionSummary {
    pub sheet: String,
    pub label: String,
    pub total: usize,
    pub present: usize,
    pub absent: Vec<String>,
}

#[derive(Serialize)]
pub struct EndReport {
    pub synced: bool,
    pub locked: bool,
    pub errors: Vec<String>,
    pub unmatched: usize,
    pub summary: Vec<SectionSummary>,
    pub backup: Option<String>,
}

#[tauri::command]
pub async fn end_session(st: State<'_, AppState>, session_id: String) -> Result<EndReport, String> {
    {
        let store = st.store.lock().unwrap();
        let s = store.get_session(&session_id).ok_or("الجلسة غير موجودة")?;
        if s.status == "active" {
            store.set_session_status(&session_id, "ended")?;
        }
    }
    let status = sync_now_inner(&st)?;
    let mut backup_path = None;
    if status.ok && status.pending == 0 {
        let subject = st.store.lock().unwrap().get_session(&session_id).map(|s| s.subject).unwrap_or_default();
        let files = st.course_files_info()?;
        if let Some(f) = file_for_subject(&files, &subject) {
            backup_path = backup::backup(Path::new(&f.path), &st.backup_dir()).ok().map(|p| p.display().to_string());
        }
    }
    st.with_loaded(|l| {
        let store = st.store.lock().unwrap();
        let s = store.get_session(&session_id).ok_or("الجلسة غير موجودة")?;
        let scans = store.session_scans(&session_id);
        let summary = s
            .sheets
            .iter()
            .map(|sh| {
                let all: Vec<&StudentEntry> = l.students.iter().filter(|e| &e.sheet == sh).collect();
                let here: HashSet<String> = scans
                    .iter()
                    .filter(|x| !x.cancelled && x.sheet.as_deref() == Some(sh.as_str()))
                    .map(|x| email_key(&x.email_file))
                    .collect();
                let absent: Vec<String> = all.iter().filter(|e| !here.contains(&e.email_key)).map(|e| e.name.clone()).collect();
                SectionSummary { sheet: sh.clone(), label: section_label(l, sh), total: all.len(), present: all.len() - absent.len(), absent }
            })
            .collect();
        Ok(EndReport {
            synced: status.ok && status.pending == 0,
            locked: status.locked,
            errors: status.errors,
            unmatched: scans.iter().filter(|x| !x.cancelled && x.sheet.is_none()).count(),
            summary,
            backup: backup_path,
        })
    })
}

#[tauri::command]
pub async fn backup_now(st: State<'_, AppState>) -> Result<String, String> {
    let files = st.course_files_info()?;
    let dir = st.backup_dir();
    for f in &files {
        backup::backup(Path::new(&f.path), &dir)?;
    }
    Ok(format!("{} ملف في {}", files.len(), dir.display()))
}

/// يجلب ملف CSV الردود من رابط تطبيق الويب (Apps Script). يحتاج إنترنت لحظة الاستيراد فقط.
#[tauri::command]
pub async fn fetch_text(url: String) -> Result<String, String> {
    let u = url.trim().to_string();
    let local = u.starts_with("http://127.0.0.1") || u.starts_with("http://localhost");
    if !u.starts_with("https://") && !local {
        return Err("الرابط يجب أن يبدأ بـ https://".into());
    }
    run_blocking(move || -> Result<String, String> {
        let agent = ureq::AgentBuilder::new().timeout(std::time::Duration::from_secs(40)).build();
        let body = agent
            .get(&u)
            .call()
            .map_err(|e| format!("تعذّر الاتصال بالرابط. تأكد من الإنترنت ومن الرابط: {e}"))?
            .into_string()
            .map_err(|e| format!("تعذّرت قراءة الرد: {e}"))?;
        let t = body.trim_start_matches('\u{feff}').trim_start();
        if t.starts_with('<') || t.to_lowercase().starts_with("forbidden") || t.is_empty() {
            return Err("الرابط لا يعيد ملف الردود. تأكد من نشر تطبيق الويب (Anyone) ومن رمز token في آخر الرابط".into());
        }
        Ok(body)
    })
    .await?
}

// ───────────────────────── ملفات الدرجات ─────────────────────────

#[derive(Serialize)]
pub struct GradeFileView {
    pub subject: String,
    pub name: String,
    pub path: String,
    pub exists: bool,
}

#[derive(Serialize, Default)]
pub struct GradesReport {
    pub created: Vec<String>,
    pub existed: Vec<String>,
    pub added: usize,
    pub locked: Vec<String>,
    pub missing: Vec<String>,
    pub notes: Vec<String>,
}

fn grade_path(course_path: &str, f: &CourseFileInfo) -> PathBuf {
    grades::grades_dir(course_path).join(grades::grades_file_name(&f.name))
}

fn roster_of(book: &umya_spreadsheet::Spreadsheet, settings: &Settings) -> course::ByRheet {
    let mut by = course::ByRheet::new();
    for sec in &settings.sections {
        by.insert(sec.sheet.clone(), excel::read_students(book, settings, &sec.sheet).into_iter().map(|r| (r.name, r.email)).collect());
    }
    by
}

/// ينشئ ملفات الدرجات الناقصة فقط (لا يستبدل ملفًا موجودًا أبدًا)
fn create_grades_inner(path: &str, files: &[CourseFileInfo]) -> Result<GradesReport, String> {
    let mut rep = GradesReport::default();
    let gdir = grades::grades_dir(path);
    std::fs::create_dir_all(&gdir).map_err(|e| e.to_string())?;
    let course_name = file_name_of(Path::new(path)).trim_end_matches(".xlsx").to_string();
    for f in files {
        let target = grade_path(path, f);
        let gname = file_name_of(&target);
        if target.exists() {
            rep.existed.push(gname);
            continue;
        }
        let book = excel::open(Path::new(&f.path))?;
        let settings = excel::read_settings(&book)?;
        let by = roster_of(&book, &settings);
        let gbook = grades::create_workbook(&settings.sections, &by, &format!("درجات {course_name} – {}", f.subjects.join("، ")))?;
        grades::save(&gbook, &target)?;
        rep.created.push(gname);
    }
    Ok(rep)
}

/// يضيف الطلاب الجدد في آخر أوراق الدرجات؛ لا يعيد كتابة أي صف موجود
fn append_grades_inner(path: &str, files: &[CourseFileInfo]) -> GradesReport {
    let mut rep = GradesReport::default();
    for f in files {
        let target = grade_path(path, f);
        let gname = file_name_of(&target);
        if !target.exists() {
            continue; // لم تُنشأ ملفات الدرجات لهذه المادة بعد
        }
        match excel::file_state(&target) {
            excel::FileState::Ok => {}
            excel::FileState::Locked => {
                rep.locked.push(gname);
                continue;
            }
            excel::FileState::Missing => continue,
            excel::FileState::Unwritable(e) => {
                rep.notes.push(format!("{gname}: لا أستطيع الكتابة ({e})"));
                continue;
            }
        }
        let res = (|| -> Result<usize, String> {
            let att = excel::open(Path::new(&f.path))?;
            let settings = excel::read_settings(&att)?;
            let roster = roster_of(&att, &settings);
            let mut gbook = excel::open(&target)?;
            let mut added = 0;
            for sec in &settings.sections {
                let wanted = roster.get(&sec.sheet).cloned().unwrap_or_default();
                added += grades::append_new(&mut gbook, &sec.sheet, &wanted);
                // طالب انتقل في الحضور لشعبة أخرى: ننبّه فقط ولا ننقل بدلًا عنك
                let current: HashSet<String> = wanted.iter().map(|(_, e)| email_key(e)).collect();
                for (n, e) in grades::read_roster(&gbook, &sec.sheet) {
                    if !current.contains(&email_key(&e)) {
                        if let Some(other) = settings.sections.iter().find(|o| o.sheet != sec.sheet && roster.get(&o.sheet).map(|v| v.iter().any(|(_, x)| email_key(x) == email_key(&e))).unwrap_or(false)) {
                            rep.notes.push(format!("«{n}» انتقل في الحضور إلى {}؛ انقل صفه يدويًا في {gname}", other.sheet));
                        }
                    }
                }
            }
            if added > 0 {
                grades::save(&gbook, &target)?;
            }
            Ok(added)
        })();
        match res {
            Ok(n) => rep.added += n,
            Err(e) => rep.notes.push(format!("{gname}: {e}")),
        }
    }
    rep
}

#[tauri::command]
pub fn grades_status(st: State<AppState>) -> Result<Vec<GradeFileView>, String> {
    st.with_loaded(|l| {
        Ok(l.files
            .iter()
            .map(|f| {
                let t = grade_path(&l.path, f);
                GradeFileView { subject: f.subjects.join("، "), name: file_name_of(&t), path: t.display().to_string(), exists: t.exists() }
            })
            .collect())
    })
}

#[tauri::command]
pub async fn create_grades_files(st: State<'_, AppState>) -> Result<GradesReport, String> {
    let path = st.course_path()?;
    let files = st.course_files_info()?;
    run_blocking(move || create_grades_inner(&path, &files)).await?
}

#[tauri::command]
pub async fn append_grade_students(st: State<'_, AppState>) -> Result<GradesReport, String> {
    let path = st.course_path()?;
    let files = st.course_files_info()?;
    run_blocking(move || append_grades_inner(&path, &files)).await
}

#[tauri::command]
pub fn grades_folder(st: State<AppState>) -> Result<String, String> {
    let path = st.course_path()?;
    let d = grades::grades_dir(&path);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    Ok(d.display().to_string())
}
