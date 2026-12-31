//! Transforme un relevé matériel en lignes affichables (mêmes clés et priorités que la version C#).
use crate::corsair::Reading;
use crate::model::Hardware;
use crate::pick::{cooling, cpu, gpu, mainboard, memory, storage, valid_temp};
use crate::rules::Rules;
use crate::text::clean_display_name;
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Temp(Option<f64>),
    Rpm(Option<f64>),
    Text(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// Catégorie pour les seuils de couleur et l'icône.
    pub cat: &'static str,
    /// Groupe repliable : "CPU", "GPU", "CM", "REFR", "RAM" ou "STORAGE:<id>".
    pub group: String,
    pub label: String,
    pub name: String,
    pub hardware: String,
    pub value: Value,
    pub key: String,
    pub priority: i32,
    /// Ligne principale d'un groupe (toujours visible).
    pub main: bool,
    pub hidden_by_default: bool,
}

impl Row {
    pub fn text(&self) -> String {
        match &self.value {
            Value::Temp(Some(v)) => format!("{} °C", v.round()),
            Value::Rpm(Some(v)) => format!("{v:.0} tr/min"),
            Value::Text(s) => s.clone(),
            _ => "—".into(),
        }
    }
    pub fn temperature(&self) -> Option<f64> {
        match self.value {
            Value::Temp(v) => v,
            _ => None,
        }
    }
    pub fn unavailable(&self) -> bool {
        matches!(&self.value, Value::Temp(None) | Value::Rpm(None)) || self.text().starts_with('—')
    }
}

/// Informations fournies par Windows, hors LibreHardwareMonitor.
#[derive(Debug, Default, Clone)]
pub struct System {
    pub board_name: Option<String>,
    pub cpu_name: Option<String>,
    pub ram_total: u64,
    pub ram_free: u64,
}

pub struct Options<'a> {
    pub motherboard: bool,
    pub cooling: bool,
    pub memory: bool,
    pub storage: bool,
    /// Noms normalisés en minuscules.
    pub disabled_storage: &'a HashSet<String>,
}

fn row(cat: &'static str, group: &str, label: &str, name: &str, hardware: &str, value: Value, key: &str, priority: i32) -> Row {
    Row {
        cat,
        group: group.into(),
        label: label.into(),
        name: name.into(),
        hardware: hardware.into(),
        value,
        key: key.into(),
        priority,
        main: false,
        hidden_by_default: false,
    }
}

fn or_dash(v: Option<f64>, f: impl Fn(f64) -> String) -> Value {
    Value::Text(v.map_or_else(|| "—".into(), f))
}

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

fn gib_text(v: f64) -> String {
    if (v - v.round()).abs() < 0.05 { format!("{v:.0}") } else { format!("{v:.1}") }
}

fn rate_text(v: Option<f64>) -> String {
    let Some(v) = v else { return "— MB/s".into() };
    let mut v = v.max(0.0);
    if v >= 1024.0 {
        v /= 1024.0 * 1024.0;
    }
    match v {
        v if v < 0.05 => "0 MB/s".into(),
        v if v < 10.0 => format!("{v:.1} MB/s"),
        v => format!("{v:.0} MB/s"),
    }
}

pub fn build(hw: &[Hardware], rules: &Rules, sys: &System, corsair: Option<&Reading>, opt: &Options) -> Vec<Row> {
    let mut rows = Vec::new();
    build_cpu(&mut rows, hw, sys);
    build_gpu(&mut rows, hw, rules);
    if opt.motherboard {
        build_board(&mut rows, hw, rules, sys);
    }
    if opt.cooling {
        build_cooling(&mut rows, hw, rules, corsair);
    }
    if opt.memory {
        build_memory(&mut rows, hw, sys);
    }
    if opt.storage {
        build_storage(&mut rows, hw, rules, opt.disabled_storage);
    }
    rows.sort_by(|a, b| a.priority.cmp(&b.priority).then_with(|| a.hardware.to_lowercase().cmp(&b.hardware.to_lowercase())).then_with(|| a.key.cmp(&b.key)));
    rows
}

fn build_cpu(rows: &mut Vec<Row>, hw: &[Hardware], sys: &System) {
    let device = hw.iter().find(|h| h.kind == "Cpu");
    let c = device.map(cpu::read).unwrap_or_default();
    let mut name = device.map_or(String::new(), |d| clean_display_name(&d.name, ""));
    if name.len() <= 8 {
        name = sys.cpu_name.clone().unwrap_or(name);
    }
    if name.is_empty() {
        name = "CPU non détecté".into();
    }
    let mut main = row("CPU", "CPU", "CPU", "Temp. globale", &name, Value::Temp(c.temp), "CPU", 10);
    main.main = true;
    rows.push(main);
    let add = |rows: &mut Vec<Row>, name: &str, value: Value, key: &str, priority: i32| {
        rows.push(row("CPU", "CPU", "CPU", name, "", value, key, priority));
    };
    add(rows, "Charge CPU", or_dash(c.usage, |v| format!("{v:.0}%")), "CPU_USAGE", 14);
    add(rows, "Fréq. CPU", or_dash(c.mhz, |v| format!("{:.2} GHz", v / 1000.0)), "CPU_FREQ", 15);
    add(rows, "Puissance CPU", or_dash(c.watts, |v| format!("{v:.0} W")), "CPU_POWER", 16);
    if c.intel && c.detail.is_some_and(valid_temp) {
        add(rows, "Core moyenne", Value::Temp(c.detail), "CPU_CCD", 12);
    }
    if !c.amd && c.package.is_some_and(valid_temp) {
        add(rows, "Temp. Package", Value::Temp(c.package), "CPU_PACKAGE", 13);
        if let Some(r) = rows.last_mut() {
            r.hidden_by_default = true;
        }
    }
}

fn build_gpu(rows: &mut Vec<Row>, hw: &[Hardware], rules: &Rules) {
    let device = gpu::primary(hw, rules);
    let g = device.map(gpu::read).unwrap_or_default();
    let name = device.map_or_else(|| "GPU non détecté".into(), |d| clean_display_name(&d.name, "GPU"));
    let mut main = row("GPU", "GPU", "GPU", "Puce graphique", &name, Value::Temp(g.temp), "GPU", 20);
    main.main = true;
    rows.push(main);
    let mut add = |cat, name: &str, value, key: &str, priority| rows.push(row(cat, "GPU", "GPU", name, "", value, key, priority));
    add("GPU_HOTSPOT", "Hotspot", Value::Temp(g.hotspot), "GPU_HOTSPOT", 21);
    add("VRAM", "VRAM", Value::Temp(g.vram_temp), "GPU_VRAM", 22);
    let vram = match (g.vram_used_mb, g.vram_total_mb.filter(|t| *t > 0.0)) {
        (Some(u), Some(t)) => format!("{} Go / {} Go ({:.0}%)", gib_text(u / 1024.0), gib_text(t / 1024.0), u / t * 100.0).replace('.', ","),
        _ => "—".into(),
    };
    add("GPU", "VRAM utilisée", Value::Text(vram), "GPU_VRAM_USED", 23);
    add("GPU", "Charge GPU", or_dash(g.usage, |v| format!("{v:.0}%")), "GPU_USAGE", 24);
    add("GPU", "Puissance GPU", or_dash(g.watts, |v| format!("{v:.0} W")), "GPU_POWER", 25);
    for (i, fan) in g.fans.iter().enumerate() {
        let value = if fan.percent { Value::Text(format!("{:.0} %", fan.value)) } else { Value::Rpm(Some(fan.value)) };
        add("GPU", &fan.name, value, &format!("GPU_FAN_{}", i + 1), 26 + i as i32);
    }
}

fn build_board(rows: &mut Vec<Row>, hw: &[Hardware], rules: &Rules, sys: &System) {
    let m = mainboard::read(hw, rules);
    let name = sys.board_name.clone().unwrap_or_else(|| {
        hw.iter()
            .find(|h| h.kind == "Motherboard")
            .map_or_else(|| "Carte mère".into(), |h| clean_display_name(&h.name, "Carte mère"))
    });
    let mut main = row("CM", "CM", "CM", "Carte mère", &name, Value::Temp(m.system), "MB_SYSTEM", 40);
    main.main = true;
    rows.push(main);
    rows.push(row("CM", "CM", "CM", "Chipset", "", Value::Temp(m.chipset), "MB_PCH", 41));
    rows.push(row("CM", "CM", "CM", "VRM", "", Value::Temp(m.vrm), "MB_VRM", 42));
    if let Some(v) = m.rail12v {
        rows.push(row("CM", "CM", "CM", "+12V", "", Value::Text(format!("{v:.2} V")), "MB_12V", 43));
    }
}

fn build_cooling(rows: &mut Vec<Row>, hw: &[Hardware], rules: &Rules, corsair: Option<&Reading>) {
    let c = cooling::read(hw, rules);
    let board = hw
        .iter()
        .find(|h| h.kind == "Motherboard")
        .map_or_else(|| "Carte mère".into(), |h| clean_display_name(&h.name, "Carte mère"));
    // (nom, matériel, valeur, clé)
    let mut list: Vec<(String, String, Value, String)> = Vec::new();
    let mut push = |name: &str, hardware: &str, value: Value, key: &str| list.push((name.into(), hardware.into(), value, key.into()));

    if let Some(d) = corsair.filter(|d| d.has_value()) {
        if d.liquid.is_some_and(|v| v > 0.0) {
            push("Temp. liquide", &d.name, Value::Temp(d.liquid), "COOLING");
        }
        if d.pump.is_some_and(|v| v > 0.0) {
            push("Pompe AIO", &d.name, Value::Rpm(d.pump), "COOLING_CORSAIR_DIRECT_PUMP");
        }
        for (i, rpm) in d.fans.iter().enumerate() {
            push(&format!("Ventilateur AIO #{}", i + 1), "", Value::Rpm(Some(*rpm)), &format!("COOLING_CORSAIR_DIRECT_FAN_{}", i + 1));
        }
        if c.cpu_fan.is_some() {
            push("Ventilateur CPU", "", Value::Rpm(c.cpu_fan), "COOLING_CPU_FAN");
        }
    } else if let Some(p) = &c.pump {
        push(&p.name, &p.hardware, Value::Rpm(Some(p.rpm)), "COOLING");
        if c.liquid_temp.is_some() {
            push("Temp. liquide AIO Corsair", "", Value::Temp(c.liquid_temp), "COOLING_CORSAIR_H150I_LIQUID");
        }
        if c.cpu_fan.is_some() {
            push("Ventilateur CPU", "", Value::Rpm(c.cpu_fan), "COOLING_CPU_FAN");
        }
    } else if c.liquid_temp.is_some() {
        push("H150i PRO Temp. liquide", "Corsair H150i PRO", Value::Temp(c.liquid_temp), "COOLING");
        if c.cpu_fan.is_some() {
            push("Ventilateur CPU", "", Value::Rpm(c.cpu_fan), "COOLING_CPU_FAN");
        }
    } else if c.cpu_fan.is_some() {
        push("Ventilateur CPU", &board, Value::Rpm(c.cpu_fan), "COOLING");
    }
    for (i, (name, rpm)) in c.case_fans.iter().enumerate() {
        push(name, "", Value::Rpm(Some(*rpm)), &format!("COOLING_CASE_FAN_{}", i + 1));
    }

    // La première ligne porte le groupe, quel que soit le matériel disponible.
    for (i, (name, hardware, value, key)) in list.into_iter().enumerate() {
        let hardware = if i == 0 && hardware.is_empty() { board.clone() } else if i > 0 { String::new() } else { hardware };
        let mut r = row("REFR", "REFR", "REFR", &name, &hardware, value, &key, 71 + i as i32);
        r.main = i == 0;
        rows.push(r);
    }
}

fn build_memory(rows: &mut Vec<Row>, hw: &[Hardware], sys: &System) {
    let ram = memory::read(hw);
    let total = sys.ram_total as f64 / GIB;
    let used = sys.ram_total.saturating_sub(sys.ram_free) as f64 / GIB;
    let hardware = match ram.capacity_gb {
        Some(c) => format!("DDR5 {c:.0} Go"),
        None if sys.ram_total > 0 => format!("RAM {total:.0} Go"),
        None => "RAM".into(),
    };
    let known = |s: String| Value::Text(if sys.ram_total > 0 { s } else { "—".into() });
    let mut main = row("RAM", "RAM", "RAM", "Utilisation RAM", &hardware, known(format!("{} Go ({:.0}%)", gib_text(used), used / total * 100.0)), "RAM_USAGE", 80);
    main.main = true;
    rows.push(main);
    rows.push(row("RAM", "RAM", "RAM", "RAM Libre", "", known(format!("{} Go", gib_text(sys.ram_free as f64 / GIB))), "RAM_FREE", 81));
    rows.push(row("RAM", "RAM", "RAM", "Temp. RAM", "", Value::Temp(ram.temp), "RAM_TEMP", 82));
    rows.push(row("RAM", "RAM", "RAM", "Fréquence DDR5", "", or_dash(ram.mhz, |v| format!("{v:.0} MHz")), "RAM_FREQ", 83));
}

fn build_storage(rows: &mut Vec<Row>, hw: &[Hardware], rules: &Rules, disabled: &HashSet<String>) {
    for (i, d) in storage::read(hw, rules, disabled).into_iter().enumerate() {
        let cat = match d.label.as_str() {
            "HDD" => "HDD",
            "NVMe" => "NVME",
            _ => "SSD",
        };
        let group = format!("STORAGE:{}", d.id);
        // Un bloc contigu par disque.
        let base = 90 + i as i32 * 5;
        let mut main = row(cat, &group, &d.label, &d.display, &d.hardware, Value::Temp(d.temp), &group, base);
        main.main = true;
        rows.push(main);
        let mut add = |name: &str, text: String, suffix: &str, offset| {
            rows.push(row(cat, &group, &d.label, name, "", Value::Text(text), &format!("STORAGE_DETAIL:{}:{suffix}", d.id), base + offset));
        };
        add("Santé", d.health.map_or_else(|| "—".into(), |h| format!("{h:.0} %")), "health", 1);
        let to_gib = |gb: f64| gb * 1e9 / GIB;
        let space = match (d.used_gb, d.total_gb) {
            (Some(u), Some(t)) if t > 0.0 => format!("{:.0} Go / {:.0} Go", to_gib(u), to_gib(t)),
            _ => "—".into(),
        };
        add("Utilisation", space, "space", 2);
        add("Lecture", rate_text(d.read), "read", 3);
        add("Écriture", rate_text(d.write), "write", 4);
    }
}
