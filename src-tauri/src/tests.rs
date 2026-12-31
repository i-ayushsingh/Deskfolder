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
    // 3. Layout Dimensions & Sizing Tests (Shared Quiet Fluent Contract)
    // ------------------------------------------------------------
    #[test]
    fn test_compute_layout_scaling() {
        let l0 = compute_layout(0);
        assert_eq!(l0.rows, 0);
        assert_eq!(l0.card_width, crate::monitor::EMPTY_CARD_W);
        assert!(!l0.search_visible);

        // Small folders collapse trailing empty columns
        let l1 = compute_layout(1);
        assert_eq!(l1.cols, 1);
        assert_eq!(l1.rows, 1);
        assert_eq!(l1.card_width, crate::monitor::MIN_CARD_W);

        let l3 = compute_layout(3);
        assert_eq!(l3.cols, 3);
        assert_eq!(l3.rows, 1);

        let l4 = compute_layout(4);
        assert_eq!(l4.cols, 4);
        assert_eq!(l4.rows, 1);

        let l8 = compute_layout(8);
        assert_eq!(l8.cols, 4);
        assert_eq!(l8.rows, 2);
        assert!(!l8.search_visible);

        // 9+ apps automatically allocate search bar
        let l9 = compute_layout(9);
        assert_eq!(l9.cols, 4);
        assert_eq!(l9.rows, 3);
        assert!(l9.search_visible);

        // Header hidden and labels hidden meaningfully shrink height
        let with_chrome = crate::monitor::compute_layout_for_options(crate::monitor::LayoutOptions {
            app_count: 8,
            configured_columns: 4,
            show_header: true,
            show_labels: true,
            ..Default::default()
        });
        let compact = crate::monitor::compute_layout_for_options(crate::monitor::LayoutOptions {
            app_count: 8,
            configured_columns: 4,
            show_header: false,
            show_labels: false,
            ..Default::default()
        });
        assert!(compact.card_height < with_chrome.card_height);

        // Oversized folder clamps height and sets scrollable=true
        let oversized = crate::monitor::compute_layout_for_options(crate::monitor::LayoutOptions {
            app_count: 40,
            configured_columns: 4,
            max_height_logical: Some(420.0),
            max_width_logical: Some(800.0),
            ..Default::default()
        });
        assert!(oversized.scrollable);
        assert!(oversized.height <= 420.0);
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
            card_width: 264.0,
            card_height: 210.0,
            width: 288.0,
            height: 234.0,
            shadow_pad: 12.0,
            max_grid_height: 360.0,
            scrollable: false,
            search_visible: false,
        };

        // Cursor near center (opens below icon without overlapping synthetic icon box)
        let bounds_center = calculate_clamped_bounds(500, 500, layout, monitor);
        assert!(bounds_center.y > 500);
        assert_eq!(bounds_center.width, 288);
        assert_eq!(bounds_center.height, 234);

        // Cursor at bottom-right corner (must clamp visible card inside work area)
        let bounds_bottom_right = calculate_clamped_bounds(1915, 1030, layout, monitor);
        assert!(bounds_bottom_right.x + (bounds_bottom_right.width as i32) - 12 <= monitor.work_area.right);
        assert!(bounds_bottom_right.y + (bounds_bottom_right.height as i32) - 12 <= monitor.work_area.bottom);
        assert!(bounds_bottom_right.x + 12 >= monitor.work_area.left);
        assert!(bounds_bottom_right.y + 12 >= monitor.work_area.top);

        // Cursor at top-left corner (must clamp visible card inside work area)
        let bounds_top_left = calculate_clamped_bounds(5, 5, layout, monitor);
        assert!(bounds_top_left.x + 12 >= monitor.work_area.left);
        assert!(bounds_top_left.y + 12 >= monitor.work_area.top);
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
            card_width: 264.0,
            card_height: 210.0,
            width: 288.0,
            height: 234.0,
            shadow_pad: 12.0,
            max_grid_height: 360.0,
            scrollable: false,
            search_visible: false,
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

    // ------------------------------------------------------------
    // 12. Application Discovery Quality & Categorization Tests
    // ------------------------------------------------------------
    #[test]
    fn test_scanner_path_dedup_normalization() {
        let a = crate::system::normalize_dedup_path(r"C:\Program Files\Microsoft Office\Root\Office16\EXCEL.EXE");
        let b = crate::system::normalize_dedup_path("c:/program files/microsoft office/root/office16/excel.exe ");
        assert_eq!(a, b);
    }

    #[test]
    fn test_scanner_excludes_promo_uninstaller_and_background_hosts() {
        assert!(crate::system::is_excluded_target(
            r"C:\Program Files (x86)\Online Services\Adobe\WizDemo.exe"
        ));
        assert!(crate::system::is_excluded_target(
            r"C:\Program Files\WindowsApps\msteams\ms-teamsupdate.exe"
        ));
        assert!(crate::system::is_excluded_target(
            r"C:\Program Files\WindowsApps\PAD.BrowserNativeMessageHost.exe"
        ));
        assert!(crate::system::is_excluded_target(r"C:\App\unins000.exe"));
        assert!(crate::system::is_junk_shortcut("adobe offers"));
        assert!(!crate::system::is_junk_shortcut("devtools"));
        assert!(!crate::system::is_excluded_target(
            r"C:\Users\Test\AppData\Local\Programs\Microsoft VS Code\Code.exe"
        ));
    }

    #[test]
    fn test_scanner_categorizes_system_utilities_and_preserves_everyday_apps() {
        assert_eq!(
            crate::system::classify_entry_category(
                "Application Verifier (X64)",
                Some(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Windows Kits\Application Verifier.lnk"),
                r"C:\Windows\System32\appverif.exe"
            ),
            "system"
        );
        assert_eq!(
            crate::system::classify_entry_category(
                "Event Viewer",
                Some(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Administrative Tools\Event Viewer.lnk"),
                r"C:\Windows\System32\eventvwr.msc"
            ),
            "system"
        );
        assert_eq!(
            crate::system::classify_entry_category(
                "Visual Studio Installer",
                None,
                r"C:\Program Files (x86)\Microsoft Visual Studio\Installer\vs_installer.exe"
            ),
            "system"
        );
        // Everyday System32 apps stay in primary "app" category
        assert_eq!(
            crate::system::classify_entry_category(
                "Notepad",
                None,
                r"C:\Windows\System32\notepad.exe"
            ),
            "app"
        );
    }

    #[test]
    fn test_scanner_demotes_32bit_and_syswow64_duplicates() {
        use crate::system::{demote_architecture_duplicates, InstalledAppEntry};
        let mut entries = vec![
            InstalledAppEntry {
                name: "Application Verifier (X64)".to_string(),
                path: r"C:\Windows\System32\appverif.exe".to_string(),
                icon: None,
                category: Some("app".to_string()),
            },
            InstalledAppEntry {
                name: "Application Verifier (WOW)".to_string(),
                path: r"C:\Windows\SysWOW64\appverif.exe".to_string(),
                icon: None,
                category: Some("app".to_string()),
            },
            InstalledAppEntry {
                name: "Windows PowerShell 5.1".to_string(),
                path: r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe".to_string(),
                icon: None,
                category: Some("app".to_string()),
            },
            InstalledAppEntry {
                name: "Windows PowerShell 5.1 (x86)".to_string(),
                path: r"C:\Windows\SysWOW64\WindowsPowerShell\v1.0\powershell.exe".to_string(),
                icon: None,
                category: Some("app".to_string()),
            },
        ];

        demote_architecture_duplicates(&mut entries);
        assert_eq!(entries[0].category.as_deref(), Some("app"));
        assert_eq!(entries[1].category.as_deref(), Some("system"));
        assert_eq!(entries[2].category.as_deref(), Some("app"));
        assert_eq!(entries[3].category.as_deref(), Some("system"));
    }

    #[test]
    fn test_humanize_exe_stem_and_pe_sanitize() {
        assert_eq!(crate::system::humanize_exe_stem("SnippingTool"), "Snipping Tool");
        assert_eq!(crate::system::humanize_exe_stem("PowerShell"), "PowerShell");
        assert_eq!(
            crate::system::sanitize_pe_description("Microsoft Word Application"),
            Some("Microsoft Word".to_string())
        );
        assert_eq!(crate::system::sanitize_pe_description("foo.exe"), None);

        #[cfg(windows)]
        {
            let explorer = std::path::Path::new(r"C:\Windows\explorer.exe");
            if explorer.is_file() {
                let desc = crate::system::read_pe_friendly_name(explorer);
                assert!(desc.is_some(), "expected PE FileDescription on explorer.exe");
            }
        }
    }

    // ------------------------------------------------------------
    // 13. Master Prompt 2: Placement, Multi-Res ICO & Launcher Tests
    // ------------------------------------------------------------
    #[test]
    fn test_placement_prefers_below_above_right_left_and_avoids_overlap() {
        use crate::monitor::{calculate_placement_for_rect, PlacementDirection};

        let monitor = MonitorInfo {
            monitor_rect: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
            work_area: Rect { left: 0, top: 0, right: 1920, bottom: 1032 },
            dpi_scale: 1.0,
        };
        let layout = compute_layout(4);

        // Icon near top-left: fits BELOW without overlapping
        let icon_top = Rect { left: 40, top: 40, right: 116, bottom: 136 };
        let res_below = calculate_placement_for_rect(icon_top, layout, monitor);
        assert_eq!(res_below.direction, PlacementDirection::Below);
        assert!(res_below.bounds.y >= icon_top.bottom);

        // Icon near bottom edge: BELOW overflows, chooses ABOVE
        let icon_bottom = Rect { left: 500, top: 900, right: 576, bottom: 996 };
        let res_above = calculate_placement_for_rect(icon_bottom, layout, monitor);
        assert_eq!(res_above.direction, PlacementDirection::Above);
        assert!(res_above.bounds.y + res_above.bounds.height as i32 <= icon_bottom.top);

        // Short monitor where vertical space above & below cannot fit, left side icon -> RIGHT
        let short_mon = MonitorInfo {
            monitor_rect: Rect { left: 0, top: 0, right: 1280, bottom: 320 },
            work_area: Rect { left: 0, top: 0, right: 1280, bottom: 320 },
            dpi_scale: 1.0,
        };
        let tall_layout = compute_layout(8);
        let icon_left = Rect { left: 20, top: 100, right: 96, bottom: 200 };
        let res_right = calculate_placement_for_rect(icon_left, tall_layout, short_mon);
        assert_eq!(res_right.direction, PlacementDirection::Right);
        assert!(res_right.bounds.x >= icon_left.right);

        // Same short monitor, right side icon -> LEFT
        let icon_right = Rect { left: 1180, top: 100, right: 1256, bottom: 200 };
        let res_left = calculate_placement_for_rect(icon_right, tall_layout, short_mon);
        assert_eq!(res_left.direction, PlacementDirection::Left);
        assert!(res_left.bounds.x + res_left.bounds.width as i32 <= icon_right.left);
    }

    #[test]
    fn test_placement_all_taskbar_positions_and_dpi_scales() {
        use crate::monitor::calculate_placement_for_rect;
        let layout = compute_layout(6);

        let work_areas = [
            Rect { left: 0, top: 0, right: 1920, bottom: 1032 },   // bottom taskbar
            Rect { left: 0, top: 48, right: 1920, bottom: 1080 },  // top taskbar
            Rect { left: 64, top: 0, right: 1920, bottom: 1080 },  // left taskbar
            Rect { left: 0, top: 0, right: 1856, bottom: 1080 },   // right taskbar
        ];

        for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
            for wa in work_areas {
                let mon = MonitorInfo {
                    monitor_rect: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
                    work_area: wa,
                    dpi_scale: scale,
                };
                let icon = Rect { left: wa.left + 8, top: wa.top + 8, right: wa.left + 84, bottom: wa.top + 104 };
                let res = calculate_placement_for_rect(icon, layout, mon);
                let shadow = crate::monitor::logical_to_physical(layout.shadow_pad, scale);
                assert!(res.bounds.x + shadow >= wa.left);
                assert!(res.bounds.y + shadow >= wa.top);
                assert!(res.bounds.x + res.bounds.width as i32 - shadow <= wa.right);
                assert!(res.bounds.y + res.bounds.height as i32 - shadow <= wa.bottom);
            }
        }
    }

    #[test]
    fn test_multi_res_composite_ico_structure_and_aspect_ratio() {
        use crate::icons::{
            encode_multi_res_ico, fit_icon_preserve_aspect, render_folder_composite_frame,
            ICO_SIZES,
        };

        // Non-square source (200x100) must preserve 2:1 aspect ratio inside 64x64 slot
        let wide = image::RgbaImage::from_pixel(200, 100, image::Rgba([0, 120, 212, 255]));
        let fitted = fit_icon_preserve_aspect(&wide, 64, 64);
        assert_eq!(fitted.width(), 64);
        assert_eq!(fitted.height(), 32);

        // Render empty, 1-app, 2-app, 4-app, and 3x3 frames and verify outer transparency
        let sample_icon = Some(image::RgbaImage::from_pixel(64, 64, image::Rgba([76, 194, 255, 255])));
        for count in [0usize, 1, 2, 3, 4, 6] {
            let apps: Vec<Option<image::RgbaImage>> = (0..count).map(|_| sample_icon.clone()).collect();
            let frame256 = render_folder_composite_frame(256, &apps, count > 4);
            assert_eq!(frame256.dimensions(), (256, 256));
            // Outer top-right corner must remain transparent canvas
            assert_eq!(frame256.get_pixel(255, 0)[3], 0);
            // Center of folder body must be opaque
            assert!(frame256.get_pixel(128, 140)[3] > 200);
        }

        // Encode full 7-size multi-resolution .ico and parse ICONDIR header
        let apps = vec![sample_icon.clone(), sample_icon.clone(), None, sample_icon];
        let frames: Vec<image::RgbaImage> = ICO_SIZES
            .iter()
            .map(|&sz| render_folder_composite_frame(sz, &apps, false))
            .collect();
        let ico_bytes = encode_multi_res_ico(&frames).expect("ico encode succeeds");
        assert!(ico_bytes.len() > 1000);
        assert_eq!(u16::from_le_bytes([ico_bytes[0], ico_bytes[1]]), 0); // reserved
        assert_eq!(u16::from_le_bytes([ico_bytes[2], ico_bytes[3]]), 1); // type=icon
        assert_eq!(u16::from_le_bytes([ico_bytes[4], ico_bytes[5]]), 7); // 7 frames

        let expected_dims: [u8; 7] = [16, 24, 32, 48, 64, 128, 0]; // 0 = 256px in ICO spec
        for (i, &exp) in expected_dims.iter().enumerate() {
            let entry_off = 6 + i * 16;
            assert_eq!(ico_bytes[entry_off], exp);
            assert_eq!(ico_bytes[entry_off + 1], exp);
        }
    }

    #[test]
    fn test_launcher_arg_merge_and_checked_working_dir() {
        let merged = crate::launcher::merge_shortcut_arguments(
            Some(r#"--profile-directory="Profile 1""#),
            "--incognito --disable-gpu",
        );
        assert_eq!(
            merged,
            vec![
                "--profile-directory=Profile 1".to_string(),
                "--incognito".to_string(),
                "--disable-gpu".to_string(),
            ]
        );

        let target = std::path::Path::new(r"C:\Windows\notepad.exe");
        assert!(crate::launcher::resolve_working_dir_checked(
            target,
            Some(r"C:\non_existent_dir_deskfolder_xyz")
        )
        .is_err());

        assert!(crate::launcher::is_http_url("https://example.com"));
        assert!(!crate::launcher::is_http_url("file:///C:/Windows/notepad.exe"));
    }

    // ------------------------------------------------------------
    // 14. Master Prompt 2.1: Geometry Parity, Name Resolution & Matrix Tests
    // ------------------------------------------------------------
    fn parse_ts_const(ts: &str, name: &str) -> f64 {
        let needle = format!("export const {} = ", name);
        let start = ts
            .find(&needle)
            .unwrap_or_else(|| panic!("Missing TS constant {}", name))
            + needle.len();
        let rest = &ts[start..];
        let end = rest
            .find(';')
            .unwrap_or_else(|| panic!("Missing semicolon for TS constant {}", name));
        rest[..end]
            .trim()
            .parse::<f64>()
            .unwrap_or_else(|e| panic!("Invalid number for {}: {}", name, e))
    }

    #[test]
    fn test_rust_ts_geometry_parity() {
        let ts_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("src")
            .join("lib")
            .join("popoverPreview.ts");
        let ts = fs::read_to_string(&ts_path).expect("read popoverPreview.ts");

        assert_eq!(parse_ts_const(&ts, "POPOVER_SURFACE_PAD_X"), crate::monitor::SURFACE_PAD_X);
        assert_eq!(parse_ts_const(&ts, "POPOVER_SURFACE_PAD_Y"), crate::monitor::SURFACE_PAD_Y);
        assert_eq!(parse_ts_const(&ts, "POPOVER_TILE_WIDTH"), crate::monitor::CELL_W);
        assert_eq!(parse_ts_const(&ts, "POPOVER_TILE_GAP"), crate::monitor::GRID_GAP_X);
        assert_eq!(crate::monitor::GRID_GAP_X, crate::monitor::GRID_GAP_Y);
        assert_eq!(parse_ts_const(&ts, "POPOVER_MIN_CARD_WIDTH"), crate::monitor::MIN_CARD_W);
        assert_eq!(parse_ts_const(&ts, "POPOVER_EMPTY_CARD_WIDTH"), crate::monitor::EMPTY_CARD_W);
        assert_eq!(parse_ts_const(&ts, "POPOVER_SHADOW_PAD"), crate::monitor::SHADOW_PAD);
        assert_eq!(
            parse_ts_const(&ts, "POPOVER_SEARCH_AUTO_THRESHOLD") as usize,
            crate::monitor::SEARCH_AUTO_THRESHOLD
        );
        assert!(ts.contains(&format!(
            "return showLabels ? {} : {};",
            crate::monitor::CELL_H_WITH_LABEL as i32,
            crate::monitor::CELL_H_NO_LABEL as i32
        )));
    }

    #[test]
    fn test_resolve_display_name_for_real_apps() {
        assert_eq!(
            crate::system::resolve_display_name_for_path(r"C:\Apps\My Custom Tool.lnk"),
            Some("My Custom Tool".to_string())
        );
        assert_eq!(
            crate::system::resolve_display_name_for_path(r"C:\Apps\GitHub Docs.url"),
            Some("GitHub Docs".to_string())
        );

        #[cfg(windows)]
        {
            let checks = [
                (r"C:\Program Files (x86)\Microsoft\Copilot\Application\copilotapp.exe", "Copilot"),
                (r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", "Microsoft Edge"),
                (r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe", "Brave Browser"),
            ];
            for (path, expected) in checks {
                if std::path::Path::new(path).is_file() {
                    let resolved = crate::system::resolve_display_name_for_path(path);
                    assert_eq!(resolved.as_deref(), Some(expected), "path={}", path);
                }
            }
        }
    }

    #[test]
    fn test_grid_sizing_matrix_0_to_55_apps() {
        use crate::monitor::{compute_layout_for_options, LayoutOptions};

        let counts = [0usize, 1, 2, 3, 4, 5, 8, 9, 12, 30, 50, 55];
        for cfg_cols in [3usize, 4, 5, 6] {
            for &count in &counts {
                for show_header in [true, false] {
                    for show_labels in [true, false] {
                        for edit_mode in [false, true] {
                            let l = compute_layout_for_options(LayoutOptions {
                                app_count: count,
                                configured_columns: cfg_cols,
                                show_header,
                                show_labels,
                                search_visible: false,
                                edit_mode,
                                max_height_logical: Some(720.0),
                                max_width_logical: Some(1280.0),
                            });
                            assert!(l.width <= 1280.0);
                            assert!(l.height <= 720.0);
                            if count == 0 {
                                assert_eq!(l.rows, 0);
                            } else {
                                let expected_cols = count.min(cfg_cols);
                                let expected_rows = (count + expected_cols - 1) / expected_cols;
                                assert_eq!(l.cols, expected_cols);
                                assert_eq!(l.rows, expected_rows);
                                assert_eq!(l.search_visible, count >= 9);
                            }
                            let cell_h = if show_labels {
                                crate::monitor::CELL_H_WITH_LABEL
                            } else {
                                crate::monitor::CELL_H_NO_LABEL
                            };
                            let full_grid_h = if count == 0 {
                                0.0
                            } else {
                                (l.rows as f64) * cell_h
                                    + ((l.rows.saturating_sub(1)) as f64) * crate::monitor::GRID_GAP_Y
                            };
                            if full_grid_h > l.max_grid_height + 0.5 {
                                assert!(l.scrollable, "expected scroll for count={} cols={} labels={}", count, cfg_cols, show_labels);
                            } else {
                                assert!(!l.scrollable, "unexpected scroll for count={} cols={} labels={}", count, cfg_cols, show_labels);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn test_shortcut_icon_revision_update_on_app_change() {
        let make_app = |id: &str| AppEntry {
            id: id.to_string(),
            name: id.to_string(),
            path: format!(r"C:\Apps\{}.exe", id),
            arguments: None,
            working_dir: None,
            icon: "icon:app".to_string(),
            missing: false,
            last_launched: None,
        };
        let base = Folder {
            id: "rev-test".to_string(),
            name: "Tools".to_string(),
            apps: vec![make_app("a"), make_app("b")],
            created_at: "2026-01-01T00:00:00Z".to_string(),
            shortcut_path: None,
            shortcut_status: None,
            icon_type: None,
            custom_icon_path: None,
            grid_preview: Some("2x2".to_string()),
            columns: Some(4),
            layout: Some("Default".to_string()),
            show_header: Some(true),
            show_labels: Some(true),
            show_on_tray: Some(false),
            sort_by: None,
        };

        let f_base = crate::icons::folder_icon_filename(&base);
        let mut with_added = base.clone();
        with_added.apps.push(make_app("c"));
        let mut reordered = base.clone();
        reordered.apps.reverse();
        let mut as_3x3 = base.clone();
        as_3x3.grid_preview = Some("3x3".to_string());

        assert_ne!(f_base, crate::icons::folder_icon_filename(&with_added));
        assert_ne!(f_base, crate::icons::folder_icon_filename(&reordered));
        assert_ne!(f_base, crate::icons::folder_icon_filename(&as_3x3));
    }

    // ------------------------------------------------------------
    // 15. Master Prompt 3: Lifecycle Generation & Stale Callback Guards
    // ------------------------------------------------------------
    #[test]
    fn test_overlay_lifecycle_generation_guards() {
        use crate::state::{should_apply_close_for_seq, should_apply_resize_for_session};

        // Close from stale seq MUST be ignored when newer session is active
        assert!(!should_apply_close_for_seq(5, Some(4)));
        assert!(should_apply_close_for_seq(5, Some(5)));
        assert!(should_apply_close_for_seq(5, None));

        // Resize from stale seq or wrong folder MUST be ignored
        assert!(!should_apply_resize_for_session(5, Some("f-b"), Some(4), "f-a"));
        assert!(!should_apply_resize_for_session(5, Some("f-b"), Some(5), "f-a"));
        assert!(should_apply_resize_for_session(5, Some("f-b"), Some(5), "f-b"));
        assert!(!should_apply_resize_for_session(5, None, Some(5), "f-b"));
    }

    #[test]
    fn test_app_state_try_close_session_preserves_newer_open() {
        let state = crate::state::AppState::new(FoldersConfig::default());
        assert_eq!(state.current_open_seq(), 0);
        // Simulate session 0 active vs stale seq 99
        assert!(!state.try_close_session(Some(99)));
        assert!(state.try_close_session(Some(0)));
    }

    // ------------------------------------------------------------
    // 16. Master Prompt 3.1: Real Native Launch & Failure Tests
    // ------------------------------------------------------------
    #[cfg(windows)]
    #[test]
    fn test_native_launch_bat_cmd_and_errors() {
        let dir = std::env::temp_dir().join(format!("deskfolder_launch_qa_{}", Uuid::new_v4()));
        let work_dir = dir.join("custom_cwd");
        fs::create_dir_all(&work_dir).unwrap();

        let bat_log = dir.join("bat.log");
        let bat_path = dir.join("echo_test.bat");
        fs::write(
            &bat_path,
            format!("@echo off\r\necho ARGS=%* CWD=%CD% > \"{}\"\r\n", bat_log.display()),
        )
        .unwrap();

        let cmd_log = dir.join("cmd.log");
        let cmd_path = dir.join("echo_test.cmd");
        fs::write(
            &cmd_path,
            format!("@echo off\r\necho ARGS=%* CWD=%CD% > \"{}\"\r\n", cmd_log.display()),
        )
        .unwrap();

        // Missing target -> actionable Err
        let err_missing = crate::launcher::launch_app(
            r"C:\deskfolder_definitely_missing_xyz\app.exe",
            None,
            None,
        );
        assert!(err_missing.is_err());
        assert!(err_missing.unwrap_err().to_lowercase().contains("not found"));

        // Invalid working directory -> actionable Err
        let err_cwd = crate::launcher::launch_app(
            bat_path.to_str().unwrap(),
            None,
            Some(r"C:\deskfolder_definitely_missing_cwd_xyz"),
        );
        assert!(err_cwd.is_err());
        assert!(err_cwd.unwrap_err().to_lowercase().contains("working directory"));

        // Real .bat launch with custom args & custom working directory
        crate::launcher::launch_app(
            bat_path.to_str().unwrap(),
            Some("hello world"),
            Some(work_dir.to_str().unwrap()),
        )
        .expect("bat launch succeeds");

        // Real .cmd launch with custom args & custom working directory
        crate::launcher::launch_app(
            cmd_path.to_str().unwrap(),
            Some("alpha beta"),
            Some(work_dir.to_str().unwrap()),
        )
        .expect("cmd launch succeeds");

        // Wait briefly for cmd.exe /C scripts to flush log files
        for _ in 0..40 {
            if bat_log.exists() && cmd_log.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        let bat_out = fs::read_to_string(&bat_log).expect("bat.log created");
        assert!(bat_out.contains("hello") && bat_out.contains("world"), "bat_out={}", bat_out);
        assert!(
            bat_out.to_ascii_lowercase().contains("custom_cwd"),
            "bat cwd wrong: {}",
            bat_out
        );

        let cmd_out = fs::read_to_string(&cmd_log).expect("cmd.log created");
        assert!(cmd_out.contains("alpha") && cmd_out.contains("beta"), "cmd_out={}", cmd_out);
        assert!(
            cmd_out.to_ascii_lowercase().contains("custom_cwd"),
            "cmd cwd wrong: {}",
            cmd_out
        );

        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn test_native_launch_lnk_merges_original_and_custom_args() {
        let dir = std::env::temp_dir().join(format!("deskfolder_lnk_qa_{}", Uuid::new_v4()));
        let work_dir = dir.join("lnk_cwd");
        fs::create_dir_all(&work_dir).unwrap();

        let out_log = dir.join("lnk_args.log");
        let lnk_path = dir.join("test_target.lnk");
        let link = lnks::ShortcutBuilder::new(r"C:\Windows\System32\cmd.exe")
            .arguments(format!("/C echo ORIG_OK %* > \"{}\"", out_log.display()))
            .working_dir(&work_dir)
            .build();
        link.save(&lnk_path).expect("save test lnk");

        crate::launcher::launch_app(
            lnk_path.to_str().unwrap(),
            Some("CUSTOM_ARG"),
            None,
        )
        .expect("lnk launch with merged args succeeds");

        for _ in 0..40 {
            if out_log.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let content = fs::read_to_string(&out_log).unwrap_or_default();
        assert!(
            content.contains("ORIG_OK"),
            "expected preserved original .lnk args, got: {:?}",
            content
        );

        let _ = fs::remove_dir_all(&dir);
    }

    // ------------------------------------------------------------
    // 17. Master Prompt 3.2: Paired Right-Click State, Pending Nav & Pin Compat
    // ------------------------------------------------------------
    #[test]
    fn test_right_click_tracker_pairs_gestures_and_resets_cleanly() {
        use crate::hook::{RightClickTracker, RightUpDecision};

        let mut rt = RightClickTracker::default();

        // Unmatched up passes straight through to Explorer
        assert_eq!(rt.on_up((100, 100), false, 10), RightUpDecision::PassThrough);

        // Matched down+up within drag threshold suppresses both and opens menu
        rt.on_down_hit("folder-a".into(), (100, 100), 1000);
        assert!(rt.suppressed_down);
        assert_eq!(
            rt.on_up((104, 103), false, 10),
            RightUpDecision::SuppressAndOpenMenu {
                folder_id: "folder-a".into()
            }
        );
        assert!(!rt.suppressed_down);

        // Subsequent unmatched up always passes through (no state leak!)
        assert_eq!(rt.on_up((500, 500), false, 10), RightUpDecision::PassThrough);

        // Dragged gesture cancels menu but still suppresses the paired up event
        rt.on_down_hit("folder-a".into(), (100, 100), 2000);
        assert_eq!(rt.on_up((200, 100), false, 10), RightUpDecision::SuppressOnly);
        assert!(!rt.suppressed_down);

        // Shift pressed mid-gesture suppresses paired up without opening menu
        rt.on_down_hit("folder-a".into(), (100, 100), 3000);
        assert_eq!(rt.on_up((100, 100), true, 10), RightUpDecision::SuppressOnly);
        assert!(!rt.suppressed_down);

        // Explicit reset clears stale state
        rt.on_down_hit("folder-b".into(), (50, 50), 4000);
        rt.reset();
        assert!(!rt.suppressed_down);
        assert_eq!(rt.on_up((50, 50), false, 10), RightUpDecision::PassThrough);
    }

    #[test]
    fn test_pending_dashboard_nav_atomic_consume() {
        let state = crate::state::AppState::new(FoldersConfig::default());
        assert_eq!(state.take_pending_dashboard_nav(), None);

        state.set_pending_dashboard_nav("add_app", "folder-123".into());
        let first = state.take_pending_dashboard_nav();
        assert_eq!(
            first,
            Some(crate::state::PendingDashboardNav {
                kind: "add_app".into(),
                folder_id: "folder-123".into(),
            })
        );
        // Consumed exactly once — no duplicate dialog
        assert_eq!(state.take_pending_dashboard_nav(), None);
    }

    #[test]
    fn test_legacy_config_with_obsolete_pin_fields_loads_safely() {
        let raw = r#"{
            "version": 2,
            "folders": {
                "f1": {
                    "id": "f1",
                    "name": "Tools",
                    "apps": [],
                    "createdAt": "2026-01-01T00:00:00Z",
                    "pinned": true,
                    "alwaysOnTop": true
                }
            }
        }"#;
        let parsed: FoldersConfig = serde_json::from_str(raw).expect("legacy config deserializes");
        assert!(parsed.folders.contains_key("f1"));
        assert_eq!(parsed.folders["f1"].name, "Tools");
    }

    // ------------------------------------------------------------
    // 18. Master Prompt 3.3: Launch Policy, Onboarding & Quit Flag Tests
    // ------------------------------------------------------------
    #[test]
    fn test_normal_launch_onboarding_policy() {
        use crate::state::should_show_dashboard_on_normal_launch;

        // Genuine fresh install (no config file on disk, no marker) -> show dashboard once
        let fresh = FoldersConfig::default();
        assert!(should_show_dashboard_on_normal_launch(&fresh, false));

        // Existing install upgrade (config file existed on disk, no marker yet) -> do NOT restart onboarding
        assert!(!should_show_dashboard_on_normal_launch(&fresh, true));

        // User who completed onboarding and later deleted all folders -> do NOT restart onboarding
        let mut emptied = FoldersConfig::default();
        emptied.onboarding_completed = Some(true);
        assert!(emptied.folders.is_empty());
        assert!(!should_show_dashboard_on_normal_launch(&emptied, false));
        assert!(!should_show_dashboard_on_normal_launch(&emptied, true));
    }

    #[test]
    fn test_has_quit_arg() {
        assert!(crate::has_quit_arg(&["deskfolder.exe".into(), "--quit".into()]));
        assert!(!crate::has_quit_arg(&["deskfolder.exe".into()]));
        assert!(!crate::has_quit_arg(&["deskfolder.exe".into(), "--background".into()]));
    }

    #[test]
    fn test_onboarding_and_autostart_fields_backwards_compat() {
        let legacy = r#"{"version": 2, "folders": {}}"#;
        let parsed: FoldersConfig = serde_json::from_str(legacy).expect("legacy parses");
        assert_eq!(parsed.onboarding_completed, None);
        assert_eq!(parsed.autostart_configured, None);
        assert_eq!(parsed.autostart_enabled, None);

        let mut updated = parsed;
        updated.onboarding_completed = Some(true);
        updated.autostart_configured = Some(true);
        updated.autostart_enabled = Some(true);
        let serialized = serde_json::to_string(&updated).expect("serialize");
        assert!(serialized.contains("\"onboardingCompleted\":true"));
        assert!(serialized.contains("\"autostartConfigured\":true"));
        assert!(serialized.contains("\"autostartEnabled\":true"));
    }

    // ------------------------------------------------------------
    // 19. Master Prompt 3.4: Taskbar Flyout Positioning, Source Parsing & AUMID
    // ------------------------------------------------------------
    #[test]
    fn test_infer_taskbar_edge_all_sides() {
        use crate::monitor::{TaskbarEdge, infer_taskbar_edge};
        let mon = Rect { left: 0, top: 0, right: 1920, bottom: 1080 };
        assert_eq!(infer_taskbar_edge(Rect { left: 0, top: 1032, right: 1920, bottom: 1080 }, mon), TaskbarEdge::Bottom);
        assert_eq!(infer_taskbar_edge(Rect { left: 0, top: 0, right: 1920, bottom: 48 }, mon), TaskbarEdge::Top);
        assert_eq!(infer_taskbar_edge(Rect { left: 0, top: 0, right: 64, bottom: 1080 }, mon), TaskbarEdge::Left);
        assert_eq!(infer_taskbar_edge(Rect { left: 1856, top: 0, right: 1920, bottom: 1080 }, mon), TaskbarEdge::Right);
    }

    #[test]
    fn test_taskbar_placement_edges_autohide_and_multimonitor_dpi() {
        use crate::monitor::{
            TASKBAR_GAP_LOGICAL, TaskbarContext, TaskbarEdge, calculate_taskbar_placement,
            logical_to_physical,
        };

        let layout = compute_layout(4);

        // 1. Standard bottom taskbar: centered horizontally above taskbar with exact gap
        let mon = MonitorInfo {
            monitor_rect: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
            work_area: Rect { left: 0, top: 0, right: 1920, bottom: 1032 },
            dpi_scale: 1.0,
        };
        let tb_bottom = TaskbarContext {
            taskbar_rect: Rect { left: 0, top: 1032, right: 1920, bottom: 1080 },
            edge: TaskbarEdge::Bottom,
            button_rect: Some(Rect { left: 936, top: 1032, right: 984, bottom: 1080 }),
        };
        let b = calculate_taskbar_placement((960, 1056), tb_bottom, layout, mon);
        let gap = logical_to_physical(TASKBAR_GAP_LOGICAL, 1.0);
        assert_eq!(b.y + b.height as i32, tb_bottom.taskbar_rect.top - gap);
        assert_eq!(b.x + (b.width as i32) / 2, 960);

        // 2. Right edge clamping on bottom taskbar
        let tb_right_btn = TaskbarContext {
            taskbar_rect: tb_bottom.taskbar_rect,
            edge: TaskbarEdge::Bottom,
            button_rect: Some(Rect { left: 1870, top: 1032, right: 1918, bottom: 1080 }),
        };
        let br = calculate_taskbar_placement((1894, 1056), tb_right_btn, layout, mon);
        assert!(br.x + br.width as i32 <= mon.work_area.right);

        // 3. Auto-hide bottom taskbar (work_area == monitor_rect): still clears revealed taskbar_rect!
        let mon_autohide = MonitorInfo {
            monitor_rect: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
            work_area: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
            dpi_scale: 1.25,
        };
        let tb_auto = TaskbarContext {
            taskbar_rect: Rect { left: 0, top: 1020, right: 1920, bottom: 1080 },
            edge: TaskbarEdge::Bottom,
            button_rect: None,
        };
        let ba = calculate_taskbar_placement((800, 1050), tb_auto, layout, mon_autohide);
        let gap_125 = logical_to_physical(TASKBAR_GAP_LOGICAL, 1.25);
        assert_eq!(ba.y + ba.height as i32, tb_auto.taskbar_rect.top - gap_125);

        // 4. Secondary monitor negative coords + Top taskbar + 150% DPI
        let mon_neg = MonitorInfo {
            monitor_rect: Rect { left: -1920, top: 0, right: 0, bottom: 1080 },
            work_area: Rect { left: -1920, top: 72, right: 0, bottom: 1080 },
            dpi_scale: 1.5,
        };
        let tb_top = TaskbarContext {
            taskbar_rect: Rect { left: -1920, top: 0, right: 0, bottom: 72 },
            edge: TaskbarEdge::Top,
            button_rect: None,
        };
        let bt = calculate_taskbar_placement((-960, 36), tb_top, layout, mon_neg);
        let gap_15 = logical_to_physical(TASKBAR_GAP_LOGICAL, 1.5);
        assert_eq!(bt.y, tb_top.taskbar_rect.bottom + gap_15);
        assert!(bt.x >= mon_neg.work_area.left && bt.x + bt.width as i32 <= mon_neg.work_area.right);

        // 5. Left & Right vertical taskbars
        let tb_left = TaskbarContext {
            taskbar_rect: Rect { left: 0, top: 0, right: 64, bottom: 1080 },
            edge: TaskbarEdge::Left,
            button_rect: None,
        };
        let bl = calculate_taskbar_placement((32, 500), tb_left, layout, MonitorInfo {
            monitor_rect: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
            work_area: Rect { left: 64, top: 0, right: 1920, bottom: 1080 },
            dpi_scale: 1.0,
        });
        assert_eq!(bl.x, tb_left.taskbar_rect.right + gap);

        let tb_right = TaskbarContext {
            taskbar_rect: Rect { left: 1856, top: 0, right: 1920, bottom: 1080 },
            edge: TaskbarEdge::Right,
            button_rect: None,
        };
        let brt = calculate_taskbar_placement((1888, 500), tb_right, layout, MonitorInfo {
            monitor_rect: Rect { left: 0, top: 0, right: 1920, bottom: 1080 },
            work_area: Rect { left: 0, top: 0, right: 1856, bottom: 1080 },
            dpi_scale: 1.0,
        });
        assert_eq!(brt.x + brt.width as i32, tb_right.taskbar_rect.left - gap);
    }

    #[test]
    fn test_parse_activation_source_arg_and_folder_aumid() {
        use crate::monitor::ActivationSource;

        assert_eq!(
            crate::parse_activation_source_arg(&["deskfolder.exe".into(), "--source".into(), "taskbar".into()]),
            Some(ActivationSource::Taskbar)
        );
        assert_eq!(
            crate::parse_activation_source_arg(&["deskfolder.exe".into(), "--source=desktop".into()]),
            Some(ActivationSource::Desktop)
        );
        assert_eq!(
            crate::parse_activation_source_arg(&["deskfolder.exe".into(), "--open-folder".into(), "abc".into()]),
            None
        );

        let a1 = crate::shortcut::folder_aumid("id-111");
        let a2 = crate::shortcut::folder_aumid("id-222");
        assert_ne!(a1, a2);
        assert_ne!(a1, "com.deskfolder.desktop");
        assert!(a1.contains("id-111"));
    }

    // ------------------------------------------------------------
    // 20. Master Prompt 3.5: Uninstall Ownership, Compact Taskbar & Parity
    // ------------------------------------------------------------
    #[test]
    fn test_uninstall_shortcut_ownership_verification() {
        use crate::shortcut::is_owned_shortcut_evidence;
        let mut known = std::collections::HashSet::new();
        known.insert("folder-abc-123".to_string());

        // Generated folder shortcut via AUMID
        assert!(is_owned_shortcut_evidence(
            r"C:\Apps\anything.exe",
            "",
            Some("com.deskfolder.desktop.folder.folder-abc-123"),
            &known
        ));

        // Generated folder shortcut via target + --open-folder
        assert!(is_owned_shortcut_evidence(
            r"C:\Users\u\AppData\Local\DeskFolder\deskfolder.exe",
            r#"--open-folder "folder-abc-123""#,
            None,
            &known
        ));

        // Main DeskFolder app shortcut (NO --open-folder, NO folder AUMID) must NOT match folder cleanup
        assert!(!is_owned_shortcut_evidence(
            r"C:\Users\u\AppData\Local\DeskFolder\deskfolder.exe",
            "",
            Some("com.deskfolder.desktop"),
            &known
        ));

        // Unrelated app shortcut with identical name must NEVER match
        assert!(!is_owned_shortcut_evidence(
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "--profile-directory=Default",
            None,
            &known
        ));

        assert!(crate::has_cleanup_uninstall_arg(&[
            "deskfolder.exe".into(),
            "--cleanup-uninstall".into()
        ]));
        assert!(!crate::has_cleanup_uninstall_arg(&["deskfolder.exe".into()]));
    }

    #[test]
    fn test_compact_taskbar_layout_and_ts_parity() {
        use crate::monitor::{
            LayoutDensity, LayoutOptions, compute_layout_for_density, compute_layout_for_options,
        };

        let opts_no_labels = LayoutOptions {
            app_count: 4,
            configured_columns: 4,
            show_header: true,
            show_labels: false,
            search_visible: false,
            edit_mode: false,
            max_height_logical: Some(1032.0),
            max_width_logical: Some(1920.0),
        };
        let desktop = compute_layout_for_options(opts_no_labels);
        let taskbar = compute_layout_for_density(opts_no_labels, LayoutDensity::Compact);

        // Taskbar flyout must be genuinely smaller than desktop layout
        assert!(taskbar.width < desktop.width);
        assert!(taskbar.height < desktop.height);
        assert_eq!(taskbar.card_width, 230.0); // 4*48 + 3*6 + 2*10
        assert_eq!(taskbar.card_height, 88.0); // 30 header + 2 top + 46 cell + 8 bottom + 2 border

        // With labels, taskbar tiles widen for readable text
        let opts_labels = LayoutOptions { show_labels: true, ..opts_no_labels };
        let tb_labels = compute_layout_for_density(opts_labels, LayoutDensity::Compact);
        assert_eq!(tb_labels.card_width, 294.0); // 4*64 + 3*6 + 2*10
        assert_eq!(tb_labels.card_height, 108.0); // 30 + 2 + 66 + 8 + 2

        // TS parity check for compact taskbar constants
        let ts_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("src")
            .join("lib")
            .join("popoverPreview.ts");
        let ts = fs::read_to_string(&ts_path).expect("read popoverPreview.ts");
        assert_eq!(parse_ts_const(&ts, "TB_SURFACE_PAD_X"), crate::monitor::TB_SURFACE_PAD_X);
        assert_eq!(parse_ts_const(&ts, "TB_SURFACE_PAD_Y"), crate::monitor::TB_SURFACE_PAD_Y);
        assert_eq!(parse_ts_const(&ts, "TB_GRID_GAP"), crate::monitor::TB_GRID_GAP);
        assert_eq!(parse_ts_const(&ts, "TB_CELL_W_WITH_LABEL"), crate::monitor::TB_CELL_W_WITH_LABEL);
        assert_eq!(parse_ts_const(&ts, "TB_CELL_W_NO_LABEL"), crate::monitor::TB_CELL_W_NO_LABEL);
        assert_eq!(parse_ts_const(&ts, "TB_CELL_H_WITH_LABEL"), crate::monitor::TB_CELL_H_WITH_LABEL);
        assert_eq!(parse_ts_const(&ts, "TB_CELL_H_NO_LABEL"), crate::monitor::TB_CELL_H_NO_LABEL);
        assert_eq!(parse_ts_const(&ts, "TB_HEADER_H"), crate::monitor::TB_HEADER_H);
        assert_eq!(parse_ts_const(&ts, "TB_SEARCH_H"), crate::monitor::TB_SEARCH_H);
        assert_eq!(parse_ts_const(&ts, "TB_EDIT_BAR_H"), crate::monitor::TB_EDIT_BAR_H);
        assert_eq!(parse_ts_const(&ts, "TB_EMPTY_CARD_W"), crate::monitor::TB_EMPTY_CARD_W);
        assert_eq!(parse_ts_const(&ts, "TB_MIN_CARD_W"), crate::monitor::TB_MIN_CARD_W);
    }

    // ------------------------------------------------------------
    // 21. Master Prompt 4: Production Hardening Regression Tests
    // ------------------------------------------------------------
    #[test]
    fn test_sanitize_config_bounds_and_invalid_values() {
        use crate::config::{MAX_ICON_DATA_URL_BYTES, sanitize_config};

        let mut cfg = FoldersConfig::default();
        let oversized_icon = format!("data:image/png;base64,{}", "A".repeat(MAX_ICON_DATA_URL_BYTES + 10));
        cfg.folders.insert(
            "f-real".to_string(),
            Folder {
                id: "mismatched-id".to_string(),
                name: "   ".to_string(),
                apps: vec![AppEntry {
                    id: "dup-id".to_string(),
                    name: "Bad\0App".to_string(),
                    path: "C:\\Apps\\foo.exe\0".to_string(),
                    arguments: Some("  ".to_string()),
                    working_dir: None,
                    icon: oversized_icon,
                    missing: false,
                    last_launched: None,
                }, AppEntry {
                    id: "dup-id".to_string(),
                    name: "Second".to_string(),
                    path: "C:\\Apps\\bar.exe".to_string(),
                    arguments: None,
                    working_dir: None,
                    icon: "".to_string(),
                    missing: false,
                    last_launched: None,
                }],
                created_at: "2026-01-01T00:00:00Z".to_string(),
                shortcut_path: None,
                shortcut_status: None,
                icon_type: None,
                custom_icon_path: None,
                grid_preview: Some("invalid".to_string()),
                columns: Some(99),
                layout: Some("GlassInvalid".to_string()),
                show_header: Some(true),
                show_labels: Some(true),
                show_on_tray: Some(false),
                sort_by: Some("random".to_string()),
            },
        );
        cfg.folders.insert(
            "   ".to_string(),
            Folder {
                id: "".to_string(),
                name: "Ghost".to_string(),
                apps: Vec::new(),
                created_at: "2026-01-01T00:00:00Z".to_string(),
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
        cfg.folder_order = Some(vec![
            "stale-id".to_string(),
            "f-real".to_string(),
            "f-real".to_string(),
        ]);

        sanitize_config(&mut cfg);

        assert!(!cfg.folders.contains_key("   "));
        let f = &cfg.folders["f-real"];
        assert_eq!(f.id, "f-real");
        assert_eq!(f.name, "Folder");
        assert_eq!(f.columns, Some(6));
        assert_eq!(f.layout.as_deref(), Some("Default"));
        assert_eq!(f.sort_by.as_deref(), Some("custom"));
        assert_eq!(f.grid_preview.as_deref(), Some("2x2"));
        assert_eq!(f.apps[0].name, "BadApp");
        assert_eq!(f.apps[0].path, "C:\\Apps\\foo.exe");
        assert_eq!(f.apps[0].icon, "icon:app");
        assert_eq!(f.apps[0].arguments, None);
        assert_ne!(f.apps[0].id, f.apps[1].id);
        assert_eq!(f.apps[1].icon, "icon:app");
        assert_eq!(cfg.folder_order, Some(vec!["f-real".to_string()]));
    }

    #[test]
    fn test_future_schema_version_rejected() {
        let dir = std::env::temp_dir().join(format!("deskfolder_future_schema_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("folders.json");
        fs::write(&path, r#"{"version": 99, "folders": {}}"#).unwrap();
        let res = load_and_migrate_file(&path);
        assert!(res.is_err());
        assert!(res.unwrap_err().contains("Unsupported configuration schema version 99"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_corrupt_backup_pruning_bounded() {
        use crate::config::{MAX_CORRUPT_BACKUPS, prune_corrupt_backups};

        let dir = std::env::temp_dir().join(format!("deskfolder_corrupt_prune_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        for i in 0..8 {
            fs::write(dir.join(format!("folders.json.corrupt.20260101-00000{}", i)), b"{}").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
        prune_corrupt_backups(&dir, MAX_CORRUPT_BACKUPS);
        let remaining = fs::read_dir(&dir).unwrap().flatten().count();
        assert_eq!(remaining, MAX_CORRUPT_BACKUPS);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_launcher_rejects_control_characters() {
        assert!(crate::launcher::launch_app("C:\\Windows\\notepad.exe\0", None, None).is_err());
        assert!(crate::launcher::launch_app("C:\\Windows\\notepad.exe\r\n", None, None).is_err());
        assert!(crate::launcher::launch_app("C:\\Windows\\notepad.exe", Some("a\0b"), None).is_err());
        assert!(crate::launcher::launch_app("C:\\Windows\\notepad.exe", None, Some("C:\\bad\ndir")).is_err());
    }

    #[test]
    fn test_diag_log_bounded_rotation() {
        use crate::config::{MAX_DIAG_LOG_BYTES, append_diag_log};

        let dir = std::env::temp_dir().join(format!("deskfolder_diag_rot_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let log_path = dir.join("deskfolder.diag.log");
        fs::write(&log_path, vec![b'x'; MAX_DIAG_LOG_BYTES as usize]).unwrap();
        append_diag_log(&dir, "test_event", "hello\nworld");
        assert!(dir.join("deskfolder.diag.log.old").exists());
        let new_len = fs::metadata(&log_path).unwrap().len();
        assert!(new_len < 256);
        let _ = fs::remove_dir_all(&dir);
    }
}
