//! Reads short replies aloud with the Windows speech engine (SAPI), on one COM thread that
//! owns the voice. A Chinese voice is asked for first; machines without one use the default.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

enum Cmd {
    Speak(String),
    Stop,
}

static TX: OnceLock<Mutex<Option<Sender<Cmd>>>> = OnceLock::new();
static SPEAKING: AtomicBool = AtomicBool::new(false);

/// True while a reply is being read out; the wake-word listener stays deaf meanwhile so the
/// speaker cannot wake it.
pub fn is_speaking() -> bool {
    SPEAKING.load(Ordering::Relaxed)
}

pub fn speak(text: &str) {
    let text = text.trim();
    if !text.is_empty() {
        send(Cmd::Speak(text.to_string()));
    }
}

pub fn stop() {
    send(Cmd::Stop);
}

fn send(cmd: Cmd) {
    let mut slot = TX.get_or_init(|| Mutex::new(None)).lock().unwrap();
    // A speech thread that died (no COM, no voice) is started again on the next request.
    let cmd = match slot.as_ref() {
        Some(tx) => match tx.send(cmd) {
            Ok(()) => return,
            Err(e) => e.0,
        },
        None => cmd,
    };
    let (tx, rx) = channel::<Cmd>();
    let _ = tx.send(cmd);
    *slot = Some(tx);
    std::thread::spawn(move || run(rx));
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(windows)]
fn run(rx: std::sync::mpsc::Receiver<Cmd>) {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::Media::Speech::{ISpVoice, SpVoice, SPF_ASYNC, SPF_IS_XML, SPF_PURGEBEFORESPEAK};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::Win32::System::Threading::WaitForSingleObject;

    let voice: ISpVoice = unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        match CoCreateInstance(&SpVoice, None, CLSCTX_ALL) {
            Ok(v) => v,
            Err(_) => return,
        }
    };
    let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0) as u32;
    loop {
        let cmd = match rx.recv_timeout(Duration::from_millis(120)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => return,
        };
        unsafe {
            match cmd {
                Some(Cmd::Speak(text)) => {
                    let xml = format!("<voice required=\"Language=804\">{}</voice>", xml_escape(&text));
                    let ok = voice.Speak(&HSTRING::from(xml), flags | SPF_IS_XML.0 as u32, None).is_ok()
                        || voice.Speak(&HSTRING::from(text.as_str()), flags, None).is_ok();
                    SPEAKING.store(ok, Ordering::Relaxed);
                }
                Some(Cmd::Stop) => {
                    let _ = voice.Speak(&HSTRING::new(), flags, None);
                    SPEAKING.store(false, Ordering::Relaxed);
                }
                None => {}
            }
            if SPEAKING.load(Ordering::Relaxed) && WaitForSingleObject(voice.SpeakCompleteEvent(), 0) == WAIT_OBJECT_0 {
                SPEAKING.store(false, Ordering::Relaxed);
            }
        }
    }
}

#[cfg(not(windows))]
fn run(_rx: std::sync::mpsc::Receiver<Cmd>) {}

#[cfg(test)]
mod tests {
    /// Speaks one short line through SAPI: `cargo test speaks_aloud -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn speaks_aloud() {
        super::speak("测试朗读");
        let t = std::time::Instant::now();
        let mut started = None;
        while t.elapsed() < std::time::Duration::from_secs(8) {
            if super::is_speaking() && started.is_none() {
                started = Some(t.elapsed());
            }
            if started.is_some() && !super::is_speaking() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        println!("started {:?}, finished at {:?}, speaking now {}", started, t.elapsed(), super::is_speaking());
        assert!(started.is_some() && !super::is_speaking());
    }

    #[test]
    fn escapes_xml() {
        assert_eq!(super::xml_escape("a<b>&c"), "a&lt;b&gt;&amp;c");
    }
}
