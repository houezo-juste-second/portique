//! Terminal Windows (ConPTY) pour un programme choisi par le cœur.

use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Write};
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::FromRawHandle;
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{mpsc, Mutex};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Console::*;
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::*;

pub struct Pty {
    /// `None` une fois la console fermée.
    console: Mutex<Option<HPCON>>,
    /// File d'attente : un collage énorme ne doit jamais bloquer la fenêtre.
    input: mpsc::Sender<Vec<u8>>,
    process: HANDLE,
    pub pid: u32,
}
unsafe impl Send for Pty {}
unsafe impl Sync for Pty {}

impl Drop for Pty {
    fn drop(&mut self) {
        self.close();
        unsafe { CloseHandle(self.process) };
    }
}

fn size(cols: u16, rows: u16) -> COORD {
    COORD { X: cols.clamp(20, 500) as i16, Y: rows.clamp(5, 300) as i16 }
}

/// Règles de découpage de Windows : guillemets, et barres doublées devant un guillemet.
fn quote(a: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in a.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                slashes = 0;
                out.push('"');
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                slashes = 0;
                out.push(c);
            }
        }
    }
    out + &"\\".repeat(slashes * 2) + "\""
}

fn wide(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

/// Environnement de Portique, sans `drop`.
fn environment(drop: &[&str]) -> Vec<u16> {
    let mut vars: Vec<_> = std::env::vars_os().filter(|(k, _)| !drop.iter().any(|d| k.eq_ignore_ascii_case(d))).collect();
    vars.sort_by_key(|(k, _)| k.to_ascii_uppercase());
    let mut b: Vec<u16> = vars.iter().flat_map(|(k, v)| k.encode_wide().chain([b'=' as u16]).chain(v.encode_wide()).chain([0])).collect();
    b.push(0);
    b
}

fn pipe() -> io::Result<(HANDLE, HANDLE)> {
    let (mut r, mut w) = (null_mut(), null_mut());
    if unsafe { CreatePipe(&mut r, &mut w, null(), 0) } == 0 { Err(io::Error::last_os_error()) } else { Ok((r, w)) }
}

impl Pty {
    /// Lance `exe` dans un nouveau terminal. Renvoie aussi le flux de sa sortie.
    pub fn spawn(exe: &Path, args: &[&str], dir: &Path, drop: &[&str], cols: u16, rows: u16) -> io::Result<(Pty, File)> {
        unsafe {
            let (in_r, in_w) = pipe()?;
            let mut pipe_in = File::from_raw_handle(in_w);
            let (out_r, out_w) = match pipe() {
                Ok(p) => p,
                Err(e) => {
                    CloseHandle(in_r);
                    return Err(e);
                }
            };
            let output = File::from_raw_handle(out_r);
            let mut hpc: HPCON = 0;
            let hr = CreatePseudoConsole(size(cols, rows), in_r, out_w, 0, &mut hpc);
            CloseHandle(in_r);
            CloseHandle(out_w);
            if hr < 0 {
                return Err(io::Error::from_raw_os_error(hr));
            }

            let mut need = 0;
            InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut need);
            let mut attrs = vec![0usize; need.div_ceil(size_of::<usize>())];
            let list: LPPROC_THREAD_ATTRIBUTE_LIST = attrs.as_mut_ptr().cast();
            let mut si: STARTUPINFOEXW = zeroed();
            si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
            // Sans cela, le programme hériterait des flux de Portique au lieu du terminal.
            si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
            si.lpAttributeList = list;
            let line = std::iter::once(exe.to_string_lossy().as_ref()).chain(args.iter().copied()).map(quote).collect::<Vec<_>>().join(" ");
            let (app, mut line, dir, env) = (wide(exe.as_os_str()), wide(OsStr::new(&line)), wide(dir.as_os_str()), environment(drop));
            let mut pi: PROCESS_INFORMATION = zeroed();
            let ok = InitializeProcThreadAttributeList(list, 1, 0, &mut need) != 0
                && UpdateProcThreadAttribute(list, 0, PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE as usize, hpc as *const _, size_of::<HPCON>(), null_mut(), null()) != 0
                && CreateProcessW(
                    app.as_ptr(),
                    line.as_mut_ptr(),
                    null(),
                    null(),
                    0,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT,
                    env.as_ptr().cast(),
                    dir.as_ptr(),
                    &si.StartupInfo,
                    &mut pi,
                ) != 0;
            let err = io::Error::last_os_error();
            DeleteProcThreadAttributeList(list);
            if !ok {
                // Fermer la console attend que sa sortie soit lue.
                std::thread::spawn(move || io::copy(&mut { output }, &mut io::sink()));
                ClosePseudoConsole(hpc);
                return Err(err);
            }
            CloseHandle(pi.hThread);
            let (input, queue) = mpsc::channel::<Vec<u8>>();
            std::thread::spawn(move || {
                for b in queue {
                    if pipe_in.write_all(&b).is_err() {
                        break;
                    }
                }
            });
            Ok((Pty { console: Mutex::new(Some(hpc)), input, process: pi.hProcess, pid: pi.dwProcessId }, output))
        }
    }

    pub fn write(&self, data: &[u8]) -> Result<(), mpsc::SendError<Vec<u8>>> {
        self.input.send(data.to_vec())
    }

    pub fn resize(&self, cols: u16, rows: u16) {
        if let Some(c) = *self.console.lock().unwrap() {
            unsafe { ResizePseudoConsole(c, size(cols, rows)) };
        }
    }

    /// Attend la fin du programme et donne son code de sortie.
    pub fn wait(&self) -> u32 {
        let mut code = 1;
        unsafe {
            WaitForSingleObject(self.process, INFINITE);
            GetExitCodeProcess(self.process, &mut code);
        }
        code
    }

    /// Comme la croix d'une fenêtre PowerShell : Windows prévient le programme, puis l'arrête.
    /// La sortie doit être lue en parallèle.
    pub fn close(&self) {
        let c = self.console.lock().unwrap().take();
        if let Some(c) = c {
            unsafe { ClosePseudoConsole(c) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn guillemets_selon_windows() {
        assert_eq!(quote(r"C:\a b\"), r#""C:\a b\\""#);
        assert_eq!(quote(r#"{"a":"x\"}"#), r#""{\"a\":\"x\\\"}""#);
        assert_eq!(quote("& calc | x"), "\"& calc | x\"");
    }

    #[test]
    fn un_vrai_terminal_lit_ecrit_et_se_ferme() {
        let node = crate::docker::find_exe("node.exe").expect("node");
        let js = "console.log(['tty',process.stdout.isTTY,process.stdout.columns,process.argv[1]].join('-'));process.stdin.on('data',d=>console.log('recu-'+d.toString().trim()+'-'+(process.stdout._refreshSize(),process.stdout.columns)))";
        std::env::set_var("PORTIQUE_ESSAI", "1");
        let (p, mut out) = Pty::spawn(&node, &["-e", js, r#"a "b" \"#], &std::env::temp_dir(), &["PORTIQUE_ESSAI"], 90, 30).unwrap();
        let p = Arc::new(p);
        let seen = Arc::new(Mutex::new(String::new()));
        let s = seen.clone();
        let reader = std::thread::spawn(move || {
            let mut b = [0u8; 4096];
            while let Ok(n @ 1..) = out.read(&mut b) {
                s.lock().unwrap().push_str(&String::from_utf8_lossy(&b[..n]));
            }
        });
        let until = |w: &str| {
            let t = Instant::now();
            while !seen.lock().unwrap().contains(w) {
                assert!(t.elapsed() < Duration::from_secs(20), "absent : {w} dans {:?}", seen.lock().unwrap());
                std::thread::sleep(Duration::from_millis(30));
            }
        };
        until(r#"tty-true-90-a "b" \"#);
        p.write("héé\r".as_bytes()).unwrap();
        until("recu-héé-90");
        p.resize(120, 40);
        p.write(b"fin\r").unwrap();
        until("recu-fin-120");
        p.close();
        p.wait();
        reader.join().unwrap();
        p.close();
        assert!(environment(&["PORTIQUE_ESSAI"]).len() < environment(&[]).len());
    }
}
