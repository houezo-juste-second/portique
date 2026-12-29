//! Lancer un programme sans fenêtre, avec une limite de temps et un arrêt possible.

use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub fn run(cmd: &mut Command, input: Option<Vec<u8>>, limit: Duration, stop: Option<&AtomicBool>) -> Result<Output, String> {
    let mut child = cmd
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(crate::win::NO_WINDOW)
        .spawn()
        .map_err(|e| e.to_string())?;
    if let (Some(b), Some(mut w)) = (input, child.stdin.take()) {
        std::thread::spawn(move || w.write_all(&b));
    }
    let drain = |mut r: Box<dyn Read + Send>| {
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = r.read_to_end(&mut b);
            let _ = tx.send(b);
        });
        rx
    };
    let (out, err) = (drain(Box::new(child.stdout.take().unwrap())), drain(Box::new(child.stderr.take().unwrap())));
    let end = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            // Un enfant oublié peut garder la sortie ouverte : on ne l'attend pas longtemps.
            let get = |r: mpsc::Receiver<Vec<u8>>| r.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
            return Ok(Output { status, stdout: get(out), stderr: get(err) });
        }
        let asked = stop.is_some_and(|s| s.load(Ordering::SeqCst));
        if asked || Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return Err(if asked { "Annulé." } else { "Le programme met trop de temps à répondre." }.into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}
