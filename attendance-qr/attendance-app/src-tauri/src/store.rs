//! التخزين المحلي الفوري (SQLite). كل مسح يُحفظ هنا قبل أي محاولة كتابة في Excel.

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub struct Store {
    pub conn: Connection,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Session {
    pub id: String,
    pub course_path: String,
    pub created_at: String,
    pub date: String,
    pub week: u32,
    pub subject: String,
    pub kind: String,
    pub sheets: Vec<String>,
    /// active | ended | deleted
    pub status: String,
    pub held_written: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Scan {
    pub id: i64,
    pub session_id: String,
    pub raw: String,
    pub name_qr: String,
    pub email_qr: String,
    pub sheet: Option<String>,
    pub name_file: String,
    pub email_file: String,
    /// normal | manual | other_section | unmatched
    pub status: String,
    pub scanned_at: String,
    pub cancelled: bool,
    /// 0 لم يُكتب، 1 كُتب في Excel، 2 كُتب ثم أُلغي وعُكس
    pub written: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Extra {
    pub id: i64,
    pub course_path: String,
    pub sheet: String,
    pub name: String,
    pub email: String,
    pub written: bool,
    /// أسماء ملفات المواد التي كُتب فيها هذا الطالب
    pub done_files: Vec<String>,
}

const SCAN_COLS: &str = "id,session_id,raw,name_qr,email_qr,sheet,name_file,email_file,status,scanned_at,cancelled,written";

fn scan_from_row(r: &rusqlite::Row) -> rusqlite::Result<Scan> {
    Ok(Scan {
        id: r.get(0)?,
        session_id: r.get(1)?,
        raw: r.get(2)?,
        name_qr: r.get(3)?,
        email_qr: r.get(4)?,
        sheet: r.get(5)?,
        name_file: r.get(6)?,
        email_file: r.get(7)?,
        status: r.get(8)?,
        scanned_at: r.get(9)?,
        cancelled: r.get::<_, i64>(10)? != 0,
        written: r.get(11)?,
    })
}

fn session_from_row(r: &rusqlite::Row) -> rusqlite::Result<Session> {
    let sheets: String = r.get(7)?;
    Ok(Session {
        id: r.get(0)?,
        course_path: r.get(1)?,
        created_at: r.get(2)?,
        date: r.get(3)?,
        week: r.get(4)?,
        subject: r.get(5)?,
        kind: r.get(6)?,
        sheets: serde_json::from_str(&sheets).unwrap_or_default(),
        status: r.get(8)?,
        held_written: r.get::<_, i64>(9)? != 0,
    })
}

const SESSION_COLS: &str = "id,course_path,created_at,date,week,subject,kind,sheets,status,held_written";

impl Store {
    pub fn open(path: &Path) -> Result<Store, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let conn = Connection::open(path).map_err(|e| e.to_string())?;
        Self::init(conn)
    }

    #[cfg(test)]
    pub fn memory() -> Store {
        Self::init(Connection::open_in_memory().unwrap()).unwrap()
    }

    fn init(conn: Connection) -> Result<Store, String> {
        // WAL + synchronous=FULL: المسح يبقى محفوظًا حتى لو انقطعت الكهرباء
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;
             CREATE TABLE IF NOT EXISTS kv(k TEXT PRIMARY KEY, v TEXT);
             CREATE TABLE IF NOT EXISTS sessions(
               id TEXT PRIMARY KEY, course_path TEXT, created_at TEXT, date TEXT, week INTEGER,
               subject TEXT, kind TEXT, sheets TEXT, status TEXT, held_written INTEGER DEFAULT 0);
             CREATE TABLE IF NOT EXISTS scans(
               id INTEGER PRIMARY KEY AUTOINCREMENT, session_id TEXT, raw TEXT, name_qr TEXT, email_qr TEXT,
               sheet TEXT, name_file TEXT, email_file TEXT, status TEXT, scanned_at TEXT,
               cancelled INTEGER DEFAULT 0, written INTEGER DEFAULT 0);
             CREATE INDEX IF NOT EXISTS scans_session ON scans(session_id);
             CREATE TABLE IF NOT EXISTS extras(
               id INTEGER PRIMARY KEY AUTOINCREMENT, course_path TEXT, sheet TEXT, name TEXT, email TEXT,
               written INTEGER DEFAULT 0);",
        )
        .map_err(|e| e.to_string())?;
        // ترقية قاعدة قديمة: عمود تتبّع الملفات المكتوبة (يُتجاهل الخطأ إن وُجد)
        let _ = conn.execute("ALTER TABLE extras ADD COLUMN done_files TEXT DEFAULT '[]'", []);
        Ok(Store { conn })
    }

    // ── kv ──
    pub fn kv_get(&self, k: &str) -> Option<String> {
        self.conn.query_row("SELECT v FROM kv WHERE k=?1", [k], |r| r.get(0)).optional().ok().flatten()
    }
    pub fn kv_set(&self, k: &str, v: &str) -> Result<(), String> {
        self.conn.execute("INSERT INTO kv(k,v) VALUES(?1,?2) ON CONFLICT(k) DO UPDATE SET v=?2", params![k, v]).map_err(|e| e.to_string())?;
        Ok(())
    }

    // ── sessions ──
    pub fn insert_session(&self, s: &Session) -> Result<(), String> {
        self.conn
            .execute(
                &format!("INSERT INTO sessions({SESSION_COLS}) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)"),
                params![s.id, s.course_path, s.created_at, s.date, s.week, s.subject, s.kind, serde_json::to_string(&s.sheets).unwrap(), s.status, s.held_written as i64],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn get_session(&self, id: &str) -> Option<Session> {
        self.conn.query_row(&format!("SELECT {SESSION_COLS} FROM sessions WHERE id=?1"), [id], session_from_row).optional().ok().flatten()
    }
    pub fn sessions_where(&self, cond: &str, course: &str) -> Vec<Session> {
        let sql = format!("SELECT {SESSION_COLS} FROM sessions WHERE course_path=?1 AND ({cond}) ORDER BY created_at");
        let mut st = self.conn.prepare(&sql).unwrap();
        st.query_map([course], session_from_row).unwrap().filter_map(|r| r.ok()).collect()
    }
    pub fn set_session_status(&self, id: &str, status: &str) -> Result<(), String> {
        self.conn.execute("UPDATE sessions SET status=?2 WHERE id=?1", params![id, status]).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn set_session_sheets(&self, id: &str, sheets: &[String]) -> Result<(), String> {
        // إضافة شعبة للجلسة تعني أن علامة «عُقدت» تحتاج كتابة جديدة
        self.conn
            .execute("UPDATE sessions SET sheets=?2, held_written=0 WHERE id=?1", params![id, serde_json::to_string(sheets).unwrap()])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn set_held_written(&self, id: &str, v: bool) -> Result<(), String> {
        self.conn.execute("UPDATE sessions SET held_written=?2 WHERE id=?1", params![id, v as i64]).map_err(|e| e.to_string())?;
        Ok(())
    }
    /// يُعاد كل ما في الجلسة إلى «لم يُكتب» فتعيد المزامنة كتابته في Excel
    pub fn reset_session_written(&self, id: &str) -> Result<(), String> {
        self.conn.execute("UPDATE sessions SET held_written=0 WHERE id=?1", [id]).map_err(|e| e.to_string())?;
        self.conn.execute("UPDATE scans SET written=0 WHERE session_id=?1 AND cancelled=0", [id]).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn max_week(&self, course: &str, subject: &str, kind: &str) -> u32 {
        self.conn
            .query_row(
                "SELECT COALESCE(MAX(week),0) FROM sessions WHERE course_path=?1 AND subject=?2 AND kind=?3 AND status!='deleted'",
                params![course, subject, kind],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0) as u32
    }

    // ── scans ──
    pub fn insert_scan(&self, s: &Scan) -> Result<i64, String> {
        self.conn
            .execute(
                "INSERT INTO scans(session_id,raw,name_qr,email_qr,sheet,name_file,email_file,status,scanned_at,cancelled,written) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,0,0)",
                params![s.session_id, s.raw, s.name_qr, s.email_qr, s.sheet, s.name_file, s.email_file, s.status, s.scanned_at],
            )
            .map_err(|e| e.to_string())?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn get_scan(&self, id: i64) -> Option<Scan> {
        self.conn.query_row(&format!("SELECT {SCAN_COLS} FROM scans WHERE id=?1"), [id], scan_from_row).optional().ok().flatten()
    }
    pub fn session_scans(&self, session_id: &str) -> Vec<Scan> {
        let mut st = self.conn.prepare(&format!("SELECT {SCAN_COLS} FROM scans WHERE session_id=?1 ORDER BY id")).unwrap();
        st.query_map([session_id], scan_from_row).unwrap().filter_map(|r| r.ok()).collect()
    }
    pub fn scans_for_course(&self, course: &str) -> Vec<Scan> {
        let mut st = self
            .conn
            .prepare(&format!("SELECT {} FROM scans WHERE session_id IN (SELECT id FROM sessions WHERE course_path=?1) ORDER BY id", SCAN_COLS))
            .unwrap();
        st.query_map([course], scan_from_row).unwrap().filter_map(|r| r.ok()).collect()
    }
    pub fn cancel_scan(&self, id: i64) -> Result<(), String> {
        self.conn.execute("UPDATE scans SET cancelled=1 WHERE id=?1", [id]).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn cancel_session_scans(&self, session_id: &str) -> Result<(), String> {
        self.conn.execute("UPDATE scans SET cancelled=1 WHERE session_id=?1", [session_id]).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn set_scan_written(&self, id: i64, v: i64) -> Result<(), String> {
        self.conn.execute("UPDATE scans SET written=?2 WHERE id=?1", params![id, v]).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn move_scans_sheet(&self, email_file: &str, new_sheet: &str) -> Result<(), String> {
        self.conn
            .execute("UPDATE scans SET sheet=?2 WHERE lower(email_file)=lower(?1) AND status!='unmatched'", params![email_file, new_sheet])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    /// عدد المسحات والجلسات التي تنتظر الكتابة أو العكس (الطلاب المضافون تُحسب في app.rs لأنها لكل ملف)
    pub fn pending_count(&self, course: &str) -> i64 {
        let scans: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM scans WHERE session_id IN (SELECT id FROM sessions WHERE course_path=?1) AND ((cancelled=0 AND written=0) OR (cancelled=1 AND written=1))",
                [course],
                |r| r.get(0),
            )
            .unwrap_or(0);
        let sess: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sessions WHERE course_path=?1 AND ((status IN ('active','ended') AND held_written=0) OR (status='deleted' AND held_written=1))",
                [course],
                |r| r.get(0),
            )
            .unwrap_or(0);
        scans + sess
    }

    // ── extras ──
    pub fn insert_extra(&self, course: &str, sheet: &str, name: &str, email: &str) -> Result<i64, String> {
        self.conn
            .execute("INSERT INTO extras(course_path,sheet,name,email,written) VALUES(?1,?2,?3,?4,0)", params![course, sheet, name, email])
            .map_err(|e| e.to_string())?;
        Ok(self.conn.last_insert_rowid())
    }
    pub fn extras(&self, course: &str, only_pending: bool) -> Vec<Extra> {
        let sql = format!("SELECT id,course_path,sheet,name,email,written,COALESCE(done_files,'[]') FROM extras WHERE course_path=?1 {}", if only_pending { "AND written=0" } else { "" });
        let mut st = self.conn.prepare(&sql).unwrap();
        st.query_map([course], |r| {
            let done: String = r.get(6)?;
            Ok(Extra {
                id: r.get(0)?,
                course_path: r.get(1)?,
                sheet: r.get(2)?,
                name: r.get(3)?,
                email: r.get(4)?,
                written: r.get::<_, i64>(5)? != 0,
                done_files: serde_json::from_str(&done).unwrap_or_default(),
            })
        })
        .unwrap()
        .filter_map(|r| r.ok())
        .collect()
    }
    pub fn mark_extra_done(&self, id: i64, file: &str) -> Result<(), String> {
        let cur: String = self.conn.query_row("SELECT COALESCE(done_files,'[]') FROM extras WHERE id=?1", [id], |r| r.get(0)).map_err(|e| e.to_string())?;
        let mut v: Vec<String> = serde_json::from_str(&cur).unwrap_or_default();
        if !v.iter().any(|f| f == file) {
            v.push(file.to_string());
        }
        self.conn.execute("UPDATE extras SET done_files=?2 WHERE id=?1", params![id, serde_json::to_string(&v).unwrap()]).map_err(|e| e.to_string())?;
        Ok(())
    }
    pub fn move_extra_sheet(&self, course: &str, email: &str, new_sheet: &str) -> Result<(), String> {
        self.conn
            .execute("UPDATE extras SET sheet=?3 WHERE course_path=?1 AND lower(email)=lower(?2) AND written=0", params![course, email, new_sheet])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn sess(id: &str, week: u32) -> Session {
        Session {
            id: id.into(),
            course_path: "c.xlsx".into(),
            created_at: format!("2026-10-19T10:0{week}:00"),
            date: "2026-10-19".into(),
            week,
            subject: "نظام لينكس".into(),
            kind: "نظري".into(),
            sheets: vec!["A".into()],
            status: "active".into(),
            held_written: false,
        }
    }

    #[test]
    fn next_week_ignores_deleted() {
        let s = Store::memory();
        s.insert_session(&sess("1", 1)).unwrap();
        s.insert_session(&sess("2", 2)).unwrap();
        assert_eq!(s.max_week("c.xlsx", "نظام لينكس", "نظري"), 2);
        s.set_session_status("2", "deleted").unwrap();
        assert_eq!(s.max_week("c.xlsx", "نظام لينكس", "نظري"), 1);
        assert_eq!(s.max_week("c.xlsx", "نظام لينكس", "مختبر"), 0);
    }

    #[test]
    fn pending_counts_unwritten_work() {
        let s = Store::memory();
        s.insert_session(&sess("1", 1)).unwrap();
        assert_eq!(s.pending_count("c.xlsx"), 1); // علامة «عُقدت» لم تُكتب
        s.set_held_written("1", true).unwrap();
        assert_eq!(s.pending_count("c.xlsx"), 0);
        let id = s
            .insert_scan(&Scan { id: 0, session_id: "1".into(), raw: "x|y".into(), name_qr: "x".into(), email_qr: "y".into(), sheet: Some("A".into()), name_file: "x".into(), email_file: "y".into(), status: "normal".into(), scanned_at: "t".into(), cancelled: false, written: 0 })
            .unwrap();
        assert_eq!(s.pending_count("c.xlsx"), 1);
        s.set_scan_written(id, 1).unwrap();
        assert_eq!(s.pending_count("c.xlsx"), 0);
        s.cancel_scan(id).unwrap(); // أُلغي بعد كتابته: يحتاج عكسًا
        assert_eq!(s.pending_count("c.xlsx"), 1);
    }
}
