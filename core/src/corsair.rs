//! Protocole Corsair Hydro Asetek PRO (lecture seule). Les E/S sont fournies par l'appelant.

pub const VENDOR_ID: u16 = 0x1B1C;
const CMD_PUMP: u8 = 0x31;
const CMD_FAN: u8 = 0x41;
const CMD_LIQUID: u8 = 0xA9;

pub struct Model {
    pub pid: u16,
    pub name: &'static str,
    pub fans: u8,
}

/// Seuls les modèles dont le protocole est validé sont lus.
pub const READABLE: [Model; 4] = [
    Model { pid: 0x0C12, name: "Hydro H150i PRO", fans: 3 },
    Model { pid: 0x0C13, name: "Hydro H115i PRO", fans: 2 },
    Model { pid: 0x0C15, name: "Hydro H100i PRO", fans: 2 },
    Model { pid: 0x0C16, name: "Hydro H80i PRO", fans: 2 },
];

pub fn model(vid: u16, pid: u16) -> Option<&'static Model> {
    (vid == VENDOR_ID).then(|| READABLE.iter().find(|m| m.pid == pid))?
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct Reading {
    pub name: String,
    pub liquid: Option<f64>,
    pub pump: Option<f64>,
    pub fans: Vec<f64>,
}

impl Reading {
    pub fn has_value(&self) -> bool {
        self.liquid.is_some() || self.pump.is_some() || !self.fans.is_empty()
    }
}

/// Réponse : écho de commande, 2 octets d'état, puis les données.
fn payload(response: &[u8], command: u8, min: usize) -> Result<&[u8], String> {
    if response.len() < 3 + min {
        return Err(format!("réponse trop courte : {} octet(s)", response.len()));
    }
    if response[0] != command {
        return Err(format!("commande 0x{:02X} reçue, 0x{command:02X} attendue", response[0]));
    }
    Ok(&response[3..])
}

fn liquid(d: &[u8]) -> Option<f64> {
    let whole = f64::from(d[0] as i8);
    let step = if whole < 0.0 { -0.1 } else { 0.1 };
    (d[1] <= 9).then(|| whole + f64::from(d[1]) * step)
}

/// `io` envoie une requête et renvoie la réponse. Chaque mesure est indépendante.
pub fn read(model: &Model, mut io: impl FnMut(&[u8]) -> Result<Vec<u8>, String>) -> Reading {
    let mut r = Reading { name: model.name.to_string(), ..Default::default() };
    if let Ok(resp) = io(&[CMD_LIQUID]) {
        r.liquid = payload(&resp, CMD_LIQUID, 2).ok().and_then(liquid);
    }
    if let Ok(resp) = io(&[CMD_PUMP]) {
        r.pump = payload(&resp, CMD_PUMP, 2).ok().map(|d| f64::from(u16::from_be_bytes([d[0], d[1]])));
    }
    for channel in 0..model.fans {
        if let Ok(resp) = io(&[CMD_FAN, channel]) {
            if let Ok(d) = payload(&resp, CMD_FAN, 3) {
                r.fans.push(f64::from(u16::from_be_bytes([d[1], d[2]])));
            }
        }
    }
    r
}
