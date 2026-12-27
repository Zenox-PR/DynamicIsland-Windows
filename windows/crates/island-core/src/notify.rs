//! Internal alerts only: priorities, bounded queue and lifetimes. No clocks or I/O.
use crate::system::{Battery, Power};

pub const MAX_PENDING: usize = 4;
/// An important alert that could not be shown is kept at most this long.
pub const KEEP_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Priority {
    /// Informative: dropped whenever the island cannot show it right away.
    Low,
    /// Important: waits for the island to be visible and collapsed.
    High,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    TimerDone,
    BatteryLow,
    PowerConnected,
    PowerDisconnected,
    FileAdded,
    Unlocked,
}
impl Kind {
    pub fn priority(self) -> Priority {
        match self {
            Self::TimerDone | Self::BatteryLow => Priority::High,
            Self::PowerConnected | Self::PowerDisconnected | Self::FileAdded | Self::Unlocked => {
                Priority::Low
            }
        }
    }
    pub fn duration_ms(self) -> u64 {
        match self.priority() {
            Priority::High => 8000,
            Priority::Low => 3000,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Alert {
    pub kind: Kind,
    pub title: String,
    pub detail: String,
}

#[derive(Default)]
pub struct Center {
    current: Option<(Alert, u64)>,
    pending: Vec<(Alert, u64)>,
}
impl Center {
    pub fn current(&self) -> Option<&Alert> {
        self.current.as_ref().map(|(alert, _)| alert)
    }
    /// A newer alert of the same kind replaces the older one.
    pub fn push(&mut self, alert: Alert, now_ms: u64) {
        // Plugging and unplugging supersede each other.
        let power = |k| matches!(k, Kind::PowerConnected | Kind::PowerDisconnected);
        let same = |k: Kind| k == alert.kind || (power(k) && power(alert.kind));
        self.pending.retain(|(a, _)| !same(a.kind));
        if self.current.as_ref().is_some_and(|(a, _)| same(a.kind)) {
            self.current = None;
        }
        self.pending.push((alert, now_ms));
        if self.pending.len() > MAX_PENDING {
            let victim = self
                .pending
                .iter()
                .enumerate()
                .min_by_key(|(_, (a, at))| (a.kind.priority(), *at))
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.pending.remove(victim);
        }
    }
    /// Advances the queue. Returns true when what must be displayed changed.
    pub fn poll(&mut self, now_ms: u64, presentable: bool) -> bool {
        let before = self.current.clone().map(|(a, _)| a);
        if self.current.as_ref().is_some_and(|(_, end)| now_ms >= *end) {
            self.current = None;
        }
        self.pending
            .retain(|(_, at)| now_ms.saturating_sub(*at) < KEEP_MS);
        if !presentable {
            if let Some((alert, _)) = self.current.take()
                && alert.kind.priority() == Priority::High
            {
                self.pending.push((alert, now_ms));
            }
            self.pending
                .retain(|(a, _)| a.kind.priority() == Priority::High);
        } else {
            // Highest priority first, oldest first within a priority.
            let best = self
                .pending
                .iter()
                .enumerate()
                .max_by_key(|(_, (a, at))| (a.kind.priority(), std::cmp::Reverse(*at)))
                .map(|(i, (a, _))| (i, a.kind.priority()));
            if let Some((index, priority)) = best
                && self
                    .current
                    .as_ref()
                    .is_none_or(|(a, _)| priority > a.kind.priority())
            {
                let (alert, _) = self.pending.remove(index);
                let end = now_ms.saturating_add(alert.kind.duration_ms());
                self.current = Some((alert, end));
            }
        }
        before != self.current.clone().map(|(a, _)| a)
    }
    /// End of the displayed alert: the only wake this queue ever needs.
    pub fn deadline(&self) -> Option<u64> {
        self.current.as_ref().map(|(_, end)| *end)
    }
    pub fn dismiss(&mut self) {
        self.current = None;
    }
    pub fn clear(&mut self) {
        self.current = None;
        self.pending.clear();
    }
}

/// Alerts deduced from two consecutive power readings; nothing without a previous one.
pub fn power_alert(previous: Option<Power>, current: Power) -> Option<Alert> {
    let previous = previous?;
    let level = |p: Power| match p.battery {
        Battery::Present { percent, .. } => percent,
        _ => None,
    };
    if !matches!(current.battery, Battery::Present { .. }) {
        return None;
    }
    let percent = level(current);
    let detail = percent.map_or(String::new(), |p| format!("{p} %"));
    let alert = |kind, title: &str, detail| {
        Some(Alert {
            kind,
            title: title.into(),
            detail,
        })
    };
    if let (Some(before), Some(now)) = (level(previous), percent)
        && current.ac_online == Some(false)
        && [20, 10].iter().any(|&t| before > t && now <= t)
    {
        return alert(Kind::BatteryLow, "Batterie faible", detail);
    }
    match (previous.ac_online, current.ac_online) {
        (Some(false), Some(true)) => alert(Kind::PowerConnected, "Secteur branché", detail),
        (Some(true), Some(false)) => alert(Kind::PowerDisconnected, "Sur batterie", detail),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn alert(kind: Kind) -> Alert {
        Alert {
            kind,
            title: format!("{kind:?}"),
            detail: String::new(),
        }
    }
    fn power(percent: u8, ac: bool) -> Power {
        Power {
            battery: Battery::Present {
                percent: Some(percent),
                charging: ac,
            },
            ac_online: Some(ac),
        }
    }
    #[test]
    fn priority_preempts_and_hidden_islands_keep_only_important_alerts() {
        let mut c = Center::default();
        c.push(alert(Kind::PowerConnected), 0);
        assert!(c.poll(0, true));
        assert_eq!(c.deadline(), Some(3000));
        c.push(alert(Kind::TimerDone), 100);
        assert!(c.poll(100, true));
        assert_eq!(c.current().unwrap().kind, Kind::TimerDone);
        // Hidden: the timer alert waits, an informative one is discarded.
        c.push(alert(Kind::PowerDisconnected), 200);
        assert!(c.poll(200, false));
        assert!(c.current().is_none() && c.deadline().is_none());
        assert!(c.poll(5000, true));
        assert_eq!(c.current().unwrap().kind, Kind::TimerDone);
        assert!(!c.poll(5001, true));
        assert!(c.poll(5000 + 8000, true));
        assert!(c.current().is_none());
        c.push(alert(Kind::BatteryLow), 0);
        c.poll(KEEP_MS, true);
        assert!(c.current().is_none(), "stale alerts expire");
        for kind in [
            Kind::PowerConnected,
            Kind::PowerDisconnected,
            Kind::PowerConnected,
        ] {
            c.push(alert(kind), 0);
        }
        assert!(c.pending.len() == 1);
        c.clear();
        assert!(!c.poll(1, true));
    }
    #[test]
    fn power_alerts_need_a_real_transition() {
        assert!(power_alert(None, power(5, false)).is_none());
        assert!(power_alert(Some(power(50, true)), power(51, true)).is_none());
        assert_eq!(
            power_alert(Some(power(50, false)), power(50, true))
                .unwrap()
                .kind,
            Kind::PowerConnected
        );
        assert_eq!(
            power_alert(Some(power(80, true)), power(80, false))
                .unwrap()
                .detail,
            "80 %"
        );
        for (before, now) in [(21, 20), (11, 9)] {
            let a = power_alert(Some(power(before, false)), power(now, false)).unwrap();
            assert_eq!(a.kind, Kind::BatteryLow);
        }
        assert!(power_alert(Some(power(20, false)), power(19, false)).is_none());
        let absent = Power {
            battery: Battery::Absent,
            ac_online: Some(true),
        };
        assert!(power_alert(Some(power(50, false)), absent).is_none());
    }
}
