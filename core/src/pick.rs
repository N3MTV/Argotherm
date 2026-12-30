//! Sélection des capteurs, reprise de HardwareReader.cs (mêmes scores, mêmes priorités).
use crate::model::{Hardware, Sensor};
use crate::rules::Rules;
use crate::text::{contains_any, fan_number, normalize_sensor_name as norm};
use std::collections::HashSet;

pub fn valid_temp(v: f64) -> bool {
    v > 0.0 && v < 130.0
}

fn val(s: &Sensor) -> f64 {
    s.value.unwrap_or(f64::NAN)
}

/// Meilleur score > 0 ; à égalité, ordre alphabétique du nom.
fn best<'a>(sensors: impl Iterator<Item = &'a Sensor>, score: impl Fn(&Sensor) -> i32) -> Option<f64> {
    sensors
        .filter(|s| valid_temp(val(s)))
        .map(|s| (score(s), s))
        .filter(|(sc, _)| *sc > 0)
        .min_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)))
        .map(|(_, s)| val(s))
}

pub fn exact(hw: &Hardware, kind: &str, name: &str) -> Option<f64> {
    hw.of(kind).find(|s| s.name.eq_ignore_ascii_case(name)).map(val)
}

pub fn containing<S: AsRef<str>>(hw: &Hardware, kind: &str, needles: &[S]) -> Option<f64> {
    needles.iter().find_map(|n| {
        hw.of(kind)
            .find(|s| contains_any(&s.name, &[n.as_ref()]))
            .map(val)
    })
}

/// Tous les noms exacts d'abord, puis les correspondances partielles.
pub fn by_priority(hw: &Hardware, kind: &str, names: &[&str]) -> Option<f64> {
    names
        .iter()
        .find_map(|n| exact(hw, kind, n))
        .or_else(|| containing(hw, kind, names))
}

fn max_temp(hw: &Hardware) -> Option<f64> {
    hw.of("Temperature").map(val).filter(|v| valid_temp(*v)).reduce(f64::max)
}

fn average(values: impl Iterator<Item = f64>) -> Option<f64> {
    let v: Vec<f64> = values.collect();
    (!v.is_empty()).then(|| v.iter().sum::<f64>() / v.len() as f64)
}

pub mod cpu {
    use super::*;

    #[derive(Debug, Default, Clone, PartialEq)]
    pub struct Cpu {
        pub temp: Option<f64>,
        pub detail: Option<f64>,
        pub package: Option<f64>,
        pub usage: Option<f64>,
        pub mhz: Option<f64>,
        pub watts: Option<f64>,
        pub intel: bool,
        pub amd: bool,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Global,
        Detail,
        Package,
    }

    /// Identifiant du type "/amdcpu/0/temperature/N".
    fn amd_temp_index(s: &Sensor) -> Option<u32> {
        let rest = s.id.to_ascii_lowercase();
        let rest = rest.strip_prefix("/amdcpu/")?.to_string();
        rest.split_once("/temperature/")?.1.parse().ok()
    }

    fn is_tctl_tdie(s: &Sensor) -> bool {
        let n = norm(&s.name);
        amd_temp_index(s) == Some(2) || (n.contains("tctl") && n.contains("tdie"))
    }

    fn is_ccd1(s: &Sensor) -> bool {
        let n = norm(&s.name);
        amd_temp_index(s) == Some(3) || (n.starts_with("ccd1") && n.contains("tdie"))
    }

    fn score(s: &Sensor, kind: Kind, intel: bool, amd: bool) -> i32 {
        let name = norm(&s.name);
        let ccd = contains_any(&name, &["ccd"]) || amd_temp_index(s) == Some(3);
        let tctl = contains_any(&name, &["tctl", "core tctl tdie", "core (tctl/tdie)"]);
        let package = contains_any(&name, &["cpu package", "package"]) && !ccd && !tctl;
        let avg = contains_any(&name, &["core average", "core avg"]);
        let max = contains_any(&name, &["core max", "max core"]);
        let generic = name == "cpu" || name.starts_with("cpu ");
        let numbered = contains_any(&name, &["core #", "core 0", "core 1", "core 2", "core 3", "core 4", "core 5", "core 6", "core 7", "core 8", "core 9"]);
        let io_die = contains_any(&name, &["io die", "iod", "i/o die"]);
        match kind {
            Kind::Global if amd && tctl => 360,
            Kind::Global if amd && package => 310,
            Kind::Global if amd && ccd => 0,
            Kind::Global if intel && package => 360,
            Kind::Global if intel && max => 270,
            Kind::Global if intel && avg => 250,
            Kind::Global if io_die || numbered => 0,
            Kind::Global if generic => 120,
            Kind::Detail if amd && ccd => 360,
            Kind::Detail if amd && tctl => 180,
            Kind::Detail if intel && avg => 340,
            Kind::Detail if intel && max => 300,
            Kind::Detail if intel && package => 160,
            Kind::Detail if numbered => 80,
            Kind::Package if package => 360,
            Kind::Package if tctl || ccd => 0,
            Kind::Package if generic => 100,
            _ => 0,
        }
    }

    pub fn read(hw: &Hardware) -> Cpu {
        let id = hw.id.to_ascii_lowercase();
        let name = hw.name.to_ascii_lowercase();
        let intel = id.contains("/intelcpu") || name.contains("intel");
        let amd = id.contains("/amdcpu") || name.contains("amd") || name.contains("ryzen");
        let temps = || hw.of("Temperature");
        let valid = || temps().filter(|s| valid_temp(val(s)));

        let tctl = if amd { valid().find(|s| is_tctl_tdie(s)).map(val) } else { None };
        let mut temp = tctl.or_else(|| best(temps(), |s| score(s, Kind::Global, intel, amd)));
        if !amd {
            temp = temp.or_else(|| max_temp(hw));
        }
        // AMD : la ligne CCD ne vient que du vrai capteur CCD1, sans repli.
        let detail = if amd {
            valid().find(|s| is_ccd1(s)).map(val)
        } else {
            best(temps(), |s| score(s, Kind::Detail, intel, amd))
        };
        let mut package = valid()
            .find(|s| {
                let n = norm(&s.name);
                n == "cpu package"
                    || n == "package"
                    || (contains_any(&n, &["package"]) && !contains_any(&n, &["tctl", "tdie", "ccd", "power"]))
            })
            .map(val);
        if !intel && !amd {
            package = package.or_else(|| best(temps(), |s| score(s, Kind::Package, false, false)));
        }

        let cores = |prefixes: &[&str]| {
            average(
                hw.of("Clock")
                    .filter(|s| prefixes.iter().any(|p| s.name.starts_with(p)))
                    .filter(|s| !contains_any(&s.name, &["Effective"]))
                    .map(val)
                    .filter(|v| *v > 0.0),
            )
        };
        let mhz = if intel {
            cores(&["P-Core #", "E-Core #"])
                .or_else(|| exact(hw, "Clock", "Bus Speed"))
                .or_else(|| cores(&["Core #"]))
        } else {
            exact(hw, "Clock", "Cores (Average)").or_else(|| cores(&["Core #"]))
        };

        Cpu {
            temp,
            detail,
            package,
            mhz,
            usage: by_priority(hw, "Load", &["CPU Total", "Total", "Processor Total", "CPU"]),
            watts: by_priority(hw, "Power", &["CPU Package", "Package", "PPT", "Processor", "CPU"]),
            intel,
            amd,
        }
    }
}

/// Score "nom exact" (200 - rang) ou "contient" (100 - rang).
fn score_by_names<S: AsRef<str>>(name: &str, exact: &[S], contains: &[S]) -> i32 {
    if let Some(i) = exact.iter().position(|e| name.eq_ignore_ascii_case(e.as_ref())) {
        return 200 - i as i32;
    }
    contains
        .iter()
        .position(|c| name.contains(&c.as_ref().to_lowercase()))
        .map_or(0, |i| 100 - i as i32)
}

pub mod gpu {
    use super::*;

    #[derive(Debug, Default, Clone)]
    pub struct Fan {
        pub name: String,
        pub value: f64,
        pub percent: bool,
    }

    #[derive(Debug, Default, Clone)]
    pub struct Gpu {
        pub temp: Option<f64>,
        pub hotspot: Option<f64>,
        pub vram_temp: Option<f64>,
        pub usage: Option<f64>,
        pub watts: Option<f64>,
        pub vram_used_mb: Option<f64>,
        pub vram_total_mb: Option<f64>,
        pub fans: Vec<Fan>,
    }

    fn first_named(hw: &Hardware, kind: &str, exact_names: &[&str], contains: &[&str]) -> Option<f64> {
        exact_names
            .iter()
            .find_map(|n| exact(hw, kind, n))
            .or_else(|| containing(hw, kind, contains))
    }

    fn selection_score(gpu: &Hardware, r: &Rules) -> i32 {
        let name = norm(&format!("{} {}", gpu.name, gpu.id));
        let mut score = match gpu.kind.as_str() {
            "GpuNvidia" => 500,
            "GpuAmd" => 350,
            "GpuIntel" => 250,
            _ => 0,
        };
        if contains_any(&name, &r.gpu_nvidia) {
            score += 250;
        }
        if contains_any(&name, &r.gpu_radeon) {
            score += 220;
        }
        if contains_any(&name, &r.gpu_intel) {
            score += 220;
        }
        if contains_any(&name, &r.gpu_integrated) {
            score -= 300;
        }
        match first_named(gpu, "SmallData", &["GPU Memory Total", "D3D Dedicated Memory Total"], &["memory total", "dedicated memory total"]) {
            Some(v) if v > 1024.0 => score += 80,
            Some(v) if v > 0.0 => score -= 80,
            _ => {}
        }
        score
    }

    pub fn primary<'a>(all: &'a [Hardware], r: &Rules) -> Option<&'a Hardware> {
        all.iter()
            .filter(|h| h.is_gpu())
            .min_by(|a, b| selection_score(b, r).cmp(&selection_score(a, r)).then_with(|| a.name.cmp(&b.name)))
    }

    const MEMORY: [&str; 6] = ["gpu memory junction", "memory junction", "gpu memory", "memory temperature", "vram", "mem junction"];
    const HOTSPOT: [&str; 5] = ["gpu hot spot", "gpu hotspot", "hot spot", "hotspot", "junction temperature"];
    const CORE: [&str; 6] = ["gpu core", "gpu temperature", "core temperature", "edge temperature", "edge", "core"];

    pub fn read(hw: &Hardware) -> Gpu {
        let is_memory = |n: &str| contains_any(n, &["memory junction", "memory temperature", "gpu memory", "vram", "mem junction"]);
        let is_hotspot = |n: &str| contains_any(n, &["hot spot", "hotspot", "junction"]);
        let temps = || hw.of("Temperature");
        let core = best(temps(), |s| {
            let n = norm(&s.name);
            if is_memory(&n) || is_hotspot(&n) {
                return 0;
            }
            let bonus = if contains_any(&n, &["gpu core", "gpu temperature", "core temperature", "edge temperature"]) || n == "core" || n == "edge" { 40 } else { 0 };
            score_by_names(&n, &CORE, &CORE) + bonus
        });
        let hotspot = best(temps(), |s| {
            let n = norm(&s.name);
            if is_memory(&n) { 0 } else { score_by_names(&n, &HOTSPOT, &["hot spot", "hotspot", "junction"]) }
        });
        let vram_temp = best(temps(), |s| score_by_names(&norm(&s.name), &MEMORY, &MEMORY));

        // Priorité aux RPM réels (0 tr/min est une information en mode Zero RPM).
        let fans = |kind: &str, percent: bool| {
            let mut v: Vec<(u32, Fan)> = hw
                .of(kind)
                .filter(|s| contains_any(&s.name, &["fan", "ventil"]))
                .filter(|s| val(s) >= 0.0 && (!percent || val(s) <= 100.0))
                .map(|s| {
                    let idx = crate::text::trailing_number(&s.name);
                    let name = idx.map_or("Ventilateur GPU".to_string(), |i| format!("Ventilateur GPU {i}"));
                    (idx.unwrap_or(999), Fan { name, value: val(s), percent })
                })
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.name.cmp(&b.1.name)));
            v.into_iter().take(3).map(|x| x.1).collect::<Vec<_>>()
        };
        let mut fan_list = fans("Fan", false);
        if fan_list.is_empty() {
            fan_list = fans("Control", true);
        }

        Gpu {
            temp: core.or_else(|| max_temp(hw)),
            hotspot,
            vram_temp,
            usage: first_named(hw, "Load", &["GPU Core", "GPU", "3D", "D3D 3D"], &["gpu core", "d3d 3d", "3d", "gpu"]),
            watts: first_named(hw, "Power", &["GPU Package", "GPU Board Power", "Board Power", "GPU Power", "Total", "Package"], &["package", "board power", "gpu power", "total"]),
            vram_used_mb: first_named(hw, "SmallData", &["GPU Memory Used", "D3D Dedicated Memory Used", "Dedicated Memory Used"], &["gpu memory used", "dedicated memory used", "memory used"]),
            vram_total_mb: first_named(hw, "SmallData", &["GPU Memory Total", "D3D Dedicated Memory Total", "Dedicated Memory Total"], &["gpu memory total", "dedicated memory total", "memory total"]),
            fans: fan_list,
        }
    }
}

pub mod mainboard {
    use super::*;

    #[derive(Debug, Default, Clone)]
    pub struct Mainboard {
        pub system: Option<f64>,
        pub chipset: Option<f64>,
        pub vrm: Option<f64>,
        pub rail12v: Option<f64>,
    }

    #[derive(Clone, Copy)]
    enum Kind {
        System,
        Chipset,
        Vrm,
    }

    fn brand(text: &str) -> &'static str {
        const BRANDS: [(&str, &[&str]); 5] = [
            ("ASUS", &["ASUSTeK", "ASUS", "ROG", "TUF", "PRIME"]),
            ("Gigabyte", &["Gigabyte", "AORUS"]),
            ("ASRock", &["ASRock", "Steel Legend", "Phantom Gaming", "Taichi", "Pro RS"]),
            ("Biostar", &["BIOSTAR", "Racing", "Valkyrie"]),
            ("MSI", &["Micro-Star", "MSI", "MAG ", "MPG ", "MEG ", "PRO ", "CoreLiquid"]),
        ];
        BRANDS.iter().find(|(_, k)| contains_any(text, k)).map_or("Générique", |(b, _)| b)
    }

    fn score(s: &Sensor, brand: &str, kind: Kind, r: &Rules) -> i32 {
        let n = norm(&s.name);
        if contains_any(&n, &r.mb_exclusions) || contains_any(&n, &r.mb_ambiguous) {
            return 0;
        }
        let aliases = match kind {
            Kind::Chipset => &r.mb_chipset,
            Kind::System => &r.mb_system,
            Kind::Vrm => &r.mb_vrm,
        };
        let mut score = score_by_names(&n, aliases, aliases);
        if score > 0 {
            match brand {
                "ASUS" if contains_any(&n, &["t_sensor"]) => score -= 30,
                "Gigabyte" if contains_any(&n, &["pch", "vrm mos"]) => score += 5,
                "ASRock" if contains_any(&n, &["motherboard", "mainboard", "vrm"]) => score += 5,
                "MSI" if contains_any(&n, &["pch", "vrm mos", "system"]) => score += 5,
                _ => {}
            }
        }
        score
    }

    /// Rang des sondes SuperIO anonymes ; None = sonde annexe refusée.
    fn ordinal_rank(n: &str) -> Option<u32> {
        if contains_any(n, &["pcie", "pci-e", "pci express", "aux", "remote", "external", "t sensor", "t_sensor"]) {
            return None;
        }
        for i in 0..4 {
            let forms = [format!("tmpin{i}"), format!("tmpin {i}"), format!("temperature {i}"), format!("temp {i}"), format!("temperature #{i}"), format!("sensor {i}")];
            if forms.iter().any(|f| n.contains(f.as_str())) {
                return Some(i);
            }
        }
        if n == "temperature" || n == "temp" {
            Some(50)
        } else if n.contains("temp") || n.contains("tmpin") {
            Some(40)
        } else {
            None
        }
    }

    pub fn read(all: &[Hardware], r: &Rules) -> Mainboard {
        let boards: Vec<&Hardware> = all.iter().filter(|h| h.kind == "Motherboard" || h.kind == "SuperIO").collect();
        let identity: String = boards.iter().map(|h| format!("{} {} ", h.name, h.id)).collect();
        let brand = brand(&identity);
        let sensors: Vec<&Sensor> = boards.iter().flat_map(|h| h.of("Temperature")).filter(|s| valid_temp(val(s))).collect();
        let mut used: HashSet<&str> = HashSet::new();

        let mut pick = |kind: Kind| -> Option<f64> {
            let free = || sensors.iter().copied().filter(|s| !used.contains(s.id.as_str()));
            let mut chosen = free()
                .map(|s| (score(s, brand, kind, r), s))
                .filter(|(sc, _)| *sc > 0)
                .min_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)))
                .map(|x| x.1);
            if chosen.is_none() {
                let mut pool: Vec<(u32, &Sensor)> = free()
                    .filter_map(|s| {
                        let n = norm(&s.name);
                        if contains_any(&n, &r.mb_exclusions) {
                            return None;
                        }
                        ordinal_rank(&n).map(|k| (k, s))
                    })
                    .collect();
                pool.sort_by_key(|x| x.0);
                let index = match kind {
                    Kind::System => 0,
                    Kind::Chipset => 1,
                    Kind::Vrm => 2,
                };
                chosen = pool.get(index).map(|x| x.1);
            }
            chosen.map(|s| {
                used.insert(s.id.as_str());
                val(s)
            })
        };

        // Ordre : Système d'abord, puis Chipset, puis VRM.
        let system = pick(Kind::System);
        let chipset = pick(Kind::Chipset);
        let vrm = pick(Kind::Vrm);
        let rail12v = boards
            .iter()
            .flat_map(|h| h.of("Voltage"))
            .filter(|s| val(s) > 8.0 && val(s) < 16.0)
            .find(|s| {
                let n = norm(&s.name);
                n.contains("12v") || n.contains("+12") || n.contains("12 v")
            })
            .map(val);

        Mainboard { system, chipset, vrm, rail12v }
    }
}

pub mod cooling {
    use super::*;

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum Role {
        Pump,
        Cpu,
        Case,
        Hub,
    }

    #[derive(Debug, Clone)]
    pub struct Candidate {
        pub role: Role,
        pub name: String,
        pub hardware: String,
        pub rpm: f64,
        index: u32,
        score: i32,
    }

    #[derive(Debug, Default, Clone)]
    pub struct Cooling {
        pub pump: Option<Candidate>,
        pub cpu_fan: Option<f64>,
        pub case_fans: Vec<(String, f64)>,
        pub liquid_temp: Option<f64>,
    }

    fn numbered(label: &str, n: u32) -> String {
        if n > 0 { format!("{label} #{n}") } else { label.to_string() }
    }

    fn is_h150i(h: &Hardware, r: &Rules) -> bool {
        let text = format!("{} {}", h.name, h.id);
        (contains_any(&text, &r.aio)
            || contains_any(&text, &["H150i PRO", "H150iPro", "Corsair Hydro H150i", "Corsair H150i", "pid/000c12", "pid_000c12", "000c12"]))
            && !contains_any(&text, &["MP600", "Vengeance", "DDR", "Memory", "RAM", "SSD", "NVMe"])
    }

    fn candidate(h: &Hardware, s: &Sensor, r: &Rules) -> Option<Candidate> {
        let rpm = val(s);
        if rpm <= 0.0 || rpm.is_nan() {
            return None;
        }
        let sensor = s.name.trim();
        let index = fan_number(sensor).or_else(|| fan_number(&h.name)).unwrap_or(0);
        let combined = format!("{} {sensor}", h.name);

        let mut corsair = false;
        let mut profile: Option<(Role, String)> = None;
        if is_h150i(h, r) {
            if contains_any(&combined, &["Pump", "Pompe", "AIO_PUMP", "AIO Pump", "Liquid Pump"]) {
                profile = Some((Role::Pump, "Pompe AIO".into()));
            } else if contains_any(&combined, &["Fan", "Ventilateur", "Radiator"]) {
                profile = Some((Role::Hub, numbered("Ventilateur AIO", index)));
            }
            corsair = profile.is_some();
        }
        let (role, name) = match profile {
            Some(p) => p,
            None => {
                if contains_any(&combined, &r.cooling_ignore) {
                    return None;
                } else if contains_any(&combined, &r.pump) {
                    (Role::Pump, "Pompe AIO".into())
                } else if contains_any(&combined, &r.cpu_fan) {
                    (Role::Cpu, "Ventilateur CPU".into())
                } else if contains_any(&combined, &r.case_fan) {
                    (Role::Case, numbered("Ventilateur boîtier", index))
                } else if contains_any(&combined, &r.hub) {
                    (Role::Hub, numbered("Ventilateur hub", index))
                } else {
                    return None;
                }
            }
        };

        let mut score = if corsair { 300 } else { 0 };
        score += match h.kind.as_str() {
            "Cooler" => 150,
            "Motherboard" | "SuperIO" => 100,
            _ => 0,
        };
        score += match role {
            Role::Pump => 50,
            Role::Cpu => 40,
            Role::Case => 30,
            Role::Hub => 10,
        };
        if sensor.contains('#') {
            score += 5;
        }
        Some(Candidate { role, name, hardware: h.name.clone(), rpm, index, score })
    }

    pub fn read(all: &[Hardware], r: &Rules) -> Cooling {
        let candidates: Vec<Candidate> = all
            .iter()
            .filter(|h| matches!(h.kind.as_str(), "Motherboard" | "SuperIO" | "Cooler") || contains_any(&h.name, &r.cooling_sources))
            .flat_map(|h| h.of("Fan").filter_map(|s| candidate(h, s, r)))
            .collect();
        let order = |a: &&Candidate, b: &&Candidate| b.score.cmp(&a.score).then(a.index.cmp(&b.index));
        let top = |role: Role| candidates.iter().filter(|c| c.role == role).min_by(order);

        // Un seul candidat par libellé, boîtier avant hub, 8 au maximum.
        let mut others: Vec<&Candidate> = candidates.iter().filter(|c| matches!(c.role, Role::Case | Role::Hub)).collect();
        others.sort_by(order);
        let mut seen = HashSet::new();
        others.retain(|c| seen.insert(c.name.to_lowercase()));
        others.sort_by_key(|c| (c.role == Role::Hub, c.index));
        let (mut case_no, mut hub_no) = (0, 0);
        let case_fans = others
            .into_iter()
            .take(8)
            .map(|c| {
                if c.role == Role::Case {
                    case_no += 1;
                    (format!("Ventilateur boîtier #{case_no}"), c.rpm)
                } else {
                    hub_no += 1;
                    (format!("Ventilateur hub #{hub_no}"), c.rpm)
                }
            })
            .collect();

        let liquid_temp = all
            .iter()
            .filter(|h| is_h150i(h, r))
            .flat_map(|h| h.of("Temperature").map(move |s| (h, s)))
            .filter(|(_, s)| valid_temp(val(s)))
            .filter_map(|(h, s)| {
                let text = format!("{} {} {}", h.name, s.name, s.id);
                let mut score = 10;
                if contains_any(&text, &["Liquid", "Coolant", "Water", "Liquide"]) {
                    score += 100;
                }
                if contains_any(&text, &["Temperature", "Temp"]) {
                    score += 20;
                }
                if contains_any(&text, &["CPU", "GPU", "VRM", "SSD", "NVMe", "DIMM"]) {
                    score -= 100;
                }
                (score > 0).then_some((score, val(s)))
            })
            .reduce(|a, b| if b.0 > a.0 { b } else { a })
            .map(|x| x.1);

        Cooling {
            pump: top(Role::Pump).cloned(),
            cpu_fan: top(Role::Cpu).map(|c| c.rpm),
            case_fans,
            liquid_temp,
        }
    }
}

pub mod storage {
    use super::*;

    #[derive(Debug, Clone)]
    pub struct Drive {
        pub id: String,
        pub label: String,
        pub display: String,
        pub hardware: String,
        pub priority: i32,
        pub temp: Option<f64>,
        pub health: Option<f64>,
        pub used_gb: Option<f64>,
        pub total_gb: Option<f64>,
        pub read: Option<f64>,
        pub write: Option<f64>,
    }

    fn temp_score(s: &Sensor) -> i32 {
        let n = norm(&s.name);
        match n.as_str() {
            "composite temperature" => 360,
            "temperature" => 330,
            "drive temperature" => 310,
            _ if contains_any(&n, &["sensor 2", "sensor 3", "temp 2", "temp 3", "temperature 2", "temperature 3", "maximum", "max"]) => 40,
            _ if contains_any(&n, &["controller"]) => 80,
            _ if contains_any(&n, &["composite"]) => 260,
            _ if contains_any(&n, &["drive"]) => 230,
            _ if contains_any(&n, &["temperature", "temp"]) => 120,
            _ => 0,
        }
    }

    fn health(h: &Hardware, r: &Rules) -> Option<f64> {
        let direct = exact(h, "Level", "Life")
            .or_else(|| containing(h, "Level", &r.health_remaining))
            .or_else(|| containing(h, "Load", &r.health_remaining));
        if let Some(v) = direct.filter(|v| (0.0..=100.0).contains(v)) {
            return Some(v);
        }
        let id = h.id.to_ascii_lowercase();
        let solid = id.contains("/nvme") || id.contains("/ssd") || contains_any(&h.name, &r.solid_state);
        exact(h, "Level", "Percentage Used")
            .or_else(|| containing(h, "Level", &r.health_used))
            .filter(|v| solid && (0.0..=100.0).contains(v))
            .map(|v| 100.0 - v)
    }

    fn rate(h: &Hardware, name: &str) -> Option<f64> {
        exact(h, "Throughput", name)
            .or_else(|| containing(h, "Throughput", &[name.trim_end_matches(" Rate")]))
            .or_else(|| exact(h, "Data", name))
    }

    fn label(h: &Hardware, r: &Rules) -> &'static str {
        let id = h.id.to_ascii_lowercase();
        if id.contains("/nvme") || contains_any(&h.name, &r.nvme) {
            "NVMe"
        } else if id.contains("/hdd") || contains_any(&h.name, &["hdd", "hard drive", "disque dur"]) {
            "HDD"
        } else {
            "SSD"
        }
    }

    fn display_name(h: &Hardware, label: &str, index: usize) -> String {
        let name = h.name.trim();
        for brand in ["Corsair", "Predator", "Crucial", "Samsung"] {
            if contains_any(name, &[brand]) {
                return brand.to_string();
            }
        }
        name.split_whitespace().next().map_or(format!("{label} {index}"), str::to_string)
    }

    /// FNV-1a 64 bits, comme la version C# (unités UTF-16).
    fn group_id(h: &Hardware) -> String {
        let identity = format!("{}|{}", h.id, crate::text::collapse_spaces(&h.name));
        let hash = identity
            .encode_utf16()
            .fold(14695981039346656037u64, |acc, c| (acc ^ u64::from(c)).wrapping_mul(1099511628211));
        format!("extra_{hash:016x}")
    }

    pub fn read(all: &[Hardware], r: &Rules, disabled: &HashSet<String>) -> Vec<Drive> {
        let mut list: Vec<&Hardware> = all
            .iter()
            .filter(|h| h.kind == "Storage")
            .filter(|h| !disabled.contains(&crate::text::collapse_spaces(&h.name).to_lowercase()))
            .collect();
        list.sort_by(|a, b| a.name.cmp(&b.name));

        let mut extra = 0;
        let mut out: Vec<Drive> = list
            .into_iter()
            .map(|h| {
                extra += 1;
                let label = label(h, r).to_string();
                Drive {
                    id: group_id(h),
                    display: display_name(h, &label, extra),
                    label,
                    hardware: crate::text::clean_display_name(&h.name, "Disque"),
                    priority: 54,
                    temp: best(h.of("Temperature"), temp_score),
                    health: health(h, r),
                    used_gb: exact(h, "Data", "Free Space")
                        .zip(exact(h, "Data", "Total Space"))
                        .map(|(free, total)| (total - free).max(0.0)),
                    total_gb: exact(h, "Data", "Total Space"),
                    read: rate(h, "Read Rate"),
                    write: rate(h, "Write Rate"),
                }
            })
            .collect();
        out.sort_by_key(|d| d.priority);
        out
    }
}

pub mod memory {
    use super::*;

    #[derive(Debug, Default, Clone)]
    pub struct Ram {
        pub temp: Option<f64>,
        pub mhz: Option<f64>,
        pub capacity_gb: Option<f64>,
    }

    /// "…E6000C36" -> 6000, "…G60C36" -> 6000.
    pub fn speed_from_name(name: &str) -> Option<u32> {
        let b = name.to_ascii_uppercase().into_bytes();
        let find = |marker: u8, len: usize| {
            (0..b.len()).find_map(|i| {
                let part = b.get(i..i + len + 4)?;
                let digits = &part[1..1 + len];
                (part[0] == marker
                    && digits.iter().all(u8::is_ascii_digit)
                    && part[1 + len] == b'C'
                    && part[2 + len..4 + len].iter().all(u8::is_ascii_digit))
                .then(|| std::str::from_utf8(digits).ok()?.parse::<u32>().ok())?
            })
        };
        find(b'E', 4).or_else(|| find(b'G', 2).map(|v| v * 100))
    }

    pub fn read(all: &[Hardware]) -> Ram {
        let dimms: Vec<&Hardware> = all
            .iter()
            .filter(|h| h.kind == "Memory" && (h.id.to_ascii_lowercase().contains("/memory/dimm") || exact(h, "Data", "Capacity").is_some()))
            .collect();
        let temp = average(
            dimms
                .iter()
                .flat_map(|h| h.of("Temperature"))
                .filter(|s| s.name.to_ascii_uppercase().starts_with("DIMM #"))
                .map(val)
                .filter(|v| valid_temp(*v)),
        );
        let total_hw = all
            .iter()
            .find(|h| h.kind == "Memory" && h.id == "/ram")
            .or_else(|| all.iter().find(|h| h.kind == "Memory"));
        let mhz = total_hw
            .and_then(|h| containing(h, "Clock", &["Memory", "DRAM"]))
            .filter(|v| *v > 0.0)
            .or_else(|| {
                dimms
                    .iter()
                    .find_map(|h| speed_from_name(&crate::text::clean_display_name(&h.name, "")))
                    .map(f64::from)
            })
            .or_else(|| {
                dimms
                    .iter()
                    .flat_map(|h| h.of("Timing"))
                    .find(|s| s.name.contains("tCKAVGmin") && val(s) > 0.0)
                    .map(|s| (2000.0 / val(s) / 100.0).round() * 100.0)
            });
        let capacity: f64 = dimms.iter().filter_map(|h| exact(h, "Data", "Capacity")).filter(|v| *v > 0.0).sum();
        Ram { temp, mhz, capacity_gb: (capacity > 0.0).then_some(capacity) }
    }
}
