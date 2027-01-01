use argotherm_core::model::{Hardware, Sensor};
use argotherm_core::pick::{cooling, cpu, gpu, mainboard, memory};
use argotherm_core::rows::{self, Options, System, Value};
use argotherm_core::rules::Rules;
use argotherm_core::{corsair, fps, state, text, theme};
use std::collections::HashSet;
use std::time::{Duration, Instant};

fn hw(kind: &str, name: &str, id: &str, sensors: &[(&str, &str, f64)]) -> Hardware {
    Hardware {
        kind: kind.into(),
        name: name.into(),
        id: id.into(),
        sensors: sensors
            .iter()
            .enumerate()
            .map(|(i, (t, n, v))| Sensor { kind: (*t).into(), name: (*n).into(), id: format!("{id}/{}/{i}", t.to_lowercase()), value: Some(*v) })
            .collect(),
    }
}

#[test]
fn amd_uses_tctl_and_strict_ccd1() {
    let c = cpu::read(&hw("Cpu", "AMD Ryzen 7 7800X3D", "/amdcpu/0", &[
        ("Temperature", "CCD1 (Tdie)", 55.0),
        ("Temperature", "Core (Tctl/Tdie)", 61.0),
        ("Load", "CPU Total", 12.0),
    ]));
    assert_eq!((c.temp, c.detail, c.package, c.usage), (Some(61.0), Some(55.0), None, Some(12.0)));
}

#[test]
fn intel_prefers_package() {
    let c = cpu::read(&hw("Cpu", "Intel Core i7-14700K", "/intelcpu/0", &[
        ("Temperature", "Core Max", 80.0),
        ("Temperature", "CPU Package", 70.0),
        ("Temperature", "Core Average", 60.0),
        ("Clock", "P-Core #1", 5000.0),
        ("Clock", "E-Core #1", 4000.0),
    ]));
    assert_eq!((c.temp, c.detail, c.mhz), (Some(70.0), Some(60.0), Some(4500.0)));
}

#[test]
fn dedicated_gpu_wins_and_hotspot_is_not_core() {
    let all = vec![
        hw("GpuAmd", "AMD Radeon(TM) Graphics", "/gpu-amd/0", &[("Temperature", "GPU Core", 40.0)]),
        hw("GpuNvidia", "NVIDIA GeForce RTX 4070", "/gpu-nvidia/0", &[
            ("Temperature", "GPU Hot Spot", 75.0),
            ("Temperature", "GPU Core", 62.0),
            ("Fan", "GPU Fan 1", 0.0),
        ]),
    ];
    let chosen = gpu::primary(&all, &Rules::default()).unwrap();
    let g = gpu::read(chosen);
    assert_eq!((g.temp, g.hotspot, g.fans.len()), (Some(62.0), Some(75.0), 1));
}

/// Comportement repris tel quel du C# : la sonde déjà prise sort de la liste ET
/// l'index reste positionnel, donc le Chipset saute une sonde et le VRM reste vide.
#[test]
fn motherboard_ordinal_fallback_matches_csharp() {
    let all = vec![hw("SuperIO", "Nuvoton NCT6798D", "/lpc/nct", &[
        ("Temperature", "Temperature #3", 50.0),
        ("Temperature", "Temperature #2", 44.0),
        ("Temperature", "Temperature #1", 33.0),
    ])];
    let m = mainboard::read(&all, &Rules::default());
    assert_eq!((m.system, m.chipset, m.vrm), (Some(33.0), Some(50.0), None));
}

#[test]
fn fans_are_classified_and_renumbered() {
    let all = vec![hw("SuperIO", "Nuvoton", "/lpc/nct", &[
        ("Fan", "CPU Fan", 900.0),
        ("Fan", "Pump Fan", 2400.0),
        ("Fan", "System Fan #1", 0.0),
        ("Fan", "System Fan #3", 700.0),
    ])];
    let c = cooling::read(&all, &Rules::default());
    assert_eq!(c.cpu_fan, Some(900.0));
    assert_eq!(c.pump.unwrap().rpm, 2400.0);
    assert_eq!(c.case_fans, vec![("Ventilateur boîtier #1".to_string(), 700.0)]);
}

#[test]
fn rows_have_stable_keys_even_without_hardware() {
    let disabled = HashSet::new();
    let opt = Options { motherboard: true, cooling: true, memory: true, storage: true, disabled_storage: &disabled };
    let r = rows::build(&[], &Rules::default(), &System::default(), None, &opt);
    assert!(r.iter().any(|r| r.key == "CPU" && r.value == Value::Temp(None)));
    assert!(r.iter().any(|r| r.key == "RAM_USAGE" && r.text() == "—"));
}

#[test]
fn disabled_drive_is_skipped_and_two_drives_keep_distinct_groups() {
    let all = vec![
        hw("Storage", "Samsung SSD 990", "/nvme/0", &[("Temperature", "Composite Temperature", 41.0), ("Level", "Percentage Used", 3.0)]),
        hw("Storage", "Samsung SSD 990", "/nvme/1", &[("Temperature", "Temperature", 39.0)]),
        hw("Storage", "Old  Disk", "/hdd/0", &[]),
    ];
    let disabled: HashSet<String> = ["old disk".to_string()].into();
    let opt = Options { motherboard: false, cooling: false, memory: false, storage: true, disabled_storage: &disabled };
    let r = rows::build(&all, &Rules::default(), &System::default(), None, &opt);
    let mains: Vec<_> = r.iter().filter(|r| r.main && r.key.starts_with("STORAGE:")).collect();
    assert_eq!(mains.len(), 2);
    assert_ne!(mains[0].group, mains[1].group);
    assert!(r.iter().any(|r| r.name == "Santé" && r.text() == "97 %"));
}

#[test]
fn ddr_speed_and_spd_cleanup() {
    assert_eq!(memory::speed_from_name("CMK32GX5M2E6000C36"), Some(6000));
    assert_eq!(memory::speed_from_name("CP16G60C36U5B"), Some(6000));
    assert_eq!(text::clean_display_name("Crucial CP16G60C36U5B>?>?>", ""), "Crucial - CP16G60C36");
}

#[test]
fn keyword_matching_ignores_separators() {
    assert!(text::contains_any("AIO_PUMP", &["AIO Pump"]));
    assert!(text::contains_any("Ventilateur boîtier", &["boitier"]));
    assert!(!text::contains_any("", &["x"]));
}

#[test]
fn corsair_protocol() {
    let model = corsair::model(0x1B1C, 0x0C12).unwrap();
    let r = corsair::read(model, |req| {
        Ok(match req[0] {
            0xA9 => vec![0xA9, 0, 0, 31, 5],
            0x31 => vec![0x31, 0, 0, 0x09, 0x60],
            _ => vec![0x41, 0, 0, req[1], 0x03, 0x20],
        })
    });
    assert_eq!((r.liquid, r.pump, r.fans), (Some(31.5), Some(2400.0), vec![800.0; 3]));
    assert!(corsair::model(0x1B1C, 0x0C22).is_none());
    assert!(!corsair::read(model, |_| Ok(vec![0, 0, 0, 0, 0, 0])).has_value());
}

#[test]
fn fps_from_presentmon_csv() {
    let mut t = fps::Tracker::new(42);
    let start = Instant::now();
    t.line("Application,ProcessID,Dropped,msBetweenDisplayChange", start);
    for i in 0..60 {
        t.line("game.exe,42,0,10.0", start + Duration::from_millis(i * 10));
        t.line("other.exe,7,0,100.0", start + Duration::from_millis(i * 10));
    }
    let s = t.stats(start + Duration::from_millis(600));
    assert_eq!(s.fps.map(f64::round), Some(100.0));
    assert_eq!(s.low1.map(f64::round), Some(100.0));
    assert!(t.stats(start + Duration::from_secs(20)).fps.is_none());
}

#[test]
fn settings_round_trip_keeps_csharp_format() {
    let src = "\u{feff}Expanded=True\r\nUiSkin=7\r\nDisabledStorage=T2xkIERpc2s=\r\nFpsOverlayX=NaN\r\nFuture=1\r\n";
    let s = state::UiState::parse(src);
    assert!(s.expanded && s.skin == 7 && s.fps_pos.is_none());
    assert!(s.disabled_storage.contains("Old Disk"));
    let again = state::UiState::parse(&s.serialize());
    assert_eq!(s, again);
    assert!(s.serialize().contains("DisabledStorage=T2xkIERpc2s=") && s.serialize().contains("Future=1"));
}

#[test]
fn rules_file_and_colors() {
    let r = Rules::parse(include_str!("../../assets/compatibility_rules.json"));
    assert!(!r.pump.is_empty() && !r.mb_vrm.is_empty());
    assert_eq!(theme::temp_level(Some(90.0), "CPU"), 5);
    assert_eq!(theme::temp_level(None, "CPU"), 0);
}

#[test]
fn uninstall_never_leaves_its_folder_and_keeps_user_files() {
    use argotherm_core::install::{remove_files, safe_join};
    let base = std::env::temp_dir().join(format!("argotherm-test-{}", std::process::id()));
    let dir = base.join("Argotherm");
    std::fs::create_dir_all(dir.join("Icons")).unwrap();
    for f in ["Argotherm.exe", "Icons/CPU.ico", "Icons/perso.txt", "notes.txt"] {
        std::fs::write(dir.join(f), "x").unwrap();
    }
    std::fs::write(base.join("outside.txt"), "x").unwrap();
    for bad in ["../outside.txt", "..\\outside.txt", "/etc/passwd", "C:\\Windows\\x", ""] {
        assert!(safe_join(&dir, bad).is_none(), "{bad}");
    }
    remove_files(&dir, &["Argotherm.exe", "Icons/CPU.ico", "../outside.txt"]);
    assert!(!dir.join("Argotherm.exe").exists() && !dir.join("Icons/CPU.ico").exists());
    assert!(dir.join("Icons/perso.txt").exists() && dir.join("notes.txt").exists() && base.join("outside.txt").exists());
    std::fs::remove_dir_all(base).unwrap();
}

#[test]
fn overlay_background_follows_transparency() {
    use argotherm_core::overlay::{compose, Look};
    let (w, h) = (40, 20);
    let black = vec![0u32; w * h];
    let look = |t, grabbable| Look { background: 0x202020, border: 0x404040, transparency: t, radius: 8.0, grabbable };
    let centre = 10 * w + 20;
    let solid = compose(w, h, &black, &black, &look(0, false));
    assert_eq!(solid[centre] >> 24, 255);
    assert_eq!(solid[0], 0, "les coins sont transparents");
    assert_eq!(compose(w, h, &black, &black, &look(10, false))[centre], 0);
    assert_eq!(compose(w, h, &black, &black, &look(10, true))[centre] >> 24, 1);
    // Le texte reste opaque quel que soit le fond.
    let mut mask = black.clone();
    let mut color = black.clone();
    mask[centre] = 0x00ff_ffff;
    color[centre] = 0x0022_c55e;
    assert_eq!(compose(w, h, &mask, &color, &look(10, false))[centre], 0xff22_c55e);
}

#[test]
fn alarm_fires_once_with_hysteresis() {
    let mut a = argotherm_core::alarm::Alarm::default();
    assert!(!a.update(&[(Some(80.0), 85.0)]));
    assert!(a.update(&[(Some(85.0), 85.0)]));
    assert!(!a.update(&[(Some(83.0), 85.0)]));
    assert!(a.active());
    assert!(!a.update(&[(Some(81.0), 85.0), (None, 83.0)]));
    assert!(!a.active());
}

#[test]
fn games_are_targets_desktop_apps_are_not() {
    use argotherm_core::fps::ignored_process;
    for app in ["Discord", "chrome.exe", "Code", "Argotherm", "Installer Argotherm"] {
        assert!(ignored_process(app), "{app}");
    }
    assert!(!ignored_process("Cyberpunk2077"));
}

#[test]
fn values_are_split_for_display() {
    use argotherm_core::text::split_value;
    assert_eq!(split_value("31 °C"), ("31", "°C", ""));
    assert_eq!(split_value("2905 tr/min"), ("2905", "tr/min", ""));
    assert_eq!(split_value("16.4 Go (53%)"), ("16.4", "Go", "53%"));
    assert_eq!(split_value("465 Go / 466 Go"), ("465 Go / 466 Go", "", ""));
    assert_eq!(split_value("—"), ("—", "", ""));
}

#[test]
fn fill_ratio_reads_used_over_total() {
    use argotherm_core::text::fill_ratio;
    assert_eq!(fill_ratio("233 Go / 466 Go"), Some(0.5));
    assert_eq!(fill_ratio("4,0 Go / 16,0 Go (25%)"), Some(0.25));
    assert_eq!(fill_ratio("—"), None);
}

#[test]
fn windows_health_fills_missing_drive() {
    use argotherm_core::fallback::*;
    let health = parse_health("SAMSUNG HD103SJ ATA Device|0|2\r\nAutre disque|1|3\r\nPanne|0|5\r\nInconnu|5|0\r\n");
    assert_eq!(health.len(), 3);
    assert_eq!(health[0].1, "Bon");
    assert_eq!(health[2].1, "Attention");
    let drive: Vec<argotherm_core::model::Hardware> = serde_json::from_str(r#"[{"type":"Storage","name":"SAMSUNG HD103SJ","id":"/hdd/0","sensors":[]}]"#).unwrap();
    let off = Default::default();
    let opt = argotherm_core::rows::Options { motherboard: true, cooling: false, memory: false, storage: true, disabled_storage: &off };
    let mut rows = argotherm_core::rows::build(&drive, &Default::default(), &Default::default(), None, &opt);
    apply_health(&mut rows, &health);
    assert_eq!(rows.iter().find(|r| r.key.ends_with(":health")).unwrap().text(), "Bon");

    assert!(needs_temperature(&rows));
    apply_temperature(&mut rows, 41.0);
    assert!(!needs_temperature(&rows));
    assert_eq!(rows.iter().find(|r| r.key == "CPU").unwrap().temperature(), Some(41.0));
}

#[test]
fn categories_order_and_visibility() {
    use argotherm_core::state::UiState;
    let mut s = UiState::parse("CategoryOrder=RAM,CPU,RAM,xx\r\nShowGpu=False\r\nUiSkin=16\r\n");
    assert_eq!(s.order, ["RAM", "CPU", "GPU", "CM", "REFR", "STORAGE"]);
    assert_eq!(s.rank("STORAGE:extra_1"), 5);
    assert!(!s.shows("GPU") && s.shows("STORAGE"));
    assert_eq!(s.skin, 16);
    s.snap = true;
    assert_eq!(UiState::parse(&s.serialize()), s);
}

#[test]
fn temperature_colours_follow_v2_scale() {
    use argotherm_core::theme::temp_level;
    let levels = |cat, values: &[f64]| values.iter().map(|v| temp_level(Some(*v), cat)).collect::<Vec<_>>();
    assert_eq!(levels("CPU", &[39.0, 40.0, 59.0, 60.0, 70.0, 71.0, 80.0, 81.0]), [1, 2, 2, 3, 3, 4, 4, 5]);
    assert_eq!(levels("GPU", &[35.0, 36.0, 59.0, 60.0, 69.0, 70.0, 79.0, 80.0]), [1, 2, 2, 3, 3, 4, 4, 5]);
    assert_eq!(temp_level(Some(70.6), "CPU"), 4);
}

#[test]
fn pulse_alert_defaults_and_migration() {
    use argotherm_core::state::UiState;
    let old = UiState::parse("TempAlerts=False\r\nTempAlertSound=True\r\nTempAlertCpu=85\r\nTempAlertGpu=83\r\n");
    assert!(old.alerts && !old.alert_sound);
    assert_eq!((old.alert_cpu, old.alert_gpu), (81, 80));
    let kept = UiState::parse("TempAlerts=True\r\nTempAlertSound=True\r\nTempAlertCpu=90\r\n");
    assert!(kept.alert_sound && kept.alert_cpu == 90);
    let mut off = old;
    off.alerts = false;
    assert!(!UiState::parse(&off.serialize()).alerts);
}
