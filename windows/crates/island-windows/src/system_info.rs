//! One-shot native probes, intended for an on-demand worker. No timer or polling here.
use island_core::system::{Battery, CpuTimes, Link, Memory, Selection};
use windows_sys::Win32::{
    Foundation::{FILETIME, NO_ERROR},
    NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
    System::{Power::*, SystemInformation::*, Threading::*},
};

pub use island_core::system::Sample as Snapshot;

const SOFTWARE_LOOPBACK: u32 = 24;
const TUNNEL: u32 = 131;

/// Physical adapters that are up. VPN and virtual adapters are excluded because their
/// traffic is already counted on the physical card: adding them would count it twice.
/// Only byte counters and the local interface ID are read; no address, name or content.
fn links() -> Option<Vec<Link>> {
    struct Table(*mut MIB_IF_TABLE2);
    impl Drop for Table {
        fn drop(&mut self) {
            // SAFETY: allocated by GetIfTable2, freed exactly once.
            unsafe { FreeMibTable(self.0.cast()) }
        }
    }
    let mut raw = std::ptr::null_mut();
    // SAFETY: on success Windows returns an owned table holding NumEntries contiguous rows.
    // Rows are only borrowed while the owner is alive; unions are read as their integer view.
    unsafe {
        if GetIfTable2(&mut raw) != NO_ERROR || raw.is_null() {
            return None;
        }
        let table = Table(raw);
        let rows = std::slice::from_raw_parts(
            std::ptr::addr_of!((*table.0).Table).cast::<MIB_IF_ROW2>(),
            (*table.0).NumEntries as usize,
        );
        Some(
            rows.iter()
                .filter(|row| {
                    // Bit 0: HardwareInterface. Bit 1: FilterInterface (netioapi.h).
                    row.InterfaceAndOperStatusFlags._bitfield & 0b11 == 0b01
                        && row.OperStatus == IfOperStatusUp
                        && !matches!(row.Type, SOFTWARE_LOOPBACK | TUNNEL)
                })
                .map(|row| Link {
                    id: row.InterfaceLuid.Value,
                    received: row.InOctets,
                    sent: row.OutOctets,
                })
                .collect(),
        )
    }
}
pub fn sample(selection: Selection) -> Snapshot {
    let mut result = Snapshot {
        requested: selection,
        // SAFETY: parameterless monotonic system counter.
        at_ms: unsafe { GetTickCount64() },
        network: if selection.network { links() } else { None },
        ..Default::default()
    };
    // SAFETY: stack output structures are initialized and live across each synchronous call.
    // No retained pointers, subscriptions, acquired handles or system mutations.
    unsafe {
        if selection.cpu {
            let groups = GetActiveProcessorGroupCount();
            result.cpu_scope_unsupported = groups > 1;
            if groups == 1 {
                let mut idle = FILETIME::default();
                let mut kernel = FILETIME::default();
                let mut user = FILETIME::default();
                if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
                    let ticks = |v: FILETIME| {
                        (u64::from(v.dwHighDateTime) << 32) | u64::from(v.dwLowDateTime)
                    };
                    result.cpu = Some(CpuTimes {
                        idle: ticks(idle),
                        kernel: ticks(kernel),
                        user: ticks(user),
                    });
                }
            }
        }
        if selection.memory {
            let mut memory = MEMORYSTATUSEX {
                dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
                ..Default::default()
            };
            if GlobalMemoryStatusEx(&mut memory) != 0 {
                result.memory = Memory::new(memory.ullTotalPhys, memory.ullAvailPhys);
            }
        }
        if selection.battery {
            let mut power = SYSTEM_POWER_STATUS::default();
            if GetSystemPowerStatus(&mut power) != 0 {
                result.battery = Some(Battery::from_flags(
                    power.BatteryFlag,
                    power.BatteryLifePercent,
                ));
                result.ac_online = match power.ACLineStatus {
                    0 => Some(false),
                    1 => Some(true),
                    _ => None,
                };
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disabled_probes_return_no_data() {
        let s = sample(Selection::default());
        assert!(s.cpu.is_none() && s.memory.is_none() && s.battery.is_none());
        assert!(s.network.is_none() && s.ac_online.is_none() && !s.cpu_scope_unsupported);
    }
    #[test]
    fn selected_native_probes_are_independent_and_bounded() {
        let s = sample(Selection {
            memory: true,
            ..Default::default()
        });
        let memory = s.memory.expect("GlobalMemoryStatusEx unavailable");
        assert!(memory.used_percent() >= 0.0 && memory.used_percent() <= 100.0);
        assert!(s.cpu.is_none() && s.battery.is_none());
        let s = sample(Selection {
            cpu: true,
            battery: true,
            ..Default::default()
        });
        assert!(s.cpu.is_some() || s.cpu_scope_unsupported);
        assert!(s.memory.is_none());
        assert!(s.battery.is_some() && s.network.is_none());
        let s = sample(Selection {
            network: true,
            ..Default::default()
        });
        // An offline machine legitimately returns an empty list, never an absent one.
        let links = s.network.expect("GetIfTable2 unavailable");
        assert!(s.cpu.is_none() && s.memory.is_none());
        let mut ids: Vec<_> = links.iter().map(|l| l.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), links.len());
    }
}
