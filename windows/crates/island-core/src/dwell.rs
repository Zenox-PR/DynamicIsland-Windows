//! Opening a closed island that lets clicks through: the pointer has to rest on it. A
//! press or a wheel turn there was meant for the window behind, so nothing opens until
//! the pointer has left.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    Away,
    Resting([i32; 2]),
    Spent,
}

/// What to do with the one-shot delay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Timer {
    Start,
    Stop,
    Keep,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Dwell(State);

impl Dwell {
    /// One report of the mouse; `slack` is the movement still counted as resting.
    pub fn pointer(&mut self, inside: bool, at: [i32; 2], pressed: bool, slack: i32) -> Timer {
        let (state, timer) = match self.0 {
            State::Away if !inside => (State::Away, Timer::Keep),
            _ if !inside => (State::Away, Timer::Stop),
            _ if pressed => (State::Spent, Timer::Stop),
            State::Spent => (State::Spent, Timer::Keep),
            State::Resting(from)
                if (from[0] - at[0]).abs() <= slack && (from[1] - at[1]).abs() <= slack =>
            {
                (State::Resting(from), Timer::Keep)
            }
            _ => (State::Resting(at), Timer::Start),
        };
        self.0 = state;
        timer
    }
    /// The delay elapsed: true once per visit.
    pub fn fire(&mut self) -> bool {
        let due = matches!(self.0, State::Resting(_));
        if due {
            self.0 = State::Spent;
        }
        due
    }
    /// The panel just closed: under the pointer, it waits for the pointer to leave.
    pub fn collapsed(&mut self, under_pointer: bool) {
        self.0 = if under_pointer {
            State::Spent
        } else {
            State::Away
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_resting_pointer_opens_and_only_once() {
        let mut dwell = Dwell::default();
        assert_eq!(dwell.pointer(false, [0, 0], false, 4), Timer::Keep);
        assert!(!dwell.fire());
        assert_eq!(dwell.pointer(true, [100, 10], false, 4), Timer::Start);
        // A trembling hand still rests; a real movement starts the delay again.
        assert_eq!(dwell.pointer(true, [103, 12], false, 4), Timer::Keep);
        assert_eq!(dwell.pointer(true, [110, 12], false, 4), Timer::Start);
        assert!(dwell.fire());
        assert!(!dwell.fire());
        assert_eq!(dwell.pointer(true, [150, 12], false, 4), Timer::Keep);
    }

    #[test]
    fn a_click_behind_keeps_it_closed_until_the_pointer_leaves() {
        let mut dwell = Dwell::default();
        dwell.pointer(true, [100, 10], false, 4);
        assert_eq!(dwell.pointer(true, [100, 10], true, 4), Timer::Stop);
        assert!(!dwell.fire());
        assert_eq!(dwell.pointer(true, [130, 10], false, 4), Timer::Keep);
        assert!(!dwell.fire());
        assert_eq!(dwell.pointer(false, [100, 90], false, 4), Timer::Stop);
        assert_eq!(dwell.pointer(true, [100, 10], false, 4), Timer::Start);
        assert!(dwell.fire());
        dwell.collapsed(true);
        assert_eq!(dwell.pointer(true, [160, 10], false, 4), Timer::Keep);
        dwell.collapsed(false);
        assert_eq!(dwell.pointer(true, [160, 10], false, 4), Timer::Start);
    }
}
