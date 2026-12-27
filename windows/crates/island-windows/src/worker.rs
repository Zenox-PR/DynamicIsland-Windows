//! One on-demand thread with a small bounded queue, asleep whenever there is no work.
//! Results are collected by the UI after a payload-free window message.
use std::{
    collections::VecDeque,
    io,
    sync::{
        Arc, Mutex,
        mpsc::{self, SyncSender},
    },
    thread::JoinHandle,
};
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;

const QUEUE: usize = 4;

pub(super) struct Worker<Q: Send + 'static, R: Send + 'static> {
    tx: Option<SyncSender<Q>>,
    output: Arc<Mutex<VecDeque<R>>>,
    thread: Option<JoinHandle<()>>,
}
impl<Q: Send + 'static, R: Send + 'static> Worker<Q, R> {
    pub fn new(
        name: &str,
        hwnd: isize,
        message: u32,
        mut handle: impl FnMut(Q) -> R + Send + 'static,
    ) -> io::Result<Self> {
        let (tx, rx) = mpsc::sync_channel::<Q>(QUEUE);
        let output = Arc::new(Mutex::new(VecDeque::new()));
        let results = output.clone();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let result = handle(job);
                    // Never dropped: one result per accepted job, and only the UI submits.
                    results.lock().unwrap().push_back(result);
                    // SAFETY: no pointer payload; the owner joins before destroying the HWND.
                    unsafe {
                        PostMessageW(hwnd as _, message, 0, 0);
                    }
                }
            })?;
        Ok(Self {
            tx: Some(tx),
            output,
            thread: Some(thread),
        })
    }
    /// Never blocks the UI: false when the queue is already full.
    pub fn submit(&self, job: Q) -> bool {
        self.tx.as_ref().is_some_and(|tx| tx.try_send(job).is_ok())
    }
    pub fn take(&self) -> Option<R> {
        self.output.lock().unwrap().pop_front()
    }
}
impl<Q: Send + 'static, R: Send + 'static> Drop for Worker<Q, R> {
    fn drop(&mut self) {
        self.tx.take(); // accepted jobs are finished, then the loop ends
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn answers_in_order_then_finishes_accepted_jobs_before_joining() {
        let done = Arc::new(Mutex::new(Vec::new()));
        let seen = done.clone();
        let worker = Worker::new("island-test", 0, 0, move |n: u32| {
            seen.lock().unwrap().push(n);
            n * 2
        })
        .unwrap();
        assert!(worker.submit(1) && worker.submit(2));
        let started = std::time::Instant::now();
        let first = loop {
            if let Some(value) = worker.take() {
                break value;
            }
            assert!(started.elapsed().as_secs() < 5, "no answer");
            std::thread::sleep(std::time::Duration::from_millis(2));
        };
        assert_eq!(first, 2);
        drop(worker);
        assert_eq!(*done.lock().unwrap(), [1, 2]);
    }
}
