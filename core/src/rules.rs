//! compatibility_rules.json : les listes absentes ou vides reprennent les défauts internes.
use serde::Deserialize;

macro_rules! rules {
    ($($field:ident = $json:literal : [$($default:literal),* $(,)?];)*) => {
        #[derive(Debug, Clone, Deserialize)]
        #[serde(default)]
        pub struct Rules { $(#[serde(rename = $json)] pub $field: Vec<String>,)* }

        impl Default for Rules {
            fn default() -> Self {
                Self { $($field: vec![$($default.to_string()),*],)* }
            }
        }

        impl Rules {
            fn fill_missing(&mut self) {
                let d = Self::default();
                $(if self.$field.is_empty() { self.$field = d.$field; })*
            }
        }
    };
}

rules! {
    aio = "AioKeywords": ["aio","liquid cooler","water cooler","coolant","liquid","hydro","kraken","coreliquid","ryujin","ryuo","liquid freezer","h100","h115","h150","h170"];
    nvme = "StorageNvmeKeywords": ["nvme","nvm express","m.2","m2","pcie ssd","mp600","sn770","sn850","980 pro","990 pro","predator gm","firecuda"];
    sata = "StorageSataKeywords": ["sata","ssd sata","hdd","hard drive","disque dur","bx500","mx500","barracuda","blue","black"];
    mb_chipset = "MotherboardChipsetAliases": ["pch","chipset","sb","southbridge","south bridge","platform controller hub","promontory"];
    mb_system = "MotherboardSystemAliases": ["system","motherboard","mainboard","board","mb","mother board","main board","board temp","mb temp"];
    mb_vrm = "MotherboardVrmAliases": ["vrm mos","vrm","mos","mosfet","cpu vrm","vcore vrm","vr loop","vr vcc","vrm1","vrm2","cpu vr"];
    mb_exclusions = "MotherboardExclusions": ["cpu package","cpu core","core tctl","tctl","tdie","ccd","gpu","vram","memory junction","dimm","dram","ssd","hdd","nvme","drive","composite","m2 #","m.2 #","m2#","m.2#"];
    mb_ambiguous = "MotherboardAmbiguousExclusions": ["pcie","pci-e","pci express","aux","temp #","temperature #","tmpin"];
    health_remaining = "StorageHealthRemainingAliases": ["Remaining Life","Health","Available Spare","Life","Media Wearout Indicator","Wear Leveling Count"];
    health_used = "StoragePercentageUsedAliases": ["Percentage Used","Percent Used","Used"];
    solid_state = "StorageSolidStateKeywords": ["SSD","NVMe","M.2","Crucial","Samsung SSD","Kingston","Corsair","Predator","WD Black","SN","MP600"];
    gpu_nvidia = "GpuNvidiaDedicatedKeywords": ["nvidia","geforce","rtx","gtx","quadro"];
    gpu_radeon = "GpuRadeonDedicatedKeywords": ["radeon rx","rx ","xtx","radeon pro"];
    gpu_intel = "GpuIntelDedicatedKeywords": ["intel arc","arc "];
    gpu_integrated = "GpuIntegratedKeywords": ["radeon(tm) graphics","amd radeon graphics","integrated","igpu","uhd graphics","iris xe","intel hd","vega graphics","apu"];
    cooling_sources = "CoolingSourceHardwareKeywords": ["Corsair","Commander","Hydro","H100","H115","H150","H170","NZXT","Kraken","Smart Device","AIO","Liquid Cooler","Cooler"];
    cooling_ignore = "CoolingIgnoreAliases": ["GPU Fan","GPU","Graphics","VGA"];
    pump = "CoolingPumpAliases": ["Pump","Pompe","AIO Pump","AIO_PUMP","PUMP_FAN","W_PUMP","Water Pump","Liquid Pump","Kraken Pump","Hydro Pump"];
    cpu_fan = "CoolingCpuFanAliases": ["CPU Fan","CPU_FAN","CPU-FAN","CPU OPT","CPU_OPT","CPU Optional","Processor Fan","Radiator Fan","AIO Fan","Liquid Fan"];
    case_fan = "CoolingCaseFanAliases": ["System Fan","SYS Fan","SYS_FAN","Case Fan","Chassis Fan","CHA Fan","CHA_FAN","Rear Fan","Front Fan","Top Fan","Bottom Fan"];
    hub = "CoolingHubAliases": ["Commander","Corsair","NZXT","Kraken","Smart Device","Fan #","Fan ","Fan"];
}

impl Rules {
    /// Accepte les commentaires `//` de ligne. Retombe sur les défauts si le JSON est invalide.
    pub fn parse(json: &str) -> Self {
        let cleaned: String = json
            .trim_start_matches('\u{feff}')
            .lines()
            .filter(|l| !l.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut r: Rules = serde_json::from_str(&cleaned).unwrap_or_default();
        r.fill_missing();
        r
    }
}
