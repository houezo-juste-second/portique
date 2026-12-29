//! Mise à jour depuis la page GitHub de Portique. La signature est vérifiée avec la clé publique de tauri.conf.json :
//! un fichier modifié est refusé.

use serde::Serialize;
use std::sync::Arc;
use std::time::Duration;
use tauri::{ipc::Channel, AppHandle, Manager};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

use crate::{claude::Claude, honey::Cloner};

type Res<T> = Result<T, String>;

#[derive(Serialize)]
pub struct Found {
    version: String,
    notes: String,
}

fn said(e: Error) -> String {
    match e {
        Error::ReleaseNotFound => "Aucune version n'est encore publiée.".into(),
        Error::Minisign(_) | Error::SignatureUtf8(_) => "Mise à jour refusée : sa signature n'est pas la bonne.".into(),
        Error::Reqwest(_) | Error::Network(_) => "Impossible de joindre GitHub. Vérifie ta connexion Internet.".into(),
        e => format!("La mise à jour a échoué : {e}"),
    }
}

async fn look(app: &AppHandle) -> Res<Option<Update>> {
    let a = app.clone();
    let u = app.updater_builder().timeout(Duration::from_secs(20)).on_before_exit(move || {
        // Les sessions finissent d'écrire, et seront proposées au redémarrage.
        a.state::<Arc<Claude>>().close_all();
        a.state::<Arc<Cloner>>().close();
    });
    u.build().map_err(said)?.check().await.map_err(said)
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> Res<Option<Found>> {
    Ok(look(&app).await?.map(|u| Found { version: u.version, notes: u.body.unwrap_or_default().chars().take(4000).collect() }))
}

/// Télécharge, vérifie, puis lance l'installateur, qui ferme et rouvre Portique.
#[tauri::command]
pub async fn update_install(app: AppHandle, progress: Channel<u8>) -> Res<()> {
    let mut u = look(&app).await?.ok_or("Portique est déjà à jour.")?;
    u.timeout = Some(Duration::from_secs(900));
    let (mut got, mut last) = (0u64, 255);
    let step = |n: usize, all: Option<u64>| {
        got += n as u64;
        let now = all.filter(|a| *a > 0).map_or(0, |a| (got * 100 / a).min(100) as u8);
        if now != last {
            last = now;
            let _ = progress.send(now);
        }
    };
    u.download_and_install(step, || {}).await.map_err(said)
}
