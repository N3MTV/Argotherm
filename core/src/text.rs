//! Équivalents de ContainsAny / NormalizeSensorName / CleanHardwareDisplayName.

fn fold(c: char) -> char {
    match c {
        'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'î' | 'ï' => 'i',
        'ô' | 'ö' => 'o',
        'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        _ => c,
    }
}

fn keyword(value: &str) -> String {
    let spaced: String = value
        .to_lowercase()
        .chars()
        .map(fold)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Recherche directe insensible à la casse, puis recherche normalisée par mots
/// ("AIO_PUMP", "AIO-PUMP" et "AIO Pump" sont équivalents).
pub fn contains_any<S: AsRef<str>>(text: &str, needles: &[S]) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let lower = text.to_lowercase();
    let padded = format!(" {} ", keyword(text));
    needles.iter().any(|n| {
        let n = n.as_ref();
        if n.trim().is_empty() {
            return false;
        }
        if lower.contains(&n.to_lowercase()) {
            return true;
        }
        let k = keyword(n);
        !k.is_empty() && padded.contains(&format!(" {k} "))
    })
}

pub fn normalize_sensor_name(value: &str) -> String {
    value
        .trim()
        .replace(['_', '-'], " ")
        .replace("  ", " ")
        .to_lowercase()
}

pub fn collapse_spaces(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Retire les caractères parasites des champs SPD / SMBIOS.
pub fn clean_display_name(value: &str, fallback: &str) -> String {
    let stripped: String = value
        .chars()
        .filter(|c| !c.is_control() && *c != '\u{FFFD}')
        .collect();
    let stripped = stripped.replace(">?>?>", " ").replace("?>?>", " ").replace("?>", " ");
    let kept: String = stripped
        .chars()
        .map(|c| if c.is_alphanumeric() || " -_.+/()#".contains(c) { c } else { ' ' })
        .collect();
    let cleaned = micron_name(&collapse_spaces(&kept));
    if cleaned.is_empty() { fallback.to_string() } else { cleaned }
}

/// "Crucial CP16G60C36U5B.xx" -> "Crucial - CP16G60C36U5B.xx"
fn micron_name(s: &str) -> String {
    let b = s.to_ascii_uppercase().into_bytes();
    let digits = |from: usize| b[from.min(b.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
    for start in 0..b.len().saturating_sub(2) {
        if &b[start..start + 2] != b"CP" {
            continue;
        }
        let n = digits(start + 2);
        let g = start + 2 + n;
        if n == 0 || b.get(g) != Some(&b'G') || digits(g + 1) < 2 {
            continue;
        }
        let mut end = g + 3;
        let full = b.get(end) == Some(&b'C') && digits(end + 1) >= 2;
        if full {
            end += 3;
        }
        let prefix = s[..start].trim();
        let part = s[start..end].to_ascii_uppercase();
        let suffix: String = s[end..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || "._-".contains(*c))
            .collect();
        let suffix = if full && suffix.len() >= 4 { suffix } else { String::new() };
        return if prefix.is_empty() { part } else { format!("{prefix} - {part}{suffix}") };
    }
    s.to_string()
}

/// Dernier nombre en fin de texte ("Fan #2" -> 2).
pub fn trailing_number(text: &str) -> Option<u32> {
    let t = text.trim_end();
    let start = t.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    t[start..].parse().ok()
}

/// Numéro de ventilateur : après "#" ou "fan", sinon en fin de texte.
pub fn fan_number(text: &str) -> Option<u32> {
    let lower = text.to_ascii_lowercase();
    for marker in ["#", "fan"] {
        for (i, _) in lower.match_indices(marker) {
            let rest = lower[i + marker.len()..].trim_start();
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            if let Ok(n) = digits.parse() {
                return Some(n);
            }
        }
    }
    trailing_number(text)
}

/// « 16.4 Go (53%) » devient (« 16.4 », « Go », « 53% ») ; les valeurs composées restent entières.
pub fn split_value(text: &str) -> (&str, &str, &str) {
    let (main, sub) = match text.strip_suffix(')').and_then(|t| t.rsplit_once(" (")) {
        Some((main, sub)) => (main, sub),
        None => (text, ""),
    };
    match main.split_once(' ') {
        Some((number, unit)) if !unit.contains(' ') => (number, unit, sub),
        _ => (main, "", sub),
    }
}

/// Part occupée d'un texte « 465 Go / 466 Go » (virgule décimale acceptée), entre 0 et 1.
pub fn fill_ratio(text: &str) -> Option<f32> {
    let (used, total) = text.split_once(" / ")?;
    let number = |s: &str| s.split_whitespace().next()?.replace(',', ".").parse::<f32>().ok();
    let (used, total) = (number(used)?, number(total)?);
    (total > 0.0).then(|| (used / total).clamp(0.0, 1.0))
}
