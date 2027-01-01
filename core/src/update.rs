//! Mise à jour depuis les « releases » GitHub : lecture de la réponse, sans réseau.
use serde_json::Value;

pub const LATEST_API: &str = "https://api.github.com/repos/N3MTV/Argotherm/releases/latest";
pub const RELEASES_PAGE: &str = "https://github.com/N3MTV/Argotherm/releases/latest";
/// Seule origine acceptée pour un fichier à exécuter.
const DOWNLOADS: &str = "https://github.com/n3mtv/argotherm/releases/download/";
/// Emplacement du téléchargement, relatif au dossier d'installation.
pub const SETUP_FILE: &str = "update/Argotherm-Setup.exe";

#[derive(Clone, Debug, PartialEq)]
pub struct Asset {
    pub url: String,
    pub size: u64,
    /// Empreinte fournie par GitHub, en hexadécimal.
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// L'installateur joint à la release, s'il y en a un.
    pub installer: Option<Asset>,
}

/// Premier « x.y » ou « x.y.z » trouvé dans un texte ("v1.23.0", "Argotherm 1.23").
pub fn version_in(text: &str) -> Option<[u32; 3]> {
    text.split(|c: char| !c.is_ascii_digit() && c != '.').find_map(|word| {
        let parts: Vec<u32> = word.trim_matches('.').split('.').map(str::parse).collect::<Result<_, _>>().ok()?;
        match parts[..] {
            [a, b] => Some([a, b, 0]),
            [a, b, c, ..] => Some([a, b, c]),
            _ => None,
        }
    })
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((version_in(candidate), version_in(current)), (Some(a), Some(b)) if a > b)
}

/// La version vient de l'étiquette, sinon du titre, sinon du nom d'un fichier joint.
pub fn parse_release(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let assets = v["assets"].as_array().cloned().unwrap_or_default();
    let version = [v["tag_name"].as_str(), v["name"].as_str()]
        .into_iter()
        .chain(assets.iter().map(|a| a["name"].as_str()))
        .flatten()
        .find_map(version_in)?;
    // Plusieurs installateurs peuvent rester joints : le dernier envoyé l'emporte.
    let mut newest: Vec<&Value> = assets.iter().collect();
    newest.sort_by(|a, b| b["updated_at"].as_str().cmp(&a["updated_at"].as_str()));
    let installer = newest.into_iter().find_map(|a| {
        let name = a["name"].as_str()?.to_ascii_lowercase();
        let url = a["browser_download_url"].as_str()?;
        let ours = url.to_ascii_lowercase().starts_with(DOWNLOADS);
        (ours && name.ends_with(".exe") && name.contains("install") && !name.contains("uninstall")).then(|| Asset {
            url: url.to_string(),
            size: a["size"].as_u64().unwrap_or(0),
            sha256: a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_ascii_lowercase),
        })
    });
    Some(Release { version: version.map(|n| n.to_string()).join("."), installer })
}

/// Vérifie que le fichier reçu est bien celui annoncé.
pub fn verify(data: &[u8], asset: &Asset) -> bool {
    use sha2::{Digest, Sha256};
    let size_ok = data.len() as u64 == asset.size && data.starts_with(b"MZ");
    let hash_ok = asset.sha256.as_ref().is_none_or(|expected| {
        let hex: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
        &hex == expected
    });
    size_ok && hash_ok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(tag: &str, asset: &str, url: &str) -> String {
        format!(r#"{{"tag_name":"{tag}","name":"x","assets":[{{"name":"{asset}","browser_download_url":"{url}","size":3,"digest":"sha256:ab"}}]}}"#)
    }

    #[test]
    fn versions_compare_as_numbers() {
        assert!(is_newer("v1.23.0", "1.22.0"));
        assert!(is_newer("1.100", "1.99.9"));
        assert!(!is_newer("V1.22.0", "1.22.0"));
        assert!(!is_newer("Surveillance", "1.22.0"));
    }

    #[test]
    fn only_our_installer_is_accepted() {
        let good = "https://github.com/N3MTV/Argotherm/releases/download/v2.0.0/Installer.Argotherm.exe";
        let release = parse_release(&json("v2.0.0", "Installer.Argotherm.exe", good)).unwrap();
        assert_eq!(release.version, "2.0.0");
        assert_eq!(release.installer.unwrap().url, good);
        let other = "https://example.com/Installer.exe";
        assert_eq!(parse_release(&json("v2.0.0", "Installer.exe", other)).unwrap().installer, None);
        // Étiquette sans numéro : la version est lue dans le nom du fichier.
        let named = parse_release(&json("Surveillance", "argotherm-1.30.0.zip", good)).unwrap();
        assert_eq!((named.version.as_str(), named.installer), ("1.30.0", None));
        assert_eq!(parse_release(r#"{"message":"Not Found"}"#), None);
    }

    #[test]
    fn the_last_uploaded_installer_wins() {
        let asset = |file: &str, date: &str| format!(r#"{{"name":"{file}","updated_at":"{date}","size":3,"browser_download_url":"https://github.com/N3MTV/Argotherm/releases/download/v2/{file}"}}"#);
        let json = format!(r#"{{"tag_name":"v2.0","assets":[{},{}]}}"#, asset("Installer.old.exe", "2027-01-01T20:00:00Z"), asset("Installer.new.exe", "2027-01-01T21:00:00Z"));
        assert!(parse_release(&json).unwrap().installer.unwrap().url.ends_with("Installer.new.exe"));
    }

    #[test]
    fn a_wrong_file_is_rejected() {
        use sha2::{Digest, Sha256};
        let hex: String = Sha256::digest(b"MZx").iter().map(|b| format!("{b:02x}")).collect();
        let asset = Asset { url: String::new(), size: 3, sha256: Some(hex) };
        assert!(verify(b"MZx", &asset));
        assert!(!verify(b"MZy", &asset));
        assert!(!verify(b"MZxx", &asset));
    }
}
