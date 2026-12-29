//! Ouvrir une adresse là où l'utilisateur le veut : navigateur, émulateur ou téléphone Android.
//! Les programmes sont choisis ici ; l'interface ne donne qu'une adresse et un nom déjà proposé.

use crate::docker::{find_exe, output};
use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use tauri::Url;

type Res<T> = Result<T, String>;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Default,
    Chrome,
    Edge,
    Firefox,
    /// Émulateur Android, par son nom : il est démarré s'il ne tourne pas.
    Avd { name: String },
    /// Téléphone branché, par son numéro de série.
    Device { serial: String },
}

#[derive(serde::Serialize)]
pub struct Choice {
    target: Target,
    label: String,
    /// Faux pour un émulateur qu'il faudra démarrer.
    ready: bool,
}

fn browser(t: &Target) -> Option<PathBuf> {
    let rest = match t {
        Target::Chrome => r"Google\Chrome\Application\chrome.exe",
        Target::Edge => r"Microsoft\Edge\Application\msedge.exe",
        Target::Firefox => r"Mozilla Firefox\firefox.exe",
        _ => return None,
    };
    ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).map(|d| PathBuf::from(d).join(rest)).find(|p| p.is_file())
}

fn sdk(rest: &str, name: &str) -> Option<PathBuf> {
    let homes = ["ANDROID_HOME", "ANDROID_SDK_ROOT"].iter().filter_map(std::env::var_os).map(PathBuf::from);
    let usual = std::env::var_os("LOCALAPPDATA").map(|d| PathBuf::from(d).join(r"Android\Sdk"));
    homes.chain(usual).map(|d| d.join(rest).join(name)).find(|p| p.is_file()).or_else(|| find_exe(name))
}

fn quiet(exe: &PathBuf) -> Command {
    let mut c = Command::new(exe);
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

fn run(exe: &PathBuf, args: &[&str]) -> Res<String> {
    let o = output(quiet(exe).args(args), Duration::from_secs(15))?;
    if !o.status.success() {
        let e = String::from_utf8_lossy(&o.stderr).trim().to_string();
        return Err(if e.is_empty() { "Android n'a pas répondu.".into() } else { e });
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Appareils prêts : (numéro de série, modèle).
fn parse_devices(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let mut w = l.split_whitespace();
            let (serial, state) = (w.next()?, w.next()?);
            if state != "device" {
                return None;
            }
            let model = w.find_map(|x| x.strip_prefix("model:")).unwrap_or(serial).replace('_', " ");
            Some((serial.to_string(), model))
        })
        .collect()
}

fn devices(adb: &PathBuf) -> Vec<(String, String)> {
    // Le service d'adb reste en arrière-plan : sans sortie héritée, il ne retient pas l'appel suivant.
    let _ = quiet(adb).arg("start-server").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    run(adb, &["devices", "-l"]).map(|t| parse_devices(&t)).unwrap_or_default()
}

/// Émulateurs en marche : nom vers numéro de série.
fn running(adb: &PathBuf, found: &[(String, String)]) -> HashMap<String, String> {
    found
        .iter()
        .filter(|(s, _)| s.starts_with("emulator-"))
        .filter_map(|(s, _)| Some((run(adb, &["-s", s, "emu", "avd", "name"]).ok()?.lines().next()?.trim().to_string(), s.clone())))
        .collect()
}

fn avds() -> Vec<String> {
    let Some(exe) = sdk("emulator", "emulator.exe") else { return vec![] };
    let ok = |s: &&str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    run(&exe, &["-list-avds"]).unwrap_or_default().lines().map(str::trim).filter(ok).map(String::from).collect()
}

pub fn choices() -> Vec<Choice> {
    let mut v = vec![Choice { target: Target::Default, label: "Navigateur par défaut".into(), ready: true }];
    for (t, label) in [(Target::Chrome, "Chrome"), (Target::Edge, "Edge"), (Target::Firefox, "Firefox")] {
        if browser(&t).is_some() {
            v.push(Choice { target: t, label: label.into(), ready: true });
        }
    }
    let Some(adb) = sdk("platform-tools", "adb.exe") else { return v };
    let found = devices(&adb);
    let on = running(&adb, &found);
    for (serial, model) in found.iter().filter(|(s, _)| !s.starts_with("emulator-")) {
        v.push(Choice { target: Target::Device { serial: serial.clone() }, label: model.clone(), ready: true });
    }
    for name in avds() {
        v.push(Choice { label: name.replace('_', " "), ready: on.contains_key(&name), target: Target::Avd { name } });
    }
    v
}

/// Adresse web, ou adresse Expo pour Android. Réécrite par l'analyseur : ni espace, ni guillemet.
fn clean(link: &str) -> Res<Url> {
    let bad = || "Cette adresse ne peut pas être ouverte.".to_string();
    let mut u = Url::parse(link).map_err(|_| bad())?;
    if link.len() > 2048 || !matches!(u.scheme(), "http" | "https" | "exp") || u.host_str().is_none_or(str::is_empty) || !u.username().is_empty() || u.password().is_some() {
        return Err(bad());
    }
    // Un serveur annonce souvent 0.0.0.0, qui n'est pas une adresse où aller.
    if matches!(u.host_str(), Some("0.0.0.0" | "[::]")) {
        u.set_host(Some("localhost")).map_err(|_| bad())?;
    }
    Ok(u)
}

fn is_local(u: &Url) -> bool {
    matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"))
}

/// `adb shell` passe par le terminal de l'appareil : l'adresse y est mise entre apostrophes.
fn quoted(u: &Url) -> String {
    format!("'{}'", u.as_str().replace('\'', "%27"))
}

fn boot(adb: &PathBuf, name: &str) -> Res<String> {
    let exe = sdk("emulator", "emulator.exe").ok_or("L'émulateur Android est introuvable.")?;
    let mut child = quiet(&exe).args(["-avd", name]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let t = Instant::now();
    while t.elapsed() < Duration::from_secs(480) {
        std::thread::sleep(Duration::from_secs(2));
        if let Some(s) = running(adb, &devices(adb)).remove(name) {
            if run(adb, &["-s", &s, "shell", "getprop", "sys.boot_completed"]).is_ok_and(|o| o.trim() == "1") {
                return Ok(s);
            }
        }
        if matches!(child.try_wait(), Ok(Some(c)) if !c.success()) {
            return Err("L'émulateur s'est arrêté au démarrage. Essaie de le lancer depuis Android Studio pour voir pourquoi.".into());
        }
    }
    Err("L'émulateur met trop de temps à démarrer. Réessaie quand son écran d'accueil est affiché.".into())
}

pub fn open(link: &str, target: &Target) -> Res<()> {
    let u = clean(link)?;
    let android = matches!(target, Target::Avd { .. } | Target::Device { .. });
    if u.scheme() == "exp" && !android {
        return Err("Une adresse Expo s'ouvre sur un émulateur ou un téléphone.".into());
    }
    if !android {
        if *target == Target::Default {
            return tauri_plugin_opener::open_url(u.as_str(), None::<&str>).map_err(|e| e.to_string());
        }
        let exe = browser(target).ok_or("Ce navigateur est introuvable.")?;
        return Command::new(exe).arg(u.as_str()).spawn().map(drop).map_err(|e| e.to_string());
    }
    let adb = sdk("platform-tools", "adb.exe").ok_or("Les outils Android sont introuvables.")?;
    let found = devices(&adb);
    let serial = match target {
        Target::Avd { name } => match running(&adb, &found).remove(name) {
            Some(s) => s,
            None if avds().contains(name) => boot(&adb, name)?,
            None => return Err("Cet émulateur n'existe plus.".into()),
        },
        Target::Device { serial } => found.into_iter().map(|d| d.0).find(|s| s == serial).ok_or("Ce téléphone n'est plus branché, ou n'autorise pas le débogage USB.")?,
        _ => unreachable!(),
    };
    if let (true, Some(port)) = (is_local(&u), u.port_or_known_default()) {
        // Sur l'appareil, « localhost » désigne l'appareil : on relie son port à celui de cette machine.
        let p = format!("tcp:{port}");
        run(&adb, &["-s", &serial, "reverse", &p, &p])?;
    }
    let said = run(&adb, &["-s", &serial, "shell", "am", "start", "-a", "android.intent.action.VIEW", "-d", &quoted(&u)])?;
    if said.contains("Error") {
        return Err(if u.scheme() == "exp" { "Expo Go n'est pas installé sur cet appareil.".into() } else { "Aucune application de l'appareil n'a pu ouvrir cette adresse.".into() });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adresses_acceptees_et_refusees() {
        assert_eq!(clean("http://0.0.0.0:3000/a?b=1").unwrap().as_str(), "http://localhost:3000/a?b=1");
        assert_eq!(clean("exp://192.168.1.4:8081").unwrap().scheme(), "exp");
        for bad in ["", "localhost:3000", "file:///C:/Windows", "javascript:alert(1)", "ms-settings:", "http://moi:secret@exemple.fr", "--help", &format!("http://a/{}", "x".repeat(3000))] {
            assert!(clean(bad).is_err(), "{bad}");
        }
        assert!(is_local(&clean("http://[::1]:80").unwrap()) && !is_local(&clean("http://localhost.exemple.fr").unwrap()));
    }

    #[test]
    fn rien_ne_sort_des_apostrophes() {
        let q = quoted(&clean("http://localhost:3000/?a=1&b='; reboot; '$(id)").unwrap());
        assert!(q.starts_with('\'') && q.ends_with('\'') && q.matches('\'').count() == 2 && !q.contains(' '), "{q}");
    }

    #[test]
    fn lit_la_liste_des_appareils() {
        let t = "List of devices attached\r\nemulator-5554  device product:x model:sdk_gphone64 device:e\r\nR58M  unauthorized usb:1\r\nABC1  device model:Pixel_8\r\n\r\n";
        assert_eq!(parse_devices(t), vec![("emulator-5554".into(), "sdk gphone64".into()), ("ABC1".into(), "Pixel 8".into())]);
    }

    /// Démarre un vrai émulateur : PORTIQUE_AVD=Pixel_4 PORTIQUE_URL=http://localhost:3000 cargo test -- --ignored emulateur
    #[test]
    #[ignore]
    fn ouvre_dans_un_emulateur() {
        let (name, url) = (std::env::var("PORTIQUE_AVD").unwrap(), std::env::var("PORTIQUE_URL").unwrap());
        for c in choices() {
            println!("{} {}", c.label, c.ready);
        }
        open(&url, &Target::Avd { name }).unwrap();
    }
}
