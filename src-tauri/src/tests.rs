// ============================================================
// DeskFolder — Comprehensive Unit & Integration Tests
// ============================================================

#[cfg(test)]
mod tests {
    use crate::config::{load_and_migrate_file, save_atomic};
    use crate::launcher::{parse_arguments, resolve_working_dir, validate_target};
    use crate::models::{AppEntry, Folder, FoldersConfig};
    use crate::monitor::{
        calculate_clamped_bounds, compute_layout, LayoutDimensions, MonitorInfo, Rect,
    };
    use crate::shortcut::sanitize_name;
    use crate::{has_dashboard_arg, parse_open_folder_arg};
    use std::fs;
    use std::path::PathBuf;
    use uuid::Uuid;

    // ------------------------------------------------------------
    // 1. Command-Line Parsing Tests
    // ------------------------------------------------------------
    #[test]
    fn test_parse_open_folder_arg_standard() {
        let args = vec![
            "deskfolder.exe".to_string(),
            "--open-folder".to_string(),
            "folder-123".to_string(),
        ];
        assert_eq!(parse_open_folder_arg(&args), Some("folder-123".to_string()));
    }

    #[test]
    fn test_parse_open_folder_arg_equals() {
        let args = vec![
            "deskfolder.exe".to_string(),
            "--open-folder=\"folder-456\"".to_string(),
        ];
        assert_eq!(parse_open_folder_arg(&args), Some("folder-456".to_string()));
    }

    #[test]
    fn test_parse_open_folder_arg_none() {
        let args = vec!["deskfolder.exe".to_string()];
        assert_eq!(parse_open_folder_arg(&args), None);
    }

    #[test]
    fn test_has_dashboard_arg() {
        let args1 = vec!["deskfolder.exe".to_string(), "--dashboard".to_string()];
        assert!(has_dashboard_arg(&args1));

        let args2 = vec!["deskfolder.exe".to_string(), "-d".to_string()];
        assert!(has_dashboard_arg(&args2));

        let args3 = vec!["deskfolder.exe".to_string()];
        assert!(!has_dashboard_arg(&args3));
    }

    // ------------------------------------------------------------
    // 2. Shortcut Identity & Sanitization Tests
    // ------------------------------------------------------------
    #[test]
    fn test_sanitize_folder_names() {
        assert_eq!(sanitize_name("Normal Folder"), "Normal Folder");
        assert_eq!(sanitize_name("Dev/Tools: <C++ & Rust>*?"), "Dev Tools   C++ & Rust");
        assert_eq!(sanitize_name("   "), "Folder");
        assert_eq!(sanitize_name("COM1"), "COM1_");
    }

    // ------------------------------------------------------------
    // 3. Layout Dimensions & Sizing Tests
    // ------------------------------------------------------------
    #[test]
    fn test_compute_layout_scaling() {
        let l1 = compute_layout(0); // 1 slot (Add app tile)
        assert_eq!(l1.cols, 3);
        assert_eq!(l1.rows, 1);
        assert!(l1.width >= 360.0);

        let l3 = compute_layout(3); // 4 slots
        assert_eq!(l3.cols, 3);
        assert_eq!(l3.rows, 2);

        let l10 = compute_layout(10); // 11 slots
        assert_eq!(l10.cols, 4);
        assert_eq!(l10.rows, 3);

        let l25 = compute_layout(25); // 26 slots
        assert_eq!(l25.cols, 6);
        assert_eq!(l25.rows, 5);
    }

    #[test]
    fn test_chrono_timestamp_valid_rfc3339() {
        let ts = crate::state::chrono_timestamp();
        assert!(chrono::DateTime::parse_from_rfc3339(&ts).is_ok());
    }

    // ------------------------------------------------------------
    // 4. Multi-Monitor & High-DPI Clamping Tests
    // ------------------------------------------------------------
    #[test]
    fn test_monitor_clamping_primary_display() {
        let monitor = MonitorInfo {
            monitor_rect: Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            work_area: Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1040, // 40px taskbar at bottom
            },
            dpi_scale: 1.0,
        };

        let layout = LayoutDimensions {
            cols: 3,
            rows: 2,
            card_width: 284.0,
            card_height: 256.0,
            width: 324.0,
            height: 296.0,
        };

        // Cursor near center (opens below icon)
        let bounds_center = calculate_clamped_bounds(500, 500, layout, monitor);
        assert_eq!(bounds_center.x, 500 - 324 / 2);
        assert_eq!(bounds_center.y, 500 + 32);
        assert_eq!(bounds_center.width, 324);
        assert_eq!(bounds_center.height, 296);

        // Cursor at bottom-right corner (must clamp inside work area)
        let bounds_bottom_right = calculate_clamped_bounds(1915, 1030, layout, monitor);
        assert!(bounds_bottom_right.x + (bounds_bottom_right.width as i32) <= monitor.work_area.right);
        assert!(bounds_bottom_right.y + (bounds_bottom_right.height as i32) <= monitor.work_area.bottom);
        assert!(bounds_bottom_right.x >= monitor.work_area.left);
        assert!(bounds_bottom_right.y >= monitor.work_area.top);

        // Cursor at top-left corner (must clamp inside work area)
        let bounds_top_left = calculate_clamped_bounds(5, 5, layout, monitor);
        assert!(bounds_top_left.x >= monitor.work_area.left);
        assert!(bounds_top_left.y >= monitor.work_area.top);
    }

    #[test]
    fn test_monitor_clamping_secondary_negative_coords() {
        // Secondary monitor positioned to the LEFT of primary display: [-1920, 0] to [0, 1080]
        let monitor = MonitorInfo {
            monitor_rect: Rect {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1080,
            },
            work_area: Rect {
                left: -1920,
                top: 0,
                right: 0,
                bottom: 1040,
            },
            dpi_scale: 1.5, // 150% scaling
        };

        let layout = LayoutDimensions {
            cols: 3,
            rows: 2,
            card_width: 284.0,
            card_height: 256.0,
            width: 324.0,
            height: 296.0,
        };

        let bounds = calculate_clamped_bounds(-960, 400, layout, monitor);
        assert!(bounds.x >= monitor.work_area.left);
        assert!(bounds.x + (bounds.width as i32) <= monitor.work_area.right);
        assert!(bounds.y >= monitor.work_area.top);
        assert!(bounds.y + (bounds.height as i32) <= monitor.work_area.bottom);
    }

    // ------------------------------------------------------------
    // 5. Argument Parsing & Launcher Tests
    // ------------------------------------------------------------
    #[test]
    fn test_parse_arguments_tokens() {
        let args = parse_arguments(r#"--flag "quoted value" 'single quoted' -v"#);
        assert_eq!(
            args,
            vec![
                "--flag".to_string(),
                "quoted value".to_string(),
                "single quoted".to_string(),
                "-v".to_string()
            ]
        );
    }

    #[test]
    fn test_resolve_working_dir() {
        let target = PathBuf::from("C:/Program Files/DeskApp/app.exe");
        let parent = resolve_working_dir(&target, None);
        assert_eq!(parent, Some(PathBuf::from("C:/Program Files/DeskApp")));
    }

    #[test]
    fn test_validate_target_existence() {
        assert!(!validate_target("C:/non_existent_folder_xyz/fake.exe"));
    }

    // ------------------------------------------------------------
    // 6. Persistence, Recovery & Migration Tests
    // ------------------------------------------------------------
    #[test]
    fn test_persistence_atomic_and_backup() {
        let temp_dir = std::env::temp_dir().join(format!("deskfolder_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&temp_dir).unwrap();

        let cfg_path = temp_dir.join("folders.json");
        let bak_path = temp_dir.join("folders.json.bak");

        let mut cfg = FoldersConfig::default();
        let folder_id = "test-folder-1".to_string();
        cfg.folders.insert(
            folder_id.clone(),
            Folder {
                id: folder_id.clone(),
                name: "Work Tools".to_string(),
                apps: vec![AppEntry {
                    id: "app-1".to_string(),
                    name: "Editor".to_string(),
                    path: "C:/tools/editor.exe".to_string(),
                    arguments: Some("--new-window".to_string()),
                    working_dir: None,
                    icon: "icon:code".to_string(),
                    missing: false,
                    last_launched: None,
                }],
                created_at: "2026-08-14T00:00:00Z".to_string(),
                shortcut_path: None,
                shortcut_status: Some("ok".to_string()),
                icon_type: None,
                custom_icon_path: None,
                grid_preview: None,
                columns: None,
                layout: None,
                show_header: None,
                show_labels: None,
                show_on_tray: None,
                sort_by: None,
            },
        );

        // First save
        assert!(save_atomic(&cfg_path, &bak_path, &cfg).is_ok());
        assert!(cfg_path.exists());

        // Load back
        let loaded = load_and_migrate_file(&cfg_path).unwrap();
        assert_eq!(loaded.version, 2);
        assert_eq!(loaded.folders.len(), 1);
        assert_eq!(loaded.folders.get("test-folder-1").unwrap().name, "Work Tools");

        // Mutate and save again to verify backup creation
        let mut cfg2 = loaded.clone();
        cfg2.folders.get_mut("test-folder-1").unwrap().name = "Renamed Work Tools".to_string();
        assert!(save_atomic(&cfg_path, &bak_path, &cfg2).is_ok());
        assert!(bak_path.exists());

        // Backup should contain the previous state
        let bak_loaded = load_and_migrate_file(&bak_path).unwrap();
        assert_eq!(bak_loaded.folders.get("test-folder-1").unwrap().name, "Work Tools");

        // Clean up
        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_corrupt_recovery_fallback() {
        let temp_dir = std::env::temp_dir().join(format!("deskfolder_corrupt_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&temp_dir).unwrap();

        let cfg_path = temp_dir.join("folders.json");
        let bak_path = temp_dir.join("folders.json.bak");

        // Valid backup
        let mut cfg = FoldersConfig::default();
        cfg.folders.insert(
            "folder-rec".to_string(),
            Folder {
                id: "folder-rec".to_string(),
                name: "Recovered".to_string(),
                apps: vec![],
                created_at: "2026-08-14T00:00:00Z".to_string(),
                shortcut_path: None,
                shortcut_status: None,
                icon_type: None,
                custom_icon_path: None,
                grid_preview: None,
                columns: None,
                layout: None,
                show_header: None,
                show_labels: None,
                show_on_tray: None,
                sort_by: None,
            },
        );
        let valid_body = serde_json::to_string_pretty(&cfg).unwrap();
        fs::write(&bak_path, valid_body).unwrap();

        // Corrupted primary file
        fs::write(&cfg_path, "{ broken json ... !@#$").unwrap();

        // Attempting to parse primary fails
        assert!(load_and_migrate_file(&cfg_path).is_err());

        // Loading backup succeeds
        let recovered = load_and_migrate_file(&bak_path).unwrap();
        assert_eq!(recovered.folders.get("folder-rec").unwrap().name, "Recovered");

        let _ = fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_v1_to_v2_migration() {
        let temp_dir = std::env::temp_dir().join(format!("deskfolder_mig_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&temp_dir).unwrap();
        let v1_file = temp_dir.join("v1.json");

        let v1_json = r#"{
            "version": 1,
            "folders": {
                "f1": {
                    "id": "f1",
                    "name": "Legacy",
                    "apps": [
                        { "id": "a1", "name": "Notepad", "path": "notepad.exe", "icon": "" }
                    ],
                    "createdAt": "2026-01-01"
                }
            }
        }"#;

        fs::write(&v1_file, v1_json).unwrap();
        let migrated = load_and_migrate_file(&v1_file).unwrap();

        assert_eq!(migrated.version, 2);
        let app_entry = &migrated.folders.get("f1").unwrap().apps[0];
        assert_eq!(app_entry.icon, "icon:app");
        assert_eq!(app_entry.missing, false);

        let _ = fs::remove_dir_all(&temp_dir);
    }

    // ------------------------------------------------------------
    // 7. Name Collisions (User Desktop + Public Desktop, temp dirs only)
    // ------------------------------------------------------------
    #[test]
    fn test_shortcut_collision_foreign_on_user_desktop() {
        let base = std::env::temp_dir().join(format!("deskfolder_coll_user_{}", Uuid::new_v4()));
        let user_desk = base.join("user_desktop");
        let pub_desk = base.join("public_desktop");
        fs::create_dir_all(&user_desk).unwrap();
        fs::create_dir_all(&pub_desk).unwrap();

        // Foreign Chrome.lnk exists on user desktop (owner returns None).
        fs::write(user_desk.join("Chrome.lnk"), b"foreign").unwrap();

        let id = "12345678-aaaa-bbbb-cccc-ddddeeeeffff";
        let chosen = crate::shortcut::shortcut_path_for_folder_id_in_dirs(
            &user_desk,
            Some(&pub_desk),
            "Chrome",
            id,
            |_| None,
        );
        assert_eq!(chosen, user_desk.join("Chrome (12345678).lnk"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_shortcut_collision_same_id_reuses_base() {
        let base = std::env::temp_dir().join(format!("deskfolder_coll_reuse_{}", Uuid::new_v4()));
        let user_desk = base.join("user_desktop");
        let pub_desk = base.join("public_desktop");
        fs::create_dir_all(&user_desk).unwrap();
        fs::create_dir_all(&pub_desk).unwrap();

        fs::write(user_desk.join("Chrome.lnk"), b"ours").unwrap();

        let id = "12345678-aaaa-bbbb-cccc-ddddeeeeffff";
        let chosen = crate::shortcut::shortcut_path_for_folder_id_in_dirs(
            &user_desk,
            Some(&pub_desk),
            "Chrome",
            id,
            |_| Some(id.to_string()),
        );
        assert_eq!(chosen, user_desk.join("Chrome.lnk"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_shortcut_collision_other_folder_id() {
        let base = std::env::temp_dir().join(format!("deskfolder_coll_other_{}", Uuid::new_v4()));
        let user_desk = base.join("user_desktop");
        fs::create_dir_all(&user_desk).unwrap();
        fs::write(user_desk.join("Tools.lnk"), b"other-folder").unwrap();

        let chosen = crate::shortcut::shortcut_path_for_folder_id_in_dirs(
            &user_desk,
            None,
            "Tools",
            "abcdef01-0000-0000-0000-000000000000",
            |_| Some("99999999-0000-0000-0000-000000000000".to_string()),
        );
        assert_eq!(chosen, user_desk.join("Tools (abcdef01).lnk"));

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn test_shortcut_collision_public_desktop_forces_suffix() {
        let base = std::env::temp_dir().join(format!("deskfolder_coll_pub_{}", Uuid::new_v4()));
        let user_desk = base.join("user_desktop");
        let pub_desk = base.join("public_desktop");
        fs::create_dir_all(&user_desk).unwrap();
        fs::create_dir_all(&pub_desk).unwrap();

        // Same-named shortcut exists on Public Desktop.
        fs::write(pub_desk.join("Chrome.lnk"), b"public-chrome").unwrap();

        let id = "deadbeef-1111-2222-3333-444455556666";
        let chosen = crate::shortcut::shortcut_path_for_folder_id_in_dirs(
            &user_desk,
            Some(&pub_desk),
            "Chrome",
            id,
            |_| None,
        );
        assert_eq!(chosen, user_desk.join("Chrome (deadbeef).lnk"));

        let _ = fs::remove_dir_all(&base);
    }

    // ------------------------------------------------------------
    // 8. Hook Name Matching Tests (actual stem, hidden/visible ext, Public Desktop)
    // ------------------------------------------------------------
    #[test]
    fn test_hook_matches_actual_shortcut_stem_not_folder_name() {
        let mut cfg = FoldersConfig::default();
        cfg.folders.insert(
            "12345678-aaaa".to_string(),
            Folder {
                id: "12345678-aaaa".to_string(),
                name: "Chrome".to_string(),
                apps: vec![],
                created_at: "2026-01-01T00:00:00Z".to_string(),
                shortcut_path: Some(r"C:\Users\Test\Desktop\Chrome (12345678).lnk".to_string()),
                shortcut_status: Some("ok".to_string()),
                icon_type: None,
                custom_icon_path: None,
                grid_preview: None,
                columns: None,
                layout: None,
                show_header: None,
                show_labels: None,
                show_on_tray: None,
                sort_by: None,
            },
        );
        // Folder without a shortcut path must not hijack anything by display name.
        cfg.folders.insert(
            "no-shortcut".to_string(),
            Folder {
                id: "no-shortcut".to_string(),
                name: "Firefox".to_string(),
                apps: vec![],
                created_at: "2026-01-01T00:00:00Z".to_string(),
                shortcut_path: None,
                shortcut_status: Some("missing".to_string()),
                icon_type: None,
                custom_icon_path: None,
                grid_preview: None,
                columns: None,
                layout: None,
                show_header: None,
                show_labels: None,
                show_on_tray: None,
                sort_by: None,
            },
        );

        let entries = crate::hook::build_hook_entries(&cfg, |_| false);
        assert_eq!(entries.len(), 1);

        // Must NOT match foreign real Chrome icon!
        assert!(crate::hook::match_accessible_label(&entries, "Chrome").is_none());
        assert!(crate::hook::match_accessible_label(&entries, "Chrome.lnk").is_none());
        assert!(crate::hook::match_accessible_label(&entries, "Firefox").is_none());

        // Must match actual shortcut stem with hidden AND visible .lnk extensions (case-insensitive).
        assert_eq!(
            crate::hook::match_accessible_label(&entries, "Chrome (12345678)").map(|e| e.id.as_str()),
            Some("12345678-aaaa")
        );
        assert_eq!(
            crate::hook::match_accessible_label(&entries, "chrome (12345678).LNK").map(|e| e.id.as_str()),
            Some("12345678-aaaa")
        );
    }

    #[test]
    fn test_hook_skips_public_desktop_ambiguous_entry() {
        let mut cfg = FoldersConfig::default();
        cfg.folders.insert(
            "f1".to_string(),
            Folder {
                id: "f1".to_string(),
                name: "Chrome".to_string(),
                apps: vec![],
                created_at: "2026-01-01T00:00:00Z".to_string(),
                shortcut_path: Some(r"C:\Users\Test\Desktop\Chrome.lnk".to_string()),
                shortcut_status: Some("ok".to_string()),
                icon_type: None,
                custom_icon_path: None,
                grid_preview: None,
                columns: None,
                layout: None,
                show_header: None,
                show_labels: None,
                show_on_tray: None,
                sort_by: None,
            },
        );

        let entries = crate::hook::build_hook_entries(&cfg, |stem| stem == "chrome");
        assert_eq!(entries.len(), 1);
        assert!(entries[0].ambiguous_with_public);
        assert!(crate::hook::match_accessible_label(&entries, "Chrome").is_none());
        assert!(crate::hook::match_accessible_label(&entries, "Chrome.lnk").is_none());
    }

    // ------------------------------------------------------------
    // 9. Safe Delete Tests (temp dirs only)
    // ------------------------------------------------------------
    #[test]
    fn test_safe_delete_refuses_outside_non_lnk_foreign_and_wrong_id() {
        let base = std::env::temp_dir().join(format!("deskfolder_safedel_{}", Uuid::new_v4()));
        let desk = base.join("desktop");
        let outside = base.join("outside");
        fs::create_dir_all(&desk).unwrap();
        fs::create_dir_all(&outside).unwrap();

        let outside_lnk = outside.join("Work.lnk");
        fs::write(&outside_lnk, b"outside").unwrap();
        assert!(crate::shortcut::safe_delete_lnk_in_dir(
            &desk,
            &outside_lnk,
            Some("id-1"),
            |_| true,
            |_| Some("id-1".to_string()),
        )
        .is_err());
        assert!(outside_lnk.exists());

        let non_lnk = desk.join("notes.txt");
        fs::write(&non_lnk, b"txt").unwrap();
        assert!(crate::shortcut::safe_delete_lnk_in_dir(
            &desk,
            &non_lnk,
            Some("id-1"),
            |_| true,
            |_| Some("id-1".to_string()),
        )
        .is_err());
        assert!(non_lnk.exists());

        let foreign_lnk = desk.join("Chrome.lnk");
        fs::write(&foreign_lnk, b"foreign").unwrap();
        assert!(crate::shortcut::safe_delete_lnk_in_dir(
            &desk,
            &foreign_lnk,
            Some("id-1"),
            |_| false,
            |_| None,
        )
        .is_err());
        assert!(foreign_lnk.exists());

        let other_id_lnk = desk.join("Other.lnk");
        fs::write(&other_id_lnk, b"other").unwrap();
        assert!(crate::shortcut::safe_delete_lnk_in_dir(
            &desk,
            &other_id_lnk,
            Some("id-1"),
            |_| true,
            |_| Some("id-2".to_string()),
        )
        .is_err());
        assert!(other_id_lnk.exists());

        // Matching owned shortcut IS deleted.
        let own_lnk = desk.join("Mine.lnk");
        fs::write(&own_lnk, b"mine").unwrap();
        assert!(crate::shortcut::safe_delete_lnk_in_dir(
            &desk,
            &own_lnk,
            Some("id-1"),
            |_| true,
            |_| Some("id-1".to_string()),
        )
        .is_ok());
        assert!(!own_lnk.exists());

        // Matching legacy DeskFolder_<id>.lnk IS deleted.
        let legacy_lnk = desk.join("DeskFolder_id-1.lnk");
        fs::write(&legacy_lnk, b"legacy").unwrap();
        assert!(crate::shortcut::safe_delete_lnk_in_dir(
            &desk,
            &legacy_lnk,
            Some("id-1"),
            |_| false,
            |_| None,
        )
        .is_ok());
        assert!(!legacy_lnk.exists());

        let _ = fs::remove_dir_all(&base);
    }

    // ------------------------------------------------------------
    // 10. Icon Cache Retention Tests
    // ------------------------------------------------------------
    #[test]
    fn test_prune_icon_cache_never_deletes_protected_icons() {
        let dir = std::env::temp_dir().join(format!("deskfolder_iconprune_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();

        let protected_file = dir.join("folder_active_12345678.ico");
        fs::write(&protected_file, b"ico").unwrap();
        // Ensure protected file is the oldest by sleeping briefly before creating others.
        std::thread::sleep(std::time::Duration::from_millis(25));
        let p1 = dir.join("icon_old1.png");
        fs::write(&p1, b"1").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(25));
        let p2 = dir.join("icon_old2.png");
        fs::write(&p2, b"2").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(25));
        let p3 = dir.join("icon_new.png");
        fs::write(&p3, b"3").unwrap();

        let mut protected = std::collections::HashSet::new();
        protected.insert("folder_active_12345678.ico".to_string());

        let removed = crate::icons::prune_icon_cache_in_dir(&dir, 2, &protected);
        assert_eq!(removed, 2);
        // Protected .ico survived even though it was oldest!
        assert!(protected_file.exists());
        assert!(!p1.exists());
        assert!(!p2.exists());
        assert!(p3.exists());

        // Even when max_files == 0, protected files are NEVER deleted.
        let removed2 = crate::icons::prune_icon_cache_in_dir(&dir, 0, &protected);
        assert_eq!(removed2, 1); // removes p3 only
        assert!(protected_file.exists());
        assert!(!p3.exists());

        let _ = fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------
    // 11. Self-Target Guard, Corrupt Preservation, Debounce & Background Arg Tests
    // ------------------------------------------------------------
    #[test]
    fn test_self_target_guard_allows_real_chrome_lnk() {
        assert!(!crate::shortcut::is_deskfolder_target_or_args(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "--profile-directory=Default"
        ));
        assert!(crate::shortcut::is_deskfolder_target_or_args(
            r"C:\Users\Test\AppData\Local\Programs\DeskFolder\deskfolder.exe",
            ""
        ));
        assert!(crate::shortcut::is_deskfolder_target_or_args(
            r"C:\Windows\System32\cmd.exe",
            r#"--open-folder "12345678""#
        ));
        assert!(!crate::state::is_deskfolder_self_target(
            r"C:\Users\Public\Desktop\Chrome.lnk",
            None,
            &["chrome-group-id".to_string()]
        ));
        assert!(crate::state::is_deskfolder_self_target(
            r"C:\Apps\DeskFolder.exe",
            None,
            &[]
        ));
    }

    #[test]
    fn test_corrupt_both_config_and_backup_are_preserved() {
        let dir = std::env::temp_dir().join(format!("deskfolder_bothcorrupt_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let cfg_path = dir.join("folders.json");
        let bak_path = dir.join("folders.json.bak");
        fs::write(&cfg_path, "{corrupt primary").unwrap();
        fs::write(&bak_path, "{corrupt backup").unwrap();

        let (cfg, warning) = crate::config::load_with_notice_in_paths(&cfg_path, &bak_path);
        assert!(cfg.folders.is_empty());
        let warn_msg = warning.expect("must warn user when both files are corrupt");
        assert!(warn_msg.contains("preserved"));

        let names: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        assert!(names.iter().any(|n| n.starts_with("folders.json.corrupt.")));
        assert!(names.iter().any(|n| n.starts_with("folders.json.bak.corrupt.")));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_replace_file_safe_keeps_dest_on_missing_src() {
        let dir = std::env::temp_dir().join(format!("deskfolder_replace_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let dest = dir.join("folders.json");
        let missing_src = dir.join("does_not_exist.tmp");
        fs::write(&dest, "original-data").unwrap();

        assert!(crate::config::replace_file_safe(&missing_src, &dest).is_err());
        assert_eq!(fs::read_to_string(&dest).unwrap(), "original-data");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_debounce_open_window() {
        let now = std::time::Instant::now();
        let window = std::time::Duration::from_millis(450);
        assert!(!crate::state::should_debounce_open(None, now, window));
        assert!(crate::state::should_debounce_open(
            Some(now),
            now + std::time::Duration::from_millis(100),
            window
        ));
        assert!(!crate::state::should_debounce_open(
            Some(now),
            now + std::time::Duration::from_millis(500),
            window
        ));
    }

    #[test]
    fn test_has_background_arg() {
        assert!(crate::has_background_arg(&[
            "deskfolder.exe".to_string(),
            "--background".to_string()
        ]));
        assert!(!crate::has_background_arg(&["deskfolder.exe".to_string()]));
    }
}
