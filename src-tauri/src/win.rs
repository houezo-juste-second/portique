//! Tout ce qui touche à l'API Windows : ports, processus, services, élévation, groupes de processus.
//! Aucune fonction d'ici ne construit de ligne de commande à partir d'une saisie.

use std::collections::HashMap;
use std::ffi::c_void;
use std::io;
use std::mem::{size_of, zeroed};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::NetworkManagement::IpHelper::*;
use windows_sys::Win32::Security::Credentials::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Services::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::*;

pub const NO_WINDOW: u32 = CREATE_NO_WINDOW;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

fn from_wide(s: &[u16]) -> String {
    let end = s.iter().position(|c| *c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

unsafe fn from_ptr(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, n))
}

/// Handle fermé automatiquement.
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Chemin court de Windows (`C:/PROGRA~1`), sans espace quand le disque le permet.
pub fn short_path(p: &std::path::Path) -> Option<String> {
    let mut b = [0u16; 1024];
    let n = unsafe { windows_sys::Win32::Storage::FileSystem::GetShortPathNameW(wide(p.to_str()?).as_ptr(), b.as_mut_ptr(), b.len() as u32) };
    (n > 0 && (n as usize) < b.len()).then(|| from_wide(&b))
}

/// Barre de titre de la couleur du ciel, pour que le décor semble commencer tout en haut.
pub fn tint_title_bar(window: *mut c_void) {
    use windows_sys::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE};
    // 0x00BBGGRR ; la même couleur que le haut de `Scene.tsx`.
    for (what, value) in [(DWMWA_USE_IMMERSIVE_DARK_MODE, 1u32), (DWMWA_CAPTION_COLOR, 0x003d4612), (DWMWA_TEXT_COLOR, 0x00f0f5ed)] {
        // Refusé avant Windows 11 : la barre garde alors sa couleur d'origine.
        unsafe { DwmSetWindowAttribute(window as _, what as u32, (&value as *const u32).cast(), size_of::<u32>() as u32) };
    }
}

// ---------------------------------------------------------------- ports

#[derive(Clone, Debug, PartialEq)]
pub struct Listener {
    pub port: u16,
    pub addr: IpAddr,
    pub pid: u32,
}

fn tcp_table(family: u32) -> Vec<u32> {
    let mut size = 32 * 1024u32;
    for _ in 0..5 {
        let mut buf = vec![0u32; size as usize / 4 + 1];
        let mut len = (buf.len() * 4) as u32;
        let r = unsafe {
            GetExtendedTcpTable(buf.as_mut_ptr().cast(), &mut len, 0, family, TCP_TABLE_OWNER_PID_LISTENER, 0)
        };
        match r {
            NO_ERROR => return buf,
            ERROR_INSUFFICIENT_BUFFER => size = len + 4096,
            _ => break,
        }
    }
    vec![0]
}

pub fn listeners() -> Vec<Listener> {
    let mut out = Vec::new();
    unsafe {
        let v4 = tcp_table(2);
        let t = v4.as_ptr() as *const MIB_TCPTABLE_OWNER_PID;
        let rows = std::ptr::addr_of!((*t).table) as *const MIB_TCPROW_OWNER_PID;
        for i in 0..v4[0] as usize {
            let r = &*rows.add(i);
            out.push(Listener {
                port: u16::from_be(r.dwLocalPort as u16),
                addr: IpAddr::V4(Ipv4Addr::from(u32::from_be(r.dwLocalAddr))),
                pid: r.dwOwningPid,
            });
        }
        let v6 = tcp_table(23);
        let t = v6.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID;
        let rows = std::ptr::addr_of!((*t).table) as *const MIB_TCP6ROW_OWNER_PID;
        for i in 0..v6[0] as usize {
            let r = &*rows.add(i);
            out.push(Listener {
                port: u16::from_be(r.dwLocalPort as u16),
                addr: IpAddr::V6(Ipv6Addr::from(r.ucLocalAddr)),
                pid: r.dwOwningPid,
            });
        }
    }
    out
}

// ---------------------------------------------------------------- processus

#[derive(Clone, Debug)]
pub struct Proc {
    pub name: String,
    pub parent: u32,
}

pub fn processes() -> HashMap<u32, Proc> {
    let mut out = HashMap::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let snap = Handle(snap);
        let mut e: PROCESSENTRY32W = zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap.0, &mut e);
        while ok != 0 {
            out.insert(e.th32ProcessID, Proc { name: from_wide(&e.szExeFile), parent: e.th32ParentProcessID });
            ok = Process32NextW(snap.0, &mut e);
        }
    }
    out
}

unsafe fn creation_time(h: HANDLE) -> Option<u64> {
    let (mut c, mut e, mut k, mut u): (FILETIME, FILETIME, FILETIME, FILETIME) = (zeroed(), zeroed(), zeroed(), zeroed());
    if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) == 0 {
        return None;
    }
    Some(((c.dwHighDateTime as u64) << 32) | c.dwLowDateTime as u64)
}

/// Chemin de l'exécutable et date de création. `None` si Windows refuse l'accès.
pub fn process_info(pid: u32) -> Option<(String, u64)> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let h = Handle(h);
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        if QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut len) == 0 {
            return None;
        }
        Some((String::from_utf16_lossy(&buf[..len as usize]), creation_time(h.0)?))
    }
}

/// Arrête un processus, seulement si c'est encore celui que l'utilisateur a vu.
pub fn kill(pid: u32, started_at: u64) -> Result<(), String> {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return Err(match GetLastError() {
                ERROR_ACCESS_DENIED => "Windows refuse l'arrêt de ce programme.".into(),
                _ => "Ce programme est déjà arrêté.".into(),
            });
        }
        let h = Handle(h);
        // Le handle est ouvert avant la vérification : le PID ne peut plus être réattribué.
        if creation_time(h.0) != Some(started_at) {
            return Err("Le programme a changé entre-temps. Vérifie la liste et recommence.".into());
        }
        if TerminateProcess(h.0, 1) == 0 {
            return Err("Windows n'a pas pu arrêter ce programme.".into());
        }
        WaitForSingleObject(h.0, 3000);
        Ok(())
    }
}

// ---------------------------------------------------------------- groupe de processus d'un projet

/// Un projet lancé vit dans un « job » : l'arrêter arrête aussi tous ses enfants,
/// et Windows le ferme tout seul si Portique disparaît.
pub struct Job(HANDLE);
unsafe impl Send for Job {}
unsafe impl Sync for Job {}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

impl Job {
    pub fn new() -> io::Result<Job> {
        unsafe {
            let h = CreateJobObjectW(null(), null());
            if h.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Job(h);
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const c_void,
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(job)
        }
    }

    /// Démarre la commande suspendue, la place dans le groupe, puis la libère :
    /// aucun enfant ne peut naître hors du groupe.
    pub fn spawn(&self, cmd: &mut Command) -> io::Result<Child> {
        let mut child = cmd.creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED).spawn()?;
        unsafe {
            if AssignProcessToJobObject(self.0, child.as_raw_handle() as HANDLE) == 0 {
                let e = io::Error::last_os_error();
                let _ = child.kill();
                return Err(e);
            }
        }
        if !resume(child.id()) {
            let _ = child.kill();
            return Err(io::Error::other("le processus n'a pas pu être libéré"));
        }
        Ok(child)
    }

    pub fn terminate(&self) {
        unsafe { TerminateJobObject(self.0, 1) };
    }

    pub fn pids(&self) -> Vec<u32> {
        let mut buf = vec![0u64; 1 + 512];
        let ok = unsafe {
            QueryInformationJobObject(
                self.0,
                JobObjectBasicProcessIdList,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                null_mut(),
            )
        };
        if ok == 0 {
            return vec![];
        }
        let n = (buf[0] >> 32) as usize;
        buf[1..].iter().take(n).map(|p| *p as u32).collect()
    }
}

fn resume(pid: u32) -> bool {
    let mut done = false;
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let snap = Handle(snap);
        let mut e: THREADENTRY32 = zeroed();
        e.dwSize = size_of::<THREADENTRY32>() as u32;
        let mut ok = Thread32First(snap.0, &mut e);
        while ok != 0 {
            if e.th32OwnerProcessID == pid {
                let t = OpenThread(THREAD_SUSPEND_RESUME, 0, e.th32ThreadID);
                if !t.is_null() {
                    done |= ResumeThread(t) != u32::MAX;
                    CloseHandle(t);
                }
            }
            ok = Thread32Next(snap.0, &mut e);
        }
    }
    done
}

// ---------------------------------------------------------------- services

#[derive(Clone, Debug)]
pub struct Service {
    pub name: String,
    pub label: String,
    pub pid: u32,
    pub state: &'static str,
}

/// Seuls ces services peuvent être pilotés, y compris par la partie élevée.
const DEV_SERVICES: &[&str] = &[
    "postgresql", "mongodb", "redis", "memurai", "valkey", "mysql", "mariadb", "mssql", "sqlexpress",
    "rabbitmq", "elasticsearch", "opensearch", "nginx", "apache", "influxdb", "neo4j", "com.docker.service",
];

pub fn is_dev_service(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    !n.is_empty()
        && n.len() <= 80
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "._-$".contains(c))
        && DEV_SERVICES.iter().any(|p| n.starts_with(p))
}

struct Sc(SC_HANDLE);
impl Drop for Sc {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn state_name(s: u32) -> &'static str {
    match s {
        SERVICE_RUNNING => "running",
        SERVICE_STOPPED => "stopped",
        SERVICE_START_PENDING | SERVICE_CONTINUE_PENDING => "starting",
        SERVICE_STOP_PENDING | SERVICE_PAUSE_PENDING => "stopping",
        _ => "stopped",
    }
}

pub fn services() -> Vec<Service> {
    let mut out = Vec::new();
    unsafe {
        let m = OpenSCManagerW(null(), null(), SC_MANAGER_ENUMERATE_SERVICE);
        if m.is_null() {
            return out;
        }
        let m = Sc(m);
        let mut buf = vec![0u64; 32 * 1024];
        let mut resume_at = 0u32;
        loop {
            let (mut needed, mut count) = (0u32, 0u32);
            let ok = EnumServicesStatusExW(
                m.0,
                SC_ENUM_PROCESS_INFO,
                SERVICE_WIN32,
                SERVICE_STATE_ALL,
                buf.as_mut_ptr().cast(),
                (buf.len() * 8) as u32,
                &mut needed,
                &mut count,
                &mut resume_at,
                null(),
            );
            let more = ok == 0 && GetLastError() == ERROR_MORE_DATA;
            if ok == 0 && !more {
                break;
            }
            let rows = buf.as_ptr() as *const ENUM_SERVICE_STATUS_PROCESSW;
            for i in 0..count as usize {
                let r = &*rows.add(i);
                let name = from_ptr(r.lpServiceName);
                // « MongoDB Server (MongoDB) » : inutile de répéter le nom.
                let label = from_ptr(r.lpDisplayName).replace(&format!(" ({name})"), "");
                out.push(Service {
                    name,
                    label,
                    pid: r.ServiceStatusProcess.dwProcessId,
                    state: state_name(r.ServiceStatusProcess.dwCurrentState),
                });
            }
            if !more || count == 0 {
                break;
            }
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ServiceAction {
    Start,
    Stop,
    Restart,
}

impl ServiceAction {
    fn word(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop",
            Self::Restart => "restart",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        [Self::Start, Self::Stop, Self::Restart].into_iter().find(|a| a.word() == s)
    }
}

pub fn control_service(name: &str, action: ServiceAction) -> Result<(), u32> {
    match action {
        ServiceAction::Start => switch_service(name, true),
        ServiceAction::Stop => switch_service(name, false),
        ServiceAction::Restart => switch_service(name, false).and_then(|_| switch_service(name, true)),
    }
}

/// Démarre ou arrête un service de développement et attend le résultat. Renvoie un code d'erreur Windows.
fn switch_service(name: &str, start: bool) -> Result<(), u32> {
    if !is_dev_service(name) {
        return Err(ERROR_INVALID_PARAMETER);
    }
    unsafe {
        let m = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
        if m.is_null() {
            return Err(GetLastError());
        }
        let m = Sc(m);
        let right = if start { SERVICE_START } else { SERVICE_STOP };
        let s = OpenServiceW(m.0, wide(name).as_ptr(), right | SERVICE_QUERY_STATUS);
        if s.is_null() {
            return Err(GetLastError());
        }
        let s = Sc(s);
        let mut st: SERVICE_STATUS = zeroed();
        let ok = if start { StartServiceW(s.0, 0, null()) } else { ControlService(s.0, SERVICE_CONTROL_STOP, &mut st) };
        if ok == 0 {
            let e = GetLastError();
            if e != ERROR_SERVICE_ALREADY_RUNNING && e != ERROR_SERVICE_NOT_ACTIVE {
                return Err(e);
            }
        }
        let want = if start { SERVICE_RUNNING } else { SERVICE_STOPPED };
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(30) {
            if QueryServiceStatus(s.0, &mut st) == 0 {
                return Err(GetLastError());
            }
            if st.dwCurrentState == want {
                return Ok(());
            }
            // Le service est retombé de lui-même.
            if start && st.dwCurrentState == SERVICE_STOPPED && t.elapsed() > Duration::from_secs(1) {
                return Err(ERROR_SERVICE_SPECIFIC_ERROR);
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err(ERROR_SERVICE_REQUEST_TIMEOUT)
    }
}

/// Commande enregistrée d'un service : sert à retrouver son fichier journal.
pub fn service_command(name: &str) -> Option<String> {
    if !is_dev_service(name) {
        return None;
    }
    unsafe {
        let m = Sc(Some(OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT)).filter(|h| !h.is_null())?);
        let s = Sc(Some(OpenServiceW(m.0, wide(name).as_ptr(), SERVICE_QUERY_CONFIG)).filter(|h| !h.is_null())?);
        let mut buf = vec![0u64; 1024];
        let mut need = 0;
        let q = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
        if QueryServiceConfigW(s.0, q, (buf.len() * 8) as u32, &mut need) == 0 {
            return None;
        }
        Some(from_ptr((*q).lpBinaryPathName))
    }
}

// ---------------------------------------------------------------- secrets

pub fn write_secret(target: &str, data: &[u8]) -> Result<(), String> {
    let mut t = wide(target);
    let mut user = wide("Portique");
    unsafe {
        let mut c: CREDENTIALW = zeroed();
        c.Type = CRED_TYPE_GENERIC;
        c.TargetName = t.as_mut_ptr();
        c.UserName = user.as_mut_ptr();
        c.CredentialBlobSize = data.len() as u32;
        c.CredentialBlob = data.as_ptr() as *mut u8;
        c.Persist = CRED_PERSIST_LOCAL_MACHINE;
        if CredWriteW(&c, 0) == 0 {
            return Err("Windows n'a pas pu enregistrer la connexion dans son coffre.".into());
        }
    }
    Ok(())
}

pub fn read_secret(target: &str) -> Option<Vec<u8>> {
    unsafe {
        let mut p: *mut CREDENTIALW = null_mut();
        if CredReadW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) == 0 {
            return None;
        }
        let v = std::slice::from_raw_parts((*p).CredentialBlob, (*p).CredentialBlobSize as usize).to_vec();
        CredFree(p as *const c_void);
        Some(v)
    }
}

pub fn delete_secret(target: &str) -> Result<(), String> {
    unsafe {
        if CredDeleteW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0) == 0 && GetLastError() != ERROR_NOT_FOUND {
            return Err("Windows n'a pas pu effacer la connexion de son coffre.".into());
        }
    }
    Ok(())
}

fn service_error(code: u32) -> String {
    match code {
        ERROR_CANCELLED => "Autorisation Windows refusée : rien n'a été modifié.".into(),
        ERROR_SERVICE_DISABLED => "Ce service est désactivé dans Windows.".into(),
        ERROR_DEPENDENT_SERVICES_RUNNING => "D'autres services en cours dépendent de celui-ci.".into(),
        ERROR_SERVICE_DOES_NOT_EXIST => "Ce service n'existe plus.".into(),
        ERROR_SERVICE_REQUEST_TIMEOUT => "Le service n'a pas répondu en 30 secondes.".into(),
        ERROR_INVALID_PARAMETER => "Ce service n'est pas dans la liste autorisée.".into(),
        ERROR_SERVICE_SPECIFIC_ERROR => "Le service s'est arrêté dès son démarrage. Consulte ses journaux.".into(),
        c => format!("Le service a renvoyé l'erreur Windows {c}."),
    }
}

/// Essaie sans privilège, puis demande l'autorisation Windows pour cette seule action.
pub fn set_service(name: &str, action: ServiceAction) -> Result<(), String> {
    match control_service(name, action) {
        Err(ERROR_ACCESS_DENIED) => {}
        r => return r.map_err(service_error),
    }
    // `name` est déjà validé par control_service : ni espace, ni guillemet.
    let args = format!("--elevated-service {} {}", action.word(), name);
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let (verb, file, args) = (wide("runas"), wide(&exe.to_string_lossy()), wide(&args));
    unsafe {
        let mut i: SHELLEXECUTEINFOW = zeroed();
        i.cbSize = size_of::<SHELLEXECUTEINFOW>() as u32;
        i.fMask = SEE_MASK_NOCLOSEPROCESS;
        i.lpVerb = verb.as_ptr();
        i.lpFile = file.as_ptr();
        i.lpParameters = args.as_ptr();
        if ShellExecuteExW(&mut i) == 0 {
            return Err(service_error(GetLastError()));
        }
        let h = Handle(i.hProcess);
        if WaitForSingleObject(h.0, 75_000) != WAIT_OBJECT_0 {
            return Err(service_error(ERROR_SERVICE_REQUEST_TIMEOUT));
        }
        let mut code = 0;
        GetExitCodeProcess(h.0, &mut code);
        if code == 0 { Ok(()) } else { Err(service_error(code)) }
    }
}

/// Mode élevé : une action de la liste fermée, puis fin du processus. `None` = lancement normal.
pub fn elevated_main(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some("--elevated-service") {
        return None;
    }
    let code = match (args.len(), args.get(2).and_then(|a| ServiceAction::parse(a)), args.get(3)) {
        (4, Some(a), Some(n)) => control_service(n, a),
        _ => Err(ERROR_INVALID_PARAMETER),
    };
    Some(code.err().unwrap_or(0) as i32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::process::Stdio;

    #[test]
    fn voit_un_port_ouvert_par_ce_processus() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let found = listeners().into_iter().find(|x| x.port == port).expect("port absent");
        assert_eq!(found.pid, std::process::id());
        assert!(found.addr.is_loopback());
        assert!(processes().contains_key(&found.pid));
        let l6 = TcpListener::bind("[::1]:0").unwrap();
        let port = l6.local_addr().unwrap().port();
        assert!(listeners().iter().any(|x| x.port == port && x.addr.is_ipv6()));
    }

    #[test]
    fn refuse_de_tuer_si_la_date_ne_correspond_pas() {
        let mut c = Command::new("ping").args(["-n", "20", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
        let (_, at) = process_info(c.id()).unwrap();
        assert!(kill(c.id(), at + 1).is_err());
        assert!(c.try_wait().unwrap().is_none());
        kill(c.id(), at).unwrap();
        assert!(c.wait().is_ok());
    }

    #[test]
    fn le_groupe_emporte_les_enfants() {
        let job = Job::new().unwrap();
        let mut c = job
            .spawn(Command::new("cmd").args(["/c", "ping -n 20 127.0.0.1"]).stdout(Stdio::null()))
            .unwrap();
        let t = Instant::now();
        while job.pids().len() < 2 && t.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(job.pids().len() >= 2, "{:?}", job.pids());
        job.terminate();
        c.wait().unwrap();
        std::thread::sleep(Duration::from_millis(200));
        assert!(job.pids().is_empty());
    }

    #[test]
    fn liste_fermee_de_services() {
        for ok in ["MongoDB", "postgresql-x64-17", "MSSQL$SQLEXPRESS", "com.docker.service"] {
            assert!(is_dev_service(ok), "{ok}");
        }
        for bad in ["", "WinDefend", "mongodb & calc", "redis\" x", "redis x", "../redis", "LanmanServer", "redis\0"] {
            assert!(!is_dev_service(bad), "{bad}");
            assert_eq!(control_service(bad, ServiceAction::Stop), Err(ERROR_INVALID_PARAMETER));
        }
        assert!(services().len() > 20);
    }

    #[test]
    fn mode_eleve_refuse_tout_argument_imprevu() {
        let a = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(elevated_main(&a(&["p"])), None);
        for bad in [
            &["p", "--elevated-service"][..],
            &["p", "--elevated-service", "delete", "MongoDB"],
            &["p", "--elevated-service", "stop", "WinDefend"],
            &["p", "--elevated-service", "restart", "WinDefend"],
            &["p", "--elevated-service", "Restart", "MongoDB"],
            &["p", "--elevated-service", "stop", "MongoDB", "extra"],
        ] {
            assert_eq!(elevated_main(&a(bad)), Some(ERROR_INVALID_PARAMETER as i32));
        }
    }
}
