//! System page layout, French formatting and gauges. No operating system dependencies.
use crate::{TextRect, navigation::text_rect, theme};
use island_core::system::{Battery, Power, Rates, Reading, Readings, Selection};

pub struct Row {
    pub label: &'static str,
    pub value: String,
    /// Filled fraction, only for indicators that have a meaningful bound.
    pub gauge: Option<f64>,
    pub enabled: bool,
}

const TOP: f64 = 42.0;
const PITCH: f64 = 24.0;

fn top(row: usize) -> f64 {
    TOP + row as f64 * PITCH
}
pub fn label_rect(row: usize, scale: f64) -> TextRect {
    text_rect([24.0, top(row), 104.0, top(row) + 20.0], scale)
}
/// Without a gauge the value may use its room too (network rates, disabled rows).
pub fn value_rect(row: usize, gauge: bool, scale: f64) -> TextRect {
    let left = if gauge { 236.0 } else { 108.0 };
    text_rect([left, top(row), 362.0, top(row) + 20.0], scale)
}
pub fn footer_rect(scale: f64) -> TextRect {
    text_rect([24.0, 141.0, 256.0, 160.0], scale)
}

pub fn percent(value: f64) -> String {
    format!("{} %", value.clamp(0.0, 100.0).round() as u32)
}
/// Binary units, labelled like the French Windows task manager.
pub fn gigabytes(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / (1u64 << 30) as f64).replace('.', ",")
}
pub fn rate(bytes_per_second: u64) -> String {
    let kilo = bytes_per_second as f64 / 1024.0;
    if kilo < 999.5 {
        format!("{} Ko/s", kilo.round() as u64)
    } else {
        format!("{:.1} Mo/s", kilo / 1024.0).replace('.', ",")
    }
}

fn state<T>(
    reading: Reading<T>,
    ready: impl FnOnce(T) -> (String, Option<f64>),
) -> (String, Option<f64>) {
    match reading {
        Reading::Pending => ("Mesure…".into(), None),
        Reading::Unavailable => ("Indisponible".into(), None),
        Reading::Ready(value) => ready(value),
    }
}
fn power(value: Power) -> (String, Option<f64>) {
    match value.battery {
        Battery::Unknown => ("État inconnu".into(), None),
        Battery::Absent => ("Aucune batterie".into(), None),
        Battery::Present {
            percent: None,
            charging,
        } => (
            if charging {
                "En charge · niveau inconnu"
            } else {
                "Niveau inconnu"
            }
            .into(),
            None,
        ),
        Battery::Present {
            percent: Some(level),
            charging,
        } => {
            let source = match (charging, value.ac_online) {
                (true, _) => " · en charge",
                (false, Some(true)) => " · secteur",
                (false, Some(false)) => " · batterie",
                (false, None) => "",
            };
            (format!("{level} %{source}"), Some(f64::from(level) / 100.0))
        }
    }
}
fn network(value: Option<Rates>) -> (String, Option<f64>) {
    let text = match value {
        Some(r) => format!("↓ {}     ↑ {}", rate(r.down), rate(r.up)),
        None => "Aucune carte active".into(),
    };
    (text, None)
}

pub fn rows(readings: &Readings, shown: Selection) -> [Row; 4] {
    let row = |label, enabled: bool, content: (String, Option<f64>)| {
        let (value, gauge) = if enabled {
            content
        } else {
            ("Désactivé".into(), None)
        };
        Row {
            label,
            value,
            gauge,
            enabled,
        }
    };
    [
        row(
            "Processeur",
            shown.cpu,
            state(readings.cpu, |v| (percent(v), Some(v / 100.0))),
        ),
        row(
            "Mémoire",
            shown.memory,
            state(readings.memory, |m| {
                (
                    format!(
                        "{} · {}/{} Go",
                        percent(m.used_percent()),
                        gigabytes(m.total - m.available),
                        gigabytes(m.total)
                    ),
                    Some(m.used_percent() / 100.0),
                )
            }),
        ),
        row("Batterie", shown.battery, state(readings.power, power)),
        row("Réseau", shown.network, state(readings.network, network)),
    ]
}

pub fn footer(shown: Selection) -> &'static str {
    if !shown.any() {
        "Toutes les mesures sont désactivées."
    } else if shown.periodic() {
        "Actualisé toutes les 2 secondes."
    } else {
        "Batterie mise à jour par Windows."
    }
}

pub fn paint(pixels: &mut [u32], size: (i32, i32), scale: f64, rows: &[Row; 4]) {
    for (index, row) in rows.iter().enumerate() {
        let Some(fill) = row.gauge else {
            continue;
        };
        let y = top(index) + 8.0;
        let bar = |right: f64| [110.0, y, right, y + 4.0].map(|n| n * scale);
        theme::rounded(pixels, size, bar(224.0), 2.0 * scale, theme::HOVER);
        let fill = fill.clamp(0.0, 1.0);
        if fill > 0.0 {
            theme::rounded(
                pixels,
                size,
                bar(110.0 + 114.0 * fill),
                2.0 * scale,
                theme::accent(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use island_core::system::Memory;
    #[test]
    fn unknown_and_disabled_values_are_never_shown_as_zero() {
        let pending = rows(&Readings::default(), Selection::ALL);
        assert!(
            pending
                .iter()
                .all(|r| r.value == "Mesure…" && r.gauge.is_none())
        );
        let unavailable = Readings {
            cpu: Reading::Unavailable,
            memory: Reading::Unavailable,
            power: Reading::Unavailable,
            network: Reading::Unavailable,
        };
        assert!(
            rows(&unavailable, Selection::ALL)
                .iter()
                .all(|r| r.value == "Indisponible")
        );
        assert!(
            rows(&unavailable, Selection::default())
                .iter()
                .all(|r| r.value == "Désactivé" && !r.enabled)
        );
    }
    #[test]
    fn values_use_french_units_and_stay_bounded() {
        let gib = 1u64 << 30;
        let readings = Readings {
            cpu: Reading::Ready(23.4),
            memory: Reading::Ready(Memory {
                total: 16 * gib,
                available: 6 * gib,
            }),
            power: Reading::Ready(Power {
                battery: Battery::Present {
                    percent: Some(84),
                    charging: true,
                },
                ac_online: Some(true),
            }),
            network: Reading::Ready(Some(Rates {
                down: 1_300_000,
                up: 86_016,
            })),
        };
        let shown = rows(&readings, Selection::ALL);
        assert_eq!(shown[0].value, "23 %");
        assert_eq!(shown[1].value, "63 % · 10,0/16,0 Go");
        assert_eq!(shown[2].value, "84 % · en charge");
        assert_eq!(shown[3].value, "↓ 1,2 Mo/s     ↑ 84 Ko/s");
        assert_eq!(rate(0), "0 Ko/s");
        assert_eq!(rate(1_023_999), "1,0 Mo/s");
        assert_eq!(network(None).0, "Aucune carte active");
    }
    #[test]
    fn rows_and_footer_stay_inside_the_panel_at_every_scale() {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let (w, h, r) = crate::dimensions(1.0, scale);
            let mut rects = vec![footer_rect(scale)];
            for row in 0..4 {
                rects.push(label_rect(row, scale));
                rects.push(value_rect(row, true, scale));
                rects.push(value_rect(row, false, scale));
            }
            for rect in rects {
                for x in [rect.left, rect.right - 1] {
                    for y in [rect.top, rect.bottom - 1] {
                        let d = island_core::distance(
                            x as f64 + 0.5,
                            y as f64 + 0.5,
                            w as f64,
                            h as f64,
                            r,
                        );
                        assert!(d < -1.0, "{scale}: {x},{y}");
                    }
                }
            }
        }
    }
}
