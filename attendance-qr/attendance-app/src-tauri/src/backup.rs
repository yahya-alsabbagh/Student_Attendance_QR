//! نسخ احتياطي لملف الكورس بعد كل جلسة، مع الاحتفاظ بآخر N نسخة.

use std::path::{Path, PathBuf};

pub const KEEP: usize = 30;

pub fn backup(file: &Path, dir: &Path) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let stem = file.file_stem().and_then(|s| s.to_str()).unwrap_or("course");
    let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
    let dest = dir.join(format!("{stem}_{stamp}.xlsx"));
    std::fs::copy(file, &dest).map_err(|e| format!("تعذّر النسخ الاحتياطي: {e}"))?;
    prune(dir, stem, KEEP);
    Ok(dest)
}

/// يحذف الأقدم ويبقي آخر `keep` نسخة لهذا الكورس فقط
fn prune(dir: &Path, stem: &str, keep: usize) {
    let prefix = format!("{stem}_");
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<PathBuf> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n.starts_with(&prefix) && n.ends_with(".xlsx")).unwrap_or(false))
        .collect();
    files.sort(); // الاسم فيه التاريخ والوقت، فالترتيب الأبجدي = الزمني
    if files.len() > keep {
        for old in &files[..files.len() - keep] {
            let _ = std::fs::remove_file(old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_only_latest() {
        let dir = std::env::temp_dir().join(format!("attq_bk_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..5 {
            std::fs::write(dir.join(format!("c_2026-01-0{i}_00-00-00.xlsx")), b"x").unwrap();
        }
        std::fs::write(dir.join("other_2026-01-01_00-00-00.xlsx"), b"x").unwrap();
        prune(&dir, "c", 2);
        let n = std::fs::read_dir(&dir).unwrap().count();
        assert_eq!(n, 3); // 2 من c + 1 من other
        let _ = std::fs::remove_dir_all(&dir);
    }
}
