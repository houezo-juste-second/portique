//! Réglages lus par le cœur. L'affichage, lui, est réglé et retenu par l'interface.

use serde::{Deserialize, Serialize};
use std::ptr::null_mut;
use windows_sys::Win32::System::Registry::*;

use crate::links::Target;

/// Place de HoneyClone avant une action.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Auto,
    /// L'utilisateur choisit à chaque fois.
    Ask,
    Off,
}

impl Level {
    /// La demande de l'interface ne compte que si le réglage la laisse décider.
    pub fn wants(self, asked: bool) -> bool {
        match self {
            Level::Auto => true,
            Level::Ask => asked,
            Level::Off => false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Close {
    /// Reste près de l'horloge seulement si quelque chose tourne.
    #[default]
    Auto,
    Tray,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Prefs {
    pub clone: Level,
    pub packages: Level,
    /// Une seule machine isolée à la fois : plus lent, moins de mémoire.
    pub gentle: bool,
    pub notify: bool,
    pub close: Close,
    /// Où ouvrir un site, sauf choix propre au projet.
    pub opens: Option<Target>,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { clone: Level::Auto, packages: Level::Auto, gentle: false, notify: true, close: Close::Auto, opens: None }
    }
}

/// Ouvert avec Windows, Portique reste rangé près de l'horloge.
pub const QUIET: &str = "--discret";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Le registre fait foi : Windows et l'utilisateur peuvent aussi le changer.
pub fn starts_with_windows(name: &str) -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == 0 }
}

pub fn start_with_windows(name: &str, on: bool) -> Result<(), String> {
    let (key, name) = (wide(RUN), wide(name));
    let code = if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let line = wide(&format!("\"{}\" {QUIET}", exe.display()));
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, line.as_ptr().cast(), (line.len() * 2) as u32) }
    } else {
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
            2 => 0, // déjà absent
            c => c,
        }
    };
    if code == 0 { Ok(()) } else { Err(format!("Windows a refusé ce réglage : {}", std::io::Error::from_raw_os_error(code as i32))) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn niveaux_et_valeurs_absentes() {
        assert!(Level::Auto.wants(false) && Level::Ask.wants(true) && !Level::Ask.wants(false) && !Level::Off.wants(true));
        let p: Prefs = serde_json::from_str(r#"{"clone":"off","inconnu":1}"#).unwrap();
        assert_eq!(p, Prefs { clone: Level::Off, ..Default::default() });
    }

    #[test]
    fn demarrage_avec_windows() {
        let name = format!("Portique-test-{}", std::process::id());
        assert!(!starts_with_windows(&name));
        start_with_windows(&name, true).unwrap();
        assert!(starts_with_windows(&name));
        start_with_windows(&name, false).unwrap();
        start_with_windows(&name, false).unwrap();
        assert!(!starts_with_windows(&name));
    }
}
