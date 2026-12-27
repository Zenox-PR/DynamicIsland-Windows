//! One on-demand thread running the probes, asleep on a condition variable otherwise.
//! One request slot and one result slot: nothing can queue up behind a slow Windows call,
//! and a newer request is never refused (rapid open/close must not lose a battery read).
use super::system_info::{Snapshot, sample};
use island_core::system::Selection;
use std::{
    io,
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub(super) const CHANGED: u32 = WM_APP + 10;

#[derive(Default)]
struct Mail {
    request: Option<(u64, Selection)>,
    result: Option<(u64, Snapshot)>,
    stop: bool,
}
pub(super) struct Worker {
    state: Arc<(Mutex<Mail>, Condvar)>,
    thread: Option<JoinHandle<()>>,
}
impl Worker {
    pub fn new(hwnd: isize) -> io::Result<Self> {
        let state = Arc::new((Mutex::new(Mail::default()), Condvar::new()));
        let shared = state.clone();
        let thread = std::thread::Builder::new()
            .name("island-system".into())
            .spawn(move || {
                let (lock, wake) = &*shared;
                loop {
                    let mut mail = lock.lock().unwrap();
                    while mail.request.is_none() && !mail.stop {
                        mail = wake.wait(mail).unwrap();
                    }
                    if mail.stop {
                        break;
                    }
                    let Some((generation, selection)) = mail.request.take() else {
                        continue;
                    };
                    drop(mail); // never hold the UI thread behind a probe
                    let snapshot = sample(selection);
                    lock.lock().unwrap().result = Some((generation, snapshot));
                    // SAFETY: no pointer payload; the owner joins before destroying the HWND.
                    unsafe {
                        PostMessageW(hwnd as _, CHANGED, 0, 0);
                    }
                }
            })?;
        Ok(Self {
            state,
            thread: Some(thread),
        })
    }
    pub fn request(&self, generation: u64, selection: Selection) {
        let (lock, wake) = &*self.state;
        lock.lock().unwrap().request = Some((generation, selection));
        wake.notify_one();
    }
    pub fn take(&self) -> Option<(u64, Snapshot)> {
        self.state.0.lock().unwrap().result.take()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let (lock, wake) = &*self.state;
        lock.lock().unwrap().stop = true;
        wake.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_the_latest_request_then_joins() {
        let worker = Worker::new(0).unwrap();
        assert!(worker.take().is_none());
        worker.request(
            7,
            Selection {
                memory: true,
                ..Default::default()
            },
        );
        let started = std::time::Instant::now();
        let (generation, snapshot) = loop {
            if let Some(result) = worker.take() {
                break result;
            }
            assert!(started.elapsed().as_secs() < 5, "no probe answer");
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert_eq!(generation, 7);
        assert!(snapshot.memory.is_some() && snapshot.cpu.is_none());
        drop(worker);
    }
}
