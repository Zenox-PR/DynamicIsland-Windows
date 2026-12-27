//! The two independent reasons to hide the window.
#[derive(Default, Debug)]
pub struct Visibility {
    pub manual: bool,
    pub fullscreen: bool,
}

impl Visibility {
    pub fn hidden(&self) -> bool {
        self.manual || self.fullscreen
    }

    pub fn restore_normal(&mut self) {
        self.manual = false;
        // Fullscreen is controlled only by the environment, never by a restore action.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_restore_action_never_shows_over_fullscreen() {
        let mut v = Visibility {
            manual: true,
            fullscreen: true,
        };
        v.fullscreen = false;
        assert!(v.hidden());
        v.fullscreen = true;
        v.restore_normal();
        assert!(v.hidden());
        v.fullscreen = false;
        assert!(!v.hidden());
    }
}
