//! Relevé brut envoyé par le pont LibreHardwareMonitor. Les noms de types sont ceux de LHM.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Sensor {
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    pub value: Option<f64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hardware {
    #[serde(rename = "type")]
    pub kind: String,
    pub name: String,
    pub id: String,
    #[serde(default)]
    pub sensors: Vec<Sensor>,
}

impl Hardware {
    /// Capteurs d'un type donné qui ont une valeur.
    pub fn of<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = &'a Sensor> {
        self.sensors
            .iter()
            .filter(move |s| s.kind == kind && s.value.is_some_and(f64::is_finite))
    }
    pub fn is_gpu(&self) -> bool {
        matches!(self.kind.as_str(), "GpuNvidia" | "GpuAmd" | "GpuIntel")
    }
}
