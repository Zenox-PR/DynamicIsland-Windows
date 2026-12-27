//! Pictures for the presentation site, drawn by the application's own rasteriser with
//! invented data. Ignored by the normal test run:
//! `ISLAND_SITE_IMAGES=<dir> cargo test --release -p island-windows site_images -- --ignored`
//! then `node site/scripts/images.mjs <dir>`.
use crate::{
    NATIVE_TEST_LOCK, ambient_view, launcher_view, live_view::Live, media_view,
    navigation::ListContent, surface::Surface, surface::Typography,
};
use island_core::{
    media::{Artwork, Capabilities, Playback, Session, Snapshot, Timeline},
    modules::{Modules, Page},
    notify::{Alert, Kind},
    system::{Battery, Memory, Power, Rates, Reading, Readings, Selection},
    timer::{Mode, State, Timer},
};
use island_ui::navigation::{Action, Feedback};
use std::{io::Write, path::Path, sync::Arc};

const SCALE: f64 = 2.0;

/// Premultiplied BGRA with its size; the script turns it into a PNG.
fn export(dir: &Path, name: &str, surface: &mut Surface) {
    let (width, height) = surface.size();
    let mut file = std::fs::File::create(dir.join(format!("{name}.bgra"))).unwrap();
    file.write_all(&width.to_le_bytes()).unwrap();
    file.write_all(&height.to_le_bytes()).unwrap();
    for pixel in surface.raster() {
        file.write_all(&pixel.to_le_bytes()).unwrap();
    }
}

/// An original abstract cover: a sunset made of two gradients and a few discs.
fn cover(night: bool) -> Arc<Artwork> {
    const SIDE: u32 = 600;
    let mix = |a: [f64; 3], b: [f64; 3], t: f64| {
        let t = t.clamp(0.0, 1.0);
        [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
    };
    let disc = |x: f64, y: f64, cx: f64, cy: f64, r: f64| {
        (r - ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() + 0.5).clamp(0.0, 1.0)
    };
    let mut bgra = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for row in 0..SIDE {
        for column in 0..SIDE {
            let (x, y) = (
                f64::from(column) / f64::from(SIDE),
                f64::from(row) / f64::from(SIDE),
            );
            let [sky, middle, deep, glow] = if night {
                [
                    [20.0, 36.0, 78.0],
                    [32.0, 112.0, 150.0],
                    [8.0, 40.0, 66.0],
                    [225.0, 240.0, 255.0],
                ]
            } else {
                [
                    [255.0, 159.0, 107.0],
                    [214.0, 64.0, 159.0],
                    [52.0, 40.0, 150.0],
                    [255.0, 222.0, 160.0],
                ]
            };
            let mut rgb = mix(sky, middle, y * 1.4);
            rgb = mix(rgb, deep, (y - 0.5) * 2.0);
            let px = |n: f64| n * f64::from(SIDE);
            let sun = disc(px(x), px(y), px(0.5), px(0.56), px(0.22));
            rgb = mix(rgb, glow, sun);
            // Three waves cross the lower part of the sun.
            for (index, level) in [0.66, 0.76, 0.87].into_iter().enumerate() {
                let edge = level + 0.025 * (x * 9.0 + index as f64 * 2.0).sin();
                let water = ((y - edge) * f64::from(SIDE)).clamp(0.0, 1.0);
                let depth = 22.0 * index as f64;
                let shade = if night {
                    [14.0, 74.0 - depth, 108.0 - depth]
                } else {
                    [92.0 - depth, 44.0, 140.0 - depth]
                };
                rgb = mix(rgb, shade, water);
            }
            bgra.extend([rgb[2] as u8, rgb[1] as u8, rgb[0] as u8, 255]);
        }
    }
    Arc::new(Artwork {
        width: SIDE,
        height: SIDE,
        bgra,
    })
}

#[test]
#[ignore = "writes the pictures of the presentation site"]
fn site_images() {
    let Some(dir) = std::env::var_os("ISLAND_SITE_IMAGES") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _guard = NATIVE_TEST_LOCK.lock().unwrap();
    let fonts = Typography::new(SCALE).unwrap();
    let art = cover(false);

    let mut media = media_view::View::default();
    media.snapshot = Snapshot {
        sessions: vec![Session {
            id: 1,
            title: "La lumière du matin".into(),
            artist: "Atelier sonore".into(),
            source: "Lecteur de démonstration".into(),
            source_name: "Lecteur de démonstration".into(),
            playback: Playback::Playing,
            capabilities: Capabilities {
                play: true,
                pause: true,
                toggle: true,
                previous: true,
                next: true,
            },
            timeline: Some(Timeline {
                position: 83.0,
                duration: 214.0,
                sampled: std::time::Instant::now(),
                rate: 1.0,
            }),
            artwork: Some(art.clone()),
            ..Default::default()
        }],
        selected: Some(1),
        ..Default::default()
    };
    let player = media.snapshot.sessions[0].clone();
    let launcher = launcher_view::View {
        catalog: Default::default(),
        loaded: true,
        notice: "Raccourcis".into(),
        ..Default::default()
    };
    let mut timer = Timer::default();
    timer.configure(Default::default(), Mode::Pomodoro);
    timer.state = State::Running {
        deadline: 1_122_000,
    };
    let readings = Readings {
        cpu: Reading::Ready(14.0),
        memory: Reading::Ready(Memory {
            total: 16 << 30,
            available: 7 << 30,
        }),
        power: Reading::Ready(Power {
            battery: Battery::Present {
                percent: Some(86),
                charging: true,
            },
            ac_online: Some(true),
        }),
        network: Reading::Ready(Some(Rates {
            down: 4_200_000,
            up: 380_000,
        })),
    };
    let rows = |texts: [&str; 4], clipboard: bool| {
        let mut labels = vec![if clipboard {
            (Action::ClipboardClear, "Vider".to_string(), false)
        } else {
            (Action::FilesAdd, "+ Ajouter".to_string(), false)
        }];
        for (row, text) in (0u8..).zip(texts) {
            if clipboard {
                labels.push((Action::ClipboardCopy(row), text.into(), false));
                labels.push((Action::ClipboardRemove(row), "✕".into(), false));
            } else {
                labels.push((Action::FilesOpen(row), text.into(), false));
                labels.push((Action::FilesReveal(row), "Voir".into(), false));
                labels.push((Action::FilesRemove(row), "✕".into(), false));
            }
        }
        labels
    };
    let clipboard = ListContent {
        header: "Cliquez un texte pour le recopier".into(),
        empty: None,
        locked: false,
        labels: rows(
            [
                "Rendez-vous mardi à 14 h",
                "https://exemple.fr/recette",
                "12 rue des Lilas",
                "Merci, à très vite !",
            ],
            true,
        ),
    };
    let files = ListContent {
        header: "Cliquez pour ouvrir · originaux intacts".into(),
        empty: None,
        locked: false,
        labels: rows(
            [
                "Rapport de synthèse.pdf",
                "Photos de vacances",
                "Budget 2027.xlsx",
                "Affiche.png",
            ],
            false,
        ),
    };
    let locked = ListContent {
        header: "Protégé par Windows Hello".into(),
        empty: Some("Vos fichiers sont masqués."),
        locked: true,
        labels: vec![(Action::Unlock, "Déverrouiller".into(), false)],
    };

    let locked_clipboard = ListContent {
        header: "Protégé par Windows Hello".into(),
        empty: Some("Vos textes copiés sont masqués."),
        locked: true,
        labels: vec![(Action::Unlock, "Déverrouiller".into(), false)],
    };

    let (width, height, radius) = island_ui::dimensions(1.0, SCALE);
    let pages = [
        ("home", Page::Home, None),
        ("media", Page::Media, None),
        ("timer", Page::Timer, None),
        ("launcher", Page::Launcher, None),
        ("system", Page::System, None),
        ("clipboard", Page::Clipboard, Some(&clipboard)),
        ("files", Page::Files, Some(&files)),
        ("locked", Page::Files, Some(&locked)),
        ("locked-clipboard", Page::Clipboard, Some(&locked_clipboard)),
    ];
    for (name, title, night, playing) in [
        ("media-paused", "La lumière du matin", false, false),
        ("media-2", "Les heures bleues", true, true),
        ("media-2-paused", "Les heures bleues", true, false),
    ] {
        let mut session = player.clone();
        session.title = title.into();
        session.artwork = Some(cover(night));
        if !playing {
            session.playback = Playback::Paused;
        }
        let mut view = media_view::View::default();
        view.snapshot = Snapshot {
            sessions: vec![session],
            selected: Some(1),
            ..Default::default()
        };
        let modules = Modules {
            page: Page::Media,
            clipboard_enabled: true,
            ..Default::default()
        };
        let mut surface = Surface::new(width, height).unwrap();
        surface
            .draw_media(radius, SCALE, false, &fonts, &view)
            .unwrap();
        surface
            .draw_navigation(SCALE, &fonts, modules, &Default::default(), &timer)
            .unwrap();
        export(&dir, name, &mut surface);
    }
    for (name, state) in [
        ("timer-ready", State::Ready),
        (
            "timer-paused",
            State::Paused {
                remaining: 1_122_000,
            },
        ),
    ] {
        let mut idle = timer.clone();
        idle.state = state;
        let modules = Modules {
            page: Page::Timer,
            clipboard_enabled: true,
            ..Default::default()
        };
        let mut surface = Surface::new(width, height).unwrap();
        surface
            .draw_timer(radius, SCALE, false, &fonts, &idle, 0)
            .unwrap();
        surface
            .draw_navigation(SCALE, &fonts, modules, &Default::default(), &idle)
            .unwrap();
        export(&dir, name, &mut surface);
    }
    for (name, page, list) in pages {
        let modules = Modules {
            page,
            clipboard_enabled: true,
            ..Default::default()
        };
        let mut surface = Surface::new(width, height).unwrap();
        match page {
            Page::Media => surface.draw_media(radius, SCALE, false, &fonts, &media),
            Page::Timer => surface.draw_timer(radius, SCALE, false, &fonts, &timer, 0),
            Page::System => {
                surface.draw_system(radius, SCALE, false, &fonts, &readings, Selection::ALL)
            }
            _ => surface.draw_shell(radius, SCALE, false, &fonts),
        }
        .unwrap();
        let feedback = Feedback {
            items: match list {
                Some(list) if !list.locked => 4,
                _ => 0,
            },
            locked: list.is_some_and(|list| list.locked),
            ..Default::default()
        };
        surface
            .draw_navigation(SCALE, &fonts, modules, &feedback, &timer)
            .unwrap();
        if page == Page::Launcher {
            surface
                .draw_launcher_content(SCALE, &fonts, &launcher)
                .unwrap();
        }
        if let Some(list) = list {
            surface.draw_list_content(SCALE, &fonts, list).unwrap();
        }
        export(&dir, name, &mut surface);
    }

    let (width, height, radius) = island_ui::dimensions(0.0, SCALE);
    for (name, live) in [
        (
            "compact-media",
            Live::Media {
                title: "La lumière du matin".into(),
                art: Some(art.clone()),
            },
        ),
        (
            "compact-timer",
            Live::Timer {
                label: "Travail",
                time: "18:42".into(),
            },
        ),
        (
            "compact-clock",
            Live::Clock("14:32  ·  dim. 27 déc.".into()),
        ),
    ] {
        let mut surface = Surface::new(width, height).unwrap();
        surface
            .draw_live(radius, SCALE, false, &fonts, &live)
            .unwrap();
        export(&dir, name, &mut surface);
    }

    for (name, kind, title, detail) in [
        (
            "alert-timer",
            Kind::TimerDone,
            "Minuteur terminé",
            "Pause courte",
        ),
        ("alert-battery", Kind::BatteryLow, "Batterie faible", "18 %"),
        ("alert-unlock", Kind::Unlocked, "Déverrouillé", ""),
    ] {
        let alert = Alert {
            kind,
            title: title.into(),
            detail: detail.into(),
        };
        let mut surface =
            Surface::new((300.0 * SCALE) as i32, (32.0 * SCALE).round() as i32).unwrap();
        surface
            .draw_banner(16.0 * SCALE, SCALE, &fonts, Some(&alert), false)
            .unwrap();
        export(&dir, name, &mut surface);
    }

    for (name, lock) in [("ambient", false), ("lock", true)] {
        let mut screen = Surface::new(1600, 900).unwrap();
        screen
            .draw_ambient(
                &ambient_view::Content {
                    title: "La lumière du matin".into(),
                    artist: "Atelier sonore".into(),
                    art: Some(art.clone()),
                    time: "14:32".into(),
                    date: "dim. 27 déc.".into(),
                },
                lock,
            )
            .unwrap();
        export(&dir, name, &mut screen);
    }
}
