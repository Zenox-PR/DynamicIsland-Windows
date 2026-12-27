//! Validated system snapshots, differences and collection policy. No clocks, I/O or background activity.
use crate::modules::Modules;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    /// Windows kernel time includes idle time.
    pub kernel: u64,
    pub user: u64,
}
#[derive(Default)]
pub struct CpuMeter(Option<CpuTimes>);
impl CpuMeter {
    pub fn reset(&mut self) {
        self.0 = None;
    }
    pub fn has_reference(&self) -> bool {
        self.0.is_some()
    }
    /// None means warming up, reset, API failure or inconsistent counters, never 0%.
    pub fn sample(&mut self, current: Option<CpuTimes>) -> Option<f64> {
        let previous = std::mem::replace(&mut self.0, current)?;
        let current = current?;
        let idle = current.idle.checked_sub(previous.idle)?;
        let kernel = current.kernel.checked_sub(previous.kernel)?;
        let user = current.user.checked_sub(previous.user)?;
        let total = kernel.checked_add(user)?;
        let busy = total.checked_sub(idle)?;
        (total > 0).then(|| 100.0 * busy as f64 / total as f64)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory {
    pub total: u64,
    pub available: u64,
}
impl Memory {
    pub fn new(total: u64, available: u64) -> Option<Self> {
        (total > 0 && available <= total).then_some(Self { total, available })
    }
    pub fn used_percent(self) -> f64 {
        100.0 * (self.total - self.available) as f64 / self.total as f64
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Battery {
    #[default]
    Unknown,
    Absent,
    Present {
        percent: Option<u8>,
        charging: bool,
    },
}
impl Battery {
    pub fn from_flags(flags: u8, percent: u8) -> Self {
        if flags == 255 {
            Self::Unknown
        } else if flags & 128 != 0 {
            Self::Absent
        } else {
            Self::Present {
                percent: (percent <= 100).then_some(percent),
                charging: flags & 8 != 0,
            }
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    pub cpu: bool,
    pub memory: bool,
    pub battery: bool,
    pub network: bool,
}
impl Selection {
    pub const ALL: Self = Self {
        cpu: true,
        memory: true,
        battery: true,
        network: true,
    };
    pub fn any(self) -> bool {
        self.periodic() || self.battery
    }
    /// Battery alone is read once, then on power events: it never needs a cadence.
    pub fn periodic(self) -> bool {
        self.cpu || self.memory || self.network
    }
}
/// User-selected indicators: all visible until the user turns one off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Indicators(pub Selection);
impl Default for Indicators {
    fn default() -> Self {
        Self(Selection::ALL)
    }
}

/// The only panel facts that may authorize a collection.
#[derive(Clone, Copy, Debug)]
pub struct Panel {
    pub hidden: bool,
    pub expanded: bool,
    pub animating: bool,
}
impl Panel {
    pub fn ready(self) -> bool {
        !self.hidden && self.expanded && !self.animating
    }
}
/// `None` means no probe, timer or wake is allowed.
pub fn demand(modules: &Modules, indicators: Indicators, panel: Panel) -> Option<Selection> {
    (modules.system_visible() && panel.ready() && indicators.0.any()).then_some(indicators.0)
}

/// Cumulative byte counters of one network adapter, identified by its stable local ID.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    pub id: u64,
    pub received: u64,
    pub sent: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    /// Bytes per second.
    pub down: u64,
    pub up: u64,
}
#[derive(Default)]
pub struct NetworkMeter(Option<(u64, Vec<Link>)>);
impl NetworkMeter {
    pub fn reset(&mut self) {
        self.0 = None;
    }
    /// Sums per-adapter differences. A new, vanished or reset adapter is skipped for one
    /// interval, so a change of network card never appears as a burst of traffic.
    pub fn sample(&mut self, now_ms: u64, current: Option<&[Link]>) -> Reading<Option<Rates>> {
        let previous = std::mem::replace(&mut self.0, current.map(|c| (now_ms, c.to_vec())));
        let Some(current) = current else {
            return Reading::Unavailable;
        };
        if current.is_empty() {
            return Reading::Ready(None);
        }
        let Some((then, old)) = previous else {
            return Reading::Pending;
        };
        let Some(elapsed) = now_ms.checked_sub(then).filter(|ms| *ms > 0) else {
            return Reading::Pending;
        };
        let mut total: Option<(u64, u64)> = None;
        for link in current {
            if let Some(before) = old.iter().find(|l| l.id == link.id)
                && let Some(down) = link.received.checked_sub(before.received)
                && let Some(up) = link.sent.checked_sub(before.sent)
            {
                let (a, b) = total.unwrap_or_default();
                total = Some((a.saturating_add(down), b.saturating_add(up)));
            }
        }
        let rate = |bytes: u64| (u128::from(bytes) * 1000 / u128::from(elapsed)) as u64;
        total.map_or(Reading::Pending, |(down, up)| {
            Reading::Ready(Some(Rates {
                down: rate(down),
                up: rate(up),
            }))
        })
    }
}

/// Raw result of one probe pass. Absent values are failures only when requested.
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub requested: Selection,
    /// Monotonic milliseconds, taken with the counters.
    pub at_ms: u64,
    pub cpu: Option<CpuTimes>,
    pub memory: Option<Memory>,
    pub battery: Option<Battery>,
    pub ac_online: Option<bool>,
    /// Physical adapters that are up; empty when offline.
    pub network: Option<Vec<Link>>,
    /// Multi-group systems are not represented as whole-machine CPU by GetSystemTimes.
    pub cpu_scope_unsupported: bool,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Reading<T> {
    /// Not measured yet, or warming up: never shown as zero.
    #[default]
    Pending,
    Unavailable,
    Ready(T),
}
impl<T> Reading<T> {
    fn from_option(value: Option<T>) -> Self {
        value.map_or(Self::Unavailable, Self::Ready)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Power {
    pub battery: Battery,
    pub ac_online: Option<bool>,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Readings {
    pub cpu: Reading<f64>,
    pub memory: Reading<Memory>,
    pub power: Reading<Power>,
    /// `Ready(None)` means that no physical adapter is up.
    pub network: Reading<Option<Rates>>,
}
/// Keeps the references needed by the rate indicators for one continuous visible period.
#[derive(Default)]
pub struct Monitor {
    cpu: CpuMeter,
    network: NetworkMeter,
    pub readings: Readings,
}
impl Monitor {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// Only requested indicators change: a battery reading survives periodic passes.
    pub fn apply(&mut self, sample: &Sample) {
        if sample.requested.cpu {
            let warming = !self.cpu.has_reference();
            self.readings.cpu = match self.cpu.sample(sample.cpu) {
                Some(value) => Reading::Ready(value),
                None if sample.cpu.is_some() && warming => Reading::Pending,
                None => Reading::Unavailable,
            };
        }
        if sample.requested.memory {
            self.readings.memory = Reading::from_option(sample.memory);
        }
        if sample.requested.battery {
            self.readings.power = Reading::from_option(sample.battery.map(|battery| Power {
                battery,
                ac_online: sample.ac_online,
            }));
        }
        if sample.requested.network {
            self.readings.network = self.network.sample(sample.at_ms, sample.network.as_deref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn times(idle: u64, kernel: u64, user: u64) -> Option<CpuTimes> {
        Some(CpuTimes { idle, kernel, user })
    }
    #[test]
    fn cpu_includes_idle_and_uses_differences() {
        let mut m = CpuMeter::default();
        assert_eq!(m.sample(times(80, 100, 100)), None);
        assert_eq!(m.sample(times(160, 200, 200)), Some(60.0));
        m.reset();
        assert_eq!(m.sample(times(160, 200, 200)), None);
        assert_eq!(m.sample(times(160, 200, 200)), None);
    }
    #[test]
    fn invalid_or_missing_cpu_never_fabricates_zero() {
        let mut m = CpuMeter::default();
        m.sample(times(0, 100, 100));
        assert_eq!(m.sample(times(1, 0, 0)), None);
        assert_eq!(m.sample(None), None);
        assert_eq!(m.sample(times(0, 0, 0)), None);
        assert_eq!(m.sample(times(10, 1, 1)), None);
        m.reset();
        m.sample(times(0, 0, 0));
        assert_eq!(m.sample(times(0, u64::MAX, 1)), None);
    }
    #[test]
    fn memory_and_battery_unknown_states_are_explicit() {
        assert_eq!(Memory::new(100, 25).unwrap().used_percent(), 75.0);
        assert!(Memory::new(0, 0).is_none());
        assert!(Memory::new(100, 101).is_none());
        assert_eq!(Battery::from_flags(255, 255), Battery::Unknown);
        assert_eq!(Battery::from_flags(128, 100), Battery::Absent);
        assert_eq!(
            Battery::from_flags(8, 255),
            Battery::Present {
                percent: None,
                charging: true
            }
        );
        assert!(!Selection::default().any());
    }
    fn link(id: u64, received: u64, sent: u64) -> Link {
        Link { id, received, sent }
    }
    #[test]
    fn network_uses_elapsed_time_and_never_counts_a_new_or_reset_adapter() {
        let mut m = NetworkMeter::default();
        assert_eq!(m.sample(1000, Some(&[link(1, 100, 10)])), Reading::Pending);
        assert_eq!(
            m.sample(
                3000,
                Some(&[link(1, 4100, 1010), link(2, 1 << 40, 1 << 40)])
            ),
            Reading::Ready(Some(Rates {
                down: 2000,
                up: 500
            }))
        );
        // Adapter 1 removed, adapter 2 counters restarted: nothing trustworthy this interval.
        assert_eq!(m.sample(5000, Some(&[link(2, 0, 0)])), Reading::Pending);
        assert_eq!(m.sample(5000, Some(&[link(2, 50, 50)])), Reading::Pending);
        assert_eq!(m.sample(6000, Some(&[])), Reading::Ready(None));
        assert_eq!(m.sample(7000, Some(&[link(2, 90, 90)])), Reading::Pending);
        assert_eq!(m.sample(8000, None), Reading::Unavailable);
        assert_eq!(m.sample(9000, Some(&[link(2, 99, 99)])), Reading::Pending);
        m.reset();
        assert_eq!(m.sample(9500, Some(&[link(2, 100, 100)])), Reading::Pending);
    }
    #[test]
    fn demand_requires_every_visibility_condition() {
        use crate::modules::{ModuleId, Page};
        let mut modules = Modules {
            page: Page::System,
            ..Default::default()
        };
        let shown = Panel {
            hidden: false,
            expanded: true,
            animating: false,
        };
        let all = Indicators::default();
        assert_eq!(demand(&modules, all, shown), Some(Selection::ALL));
        for panel in [
            // Manual hide and fullscreen both arrive as `hidden`.
            Panel {
                hidden: true,
                ..shown
            },
            Panel {
                expanded: false,
                ..shown
            },
            Panel {
                animating: true,
                ..shown
            },
        ] {
            assert_eq!(demand(&modules, all, panel), None);
        }
        assert_eq!(
            demand(&modules, Indicators(Selection::default()), shown),
            None
        );
        for page in [Page::Home, Page::Media, Page::Timer, Page::Launcher] {
            modules.page = page;
            assert_eq!(demand(&modules, all, shown), None);
        }
        modules.page = Page::System;
        modules.set_enabled(ModuleId::System, false);
        assert_eq!(demand(&modules, all, shown), None);
    }
    #[test]
    fn monitor_keeps_unrequested_values_and_reset_restarts_warmup() {
        let mut monitor = Monitor::default();
        let mut sample = Sample {
            requested: Selection::ALL,
            at_ms: 1000,
            cpu: times(80, 100, 100),
            memory: Memory::new(100, 25),
            battery: Some(Battery::Absent),
            ac_online: Some(true),
            network: Some(vec![link(1, 0, 0)]),
            cpu_scope_unsupported: false,
        };
        monitor.apply(&sample);
        assert_eq!(monitor.readings.cpu, Reading::Pending);
        assert_eq!(monitor.readings.network, Reading::Pending);
        sample.requested.battery = false;
        sample.battery = None;
        sample.at_ms = 3000;
        sample.cpu = times(160, 200, 200);
        monitor.apply(&sample);
        assert_eq!(monitor.readings.cpu, Reading::Ready(60.0));
        assert!(matches!(monitor.readings.power, Reading::Ready(_)));
        sample.cpu = None;
        sample.memory = None;
        monitor.apply(&sample);
        assert_eq!(monitor.readings.cpu, Reading::Unavailable);
        assert_eq!(monitor.readings.memory, Reading::Unavailable);
        monitor.reset();
        assert_eq!(monitor.readings, Readings::default());
        sample.cpu = times(170, 300, 300);
        monitor.apply(&sample);
        assert_eq!(monitor.readings.cpu, Reading::Pending);
    }
}
