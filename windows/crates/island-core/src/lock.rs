//! Lock of the pages that show private content. It hides them on screen: it is not
//! encryption, and it does not protect the files on disk.

/// Time left open after the last verification or the last action on a protected page.
pub const OPEN_FOR_MS: u64 = 2 * 60 * 1000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Lock {
    until: Option<u64>,
}
impl Lock {
    /// Only after a successful verification.
    pub fn open(&mut self, now: u64) {
        self.until = Some(now.saturating_add(OPEN_FOR_MS));
    }
    pub fn is_open(&self, now: u64) -> bool {
        self.until.is_some_and(|until| now < until)
    }
    /// An action keeps an open lock open; it never reopens one.
    pub fn touch(&mut self, now: u64) {
        if self.is_open(now) {
            self.open(now);
        }
    }
    pub fn close(&mut self) {
        self.until = None;
    }
    /// Delay before it closes by itself.
    pub fn remaining(&self, now: u64) -> Option<u64> {
        self.until.map(|until| until.saturating_sub(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closed_by_default_expires_and_is_never_reopened_by_an_action() {
        let mut lock = Lock::default();
        assert!(!lock.is_open(0));
        lock.touch(0);
        assert!(!lock.is_open(0));
        lock.open(1_000);
        assert!(lock.is_open(1_000 + OPEN_FOR_MS - 1));
        assert!(!lock.is_open(1_000 + OPEN_FOR_MS));
        lock.touch(1_000 + OPEN_FOR_MS);
        assert!(!lock.is_open(1_000 + OPEN_FOR_MS));
        lock.open(0);
        lock.touch(OPEN_FOR_MS - 1);
        assert_eq!(lock.remaining(OPEN_FOR_MS - 1), Some(OPEN_FOR_MS));
        lock.close();
        assert!(!lock.is_open(0) && lock.remaining(0).is_none());
    }
}
