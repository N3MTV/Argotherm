//! Habillages (couleurs et mise en forme) et seuils de couleur des températures.

pub const SKIN_NAMES: [&str; 27] = ["Atelier", "Terminal", "Studio", "HUD", "Graphite", "Paper", "Ember", "Nord", "OLED", "Olive", "Sakura", "Aurora", "Néon", "Carbone", "Titane", "Cristal", "Hologramme", "Océan", "Émeraude", "Améthyste", "Saphir", "Cuivre", "Lin", "Synthwave", "Matrix", "Lave", "Glacier"];

/// Habillages qui ne changent que les couleurs, dans l'ordre du menu.
/// Les indices sont enregistrés dans les réglages : on ajoute à la fin, sans renuméroter.
pub const COLOR_SKINS: [usize; 17] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 17, 18, 19, 20, 21, 22];
/// Habillages qui changent aussi la mise en forme.
pub const DESIGN_SKINS: [usize; 10] = [11, 12, 13, 14, 15, 16, 23, 24, 25, 26];

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gauge {
    None,
    /// Anneau autour de l'icône.
    Ring,
    /// Trait fin sous l'en-tête.
    Line,
    /// Petits segments sous l'en-tête.
    Segments,
}

#[derive(Debug, Clone, Copy)]
pub struct Look {
    pub window_radius: u8,
    pub card_radius: u8,
    /// Contour des cartes.
    pub card_border: Option<u32>,
    /// Bas du dégradé de fond ; le haut est la couleur de fond de la palette.
    pub gradient: Option<u32>,
    pub accent: u32,
    pub gauge: Gauge,
    /// Halo autour des valeurs.
    pub glow: bool,
    /// Équerres aux coins des cartes.
    pub brackets: bool,
    /// Repère coloré à gauche des cartes.
    pub strip: bool,
    /// Fond clair : texte sombre.
    pub light: bool,
}

pub fn look(skin: usize) -> Look {
    let classic = Look { window_radius: 8, card_radius: 8, card_border: None, gradient: None, accent: 0, gauge: Gauge::None, glow: false, brackets: false, strip: true, light: false };
    let design = Look { strip: false, ..classic };
    match skin {
        5 => Look { accent: 0x4a3f8c, light: true, ..classic },
        22 => Look { accent: 0x9a5b2e, light: true, ..classic },
        23 => Look { window_radius: 16, card_radius: 12, card_border: Some(0x8a2f8f), gradient: Some(0x4a1534), accent: 0xff7ac6, gauge: Gauge::Line, glow: true, ..design },
        24 => Look { window_radius: 2, card_radius: 0, card_border: Some(0x146b33), accent: 0x3dff88, gauge: Gauge::Segments, brackets: true, ..design },
        25 => Look { window_radius: 12, card_radius: 8, card_border: Some(0x7a3418), gradient: Some(0x3a0f05), accent: 0xff6a2a, gauge: Gauge::Segments, ..design },
        26 => Look { window_radius: 20, card_radius: 18, card_border: Some(0xb9dbea), gradient: Some(0xcfe6f3), accent: 0x0284c7, gauge: Gauge::Line, light: true, ..design },
        11 => Look { window_radius: 18, card_radius: 16, card_border: Some(0x4a4f8a), gradient: Some(0x0f3d4a), accent: 0x7c8cff, gauge: Gauge::Ring, ..design },
        12 => Look { window_radius: 3, card_radius: 2, card_border: Some(0x3a1f55), gradient: Some(0x14041f), accent: 0xff2fd0, gauge: Gauge::Segments, glow: true, brackets: true, ..design },
        13 => Look { window_radius: 10, card_radius: 6, card_border: Some(0x30343b), accent: 0x3b82f6, gauge: Gauge::Line, ..classic },
        14 => Look { window_radius: 14, card_radius: 12, card_border: Some(0x57482c), gradient: Some(0x0e0d0c), accent: 0xd9b76a, gauge: Gauge::Ring, ..design },
        15 => Look { window_radius: 16, card_radius: 14, card_border: Some(0xd7deea), gradient: Some(0xdfe6f2), accent: 0x2563eb, gauge: Gauge::Ring, light: true, ..design },
        16 => Look { window_radius: 12, card_radius: 10, card_border: Some(0x14708a), gradient: Some(0x02121f), accent: 0x22e3ff, gauge: Gauge::Ring, glow: true, brackets: true, ..design },
        _ => Look { accent: PALETTES[skin.min(PALETTES.len() - 1)].text_ram, ..classic },
    }
}

pub struct Palette {
    pub background: u32,
    pub footer: u32,
    pub card: u32,
    pub border: u32,
    pub text: u32,
    pub text_secondary: u32,
    pub text_tiny: u32,
    pub text_fan: u32,
    pub text_ram: u32,
    /// inconnu, froid, normal, modéré, élevé, critique
    pub temp: [u32; 6],
    pub bar: u32,
    pub hover: u32,
    pub mono: bool,
}

macro_rules! p {
    ($bg:literal $f:literal $c:literal $b:literal $t:literal $t2:literal $t3:literal $fan:literal $ram:literal [$($temp:literal)*] $bar:literal $h:literal $mono:literal) => {
        Palette { background: $bg, footer: $f, card: $c, border: $b, text: $t, text_secondary: $t2, text_tiny: $t3, text_fan: $fan, text_ram: $ram, temp: [$($temp),*], bar: $bar, hover: $h, mono: $mono }
    };
}

pub const PALETTES: [Palette; 27] = [
    p!(0x212125 0x1a1a1e 0x161619 0x2a2a30 0xe8e8e8 0xc8d0e8 0x737380 0x6fc5af 0x9b8cff [0x737380 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x2a2a32 0x3a3a44 false),
    p!(0x000000 0x050505 0x0a0a0a 0x333333 0xd0d0d0 0xc4a574 0x7a7a7a 0x6fc5af 0xc4a574 [0x666666 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x1a1a1a 0x222222 true),
    p!(0x2b2d31 0x25262a 0x313338 0x3f4147 0xf2f3f5 0xb5bac1 0x80848e 0x57c5a0 0x8b9cff [0x80848e 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x3a3c42 0x3d3f45 false),
    p!(0x0b1220 0x081018 0x101a2c 0x1c3a4a 0xe8fbff 0x7ad7ea 0x5b7c88 0x5eead4 0x67e8f9 [0x5b7c88 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x123044 0x164e63 false),
    p!(0x1c1c1f 0x141416 0x242428 0x3a3a40 0xececec 0xa8a8b0 0x6e6e76 0x7dcea0 0xa89bff [0x6e6e76 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x2e2e34 0x3a3a42 false),
    p!(0xe8e6e1 0xddd9d2 0xf4f1ea 0xcfc9be 0x2a2a28 0x5a574e 0x8a867c 0x2f6f5e 0x4a3f8c [0x8a867c 0x1d5fc4 0x1f2937 0x8a6500 0xb84d0a 0xc01f35] 0xd6d0c6 0xddd8ce false),
    p!(0x1a1210 0x140e0c 0x241714 0x4a3024 0xf3e7dc 0xd4a574 0x8a6a58 0x7dcea0 0xf0b27a [0x8a6a58 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x3a241c 0x5a3828 false),
    p!(0x2e3440 0x3b4252 0x3b4252 0x4c566a 0xeceff4 0x88c0d0 0x7b88a1 0x8fbcbb 0x81a1c1 [0x7b88a1 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x434c5e 0x4c566a false),
    p!(0x000000 0x050505 0x0a0a0a 0x1a1a1a 0xc8c8c8 0x8a8a8a 0x5a5a5a 0x6a9a88 0x8a8ab0 [0x5a5a5a 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x141414 0x222222 false),
    p!(0x1c1d16 0x16170f 0x24261c 0x3a3d2e 0xe6e2c9 0xb7b089 0x7a7a5c 0x8fbc6e 0xc4b87a [0x7a7a5c 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x2c2e22 0x3a3d2e false),
    p!(0x1c1418 0x161012 0x261c22 0x4a3040 0xf6e8ee 0xe8a0b8 0x8a6a78 0x7dcea0 0xe8b0c4 [0x8a6a78 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x3a2430 0x5a3848 false),
    // Aurora
    p!(0x1b1840 0x151233 0x262552 0x4a4f8a 0xffffff 0xd5d9ff 0x9aa0d0 0x5eead4 0xc4b5fd [0x9aa0d0 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x3a3a70 0x4a4a85 false),
    // Néon
    p!(0x07060d 0x05040a 0x100c1c 0x6a2a8a 0xffffff 0xf5c2ff 0x9a7ab0 0x00f5d4 0xff5ce1 [0x9a7ab0 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x241a3a 0x3a2a5a false),
    // Carbone
    p!(0x111316 0x0c0e10 0x1a1d22 0x30343b 0xffffff 0xc9ced6 0x8b929c 0x34d399 0x60a5fa [0x8b929c 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x2a2e35 0x383d46 false),
    // Titane
    p!(0x24211d 0x181613 0x211e1a 0x57482c 0xfbf6ea 0xd9c79a 0x9c9178 0xd9b76a 0xe9d3a0 [0x9c9178 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x3a3428 0x4a4232 false),
    // Cristal (clair)
    p!(0xf6f8fc 0xeef2f8 0xffffff 0xd7deea 0x0f172a 0x334155 0x64748b 0x0f766e 0x4338ca [0x64748b 0x1d5fc4 0x1f2937 0x8a6500 0xb84d0a 0xc01f35] 0xe2e8f0 0xdbe4f0 false),
    // Hologramme
    p!(0x061a2b 0x04121f 0x082338 0x14708a 0xeaffff 0x8cf3ff 0x5a9fb0 0x4dffd2 0x7ae7ff [0x5a9fb0 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x0f3a52 0x145070 false),
    // Océan
    p!(0x0b1a2a 0x081422 0x0f2438 0x1e4460 0xe6f4ff 0x9cc8e8 0x5d7f99 0x4fd1c5 0x5ab8ff [0x5d7f99 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x163049 0x22486a false),
    // Émeraude
    p!(0x0c1a16 0x081310 0x11251f 0x1f4a3d 0xe8fbf3 0x9fd8c2 0x5f8a7a 0x5eead4 0x34d399 [0x5f8a7a 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x173329 0x21493b false),
    // Améthyste
    p!(0x1a1224 0x130d1b 0x231833 0x44305f 0xf3ecff 0xcbb3ee 0x846f9e 0x7dd3c0 0xb98cff [0x846f9e 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x2f2144 0x46316a false),
    // Saphir
    p!(0x0d1130 0x090c24 0x141a42 0x2c386e 0xeef1ff 0xb4bfee 0x707aa8 0x5fd0d8 0x6e8bff [0x707aa8 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x1e2656 0x303b78 false),
    // Cuivre
    p!(0x1b1512 0x14100d 0x261d18 0x4d382b 0xf7ede4 0xdfb897 0x93776a 0x7fc8a9 0xe08a55 [0x93776a 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x35271f 0x523a2c false),
    // Lin
    p!(0xf3ede2 0xe9e1d2 0xfbf7ef 0xd8ccb8 0x33291f 0x695a48 0x8d8070 0x2f6f5e 0x9a5b2e [0x8d8070 0x1d5fc4 0x1f2937 0x8a6500 0xb84d0a 0xc01f35] 0xe0d6c4 0xe6ddcc false),
    // Synthwave
    p!(0x1f0f38 0x160a29 0x2a1648 0x6b2f7a 0xfff0fb 0xffb3e6 0xa37ab5 0x5ef2e0 0xff9e64 [0xa37ab5 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x38205c 0x52307f false),
    // Matrix
    p!(0x010804 0x000502 0x04140a 0x0f4a25 0xd8ffe4 0x6ee79a 0x3f8a5a 0x5eead4 0x3dff88 [0x3f8a5a 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x082413 0x0d3a1f true),
    // Lave
    p!(0x1c0d08 0x130805 0x27120b 0x5c2a16 0xfff1e8 0xffc2a1 0x9c7363 0x7fd4b8 0xff7a45 [0x9c7363 0x5a9bf0 0xffffff 0xf5c542 0xff8438 0xf0465a] 0x38190e 0x552514 false),
    // Glacier
    p!(0xeef7fb 0xe2f0f7 0xffffff 0xc6e0ec 0x0b2536 0x2b506a 0x5f7f92 0x0f766e 0x0369a1 [0x5f7f92 0x1d5fc4 0x1f2937 0x8a6500 0xb84d0a 0xc01f35] 0xd8ebf4 0xcde4f0 false),
];

/// Indice dans `Palette::temp` selon la catégorie de la ligne.
pub fn temp_level(value: Option<f64>, category: &str) -> usize {
    let Some(v) = value else { return 0 };
    let limits: [f64; 4] = THRESHOLDS.iter().find(|t| t.0.contains(&category)).map_or(DEFAULT_LIMITS, |t| t.1);
    // Arrondi comme à l'affichage : la couleur correspond au chiffre lu.
    1 + limits.iter().filter(|l| v.round() >= **l).count()
}

// Premier degré de chaque palier : blanc, jaune, orange, rouge (en dessous : bleu).
// CPU et GPU : barème « V2 » de l'auteur ; le reste reprend UiConfig.cs.
const THRESHOLDS: [(&[&str], [f64; 4]); 7] = [
    (&["CPU"], [40.0, 60.0, 71.0, 81.0]),
    (&["GPU"], [36.0, 60.0, 70.0, 80.0]),
    (&["GPU_HOTSPOT"], [40.0, 75.0, 90.0, 100.0]),
    (&["VRAM"], [35.0, 70.0, 84.0, 95.0]),
    (&["MB", "CM"], [30.0, 50.0, 65.0, 80.0]),
    (&["SSD", "NVME", "HDD"], [30.0, 50.0, 60.0, 70.0]),
    (&["RAM"], [30.0, 45.0, 55.0, 65.0]),
];
const DEFAULT_LIMITS: [f64; 4] = [35.0, 60.0, 75.0, 85.0];
