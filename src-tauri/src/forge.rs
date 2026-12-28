//! GitHub et GitLab : connexion par code d'appareil, lecture seule, clonage.
//! Les jetons restent dans le Gestionnaire d'identification de Windows et ne sont jamais envoyés à l'interface.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::docker::find_exe;
use crate::store::now;
use crate::win;

type Res<T> = Result<T, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Github,
    Gitlab,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Status {
    Disconnected { message: Option<String> },
    Waiting { code: String, url: String },
    Connected { login: String },
}

#[derive(Serialize, Deserialize)]
struct Token {
    access: String,
    refresh: Option<String>,
    /// Millisecondes depuis 1970, 0 si le jeton n'expire pas.
    expires: u64,
    login: String,
    client: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Repo {
    pub name: String,
    pub private: bool,
    pub description: String,
    pub updated: String,
    pub url: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub number: u64,
    pub title: String,
    pub author: String,
    pub draft: bool,
    pub updated: String,
    pub url: String,
    /// "ok", "failed", "running" ou rien.
    pub ci: Option<&'static str>,
}

pub struct Forge {
    kind: Kind,
    web: String,
    api: String,
    vault: String,
    status: Mutex<Status>,
    /// Un jeton de renouvellement ne sert qu'une fois : un seul renouvellement à la fois.
    renew: Mutex<()>,
    attempt: AtomicU64,
}

pub fn valid_client(s: &str) -> bool {
    (8..=128).contains(&s.len()) && s.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
}

pub fn valid_repo(s: &str) -> bool {
    s.len() <= 255
        && s.contains('/')
        && s.split('/').all(|p| {
            p.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.')
                && p != "."
                && p != ".."
                && p.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        })
}

/// Seules des pages de github.com et gitlab.com peuvent être ouvertes.
pub fn valid_page(url: &str) -> bool {
    ["https://github.com/", "https://gitlab.com/"].iter().any(|p| url.starts_with(p))
        && url.chars().all(|c| c.is_ascii_graphic() && !"\"'<>\\^`{}|".contains(c))
}

fn agent() -> Res<ureq::Agent> {
    let tls = native_tls::TlsConnector::new().map_err(|e| e.to_string())?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .https_only(!cfg!(test))
        .redirects(0)
        .timeout(Duration::from_secs(20))
        .user_agent("Portique")
        .build())
}

/// Réponse JSON et code HTTP, y compris pour les refus : les forges y décrivent l'erreur.
fn read(r: Result<ureq::Response, ureq::Error>) -> Res<(u16, Value)> {
    let r = match r {
        Ok(r) | Err(ureq::Error::Status(_, r)) => r,
        Err(ureq::Error::Transport(_)) => return Err("Pas de réponse du serveur. Vérifie ta connexion Internet.".into()),
    };
    let code = r.status();
    Ok((code, r.into_json().unwrap_or(Value::Null)))
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

impl Forge {
    pub fn new(kind: Kind) -> Arc<Forge> {
        let (web, api, vault) = match kind {
            Kind::Github => ("https://github.com", "https://api.github.com", "Portique/github"),
            Kind::Gitlab => ("https://gitlab.com", "https://gitlab.com/api/v4", "Portique/gitlab"),
        };
        Forge::at(kind, web, api, vault)
    }

    fn at(kind: Kind, web: &str, api: &str, vault: &str) -> Arc<Forge> {
        let f = Forge {
            kind,
            web: web.into(),
            api: api.into(),
            vault: vault.into(),
            status: Mutex::new(Status::Disconnected { message: None }),
            renew: Mutex::new(()),
            attempt: AtomicU64::new(0),
        };
        if let Some(t) = f.load() {
            f.set(Status::Connected { login: t.login });
        }
        Arc::new(f)
    }

    pub fn status(&self) -> Status {
        self.status.lock().unwrap().clone()
    }

    fn set(&self, s: Status) {
        *self.status.lock().unwrap() = s;
    }

    fn load(&self) -> Option<Token> {
        serde_json::from_slice(&win::read_secret(&self.vault)?).ok()
    }

    fn save(&self, t: &Token) -> Res<()> {
        win::write_secret(&self.vault, &serde_json::to_vec(t).map_err(|e| e.to_string())?)
    }

    fn token_url(&self) -> String {
        match self.kind {
            Kind::Github => format!("{}/login/oauth/access_token", self.web),
            Kind::Gitlab => format!("{}/oauth/token", self.web),
        }
    }

    fn form(&self, url: &str, fields: &[(&str, &str)]) -> Res<(u16, Value)> {
        read(agent()?.post(url).set("Accept", "application/json").send_form(fields))
    }

    /// Demande un code, puis attend en arrière-plan que l'utilisateur le valide dans son navigateur.
    pub fn connect(self: &Arc<Self>, client: &str) -> Res<Status> {
        if !valid_client(client) {
            return Err("L'identifiant d'application n'est pas valide.".into());
        }
        let me = self.attempt.fetch_add(1, Ordering::SeqCst) + 1;
        let (path, scope) = match self.kind {
            Kind::Github => ("/login/device/code", ""),
            Kind::Gitlab => ("/oauth/authorize_device", "read_user read_api read_repository"),
        };
        let mut fields = vec![("client_id", client)];
        if !scope.is_empty() {
            fields.push(("scope", scope));
        }
        let (code, j) = self.form(&format!("{}{path}", self.web), &fields)?;
        let (device, user, url) = (text(&j["device_code"]), text(&j["user_code"]), text(&j["verification_uri"]));
        if device.is_empty() || user.is_empty() {
            return Err(match (code, j["error"].as_str()) {
                (_, Some("device_flow_disabled")) => "Coche « Enable Device Flow » dans les réglages de ton application GitHub.".into(),
                (404, _) | (_, Some("invalid_client" | "unauthorized_client")) => "Identifiant d'application inconnu. Vérifie que tu as copié le bon.".into(),
                _ => format!("La connexion a été refusée ({code})."),
            });
        }
        if !cfg!(test) && !valid_page(&url) {
            return Err("La page de validation reçue n'est pas celle attendue.".into());
        }
        let st = Status::Waiting { code: user, url };
        self.set(st.clone());
        let limit = Duration::from_secs(j["expires_in"].as_u64().unwrap_or(900).min(1800));
        let mut every = j["interval"].as_u64().unwrap_or(5).clamp(u64::from(!cfg!(test)), 60);
        let (f, client) = (self.clone(), client.to_string());
        thread::spawn(move || {
            let t = Instant::now();
            let end = loop {
                thread::sleep(Duration::from_millis(every * 1000 + 100));
                if f.attempt.load(Ordering::SeqCst) != me {
                    return;
                }
                if t.elapsed() > limit {
                    break Err("Le code a expiré. Recommence.".to_string());
                }
                let r = f.form(
                    &f.token_url(),
                    &[
                        ("client_id", &client),
                        ("device_code", &device),
                        ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                    ],
                );
                // Une coupure réseau passagère n'annule pas l'attente.
                let Ok((_, j)) = r else { continue };
                match j["error"].as_str() {
                    None if j["access_token"].is_string() => break Ok(j),
                    Some("authorization_pending") => {}
                    Some("slow_down") => every = (every + 5).min(60),
                    Some("access_denied") => break Err("Tu as refusé l'accès.".into()),
                    Some("expired_token") => break Err("Le code a expiré. Recommence.".into()),
                    _ => break Err("La forge a refusé la connexion.".into()),
                }
            };
            let r = end.and_then(|j| f.finish(&j, &client, me));
            if f.attempt.load(Ordering::SeqCst) == me {
                f.set(match r {
                    Ok(login) => Status::Connected { login },
                    Err(m) => Status::Disconnected { message: Some(m) },
                });
            }
        });
        Ok(st)
    }

    fn token_from(j: &Value, client: &str, login: String) -> Token {
        Token {
            access: text(&j["access_token"]),
            refresh: j["refresh_token"].as_str().map(str::to_string),
            expires: j["expires_in"].as_u64().map(|s| now() + s * 1000).unwrap_or(0),
            login,
            client: client.into(),
        }
    }

    fn finish(&self, j: &Value, client: &str, me: u64) -> Res<String> {
        let mut t = Forge::token_from(j, client, String::new());
        let (code, u) = self.fetch(&t.access, "/user")?;
        let key = if self.kind == Kind::Github { "login" } else { "username" };
        t.login = text(&u[key]);
        if code != 200 || t.login.is_empty() {
            return Err("Connexion acceptée, mais ton profil n'a pas pu être lu.".into());
        }
        if self.attempt.load(Ordering::SeqCst) != me {
            return Err("interrompu".into());
        }
        self.save(&t)?;
        Ok(t.login)
    }

    pub fn cancel(&self) {
        self.attempt.fetch_add(1, Ordering::SeqCst);
        if matches!(self.status(), Status::Waiting { .. }) {
            self.set(Status::Disconnected { message: None });
        }
    }

    /// Efface le jeton local. Chez GitLab, tente aussi de le révoquer.
    pub fn disconnect(&self) -> Res<()> {
        self.attempt.fetch_add(1, Ordering::SeqCst);
        let _g = self.renew.lock().unwrap();
        let old = self.load();
        win::delete_secret(&self.vault)?;
        self.set(Status::Disconnected { message: None });
        if let (Kind::Gitlab, Some(t)) = (self.kind, old) {
            let _ = self.form(&format!("{}/oauth/revoke", self.web), &[("client_id", &t.client), ("token", &t.access)]);
        }
        Ok(())
    }

    /// Jeton valide, renouvelé s'il expire bientôt ou si `stale` vient d'être refusé.
    fn token(&self, stale: Option<&str>) -> Res<Token> {
        let _g = self.renew.lock().unwrap();
        let t = self.load().ok_or("Connecte d'abord ton compte.")?;
        let expired = t.expires != 0 && t.expires < now() + 60_000;
        if !expired && stale != Some(t.access.as_str()) {
            return Ok(t);
        }
        let lost = || {
            let _ = win::delete_secret(&self.vault);
            let m = "La connexion a expiré. Reconnecte ton compte.".to_string();
            self.set(Status::Disconnected { message: Some(m.clone()) });
            m
        };
        let Some(r) = &t.refresh else { return Err(lost()) };
        let (code, j) =
            self.form(&self.token_url(), &[("client_id", &t.client), ("grant_type", "refresh_token"), ("refresh_token", r)])?;
        if !j["access_token"].is_string() {
            // Une panne du serveur n'est pas une perte de connexion.
            return Err(if code >= 500 { "La forge est indisponible pour le moment.".into() } else { lost() });
        }
        let n = Forge::token_from(&j, &t.client, t.login);
        self.save(&n)?;
        Ok(n)
    }

    fn fetch(&self, token: &str, path: &str) -> Res<(u16, Value)> {
        read(
            agent()?
                .get(&format!("{}{path}", self.api))
                .set("Authorization", &format!("Bearer {token}"))
                .set("Accept", "application/json")
                .call(),
        )
    }

    fn get(&self, path: &str) -> Res<Value> {
        let mut t = self.token(None)?;
        let mut r = self.fetch(&t.access, path)?;
        if r.0 == 401 {
            t = self.token(Some(&t.access))?;
            r = self.fetch(&t.access, path)?;
        }
        match r.0 {
            200 => Ok(r.1),
            403 | 429 => Err("Accès refusé : permission manquante dans ton application, ou trop de demandes.".into()),
            404 => Err("Introuvable. Vérifie que ton application a accès à ce dépôt.".into()),
            c => Err(format!("La forge a répondu avec l'erreur {c}.")),
        }
    }

    pub fn repos(&self) -> Res<Vec<Repo>> {
        let mut out = Vec::new();
        for page in 1..=5 {
            let path = match self.kind {
                Kind::Github => format!("/user/repos?per_page=100&sort=pushed&page={page}"),
                Kind::Gitlab => format!("/projects?membership=true&order_by=last_activity_at&per_page=100&page={page}"),
            };
            let j = self.get(&path)?;
            let list = j.as_array().cloned().unwrap_or_default();
            out.extend(list.iter().map(|r| match self.kind {
                Kind::Github => Repo {
                    name: text(&r["full_name"]),
                    private: r["private"].as_bool().unwrap_or(true),
                    description: text(&r["description"]),
                    updated: text(&r["pushed_at"]),
                    url: text(&r["html_url"]),
                },
                Kind::Gitlab => Repo {
                    name: text(&r["path_with_namespace"]),
                    private: r["visibility"] != "public",
                    description: text(&r["description"]),
                    updated: text(&r["last_activity_at"]),
                    url: text(&r["web_url"]),
                },
            }));
            if list.len() < 100 {
                break;
            }
        }
        out.retain(|r| valid_repo(&r.name));
        Ok(out)
    }

    /// Demandes de fusion ouvertes, avec le dernier résultat de CI de leur commit.
    pub fn requests(&self, repo: &str) -> Res<Vec<Request>> {
        if !valid_repo(repo) {
            return Err("Nom de dépôt invalide.".into());
        }
        let (list, runs) = match self.kind {
            Kind::Github => (
                self.get(&format!("/repos/{repo}/pulls?state=open&per_page=50"))?,
                self.get(&format!("/repos/{repo}/actions/runs?per_page=100")).map(|j| j["workflow_runs"].clone()),
            ),
            Kind::Gitlab => {
                let id = repo.replace('/', "%2F");
                (
                    self.get(&format!("/projects/{id}/merge_requests?state=opened&per_page=50"))?,
                    self.get(&format!("/projects/{id}/pipelines?per_page=100")),
                )
            }
        };
        // La CI est un complément : sans elle, la liste reste utile.
        let ci = runs.map(|r| self.ci(&r)).unwrap_or_default();
        Ok(list
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| match self.kind {
                Kind::Github => Request {
                    number: r["number"].as_u64().unwrap_or(0),
                    title: text(&r["title"]),
                    author: text(&r["user"]["login"]),
                    draft: r["draft"].as_bool().unwrap_or(false),
                    updated: text(&r["updated_at"]),
                    url: text(&r["html_url"]),
                    ci: ci.get(r["head"]["sha"].as_str().unwrap_or("")).copied(),
                },
                Kind::Gitlab => Request {
                    number: r["iid"].as_u64().unwrap_or(0),
                    title: text(&r["title"]),
                    author: text(&r["author"]["username"]),
                    draft: r["draft"].as_bool().unwrap_or(false),
                    updated: text(&r["updated_at"]),
                    url: text(&r["web_url"]),
                    ci: ci.get(r["sha"].as_str().unwrap_or("")).copied(),
                },
            })
            .collect())
    }

    /// Pire résultat par commit, en ne gardant que la dernière exécution de chaque workflow.
    fn ci(&self, runs: &Value) -> HashMap<String, &'static str> {
        let rank = |s: &str| match s { "failed" => 2, "running" => 1, _ => 0 };
        let mut seen = std::collections::HashSet::new();
        let mut out: HashMap<String, &'static str> = HashMap::new();
        for r in runs.as_array().into_iter().flatten() {
            let (sha, flow, st) = match self.kind {
                Kind::Github => {
                    let st = match (r["status"].as_str(), r["conclusion"].as_str()) {
                        (Some("completed"), Some("success" | "neutral" | "skipped")) => "ok",
                        (Some("completed"), _) => "failed",
                        _ => "running",
                    };
                    (text(&r["head_sha"]), r["workflow_id"].to_string(), st)
                }
                Kind::Gitlab => {
                    let st = match r["status"].as_str() {
                        Some("success" | "skipped" | "manual") => "ok",
                        Some("failed" | "canceled") => "failed",
                        _ => "running",
                    };
                    (text(&r["sha"]), String::new(), st)
                }
            };
            if seen.insert((sha.clone(), flow)) {
                let e = out.entry(sha).or_insert(st);
                if rank(st) > rank(e) {
                    *e = st;
                }
            }
        }
        out
    }

    /// Clone dans `parent`. Le jeton passe par l'environnement de git, jamais par l'URL ni les arguments,
    /// et n'est proposé qu'au serveur de la forge.
    pub fn clone_repo(&self, repo: &str, parent: &Path) -> Res<std::path::PathBuf> {
        if !valid_repo(repo) {
            return Err("Nom de dépôt invalide.".into());
        }
        let git = find_exe("git.exe").ok_or("Git est introuvable dans le PATH.")?;
        let dest = parent.join(repo.rsplit('/').next().unwrap_or(repo));
        if dest.exists() {
            return Err(format!("{} existe déjà.", dest.display()));
        }
        let t = self.token(None)?;
        let o = clone_command(&git, &self.web, repo, &dest, self.kind, &t.access).output().map_err(|e| e.to_string())?;
        if !o.status.success() {
            let e = String::from_utf8_lossy(&o.stderr).replace(&t.access, "•••");
            let last = e.lines().rev().find(|l| l.starts_with("fatal") || l.starts_with("error")).unwrap_or("Git a échoué.");
            return Err(last.to_string());
        }
        Ok(dest)
    }
}

fn clone_command(git: &Path, web: &str, repo: &str, dest: &Path, kind: Kind, token: &str) -> Command {
    use std::os::windows::process::CommandExt;
    let user = if kind == Kind::Github { "x-access-token" } else { "oauth2" };
    let mut c = Command::new(git);
    c.args(["-c", "credential.helper=", "-c"])
        .arg(format!("credential.{web}.helper=!f() {{ test \"$1\" = get && echo username={user} && echo \"password=$PORTIQUE_JETON\"; }}; f"))
        .args(["clone", "--"])
        .arg(format!("{web}/{repo}.git"))
        .arg(dest)
        .env("PORTIQUE_JETON", token)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null())
        .creation_flags(win::NO_WINDOW);
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// Petit serveur HTTP : rejoue des réponses dans l'ordre et garde les requêtes reçues.
    fn server(replies: Vec<(u16, &'static str)>) -> (String, Arc<Mutex<Vec<String>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        thread::spawn(move || {
            for (code, body) in replies {
                let (mut s, _) = l.accept().unwrap();
                let mut req = String::new();
                let mut b = [0u8; 4096];
                loop {
                    let n = s.read(&mut b).unwrap_or(0);
                    req += &String::from_utf8_lossy(&b[..n]);
                    let len = req.to_lowercase().split("content-length: ").nth(1).and_then(|x| x.lines().next()?.trim().parse::<usize>().ok()).unwrap_or(0);
                    if n == 0 || req.split_once("\r\n\r\n").is_some_and(|(_, b)| b.len() >= len) {
                        break;
                    }
                }
                log.lock().unwrap().push(req);
                let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (url, seen)
    }

    fn wait(f: &Forge) -> Status {
        for _ in 0..100 {
            if !matches!(f.status(), Status::Waiting { .. }) {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        f.status()
    }

    #[test]
    fn connexion_renouvellement_et_deconnexion() {
        let (url, seen) = server(vec![
            (200, r#"{"device_code":"dev","user_code":"AB-12","verification_uri":"https://github.com/login/device","interval":0,"expires_in":60}"#),
            (200, r#"{"error":"authorization_pending"}"#),
            // Jeton qui expire tout de suite : le premier appel doit le renouveler.
            (200, r#"{"access_token":"vieux","refresh_token":"r1","expires_in":1}"#),
            (200, r#"{"login":"moi"}"#),
            (200, r#"{"access_token":"neuf","refresh_token":"r2","expires_in":28800}"#),
            (200, r#"[{"full_name":"moi/app","private":true,"description":null,"pushed_at":"2026-01-01T00:00:00Z","html_url":"https://github.com/moi/app"},{"full_name":"../x"}]"#),
        ]);
        let vault = format!("Portique-test/{}", std::process::id());
        let f = Forge::at(Kind::Github, &url, &url, &vault);
        assert!(f.connect("a b").is_err());
        assert!(matches!(f.connect("Iv1.abcdef12").unwrap(), Status::Waiting { code, .. } if code == "AB-12"));
        assert_eq!(wait(&f), Status::Connected { login: "moi".into() });
        let repos = f.repos().unwrap();
        assert_eq!(repos.len(), 1, "les noms suspects sont écartés");
        assert!(repos[0].private);
        let s = seen.lock().unwrap();
        assert!(s[4].contains("refresh_token=r1") && !s[4].contains("client_secret"));
        assert!(s[5].contains("Bearer neuf"));
        // Le compte est retrouvé au démarrage suivant, puis effacé.
        assert_eq!(Forge::at(Kind::Github, &url, &url, &vault).status(), Status::Connected { login: "moi".into() });
        f.disconnect().unwrap();
        assert!(win::read_secret(&vault).is_none());
        assert!(f.repos().is_err());
    }

    #[test]
    fn refus_et_renouvellement_impossible() {
        let (url, _) = server(vec![
            (200, r#"{"device_code":"d","user_code":"U","verification_uri":"x","interval":0}"#),
            (400, r#"{"error":"access_denied"}"#),
        ]);
        let f = Forge::at(Kind::Gitlab, &url, &url, "Portique-test/refus");
        f.connect("abcdefgh").unwrap();
        assert!(matches!(wait(&f), Status::Disconnected { message: Some(m) } if m.contains("refusé")));

        let (url, _) = server(vec![(503, "{}"), (400, r#"{"error":"invalid_grant"}"#)]);
        let vault = format!("Portique-test/perdu-{}", std::process::id());
        let f = Forge::at(Kind::Gitlab, &url, &url, &vault);
        f.save(&Token { access: "a".into(), refresh: Some("r".into()), expires: 1, login: "m".into(), client: "c".into() }).unwrap();
        assert!(f.repos().unwrap_err().contains("indisponible"));
        assert!(win::read_secret(&vault).is_some(), "une panne ne déconnecte pas");
        assert!(f.repos().unwrap_err().contains("Reconnecte"));
        assert!(win::read_secret(&vault).is_none());
    }

    #[test]
    fn demandes_et_ci() {
        let (url, seen) = server(vec![
            (200, r#"[{"number":7,"title":"T","user":{"login":"a"},"draft":false,"updated_at":"d","html_url":"u","head":{"sha":"s1"}}]"#),
            (200, r#"{"workflow_runs":[
                {"head_sha":"s1","workflow_id":1,"status":"completed","conclusion":"success"},
                {"head_sha":"s1","workflow_id":1,"status":"completed","conclusion":"failure"},
                {"head_sha":"s1","workflow_id":2,"status":"in_progress","conclusion":null}]}"#),
        ]);
        let vault = format!("Portique-test/ci-{}", std::process::id());
        let f = Forge::at(Kind::Github, &url, &url, &vault);
        f.save(&Token { access: "a".into(), refresh: None, expires: 0, login: "m".into(), client: "c".into() }).unwrap();
        let r = f.requests("moi/app").unwrap();
        assert_eq!((r[0].number, r[0].ci), (7, Some("running")), "un échec relancé avec succès ne compte plus");
        assert!(f.requests("moi/../x").is_err());
        assert_eq!(seen.lock().unwrap().len(), 2);
        f.disconnect().unwrap();
    }

    #[test]
    fn noms_et_pages_permis() {
        for ok in ["a/b", "groupe/sous/projet", "a/.github", "a/b_c.d-e"] {
            assert!(valid_repo(ok), "{ok}");
        }
        for bad in ["a", "a/", "/a", "a/..", "a/-x", "a/b c", "a/b;c", "a/b?x", "a/b%2f"] {
            assert!(!valid_repo(bad), "{bad}");
        }
        assert!(valid_page("https://github.com/a/b/pull/1"));
        for bad in ["http://github.com/", "https://github.com.evil.io/", "https://github.com@evil.io/", "file:///c:/x", "https://github.com/\" x"] {
            assert!(!valid_page(bad), "{bad}");
        }
    }

    #[test]
    fn git_recoit_le_jeton_sans_qu_il_apparaisse_dans_les_arguments() {
        let git = find_exe("git.exe").unwrap();
        let c = clone_command(&git, "https://github.com", "a/b", Path::new("C:\\x"), Kind::Github, "SECRET");
        assert!(!format!("{:?}", c.get_args().collect::<Vec<_>>()).contains("SECRET"));
        // Demande à git lui-même quel identifiant il utiliserait, pour la forge puis pour un autre hôte.
        let ask = |host: &str| {
            let args: Vec<_> = c.get_args().take(4).map(|a| a.to_owned()).collect();
            let mut p = Command::new(&git)
                .args(args)
                .args(["credential", "fill"])
                .env("PORTIQUE_JETON", "SECRET")
                .env("GIT_TERMINAL_PROMPT", "0")
                .env("GIT_ASKPASS", "")
                .env("SSH_ASKPASS", "")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap();
            p.stdin.take().unwrap().write_all(format!("protocol=https\nhost={host}\n\n").as_bytes()).unwrap();
            String::from_utf8_lossy(&p.wait_with_output().unwrap().stdout).to_string()
        };
        assert!(ask("github.com").contains("password=SECRET"));
        assert!(!ask("evil.example").contains("SECRET"));
    }
}
