//! État git d'un projet, enregistrement et envoi. Jamais d'envoi forcé ni de réécriture de l'historique.

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

use crate::docker::find_exe;
use crate::exec;

type Res<T> = Result<T, String>;

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub branch: String,
    /// La branche a un pendant sur le serveur.
    pub upstream: bool,
    pub ahead: u32,
    pub behind: u32,
    pub changed: usize,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub path: String,
    /// Ancien nom d'un fichier renommé.
    pub from: Option<String>,
    pub state: &'static str,
    /// Le nom laisse penser à un secret : à ne pas envoyer par mégarde.
    pub secret: bool,
    /// Pas encore préparé pour l'enregistrement. Sinon, git refuserait de le préparer une seconde fois.
    #[serde(skip)]
    loose: bool,
}

fn git(dir: &Path, args: &[&str], input: Option<Vec<u8>>, limit: u64) -> Res<Output> {
    let exe = find_exe("git.exe").ok_or("Git est introuvable dans le PATH.")?;
    // fsmonitor est un programme choisi par le dépôt : lire un état ne doit rien exécuter.
    let mut c = Command::new(exe);
    c.args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false", "--no-optional-locks", "--literal-pathspecs"]).args(args).current_dir(dir).env("GIT_TERMINAL_PROMPT", "0");
    exec::run(&mut c, input, Duration::from_secs(limit), None)
}

fn done(o: Output) -> Res<String> {
    if o.status.success() {
        return Ok(String::from_utf8_lossy(&o.stdout).into_owned());
    }
    let e = String::from_utf8_lossy(&[o.stderr, o.stdout].concat()).into_owned();
    if e.contains("[rejected]") || e.contains("Not possible to fast-forward") {
        return Err("Le serveur et ta machine ont chacun des modifications que l'autre n'a pas. Demande à Claude de les réunir, puis réessaie.".into());
    }
    let lines: Vec<&str> = e.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with("hint:")).collect();
    let main = lines.iter().find(|l| l.starts_with("fatal") || l.starts_with("error") || l.starts_with("remote: error"));
    Err(main.or(lines.last()).map_or("Git a échoué.".into(), |l| l.to_string()))
}

pub fn secret(path: &str) -> bool {
    let n = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let env = (n == ".env" || n.starts_with(".env.")) && !["example", "sample", "template", "exemple"].iter().any(|x| n.contains(x));
    env || [".pem", ".key", ".p12", ".pfx", ".keystore", ".jks"].iter().any(|x| n.ends_with(x))
        || ["id_rsa", "id_ed25519", "id_ecdsa", "credentials.json", ".npmrc", ".netrc"].contains(&n.as_str())
        || (n.starts_with("service-account") && n.ends_with(".json"))
}

/// Format « porcelain v2 » séparé par des octets nuls : aucun nom de fichier ne peut le tromper.
fn parse(text: &str) -> (State, Vec<Change>) {
    let (mut s, mut v) = (State::default(), vec![]);
    let mut it = text.split('\0');
    while let Some(l) = it.next() {
        if let Some(h) = l.strip_prefix("# branch.") {
            match h.split_once(' ') {
                Some(("head", b)) => s.branch = b.into(),
                Some(("upstream", _)) => s.upstream = true,
                Some(("ab", n)) => {
                    let mut n = n.split(' ').map(|x| x[1..].parse().unwrap_or(0));
                    (s.ahead, s.behind) = (n.next().unwrap_or(0), n.next().unwrap_or(0));
                }
                _ => {}
            }
            continue;
        }
        let (kind, skip) = match l.as_bytes().first() {
            Some(b'1') => ("changed", 8),
            Some(b'2') => ("renamed", 9),
            Some(b'u') => ("conflict", 10),
            Some(b'?') => ("new", 1),
            _ => continue,
        };
        let Some(path) = l.splitn(skip + 1, ' ').nth(skip) else { continue };
        let xy = l.get(2..4).unwrap_or("");
        let state = match kind {
            "changed" if xy.contains('D') => "deleted",
            "changed" if xy.starts_with('A') => "new",
            k => k,
        };
        let from = (kind == "renamed").then(|| it.next().unwrap_or("").to_string());
        v.push(Change { secret: state != "deleted" && secret(path), path: path.into(), from, state, loose: kind != "changed" && kind != "renamed" || !xy.ends_with('.') });
    }
    s.changed = v.len();
    (s, v)
}

fn read(dir: &Path) -> Option<(State, Vec<Change>)> {
    // Évite de lancer git pour un dossier qui n'est pas suivi.
    dir.ancestors().find(|d| d.join(".git").exists())?;
    let o = git(dir, &["status", "--porcelain=v2", "--branch", "--untracked-files=all", "-z", "--", "."], None, 20).ok()?;
    o.status.success().then(|| parse(&String::from_utf8_lossy(&o.stdout)))
}

pub fn state(dir: &Path) -> Option<State> {
    read(dir).map(|r| r.0)
}

const NONE: &str = "Ce projet n'est pas suivi par git.";

pub fn changes(dir: &Path) -> Res<Vec<Change>> {
    read(dir).map(|r| r.1).ok_or(NONE.into())
}

/// Enregistre exactement les fichiers choisis, parmi ceux que git signale en ce moment.
pub fn save(dir: &Path, message: &str, paths: &[String]) -> Res<()> {
    let message = message.trim();
    if message.is_empty() {
        return Err("Décris ce que tu enregistres.".into());
    }
    let all = changes(dir)?;
    let (mut list, mut loose) = (String::new(), String::new());
    for p in paths {
        let c = all.iter().find(|c| c.path == *p).ok_or("La liste des fichiers vient de changer. Relis-la.")?;
        if c.state == "conflict" {
            return Err(format!("{p} est en conflit : règle-le d'abord."));
        }
        if c.loose {
            loose += &c.path;
            loose.push('\0');
        }
        for x in [Some(&c.path), c.from.as_ref()].into_iter().flatten() {
            list += x;
            list.push('\0');
        }
    }
    if list.is_empty() {
        return Err("Choisis au moins un fichier.".into());
    }
    let top = PathBuf::from(done(git(dir, &["rev-parse", "--show-toplevel"], None, 10)?)?.trim());
    if !loose.is_empty() {
        done(git(&top, &["add", "-A", "--pathspec-from-file=-", "--pathspec-file-nul"], Some(loose.into_bytes()), 60)?)?;
    }
    // Les vérifications du projet (hooks) peuvent prendre du temps.
    done(git(&top, &["commit", "-m", message, "--pathspec-from-file=-", "--pathspec-file-nul"], Some(list.into_bytes()), 300)?).map(drop)
}

pub fn push(dir: &Path) -> Res<()> {
    let s = state(dir).ok_or(NONE)?;
    if s.branch == "(detached)" {
        return Err("Aucune branche n'est active : rien à envoyer.".into());
    }
    if s.upstream {
        return done(git(dir, &["push"], None, 300)?).map(drop);
    }
    let remotes = done(git(dir, &["remote"], None, 10)?)?;
    let Some(r) = remotes.lines().find(|r| *r == "origin").or(remotes.lines().next()) else {
        return Err("Ce projet n'a pas encore de dépôt en ligne.".into());
    };
    done(git(dir, &["push", "-u", r, "HEAD"], None, 300)?).map(drop)
}

/// Récupère seulement si rien n'est à fusionner.
pub fn pull(dir: &Path) -> Res<()> {
    done(git(dir, &["pull", "--ff-only"], None, 300)?).map(drop)
}

pub fn fetch(dir: &Path) -> Res<()> {
    done(git(dir, &["fetch"], None, 120)?).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn lit_l_etat() {
        let t = "# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\x001 .M N... 100644 100644 100644 a b src/un fichier.ts\x002 R. N... 100644 100644 100644 a b R100 neuf.ts\0vieux.ts\0? .env\x001 .D N... 100644 100644 000000 a b parti.txt\0";
        let (s, v) = parse(t);
        assert_eq!(s, State { branch: "main".into(), upstream: true, ahead: 2, behind: 1, changed: 4 });
        let c = |p: &str, f: Option<&str>, state, secret| Change { path: p.into(), from: f.map(Into::into), state, secret, loose: f.is_none() };
        assert_eq!(v, vec![c("src/un fichier.ts", None, "changed", false), c("neuf.ts", Some("vieux.ts"), "renamed", false), c(".env", None, "new", true), c("parti.txt", None, "deleted", false)]);
        assert!(secret("a/id_ed25519") && !secret(".env.example") && !secret("src/key.ts"));
    }

    #[test]
    fn enregistre_les_fichiers_choisis_et_envoie() {
        let root = std::env::temp_dir().join(format!("portique-git-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (d, far) = (root.join("projet"), root.join("serveur.git"));
        fs::create_dir_all(&d).unwrap();
        let g = |dir: &Path, a: &[&str]| done(git(dir, a, None, 30).unwrap()).unwrap();
        assert!(state(&d).is_none() || root.ancestors().any(|x| x.join(".git").exists()));
        g(&root, &["init", "-q", "--bare", "serveur.git"]);
        g(&d, &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "x"), ("user.email", "x@exemple.fr"), ("commit.gpgsign", "false")] {
            g(&d, &["config", k, v]);
        }
        for f in ["a.txt", "b.txt", ".env", "é [1].txt"] {
            fs::write(d.join(f), "1").unwrap();
        }
        assert!(push(&d).is_err());
        assert!(save(&d, " ", &["a.txt".into()]).is_err());
        assert!(save(&d, "x", &["../ailleurs".into()]).is_err());
        save(&d, "-m premier", &["a.txt".into(), "b.txt".into(), "é [1].txt".into()]).unwrap();
        assert_eq!(changes(&d).unwrap().iter().map(|c| c.path.as_str()).collect::<Vec<_>>(), vec![".env"]);
        g(&d, &["remote", "add", "origin", &far.display().to_string()]);
        push(&d).unwrap();
        fs::remove_file(d.join("a.txt")).unwrap();
        g(&d, &["mv", "b.txt", "c.txt"]);
        g(&d, &["rm", "-q", "é [1].txt"]);
        save(&d, "suite", &["a.txt".into(), "c.txt".into(), "é [1].txt".into()]).unwrap();
        let s = state(&d).unwrap();
        assert_eq!((s.ahead, s.changed, s.upstream), (1, 1, true));
        push(&d).unwrap();
        assert_eq!(state(&d).unwrap().ahead, 0);
        assert_eq!(g(&d, &["ls-files"]).trim(), "c.txt");
        assert_eq!(g(&far, &["log", "--format=%s", "main"]), "suite\n-m premier\n");
        fs::remove_dir_all(root).unwrap();
    }
}
