//! Secours quand LibreHardwareMonitor ne donne rien : état de santé Windows des disques
//! et zone thermique ACPI.
use crate::rows::{Row, Value};

/// (nom du disque, libellé)
pub type Health = Vec<(String, String)>;

/// Commande PowerShell : une ligne « nom|HealthStatus|OperationalStatus » par disque.
pub const HEALTH_SCRIPT: &str = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; Get-CimInstance -Namespace root/Microsoft/Windows/Storage -ClassName MSFT_PhysicalDisk | ForEach-Object { '{0}|{1}|{2}' -f $_.FriendlyName, $_.HealthStatus, ($_.OperationalStatus -join ',') }";

pub fn parse_health(output: &str) -> Health {
    output
        .lines()
        .filter_map(|line| {
            let mut parts = line.trim().split('|');
            let name = parts.next()?.trim();
            let health = parts.next()?.trim();
            // 3 = OK, 5 = panne prévue (SMART).
            let predicted = parts.next().is_some_and(|s| s.split(',').any(|c| c.trim() == "5"));
            let label = match health {
                _ if predicted => "Attention",
                "0" | "Healthy" => "Bon",
                "1" | "Warning" => "Attention",
                "2" | "Unhealthy" => "Critique",
                _ => return None,
            };
            (!name.is_empty()).then(|| (name.to_string(), label.to_string()))
        })
        .collect()
}

fn tokens(name: &str) -> Vec<String> {
    name.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty() && !["ata", "device", "usb", "scsi", "disk", "drive"].contains(t))
        .map(str::to_string)
        .collect()
}

fn same_drive(a: &str, b: &str) -> bool {
    let (a, b) = (tokens(a), tokens(b));
    let (short, long) = if a.len() <= b.len() { (&a, &b) } else { (&b, &a) };
    !short.is_empty() && short.iter().all(|t| long.contains(t))
}

/// Complète les santés restées à « — ».
pub fn apply_health(rows: &mut [Row], health: &Health) {
    let drives: Vec<(String, String)> = rows.iter().filter(|r| r.main && r.group.starts_with("STORAGE:")).map(|r| (r.group.clone(), r.hardware.clone())).collect();
    for (group, hardware) in drives {
        let Some((_, label)) = health.iter().find(|h| same_drive(&h.0, &hardware)) else { continue };
        for r in rows.iter_mut().filter(|r| r.group == group && r.key.ends_with(":health") && r.unavailable()) {
            r.value = Value::Text(label.clone());
        }
    }
}

/// Vrai s'il manque la température principale du processeur ou de la carte mère.
pub fn needs_temperature(rows: &[Row]) -> bool {
    rows.iter().any(|r| (r.key == "CPU" || r.key == "MB_SYSTEM") && r.temperature().is_none())
}

pub fn apply_temperature(rows: &mut [Row], acpi: f64) {
    for r in rows.iter_mut().filter(|r| (r.key == "CPU" || r.key == "MB_SYSTEM") && r.temperature().is_none()) {
        r.value = Value::Temp(Some(acpi));
        r.name = "Temp. secours (ACPI)".into();
    }
}
