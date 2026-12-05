#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod app;
mod backup;
mod course;
mod excel;
mod grades;
mod matcher;
mod model;
mod normalize;
mod store;
mod sync;

use tauri::Manager;

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            // مجلد البيانات: Documents\حضور-QR
            let root = match std::env::var_os("ATTENDANCE_QR_HOME") {
                Some(p) => std::path::PathBuf::from(p), // للاختبار الآلي فقط
                None => app.path().document_dir().map_err(|e| e.to_string())?.join("حضور-QR"),
            };
            let state = app::AppState::new(root)?;
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app::app_info,
            app::list_courses,
            app::open_course,
            app::pick_course_file,
            app::default_settings,
            app::settings_from_file,
            app::reveal_path,
            app::get_pref,
            app::set_pref,
            app::create_course,
            app::import_responses,
            app::search_students,
            app::move_student,
            app::suggest_week,
            app::session_clash,
            app::list_sessions,
            app::reopen_session,
            app::rewrite_session,
            app::delete_all_sessions,
            app::list_students,
            app::paper_session,
            app::start_session,
            app::record_scan,
            app::confirm_other_section,
            app::add_unmatched,
            app::manual_add,
            app::issue_student,
            app::undo_last,
            app::session_state,
            app::delete_session,
            app::sync_now,
            app::end_session,
            app::backup_now,
            app::fetch_text,
            app::grades_status,
            app::create_grades_files,
            app::append_grade_students,
            app::grades_folder,
        ])
        .run(tauri::generate_context!())
        .expect("فشل تشغيل البرنامج");
}
