//! Projets (JSON) et journal des actions (une ligne JSON par action, 90 jours). Aucun secret n'y est écrit.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::prefs::Prefs;
use crate::project::Project;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    /// Millisecondes depuis 1970.
    pub at: u64,
    pub action: String,
    pub target: String,
    pub ok: bool,
    #[serde(default)]
    pub detail: String,
}

pub struct Store {
    dir: PathBuf,
    pub projects: Mutex<Vec<Project>>,
    journal: Mutex<()>,
    prefs: Mutex<Prefs>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

const KEEP: u64 = 90 * 24 * 3600 * 1000;

impl Store {
    pub fn open(dir: &Path) -> Result<Store, String> {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let file = dir.join("projets.json");
        let projects = match fs::read(&file) {
            Ok(b) => serde_json::from_slice(&b).unwrap_or_else(|_| {
                // Fichier abîmé : on le garde de côté au lieu de l'écraser.
                let _ = fs::rename(&file, dir.join(format!("projets.abime-{}.json", now())));
                vec![]
            }),
            Err(_) => vec![],
        };
        let prefs = fs::read(dir.join("reglages.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let s = Store { dir: dir.into(), projects: Mutex::new(projects), journal: Mutex::new(()), prefs: Mutex::new(prefs) };
        s.trim();
        Ok(s)
    }

    pub fn get(&self, id: &str) -> Result<Project, String> {
        self.projects.lock().unwrap().iter().find(|p| p.id == id).cloned().ok_or("Projet inconnu.".into())
    }

    /// Modifie la liste puis l'écrit d'un seul coup : pas de fichier à moitié écrit.
    pub fn edit<T>(&self, f: impl FnOnce(&mut Vec<Project>) -> Result<T, String>) -> Result<T, String> {
        let mut cur = self.projects.lock().unwrap();
        let mut next = cur.clone();
        let r = f(&mut next)?;
        let tmp = self.dir.join("projets.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&next).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        fs::rename(&tmp, self.dir.join("projets.json")).map_err(|e| e.to_string())?;
        *cur = next;
        Ok(r)
    }

    pub fn log<T>(&self, action: &str, target: &str, r: &Result<T, String>) {
        let _g = self.journal.lock().unwrap();
        let e = Entry {
            at: now(),
            action: action.into(),
            target: target.into(),
            ok: r.is_ok(),
            detail: r.as_ref().err().cloned().unwrap_or_default(),
        };
        if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(self.dir.join("journal.jsonl")) {
            let _ = writeln!(f, "{}", serde_json::to_string(&e).unwrap_or_default());
        }
    }

    pub fn journal(&self) -> Vec<Entry> {
        let _g = self.journal.lock().unwrap();
        let mut v = self.entries();
        v.reverse();
        v.truncate(500);
        v
    }

    fn entries(&self) -> Vec<Entry> {
        let t = fs::read_to_string(self.dir.join("journal.jsonl")).unwrap_or_default();
        t.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
    }

    pub fn prefs(&self) -> Prefs {
        self.prefs.lock().unwrap().clone()
    }

    pub fn set_prefs(&self, p: Prefs) -> Result<(), String> {
        let mut cur = self.prefs.lock().unwrap();
        let tmp = self.dir.join("reglages.tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(&p).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        fs::rename(&tmp, self.dir.join("reglages.json")).map_err(|e| e.to_string())?;
        *cur = p;
        Ok(())
    }

    /// Identifiants d'application des forges. Ils sont publics, ce ne sont pas des secrets.
    pub fn clients(&self) -> HashMap<String, String> {
        fs::read(self.dir.join("forges.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn set_client(&self, forge: &str, id: &str) -> Result<(), String> {
        let mut m = self.clients();
        m.insert(forge.into(), id.into());
        fs::write(self.dir.join("forges.json"), serde_json::to_vec_pretty(&m).unwrap_or_default()).map_err(|e| e.to_string())
    }

    fn trim(&self) {
        let all = self.entries();
        let limit = now().saturating_sub(KEEP);
        if all.first().is_some_and(|e| e.at < limit) {
            let t: String =
                all.iter().filter(|e| e.at >= limit).filter_map(|e| Some(serde_json::to_string(e).ok()? + "\n")).collect();
            let tmp = self.dir.join("journal.tmp");
            if fs::write(&tmp, t).is_ok() {
                let _ = fs::rename(tmp, self.dir.join("journal.jsonl"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conserve_projets_et_journal() {
        let d = std::env::temp_dir().join(format!("portique-store-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("journal.jsonl"), "{\"at\":1,\"action\":\"vieux\",\"target\":\"x\",\"ok\":true}\n").unwrap();
        let s = Store::open(&d).unwrap();
        assert!(s.journal().is_empty(), "les entrées de plus de 90 jours partent");
        s.edit(|v| {
            v.push(Project { id: "a".into(), dir: "C:\\x".into(), settings: Default::default(), approved: None, opens: None });
            Ok(())
        })
        .unwrap();
        assert!(s.edit(|v| { v.clear(); Err::<(), _>("non".to_string()) }).is_err());
        s.log("test", "a", &Ok(()));
        s.set_prefs(Prefs { notify: false, ..s.prefs() }).unwrap();
        let s = Store::open(&d).unwrap();
        assert_eq!(s.projects.lock().unwrap().len(), 1);
        assert_eq!(s.journal().len(), 1);
        assert!(!s.prefs().notify);
        fs::write(d.join("projets.json"), "{oups").unwrap();
        assert!(Store::open(&d).unwrap().projects.lock().unwrap().is_empty());
        assert!(fs::read_dir(&d).unwrap().flatten().any(|f| f.file_name().to_string_lossy().contains("abime")));
        fs::remove_dir_all(d).unwrap();
    }
}
