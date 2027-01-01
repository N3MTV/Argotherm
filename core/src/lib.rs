//! Logique Argotherm indépendante de Windows (testable partout).
pub mod alarm;
pub mod corsair;
pub mod fallback;
pub mod fps;
pub mod install;
pub mod model;
pub mod overlay;
pub mod pick;
pub mod rows;
pub mod rules;
pub mod state;
pub mod text;
pub mod theme;
pub mod update;

pub const APP_NAME: &str = "Argotherm";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
