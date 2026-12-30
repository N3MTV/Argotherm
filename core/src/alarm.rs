//! Alerte de température avec hystérésis : un seul signal par dépassement.

#[derive(Default)]
pub struct Alarm {
    active: bool,
}

pub const HYSTERESIS: f64 = 3.0;

impl Alarm {
    pub fn active(&self) -> bool {
        self.active
    }

    /// `readings` : (température, seuil). Renvoie vrai à l'instant où l'alerte se déclenche.
    pub fn update(&mut self, readings: &[(Option<f64>, f64)]) -> bool {
        let margin = if self.active { HYSTERESIS } else { 0.0 };
        let now = readings.iter().any(|(t, limit)| t.is_some_and(|t| t >= limit - margin));
        let fired = now && !self.active;
        self.active = now;
        fired
    }
}
