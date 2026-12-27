use std::{io, mem::size_of, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*};

/// Unavailable list entries and controls: readable, clearly weaker than the rest.
const DIMMED: u32 = 0x6b6e76;

/// Semibold text for names and page titles.
const STRONG: usize = 4;
/// Windows icon font, then its smaller size for buttons.
const ICON: usize = 5;
const SMALL_ICON: usize = 6;

/// Cached per DPI, independent of the DIB resized during an animation.
pub struct Typography {
    pub scale: f64,
    fonts: [HFONT; 7],
    text: [Vec<u16>; 4],
}
impl Typography {
    pub fn new(scale: f64) -> io::Result<Self> {
        let mut cache = Self {
            scale,
            fonts: [null_mut(); 7],
            text: island_ui::LABELS.map(|s| s.encode_utf16().collect()),
        };
        // SAFETY: created fonts are owned by this cache, never retained selected in a DC.
        unsafe {
            // Windows 11 faces. GDI substitutes the closest font where one is missing.
            let text = windows_sys::w!("Segoe UI Variable Text");
            let display = windows_sys::w!("Segoe UI Variable Display");
            let icons = windows_sys::w!("Segoe Fluent Icons");
            let [large, body, small, caption] = island_ui::FONT_SIZES;
            for (index, (size, weight, face)) in [
                (large, 600, display),
                (body, 400, text),
                (small, 400, text),
                (caption, 400, text),
                (12.5, 600, text),
                (15.0, 400, icons),
                (11.0, 400, icons),
            ]
            .into_iter()
            .enumerate()
            {
                cache.fonts[index] = CreateFontW(
                    -(size * scale).round() as i32,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    0,
                    0,
                    DEFAULT_CHARSET as u32,
                    0,
                    0,
                    ANTIALIASED_QUALITY as u32,
                    0,
                    face,
                );
                if cache.fonts[index].is_null() {
                    return Err(io::Error::last_os_error());
                }
            }
        }
        Ok(cache)
    }
}
impl Drop for Typography {
    fn drop(&mut self) {
        // SAFETY: all draws restore the original font before returning; cache owns these.
        unsafe {
            for font in self.fonts {
                if !font.is_null() {
                    DeleteObject(font);
                }
            }
        }
    }
}

/// Owns a memory DC and its selected DIB. Not Send: used only by the UI thread.
pub struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    pixels: *mut u32,
    width: i32,
    height: i32,
}

impl Surface {
    pub fn new(width: i32, height: i32) -> io::Result<Self> {
        // SAFETY: all pointers refer to initialized structures; ownership is retained here.
        unsafe {
            let dc = CreateCompatibleDC(null_mut());
            if dc.is_null() {
                return Err(io::Error::last_os_error());
            }
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bitmap.is_null() {
                let error = io::Error::last_os_error();
                DeleteDC(dc);
                return Err(error);
            }
            let previous = SelectObject(dc, bitmap);
            if previous.is_null() {
                let error = io::Error::last_os_error();
                DeleteObject(bitmap);
                DeleteDC(dc);
                return Err(error);
            }
            Ok(Self {
                dc,
                bitmap,
                previous,
                pixels: bits.cast(),
                width,
                height,
            })
        }
    }

    pub fn draw_media(
        &mut self,
        radius: f64,
        scale: f64,
        focused: bool,
        typography: &Typography,
        view: &super::media_view::View,
    ) -> io::Result<()> {
        use island_core::media::{Playback, clock};
        let empty = island_core::media::Session::default();
        let available = view.snapshot.active().is_some();
        let session = view.snapshot.active().unwrap_or(&empty);
        let position = session.timeline.as_ref().and_then(|t| {
            t.position_at(
                std::time::Instant::now(),
                session.playback == Playback::Playing,
            )
        });
        // SAFETY: owned DIB; no pending GDI accesses between CPU raster passes.
        unsafe {
            let pixels =
                std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize);
            island_ui::paint(pixels, self.size(), radius, scale, focused, 0.0);
            island_ui::media::paint(
                pixels,
                self.size(),
                scale,
                session,
                position,
                view.feedback(),
                view.busy,
            );
        }
        let title = if !available {
            "Aucun média actif"
        } else if session.title.is_empty() {
            "Titre indisponible"
        } else {
            &session.title
        };
        let secondary = if !available {
            "Lancez un lecteur compatible"
        } else if !session.artist.is_empty() {
            session.artist.as_str()
        } else if !session.album.is_empty() {
            session.album.as_str()
        } else {
            session.kind.as_deref().unwrap_or("Média Windows")
        };
        let source = if session.source_name.is_empty() {
            "Médias Windows"
        } else {
            &session.source_name
        };
        let status = if view.busy {
            "Commande en cours…".to_string()
        } else if let Some(notice) = &view.snapshot.notice {
            notice.clone()
        } else if !available {
            "Échap ou clic pour replier".into()
        } else if let (Some(pos), Some(t)) = (position, &session.timeline) {
            format!("{}  /  {}", clock(pos), clock(t.duration))
        } else {
            match session.playback {
                Playback::Playing => "En lecture · durée indisponible",
                Playback::Paused => "En pause",
                Playback::Stopped => "Arrêté",
                Playback::Unknown => "État indisponible",
            }
            .into()
        };
        for (index, text) in [title, secondary, source, &status].into_iter().enumerate() {
            // The player name ends against its chevron.
            self.aligned(
                typography,
                index,
                text,
                island_ui::media::text_rect(index, scale),
                island_ui::TEXT[index],
                if index == 2 { DT_RIGHT } else { DT_LEFT },
            )?;
        }
        Ok(())
    }

    pub(super) fn draw_system(
        &mut self,
        radius: f64,
        scale: f64,
        focused: bool,
        fonts: &Typography,
        readings: &island_core::system::Readings,
        shown: island_core::system::Selection,
    ) -> io::Result<()> {
        use island_ui::system as page;
        self.draw_shell(radius, scale, focused, fonts)?;
        let rows = page::rows(readings, shown);
        // SAFETY: owned and flushed DIB; gauges are CPU raster before the next GDI text.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize)
        };
        page::paint(pixels, self.size(), scale, &rows);
        for (index, row) in rows.iter().enumerate() {
            let font = if row.enabled { 1 } else { 3 };
            self.label(fonts, font, row.label, page::label_rect(index, scale))?;
            self.label(
                fonts,
                if row.enabled { 2 } else { 3 },
                &row.value,
                page::value_rect(index, row.gauge.is_some(), scale),
            )?;
        }
        self.label(fonts, 3, page::footer(shown), page::footer_rect(scale))
    }
    pub(super) fn draw_navigation(
        &mut self,
        scale: f64,
        fonts: &Typography,
        modules: island_core::modules::Modules,
        feedback: &island_ui::navigation::Feedback,
        timer: &island_core::timer::Timer,
    ) -> io::Result<()> {
        use island_ui::navigation::{self as nav, Action};
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize)
        };
        nav::paint(pixels, self.size(), scale, modules, feedback);
        if modules.timer_visible() {
            let r = nav::rect(if timer.mode == island_core::timer::Mode::Timer {
                Action::Countdown
            } else {
                Action::Pomodoro
            });
            // The selected half of the segmented control.
            island_ui::theme::rounded(
                pixels,
                self.size(),
                [r[0], r[1], r[2], r[3]].map(|n| n * scale),
                8.0 * scale,
                island_ui::theme::SELECTED,
            );
        }
        let actions = nav::actions(modules, feedback.locked);
        let area = |r| nav::text_rect(r, scale);
        let current = nav::current_tab(modules.page);
        for tab in nav::TABS {
            let lit = tab == current;
            let (glyph, color) = match tab {
                Action::Tab(i) => {
                    let index = usize::from(i);
                    let color = if !modules.enabled(nav::TILES[index].0) {
                        island_ui::theme::SELECTED
                    } else if lit {
                        nav::COLORS[index]
                    } else {
                        island_ui::TEXT[1]
                    };
                    (nav::ICONS[index], color)
                }
                Action::Home => ("\u{E80F}", island_ui::TEXT[if lit { 0 } else { 1 }]),
                _ => ("\u{E713}", island_ui::TEXT[1]),
            };
            self.aligned(fonts, ICON, glyph, area(nav::rect(tab)), color, DT_CENTER)?;
        }
        let pointed = [feedback.hover, feedback.focus]
            .into_iter()
            .flatten()
            .find(|a| nav::tab_name(*a).is_some());
        if let Some(name) = nav::tab_name(pointed.unwrap_or(current)) {
            self.aligned(
                fonts,
                2,
                name,
                area(nav::TAB_NAME),
                island_ui::TEXT[1],
                DT_RIGHT,
            )?;
        }
        for (action, text) in [
            (Action::SystemMeasures, "Mesures…"),
            (Action::Countdown, "Minuteur"),
            (Action::Pomodoro, "Pomodoro"),
            (Action::TimerPrimary, timer.primary_label()),
            (Action::TimerReset, "Réinitialiser"),
            (Action::TimerSettings, "Durées…"),
        ] {
            if !actions.contains(&action) {
                continue;
            }
            let [left, top, right, bottom] = nav::rect(action);
            let dim = matches!(
                action,
                Action::Countdown | Action::Pomodoro | Action::TimerSettings
            ) && !timer.configurable();
            let color = if dim { DIMMED } else { island_ui::TEXT[0] };
            self.aligned(
                fonts,
                1,
                text,
                area([left + 3.0, top + 2.0, right - 3.0, bottom - 3.0]),
                color,
                DT_CENTER,
            )?;
        }
        if modules.page == island_core::modules::Page::Home {
            for (index, (id, open, _, text)) in nav::TILES.into_iter().enumerate() {
                let [name, detail, chip] = nav::tile_text(open);
                let enabled = modules.enabled(id);
                self.aligned(
                    fonts,
                    ICON,
                    nav::ICONS[index],
                    area(chip),
                    island_ui::TEXT[if enabled { 0 } else { 1 }],
                    DT_CENTER,
                )?;
                self.tinted(
                    fonts,
                    STRONG,
                    text,
                    area(name),
                    island_ui::TEXT[if enabled { 0 } else { 1 }],
                )?;
                self.label(
                    fonts,
                    2,
                    if enabled {
                        nav::HINTS[index]
                    } else {
                        "Désactivé"
                    },
                    area(detail),
                )?;
            }
        }
        Ok(())
    }
    /// Text of the clipboard and files pages; button backgrounds come from navigation.
    pub(super) fn draw_list_content(
        &mut self,
        scale: f64,
        fonts: &Typography,
        content: &super::navigation::ListContent,
    ) -> io::Result<()> {
        use island_ui::navigation::{self as nav};
        // The page arrows, when there are some, take the end of the header line.
        let paged = content
            .labels
            .iter()
            .any(|(action, ..)| *action == nav::Action::PreviousItems);
        let right = if paged { 180.0 } else { 262.0 };
        self.label(
            fonts,
            3,
            &content.header,
            nav::text_rect([24.0, 43.0, right, 62.0], scale),
        )?;
        if content.locked {
            self.aligned(
                fonts,
                SMALL_ICON,
                "\u{E72E}",
                nav::text_rect([172.0, 66.0, 212.0, 88.0], scale),
                island_ui::theme::accent(),
                DT_CENTER,
            )?;
        }
        if let Some(empty) = content.empty {
            let area = if content.locked {
                [24.0, 92.0, 360.0, 112.0]
            } else {
                [28.0, 92.0, 360.0, 112.0]
            };
            if content.locked {
                let color = island_ui::TEXT[3];
                let area = nav::text_rect(area, scale);
                self.aligned(fonts, 2, empty, area, color, DT_CENTER)?;
            } else {
                self.label(fonts, 2, empty, nav::text_rect(area, scale))?;
            }
        }
        for (action, text, dim) in &content.labels {
            let r = nav::rect(*action);
            let color = if *dim {
                DIMMED
            } else if *action == nav::Action::Unlock {
                0xffffff
            } else {
                island_ui::TEXT[0]
            };
            let glyph = match text.as_str() {
                "✕" => Some("\u{E711}"),
                "‹" => Some("\u{E76B}"),
                "›" => Some("\u{E76C}"),
                _ => None,
            };
            let row = matches!(
                action,
                nav::Action::ClipboardCopy(_) | nav::Action::FilesOpen(_)
            );
            let inset = if row { 10.0 } else { 3.0 };
            self.aligned(
                fonts,
                if glyph.is_some() { SMALL_ICON } else { 1 },
                glyph.unwrap_or(text),
                nav::text_rect([r[0] + inset, r[1] + 1.0, r[2] - 3.0, r[3] - 1.0], scale),
                color,
                if row { DT_LEFT } else { DT_CENTER },
            )?;
        }
        Ok(())
    }

    /// The resting compact island: cover and title, countdown, or the time.
    pub(super) fn draw_live(
        &mut self,
        radius: f64,
        scale: f64,
        focused: bool,
        fonts: &Typography,
        live: &super::live_view::Live,
    ) -> io::Result<()> {
        use super::live_view::Live;
        self.draw(radius, scale, 0.0, focused, fonts)?;
        let size = self.size();
        // SAFETY: owned and flushed DIB; CPU raster precedes the next GDI text.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize)
        };
        let px = |r: [f64; 4]| r.map(|n| n * scale);
        let centre = f64::from(self.width) / 2.0;
        // Remove the idle handle before writing over the middle of the shape.
        island_ui::theme::rounded(
            pixels,
            size,
            [
                centre - 17.0 * scale,
                12.0 * scale,
                centre + 17.0 * scale,
                20.0 * scale,
            ],
            0.0,
            island_ui::BACKGROUND,
        );
        let area = |r| island_ui::navigation::text_rect(r, scale);
        match live {
            Live::Media { title, art } => {
                let cover = px([6.0, 5.0, 28.0, 27.0]);
                island_ui::theme::rounded(
                    pixels,
                    size,
                    cover,
                    7.0 * scale,
                    island_ui::theme::PRESSED,
                );
                if let Some(art) = art {
                    island_ui::live::thumbnail(pixels, size, cover, 7.0 * scale, art, 1.0);
                }
                // A still equaliser: a sign of playback without a permanent animation.
                for (x, top) in [(150.0, 13.0), (155.0, 9.0), (160.0, 15.0)] {
                    island_ui::theme::rounded(
                        pixels,
                        size,
                        px([x, top, x + 3.0, 22.0]),
                        1.5 * scale,
                        island_ui::theme::accent(),
                    );
                }
                if art.is_none() {
                    self.aligned(
                        fonts,
                        SMALL_ICON,
                        "\u{E8D6}",
                        area([6.0, 6.0, 28.0, 26.0]),
                        island_ui::TEXT[0],
                        DT_CENTER,
                    )?;
                }
                self.tinted(
                    fonts,
                    STRONG,
                    title,
                    area([35.0, 7.0, 145.0, 25.0]),
                    island_ui::TEXT[0],
                )?;
            }
            Live::Timer { label, time } => {
                self.aligned(
                    fonts,
                    ICON,
                    "\u{E916}",
                    area([9.0, 6.0, 29.0, 26.0]),
                    island_ui::theme::accent(),
                    DT_CENTER,
                )?;
                self.label(fonts, 2, label, area([33.0, 7.0, 110.0, 25.0]))?;
                self.tinted(
                    fonts,
                    STRONG,
                    time,
                    area([112.0, 7.0, 164.0, 25.0]),
                    island_ui::TEXT[0],
                )?;
            }
            Live::Clock(text) => {
                // The time stands out; the date stays quiet behind an accent dot.
                let (time, date) = text.split_once("  ·  ").unwrap_or((text, ""));
                island_ui::theme::rounded(
                    pixels,
                    size,
                    px([75.0, 14.5, 78.0, 17.5]),
                    1.5 * scale,
                    island_ui::theme::accent(),
                );
                self.aligned(
                    fonts,
                    STRONG,
                    time,
                    area([20.0, 7.0, 68.0, 25.0]),
                    island_ui::TEXT[0],
                    DT_RIGHT,
                )?;
                self.label(fonts, 2, date, area([86.0, 7.0, 164.0, 25.0]))?;
            }
        }
        Ok(())
    }

    /// The widened compact island: same height and top edge, one alert.
    pub(super) fn draw_banner(
        &mut self,
        radius: f64,
        scale: f64,
        fonts: &Typography,
        alert: Option<&island_core::notify::Alert>,
        locked: bool,
    ) -> io::Result<()> {
        self.draw(radius, scale, 0.0, false, fonts)?;
        let center = f64::from(self.width) / 2.0;
        // SAFETY: owned and flushed DIB; CPU raster precedes the next GDI text.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize)
        };
        // Remove the idle handle before writing over the middle of the shape.
        island_ui::theme::rounded(
            pixels,
            (self.width, self.height),
            [
                center - 17.0 * scale,
                12.0 * scale,
                center + 17.0 * scale,
                20.0 * scale,
            ],
            0.0,
            island_ui::BACKGROUND,
        );
        let Some(alert) = alert else {
            return Ok(()); // still moving: shape only
        };
        use island_core::notify::Kind;
        let (glyph, color) = match alert.kind {
            Kind::TimerDone => ("\u{E916}", island_ui::theme::accent()),
            Kind::BatteryLow => ("\u{E851}", 0xff7a7a),
            Kind::PowerConnected => ("\u{E945}", 0x5fdba7),
            Kind::PowerDisconnected => ("\u{E83F}", island_ui::theme::accent()),
            Kind::FileAdded => ("\u{E8B7}", 0x5ed0ea),
            Kind::Unlocked if locked => ("\u{E72E}", island_ui::TEXT[1]),
            Kind::Unlocked => ("\u{E785}", 0x5fdba7),
        };
        let rect = |r| island_ui::navigation::text_rect(r, scale);
        self.aligned(
            fonts,
            ICON,
            glyph,
            rect([10.0, 6.0, 30.0, 26.0]),
            color,
            DT_CENTER,
        )?;
        self.tinted(
            fonts,
            STRONG,
            &alert.title,
            rect([34.0, 7.0, 186.0, 25.0]),
            island_ui::TEXT[0],
        )?;
        self.label(fonts, 2, &alert.detail, rect([192.0, 7.0, 288.0, 25.0]))
    }

    /// The full-screen player. Sizes follow the height of the screen. For the lock-screen
    /// picture, Windows draws its own clock at the top: everything moves below it.
    pub(super) fn draw_ambient(
        &mut self,
        content: &super::ambient_view::Content,
        lock: bool,
    ) -> io::Result<()> {
        let (width, height) = self.size();
        let unit = f64::from(height) / 1080.0;
        let tint = content
            .art
            .as_deref()
            .map_or(0x2a2c33, island_ui::live::average);
        let top = island_ui::mix(0x07080a, tint, 0.45);
        // SAFETY: owned DIB of width*height pixels; no GDI text is pending.
        let pixels =
            unsafe { std::slice::from_raw_parts_mut(self.pixels, (width * height) as usize) };
        if let Some(art) = &content.art {
            island_ui::live::backdrop(pixels, (width, height), art);
        } else {
            for (y, row) in pixels.chunks_mut(width as usize).enumerate() {
                let depth = y as f64 / f64::from(height);
                row.fill(0xff000000 | island_ui::mix(top, 0x050607, depth));
            }
        }
        // The lock-screen picture has no clock of its own and can give the cover more room.
        let (top_edge, large) = if lock { (290.0, 500.0) } else { (232.0, 440.0) };
        let (wide, tall) = content.art.as_deref().map_or((large, large), |art| {
            island_ui::live::large_cover(art, large)
        });
        // Centred in the room kept for it; the titles stay just below.
        let start = top_edge + (large - tall) / 2.0;
        let below = start + tall - 672.0;
        let left = ((f64::from(width) - wide * unit) / 2.0).round();
        let above = (start * unit).round();
        let cover = [
            left,
            above,
            left + (wide * unit).round(),
            above + (tall * unit).round(),
        ];
        let radius = tall * unit * 0.045;
        island_ui::live::shadow(pixels, (width, height), cover, radius, 70.0 * unit, 0.55);
        island_ui::theme::rounded(
            pixels,
            (width, height),
            cover,
            radius,
            island_ui::theme::PRESSED,
        );
        if let Some(art) = &content.art {
            island_ui::live::thumbnail(pixels, (width, height), cover, radius, art, 1.0);
        }
        let middle = f64::from(width);
        let line = |from: f64, to: f64| island_ui::TextRect {
            left: (middle * 0.08) as i32,
            top: (from * unit) as i32,
            right: (middle * 0.92) as i32,
            bottom: (to * unit) as i32,
        };
        let display = windows_sys::w!("Segoe UI Variable Display");
        let text = windows_sys::w!("Segoe UI Variable Text");
        let icons = windows_sys::w!("Segoe Fluent Icons");
        if content.art.is_none() {
            self.poster(
                icons,
                150.0 * unit,
                400,
                "\u{E8D6}",
                line(top_edge, top_edge + large),
                0x9a9da8,
            )?;
        }
        if !lock {
            self.poster(
                display,
                96.0 * unit,
                600,
                &content.time,
                line(48.0, 158.0),
                0xffffff,
            )?;
            self.poster(
                text,
                24.0 * unit,
                400,
                &content.date,
                line(160.0, 196.0),
                0xdcdce2,
            )?;
        }
        self.poster(
            display,
            46.0 * unit,
            600,
            &content.title,
            line(706.0 + below, 766.0 + below),
            0xffffff,
        )?;
        self.poster(
            text,
            30.0 * unit,
            400,
            &content.artist,
            line(768.0 + below, 812.0 + below),
            0xdcdce2,
        )?;
        if lock {
            return Ok(());
        }
        self.poster(
            text,
            17.0 * unit,
            400,
            "Bougez la souris ou appuyez sur une touche pour revenir",
            line(1020.0, 1050.0),
            0xa0a0a8,
        )
    }

    /// One centred line with its own font, for sizes the island never uses.
    fn poster(
        &mut self,
        face: windows_sys::core::PCWSTR,
        size: f64,
        weight: i32,
        value: &str,
        area: island_ui::TextRect,
        rgb: u32,
    ) -> io::Result<()> {
        let value: Vec<u16> = value.encode_utf16().collect();
        // SAFETY: the font lives for this call and is deselected before being deleted.
        unsafe {
            let font = CreateFontW(
                -(size.round() as i32).max(8),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                0,
                0,
                ANTIALIASED_QUALITY as u32,
                0,
                face,
            );
            if font.is_null() {
                return Err(io::Error::last_os_error());
            }
            let old = SelectObject(self.dc, font);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, (rgb & 255) << 16 | (rgb & 0xff00) | (rgb >> 16));
            let mut rect = RECT {
                left: area.left,
                top: area.top,
                right: area.right,
                bottom: area.bottom,
            };
            DrawTextW(
                self.dc,
                value.as_ptr(),
                value.len() as i32,
                &mut rect,
                DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | DT_CENTER | DT_VCENTER,
            );
            SelectObject(self.dc, old);
            DeleteObject(font);
            GdiFlush();
            for y in area.top.max(0)..area.bottom.min(self.height) {
                for x in area.left.max(0)..area.right.min(self.width) {
                    *self.pixels.add((y * self.width + x) as usize) |= 0xff000000;
                }
            }
        }
        Ok(())
    }
    pub(super) fn draw_shell(
        &mut self,
        radius: f64,
        scale: f64,
        focused: bool,
        fonts: &Typography,
    ) -> io::Result<()> {
        self.draw(radius, scale, 0.0, focused, fonts)
    }
    pub(super) fn draw_launcher_content(
        &mut self,
        scale: f64,
        fonts: &Typography,
        view: &super::launcher_view::View,
    ) -> io::Result<()> {
        use island_ui::navigation::{self as nav, Action};
        let count = view.catalog.visible(view.favorites).len();
        let title = if view.notice == "Raccourcis" {
            format!(
                "{} raccourci(s) · page {}/{}",
                count,
                view.offset / 3 + 1,
                count.div_ceil(3).max(1)
            )
        } else {
            view.notice.clone()
        };
        self.label(
            fonts,
            3,
            &title,
            nav::text_rect([24.0, 36.0, 360.0, 53.0], scale),
        )?;
        for (a, text) in [
            (Action::AddShortcut, "+ Ajouter"),
            (
                Action::FavoriteFilter,
                if view.favorites {
                    "★ Favoris"
                } else {
                    "Tous"
                },
            ),
            (Action::PreviousShortcuts, "‹"),
            (Action::NextShortcuts, "›"),
        ] {
            let r = nav::rect(a);
            self.label(
                fonts,
                if view.busy { 3 } else { 2 },
                text,
                nav::text_rect([r[0] + 8.0, r[1] + 1.0, r[2] - 4.0, r[3] - 1.0], scale),
            )?;
        }
        for row in 0..3 {
            let Some(entry) = view.row(row) else {
                continue;
            };
            let r = nav::rect(Action::Launch(row));
            let pixels = unsafe {
                std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize)
            };
            island_ui::launcher::icon(pixels, self.size(), scale, 29.0, r[1] + 2.5, entry.kind);
            self.label(
                fonts,
                if view.busy { 3 } else { 2 },
                &entry.name,
                nav::text_rect([51.0, r[1] + 1.0, 258.0, r[3] - 1.0], scale),
            )?;
            for (a, text) in [
                (Action::Pin(row), if entry.favorite { "★" } else { "☆" }),
                (Action::EditShortcut(row), "…"),
            ] {
                let r = nav::rect(a);
                self.label(
                    fonts,
                    2,
                    text,
                    nav::text_rect([r[0] + 12.0, r[1] + 1.0, r[2] - 5.0, r[3] - 1.0], scale),
                )?;
            }
        }
        if count == 0 && !view.busy {
            self.label(
                fonts,
                2,
                "Aucun raccourci dans cette vue.",
                nav::text_rect([32.0, 87.0, 258.0, 104.0], scale),
            )?;
        }
        Ok(())
    }
    pub(super) fn draw_timer(
        &mut self,
        radius: f64,
        scale: f64,
        focused: bool,
        fonts: &Typography,
        timer: &island_core::timer::Timer,
        now: u64,
    ) -> io::Result<()> {
        use island_core::timer::{Mode, State, clock};
        self.draw(radius, scale, 0.0, focused, fonts)?;
        // SAFETY: owned DIB, CPU raster follows the flushed GDI draw above.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize)
        };
        let remaining = timer.remaining(now);
        let fill = 1.0 - remaining as f64 / timer.duration() as f64;
        island_ui::theme::rounded(
            pixels,
            self.size(),
            [24.0, 109.0, 360.0, 113.0].map(|n| n * scale),
            2.0 * scale,
            island_ui::theme::PRESSED,
        );
        if fill > 0.0 {
            island_ui::theme::rounded(
                pixels,
                self.size(),
                [24.0, 109.0, 24.0 + 336.0 * fill, 113.0].map(|n| n * scale),
                2.0 * scale,
                island_ui::theme::accent(),
            );
        }
        let rect = |r| island_ui::navigation::text_rect(r, scale);
        self.label(
            fonts,
            0,
            &clock(remaining),
            rect([26.0, 76.0, 142.0, 104.0]),
        )?;
        let state = match timer.state {
            State::Ready => "Prêt",
            State::Running { .. } => "En cours",
            State::Paused { .. } => "En pause",
            State::Finished => "Terminé",
        };
        let status = if timer.mode == Mode::Pomodoro {
            format!(
                "{} · {} · {}/4",
                timer.phase.label(),
                state,
                timer.completed
            )
        } else {
            format!("Minuteur · {state}")
        };
        self.label(fonts, 2, &status, rect([148.0, 78.0, 360.0, 103.0]))
    }
    pub(super) fn draw_popover(
        &mut self,
        scale: f64,
        typography: &Typography,
        snapshot: &island_core::media::Snapshot,
        selector: &island_core::selector::Selector,
    ) -> io::Result<()> {
        use island_core::selector::Choice;
        let checked = Some(if snapshot.manual.is_none() {
            Choice::Automatic
        } else {
            Choice::Session(snapshot.selected.unwrap_or(0))
        });
        // SAFETY: the DIB owns this exact pixel count; every text rect is inset.
        let pixels = unsafe {
            std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize)
        };
        island_ui::popover::paint(pixels, self.size(), scale, selector, checked);
        let area = |r: [f64; 4]| island_ui::TextRect {
            left: (r[0] * scale).round() as i32,
            top: (r[1] * scale).round() as i32,
            right: (r[2] * scale).round() as i32,
            bottom: (r[3] * scale).round() as i32,
        };
        self.label(typography, 0, "Lecteurs", area([24.0, 12.0, 330.0, 37.0]))?;
        for row in 0..selector.page {
            let Some(choice) = selector.at(row) else {
                break;
            };
            let (name, detail) = match choice {
                Choice::Automatic => ("Sélection automatique", "Suivre le lecteur actif"),
                Choice::Refresh => (
                    "Actualiser",
                    snapshot
                        .notice
                        .as_deref()
                        .unwrap_or("Rechercher les lecteurs Windows"),
                ),
                Choice::Session(id) => {
                    let Some(s) = snapshot.sessions.iter().find(|s| s.id == id) else {
                        continue;
                    };
                    (
                        if s.source_name.is_empty() {
                            "Lecteur Windows"
                        } else {
                            &s.source_name
                        },
                        if s.title.is_empty() {
                            "Titre indisponible"
                        } else {
                            &s.title
                        },
                    )
                }
            };
            self.label(
                typography,
                1,
                name,
                island_ui::popover::text_rect(row, false, scale),
            )?;
            self.label(
                typography,
                2,
                detail,
                island_ui::popover::text_rect(row, true, scale),
            )?;
            if let Choice::Session(id) = choice
                && snapshot
                    .sessions
                    .iter()
                    .any(|s| s.id == id && s.playback == island_core::media::Playback::Playing)
            {
                let y = island_ui::popover::TOP + row as f64 * island_ui::popover::ROW + 26.0;
                self.label(typography, 3, "▶", area([312.0, y, 338.0, y + 18.0]))?;
            }
        }
        if selector.choices.len() > selector.page {
            let count = format!(
                "{}–{} / {}  ·  Molette ou flèches",
                selector.offset + 1,
                (selector.offset + selector.page).min(selector.choices.len()),
                selector.choices.len()
            );
            let h = self.height as f64 / scale;
            self.label(
                typography,
                3,
                &count,
                area([24.0, h - 22.0, 330.0, h - 7.0]),
            )?;
        }
        Ok(())
    }

    fn label(
        &mut self,
        cache: &Typography,
        index: usize,
        text: &str,
        area: island_ui::TextRect,
    ) -> io::Result<()> {
        self.tinted(cache, index, text, area, island_ui::TEXT[index])
    }

    fn tinted(
        &mut self,
        cache: &Typography,
        index: usize,
        text: &str,
        area: island_ui::TextRect,
        rgb: u32,
    ) -> io::Result<()> {
        self.aligned(cache, index, text, area, rgb, DT_LEFT)
    }

    fn aligned(
        &mut self,
        cache: &Typography,
        index: usize,
        text: &str,
        area: island_ui::TextRect,
        rgb: u32,
        align: u32,
    ) -> io::Result<()> {
        if text.is_empty() {
            return Ok(());
        }
        let text: Vec<u16> = text.encode_utf16().collect();
        // SAFETY: local text and font outlive DrawText; selected object restored on all paths.
        unsafe {
            let old = SelectObject(self.dc, cache.fonts[index]);
            if old.is_null() {
                return Err(io::Error::last_os_error());
            }
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, (rgb & 255) << 16 | (rgb & 0xff00) | (rgb >> 16));
            let mut rect = RECT {
                left: area.left,
                top: area.top,
                right: area.right,
                bottom: area.bottom,
            };
            let drawn = DrawTextW(
                self.dc,
                text.as_ptr(),
                text.len() as i32,
                &mut rect,
                DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS | align | DT_VCENTER,
            );
            SelectObject(self.dc, old);
            GdiFlush();
            for y in area.top..area.bottom {
                for x in area.left..area.right {
                    *self.pixels.add((y * self.width + x) as usize) |= 0xff000000;
                }
            }
            if drawn == 0 {
                return Err(io::Error::other("Texte multimédia indisponible"));
            }
        }
        Ok(())
    }

    pub fn draw(
        &mut self,
        radius: f64,
        scale: f64,
        progress: f64,
        focused: bool,
        typography: &Typography,
    ) -> io::Result<()> {
        debug_assert_eq!(scale, typography.scale);
        // SAFETY: DIB owns width*height pixels. GDI writes are flushed before CPU access.
        unsafe {
            let pixels =
                std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize);
            island_ui::paint(
                pixels,
                (self.width, self.height),
                radius,
                scale,
                focused,
                progress,
            );
            let fade = island_ui::content_opacity(progress);
            if fade > 0.0 {
                let layout = island_ui::text_layout(self.width, self.height, scale);
                let mut result = Ok(());
                for (index, rect) in layout.into_iter().enumerate() {
                    if let Err(error) = self.text(typography, index, rect, fade) {
                        result = Err(error);
                        break;
                    }
                }
                GdiFlush();
                // Every text rectangle lies strictly inside the opaque body (DPI tests).
                // Restore alpha only there, without recomputing distances for the whole DIB.
                for rect in layout {
                    for y in rect.top..rect.bottom {
                        for x in rect.left..rect.right {
                            *self.pixels.add((y * self.width + x) as usize) |= 0xff000000;
                        }
                    }
                }
                result?;
            }
        }
        Ok(())
    }

    unsafe fn text(
        &self,
        cache: &Typography,
        index: usize,
        area: island_ui::TextRect,
        fade: f64,
    ) -> io::Result<()> {
        // SAFETY: fonts outlive this call; old font restored even if DrawText fails.
        unsafe {
            let old = SelectObject(self.dc, cache.fonts[index]);
            if old.is_null() {
                return Err(io::Error::last_os_error());
            }
            let rgb = island_ui::mix(island_ui::BACKGROUND, island_ui::TEXT[index], fade);
            let color = (rgb & 255) << 16 | (rgb & 0xff00) | (rgb >> 16);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, color);
            let mut rect = RECT {
                left: area.left,
                top: area.top,
                right: area.right,
                bottom: area.bottom,
            };
            let flags = DT_SINGLELINE
                | DT_NOPREFIX
                | DT_END_ELLIPSIS
                | if index == 3 {
                    DT_CENTER | DT_VCENTER
                } else {
                    DT_LEFT
                };
            let drawn = DrawTextW(
                self.dc,
                cache.text[index].as_ptr(),
                cache.text[index].len() as i32,
                &mut rect,
                flags,
            );
            SelectObject(self.dc, old);
            if drawn == 0 {
                return Err(io::Error::other("Impossible de dessiner le texte"));
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn save_preview(&self, path: &std::path::Path, background: u32) -> io::Result<()> {
        use std::io::Write;
        // Test-only BMP export of the actual native raster, flattened onto a chosen backdrop.
        let mut file = std::fs::File::create(path)?;
        let bytes = (self.width * self.height * 4) as u32;
        file.write_all(b"BM")?;
        file.write_all(&(54 + bytes).to_le_bytes())?;
        file.write_all(&[0; 4])?;
        file.write_all(&54u32.to_le_bytes())?;
        file.write_all(&40u32.to_le_bytes())?;
        file.write_all(&self.width.to_le_bytes())?;
        file.write_all(&(-self.height).to_le_bytes())?;
        file.write_all(&1u16.to_le_bytes())?;
        file.write_all(&32u16.to_le_bytes())?;
        file.write_all(&[0; 24])?;
        // SAFETY: no GDI write remains pending after draw(); initialized DIB dimensions.
        for &pixel in
            unsafe { std::slice::from_raw_parts(self.pixels, (self.width * self.height) as usize) }
        {
            let inv = 255 - (pixel >> 24);
            let channel = |shift: u32| {
                ((pixel >> shift) & 255u32) + (((background >> shift) & 255) * inv / 255)
            };
            let flattened: u32 = 0xff000000 | channel(16) << 16 | channel(8) << 8 | channel(0);
            file.write_all(&flattened.to_le_bytes())?;
        }
        Ok(())
    }

    pub fn present(&self, hwnd: HWND, x: i32, y: i32) -> io::Result<()> {
        self.present_alpha(hwnd, x, y, 255)
    }
    pub fn present_alpha(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) -> io::Result<()> {
        // SAFETY: hwnd/DC are live on the owning UI thread; descriptors are stack values.
        unsafe {
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                hwnd,
                null_mut(),
                &POINT { x, y },
                &SIZE {
                    cx: self.width,
                    cy: self.height,
                },
                self.dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }

    /// CPU raster of the whole bitmap. GDI calls must be flushed before, as in `draw`.
    pub(super) fn raster(&mut self) -> &mut [u32] {
        // SAFETY: flushes pending GDI batches; the DIB owns exactly width*height pixels.
        unsafe {
            GdiFlush();
            std::slice::from_raw_parts_mut(self.pixels, (self.width * self.height) as usize)
        }
    }
    pub(super) fn dc(&self) -> HDC {
        self.dc
    }
    pub fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: restore the original selected bitmap before releasing owned GDI resources.
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn counts() -> (u32, u32) {
        // SAFETY: read-only resource counters for this test process.
        unsafe {
            (
                GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS),
                GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS),
            )
        }
    }
    /// Each page composed as a frame composes it, with the tab bar over its content.
    #[test]
    fn every_page_draws_its_tab_bar() {
        use island_core::{
            media::{Artwork, Capabilities, Playback, Session, Snapshot, Timeline},
            modules::{Modules, Page},
        };
        use island_ui::navigation::{Action, Feedback};
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        let mut media = crate::media_view::View::default();
        media.snapshot = Snapshot {
            sessions: vec![Session {
                id: 1,
                title: "Titre d'exemple".into(),
                artist: "Artiste d'exemple".into(),
                source: "Lecteur de test".into(),
                source_name: "Lecteur de test".into(),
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
                    duration: 246.0,
                    sampled: std::time::Instant::now(),
                    rate: 1.0,
                }),
                artwork: Some(std::sync::Arc::new(Artwork {
                    width: 2,
                    height: 2,
                    bgra: vec![
                        40, 90, 220, 255, 60, 140, 240, 255, 160, 60, 120, 255, 200, 90, 80, 255,
                    ],
                })),
                ..Default::default()
            }],
            selected: Some(1),
            ..Default::default()
        };
        let launcher = crate::launcher_view::View {
            catalog: Default::default(),
            loaded: true,
            ..Default::default()
        };
        // Five texts for four rows: the page arrows share the header line.
        let mut labels = vec![
            (Action::PreviousItems, "‹".to_string(), true),
            (Action::NextItems, "›".to_string(), false),
            (Action::ClipboardClear, "Vider".to_string(), false),
        ];
        for row in 0..4 {
            labels.push((
                Action::ClipboardCopy(row),
                format!("Texte d'exemple {}", row + 1),
                false,
            ));
            labels.push((Action::ClipboardRemove(row), "✕".to_string(), false));
        }
        let clipboard = crate::navigation::ListContent {
            header: "Cliquez un texte pour le recopier".into(),
            empty: None,
            locked: false,
            labels,
        };
        let readings = Default::default();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let fonts = Typography::new(scale).unwrap();
            let (w, h, r) = island_ui::dimensions(1.0, scale);
            let mut surface = Surface::new(w, h).unwrap();
            for (name, page) in [
                ("home", Page::Home),
                ("media", Page::Media),
                ("timer", Page::Timer),
                ("launcher", Page::Launcher),
                ("system", Page::System),
                ("clipboard", Page::Clipboard),
                ("files", Page::Files),
            ] {
                let modules = Modules {
                    page,
                    clipboard_enabled: true,
                    ..Default::default()
                };
                let timer = Default::default();
                match page {
                    Page::Media => surface.draw_media(r, scale, false, &fonts, &media),
                    Page::Timer => surface.draw_timer(r, scale, false, &fonts, &timer, 0),
                    Page::System => surface.draw_system(
                        r,
                        scale,
                        false,
                        &fonts,
                        &readings,
                        island_core::system::Selection::ALL,
                    ),
                    _ => surface.draw_shell(r, scale, false, &fonts),
                }
                .unwrap();
                let feedback = Feedback {
                    items: if page == Page::Clipboard { 4 } else { 0 },
                    paged: page == Page::Clipboard,
                    // A pointed tab: the bar names it instead of the open page.
                    hover: (page == Page::Files).then_some(Action::Tab(4)),
                    ..Default::default()
                };
                surface
                    .draw_navigation(scale, &fonts, modules, &feedback, &timer)
                    .unwrap();
                if page == Page::Launcher {
                    surface
                        .draw_launcher_content(scale, &fonts, &launcher)
                        .unwrap();
                }
                if page == Page::Clipboard {
                    surface
                        .draw_list_content(scale, &fonts, &clipboard)
                        .unwrap();
                }
                // SAFETY: the draws above flushed GDI; only reads the owned DIB.
                let pixels =
                    unsafe { std::slice::from_raw_parts(surface.pixels, (w * h) as usize) };
                for i in [
                    0,
                    w as usize - 1,
                    (w * (h - 1)) as usize,
                    (w * h - 1) as usize,
                ] {
                    assert_eq!(pixels[i] >> 24, 0, "{name} {scale}");
                }
                if scale == 1.25
                    && let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR")
                {
                    let dir = std::path::PathBuf::from(dir);
                    std::fs::create_dir_all(&dir).unwrap();
                    surface
                        .save_preview(&dir.join(format!("page-{name}.bmp")), 0xe9edf2)
                        .unwrap();
                }
            }
        }
    }
    #[test]
    fn navigation_pages_keep_transparent_corners_at_all_scales() {
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let fonts = Typography::new(scale).unwrap();
            let (w, h, r) = island_ui::dimensions(1.0, scale);
            let mut surface = Surface::new(w, h).unwrap();
            for enabled in [true, false] {
                let modules = island_core::modules::Modules {
                    media_enabled: enabled,
                    page: island_core::modules::Page::Home,
                    ..Default::default()
                };
                surface.draw_shell(r, scale, false, &fonts).unwrap();
                surface
                    .draw_navigation(
                        scale,
                        &fonts,
                        modules,
                        &Default::default(),
                        &Default::default(),
                    )
                    .unwrap();
                let pixels =
                    unsafe { std::slice::from_raw_parts(surface.pixels, (w * h) as usize) };
                for i in [
                    0,
                    w as usize - 1,
                    (w * (h - 1)) as usize,
                    (w * h - 1) as usize,
                ] {
                    assert_eq!(pixels[i] >> 24, 0);
                }
                if scale == 1.25
                    && let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR")
                {
                    std::fs::create_dir_all(&dir).unwrap();
                    surface
                        .save_preview(
                            &std::path::PathBuf::from(dir).join(format!("home-{enabled}.bmp")),
                            0xe9edf2,
                        )
                        .unwrap();
                }
            }
        }
    }
    #[test]
    fn launcher_raster_is_bounded_and_keeps_rounded_transparency() {
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        let view = crate::launcher_view::View {
            catalog: Default::default(),
            loaded: true,
            ..Default::default()
        };
        let modules = island_core::modules::Modules {
            page: island_core::modules::Page::Launcher,
            ..Default::default()
        };
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let fonts = Typography::new(scale).unwrap();
            let (w, h, r) = island_ui::dimensions(1.0, scale);
            let mut surface = Surface::new(w, h).unwrap();
            surface.draw_shell(r, scale, false, &fonts).unwrap();
            surface
                .draw_navigation(
                    scale,
                    &fonts,
                    modules,
                    &Default::default(),
                    &Default::default(),
                )
                .unwrap();
            surface.draw_launcher_content(scale, &fonts, &view).unwrap();
            let pixels = unsafe { std::slice::from_raw_parts(surface.pixels, (w * h) as usize) };
            for i in [
                0,
                w as usize - 1,
                (w * (h - 1)) as usize,
                (w * h - 1) as usize,
            ] {
                assert_eq!(pixels[i] >> 24, 0);
            }
            if scale == 1.25
                && let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR")
            {
                std::fs::create_dir_all(&dir).unwrap();
                surface
                    .save_preview(
                        &std::path::PathBuf::from(dir).join("launcher.bmp"),
                        0xe9edf2,
                    )
                    .unwrap();
            }
        }
    }
    #[test]
    fn system_raster_keeps_transparency_and_releases_gdi_at_all_scales() {
        use island_core::{
            modules::{Modules, Page},
            system::{Battery, Memory, Power, Rates, Reading, Readings, Selection},
        };
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        let modules = Modules {
            page: Page::System,
            ..Default::default()
        };
        let measured = Readings {
            cpu: Reading::Ready(23.0),
            memory: Reading::Ready(Memory {
                total: 32 << 30,
                available: 12 << 30,
            }),
            power: Reading::Ready(Power {
                battery: Battery::Present {
                    percent: Some(100),
                    charging: true,
                },
                ac_online: Some(true),
            }),
            network: Reading::Ready(Some(Rates {
                down: 125_000_000,
                up: 12_500_000,
            })),
        };
        let states = [
            ("pending", Readings::default(), Selection::ALL),
            ("measured", measured, Selection::ALL),
            (
                "partial",
                measured,
                Selection {
                    cpu: true,
                    ..Default::default()
                },
            ),
        ];
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let fonts = Typography::new(scale).unwrap();
            let (w, h, r) = island_ui::dimensions(1.0, scale);
            let mut surface = Surface::new(w, h).unwrap();
            let baseline = counts();
            for round in 0..20 {
                for (name, readings, shown) in &states {
                    surface
                        .draw_system(r, scale, false, &fonts, readings, *shown)
                        .unwrap();
                    surface
                        .draw_navigation(
                            scale,
                            &fonts,
                            modules,
                            &Default::default(),
                            &Default::default(),
                        )
                        .unwrap();
                    // SAFETY: drawing flushed GDI; the DIB owns width*height pixels.
                    let pixels =
                        unsafe { std::slice::from_raw_parts(surface.pixels, (w * h) as usize) };
                    for i in [
                        0,
                        w as usize - 1,
                        (w * (h - 1)) as usize,
                        (w * h - 1) as usize,
                    ] {
                        assert_eq!(pixels[i] >> 24, 0);
                    }
                    assert!(pixels.iter().all(|p| (p & 255) <= p >> 24
                        && ((p >> 8) & 255) <= p >> 24
                        && ((p >> 16) & 255) <= p >> 24));
                    if round == 0
                        && scale == 1.25
                        && let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR")
                    {
                        std::fs::create_dir_all(&dir).unwrap();
                        surface
                            .save_preview(
                                &std::path::PathBuf::from(dir).join(format!("system-{name}.bmp")),
                                0xe9edf2,
                            )
                            .unwrap();
                    }
                }
            }
            // Windows may free a cached object of its own meanwhile: only growth is a leak.
            let after = counts();
            assert!(
                after.0 <= baseline.0 && after.1 <= baseline.1,
                "system redraw must not retain objects: {baseline:?} -> {after:?}"
            );
        }
    }
    #[test]
    fn list_pages_and_banner_stay_inside_the_shape_at_all_scales() {
        use island_core::{
            modules::{Modules, Page},
            notify::{Alert, Kind},
        };
        use island_ui::navigation::{Action, Feedback};
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        let preview = |surface: &Surface, name: &str| {
            if let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR") {
                std::fs::create_dir_all(&dir).unwrap();
                surface
                    .save_preview(
                        &std::path::PathBuf::from(dir).join(format!("{name}.bmp")),
                        0xe9edf2,
                    )
                    .unwrap();
            }
        };
        let bounded = |surface: &Surface| {
            let (w, h) = surface.size();
            // SAFETY: drawing flushed GDI; the DIB owns width*height pixels.
            let pixels = unsafe { std::slice::from_raw_parts(surface.pixels, (w * h) as usize) };
            assert_eq!(pixels[0] >> 24, 0);
            assert_eq!(pixels[(w * h - 1) as usize] >> 24, 0);
            assert!(pixels.iter().all(|p| (p & 255) <= p >> 24
                && ((p >> 8) & 255) <= p >> 24
                && ((p >> 16) & 255) <= p >> 24));
        };
        let locked = crate::navigation::ListContent {
            header: "Protégé par Windows Hello".into(),
            empty: Some("Vos fichiers sont masqués."),
            locked: true,
            labels: vec![(Action::Unlock, "Déverrouiller".into(), false)],
        };
        let files = crate::navigation::ListContent {
            header: "Cliquez pour ouvrir · originaux intacts".into(),
            empty: None,
            locked: false,
            labels: vec![
                (Action::FilesAdd, "+ Ajouter".into(), false),
                (
                    Action::FilesOpen(0),
                    "Rapport de synthèse.pdf".into(),
                    false,
                ),
                (Action::FilesReveal(0), "Voir".into(), false),
                (Action::FilesRemove(0), "✕".into(), false),
                (
                    Action::FilesOpen(1),
                    "Ancien dossier (introuvable)".into(),
                    true,
                ),
                (Action::FilesReveal(1), "Voir".into(), true),
                (Action::FilesRemove(1), "✕".into(), false),
                (Action::PreviousItems, "‹".into(), true),
                (Action::NextItems, "›".into(), true),
            ],
        };
        let empty = crate::navigation::ListContent {
            header: "Gardés 30 minutes au plus".into(),
            empty: Some("Copiez un texte (Ctrl+C) : il apparaîtra ici."),
            locked: false,
            labels: vec![(Action::ClipboardClear, "Vider".into(), true)],
        };
        let alert = Alert {
            kind: Kind::TimerDone,
            title: "Minuteur terminé".into(),
            detail: "Pause courte".into(),
        };
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let fonts = Typography::new(scale).unwrap();
            let (w, h, r) = island_ui::dimensions(1.0, scale);
            let mut surface = Surface::new(w, h).unwrap();
            for (name, page, content, items) in [
                ("files", Page::Files, &files, 2),
                ("clipboard-empty", Page::Clipboard, &empty, 0),
                ("files-locked", Page::Files, &locked, 0),
            ] {
                let modules = Modules {
                    page,
                    clipboard_enabled: true,
                    ..Default::default()
                };
                let feedback = Feedback {
                    items,
                    locked: content.locked,
                    ..Default::default()
                };
                surface.draw_shell(r, scale, false, &fonts).unwrap();
                surface
                    .draw_navigation(scale, &fonts, modules, &feedback, &Default::default())
                    .unwrap();
                surface.draw_list_content(scale, &fonts, content).unwrap();
                bounded(&surface);
                if scale == 1.25 {
                    preview(&surface, name);
                }
            }
            let mut banner =
                Surface::new((300.0 * scale) as i32, (32.0 * scale).round() as i32).unwrap();
            banner
                .draw_banner(16.0 * scale, scale, &fonts, Some(&alert), false)
                .unwrap();
            bounded(&banner);
            if scale == 1.25 {
                preview(&banner, "banner");
            }
            if scale == 1.25 {
                let mut screen = Surface::new(1280, 720).unwrap();
                screen
                    .draw_ambient(
                        &crate::ambient_view::Content {
                            title: "Titre d'exemple".into(),
                            artist: "Artiste d'exemple".into(),
                            art: Some(std::sync::Arc::new(island_core::media::Artwork {
                                width: 2,
                                height: 2,
                                bgra: vec![
                                    40, 90, 220, 255, 60, 140, 240, 255, 160, 60, 120, 255, 200,
                                    90, 80, 255,
                                ],
                            })),
                            time: "14:32".into(),
                            date: "dim. 27 déc.".into(),
                        },
                        false,
                    )
                    .unwrap();
                preview(&screen, "ambient");
                let unlocked = Alert {
                    kind: Kind::Unlocked,
                    title: "Déverrouillé".into(),
                    detail: String::new(),
                };
                for (name, locked) in [("unlock-1", true), ("unlock-2", false)] {
                    let mut banner = Surface::new(375, 40).unwrap();
                    banner
                        .draw_banner(20.0, scale, &fonts, Some(&unlocked), locked)
                        .unwrap();
                    preview(&banner, name);
                }
            }
            let cover = island_core::media::Artwork {
                width: 2,
                height: 2,
                bgra: vec![
                    40, 90, 220, 255, 60, 140, 240, 255, 160, 60, 120, 255, 200, 90, 80, 255,
                ],
            };
            for (name, live) in [
                (
                    "compact-media",
                    crate::live_view::Live::Media {
                        title: "Un titre assez long pour être abrégé".into(),
                        art: Some(std::sync::Arc::new(cover.clone())),
                    },
                ),
                (
                    "compact-timer",
                    crate::live_view::Live::Timer {
                        label: "Pause courte",
                        time: "04:12".into(),
                    },
                ),
                (
                    "compact-clock",
                    crate::live_view::Live::Clock("14:32  ·  dim. 27 déc.".into()),
                ),
            ] {
                let (cw, ch, cr) = island_ui::dimensions(0.0, scale);
                let mut compact = Surface::new(cw, ch).unwrap();
                compact.draw_live(cr, scale, false, &fonts, &live).unwrap();
                bounded(&compact);
                if scale == 1.25 {
                    preview(&compact, name);
                }
            }
        }
    }
    #[test]
    fn timer_raster_preserves_alpha_at_all_scales_and_states() {
        use island_core::{
            modules::{Modules, Page},
            timer::{Mode, State, Timer},
        };
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let fonts = Typography::new(scale).unwrap();
            let (w, h, r) = island_ui::dimensions(1.0, scale);
            let mut surface = Surface::new(w, h).unwrap();
            let mut timer = Timer::default();
            timer.configure(Default::default(), Mode::Pomodoro);
            for (i, state) in [
                State::Ready,
                State::Running { deadline: 700_000 },
                State::Paused { remaining: 123_000 },
                State::Finished,
            ]
            .into_iter()
            .enumerate()
            {
                timer.state = state;
                surface
                    .draw_timer(r, scale, false, &fonts, &timer, 0)
                    .unwrap();
                surface
                    .draw_navigation(
                        scale,
                        &fonts,
                        Modules {
                            page: Page::Timer,
                            ..Default::default()
                        },
                        &Default::default(),
                        &timer,
                    )
                    .unwrap();
                let pixels =
                    unsafe { std::slice::from_raw_parts(surface.pixels, (w * h) as usize) };
                for index in [
                    0,
                    w as usize - 1,
                    (w * (h - 1)) as usize,
                    (w * h - 1) as usize,
                ] {
                    assert_eq!(pixels[index] >> 24, 0);
                }
                if scale == 1.25
                    && let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR")
                {
                    std::fs::create_dir_all(&dir).unwrap();
                    surface
                        .save_preview(
                            &std::path::PathBuf::from(dir).join(format!("timer-{i}.bmp")),
                            0xe9edf2,
                        )
                        .unwrap();
                }
            }
        }
    }
    #[test]
    fn media_raster_is_bounded_at_all_scales() {
        use island_core::media::*;
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let typography = Typography::new(scale).unwrap();
            let (w, h, r) = island_ui::dimensions(1.0, scale);
            let mut surface = Surface::new(w, h).unwrap();
            let mut view = crate::media_view::View::default();
            view.snapshot = Snapshot {
                sessions: vec![Session {
                    id: 1,
                    title: "Exemple de test — titre long avec ellipse".into(),
                    artist: "Données de test".into(),
                    source: "Lecteur de test".into(),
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
                        duration: 246.0,
                        sampled: std::time::Instant::now(),
                        rate: 1.0,
                    }),
                    ..Default::default()
                }],
                selected: Some(1),
                ..Default::default()
            };
            for image in [false, true] {
                if image {
                    view.snapshot.sessions[0].artwork = Some(std::sync::Arc::new(Artwork {
                        width: 160,
                        height: 90,
                        bgra: [0x70, 0x55, 0x35, 0xff].repeat(160 * 90),
                    }));
                }
                surface
                    .draw_media(r, scale, false, &typography, &view)
                    .unwrap();
                // SAFETY: draw_media flushes GDI; only reads the owned DIB.
                let pixels =
                    unsafe { std::slice::from_raw_parts(surface.pixels, (w * h) as usize) };
                assert_eq!(pixels[0], 0);
                assert_eq!(pixels[(w * h - 1) as usize], 0);
                assert!(pixels.iter().all(|p| (p & 255) <= p >> 24
                    && ((p >> 8) & 255) <= p >> 24
                    && ((p >> 16) & 255) <= p >> 24));
                if scale == 1.25
                    && let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR")
                {
                    let dir = std::path::PathBuf::from(dir);
                    std::fs::create_dir_all(&dir).unwrap();
                    surface
                        .save_preview(
                            &dir.join(if image {
                                "media-art.bmp"
                            } else {
                                "media-fallback.bmp"
                            }),
                            0xe9edf2,
                        )
                        .unwrap();
                }
            }
            view.snapshot.sessions[0].title.clear();
            view.snapshot.sessions[0].artist.clear();
            view.snapshot.sessions[0].timeline = None;
            view.snapshot.sessions[0].capabilities = Capabilities::default();
            surface
                .draw_media(r, scale, false, &typography, &view)
                .unwrap();
            let baseline = counts();
            for _ in 0..100 {
                surface
                    .draw_media(r, scale, false, &typography, &view)
                    .unwrap();
            }
            assert_eq!(
                counts(),
                baseline,
                "media redraw must not retain GDI/USER objects"
            );
            view.snapshot = Snapshot::default();
            surface
                .draw_media(r, scale, false, &typography, &view)
                .unwrap();
            if scale == 1.25
                && let Some(dir) = std::env::var_os("ISLAND_PREVIEW_DIR")
            {
                surface
                    .save_preview(
                        &std::path::PathBuf::from(dir).join("media-empty.bmp"),
                        0xe9edf2,
                    )
                    .unwrap();
            }
        }
    }
    use windows_sys::Win32::System::Threading::{
        GR_GDIOBJECTS, GR_USEROBJECTS, GetCurrentProcess, GetGuiResources,
    };

    #[test]
    fn native_text_does_not_damage_transparent_corners() {
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        let output = std::env::var_os("ISLAND_PREVIEW_DIR").map(std::path::PathBuf::from);
        if let Some(path) = &output {
            std::fs::create_dir_all(path).unwrap();
        }
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let fonts = Typography::new(scale).unwrap();
            for progress in [0.0, 0.83, 1.0] {
                let (w, h, r) = island_ui::dimensions(progress, scale);
                let mut surface = Surface::new(w, h).unwrap();
                surface.draw(r, scale, progress, false, &fonts).unwrap();
                // SAFETY: draw() flushed GDI, surface owns all pixels through this loop.
                let pixels =
                    unsafe { std::slice::from_raw_parts(surface.pixels, (w * h) as usize) };
                assert_eq!(pixels[0], 0);
                assert_eq!(pixels[(w * h - 1) as usize], 0);
                for &pixel in pixels {
                    let alpha = pixel >> 24;
                    assert!(
                        (pixel & 255) <= alpha
                            && ((pixel >> 8) & 255) <= alpha
                            && ((pixel >> 16) & 255) <= alpha
                    );
                }
                if let Some(path) = &output {
                    let name = format!(
                        "satin-{}-{}.bmp",
                        (scale * 100.0) as i32,
                        (progress * 100.0) as i32
                    );
                    surface.save_preview(&path.join(name), 0xe9edf2).unwrap();
                }
            }
        }
    }

    #[test]
    fn repeated_animation_surfaces_release_gdi_resources() {
        let _guard = crate::NATIVE_TEST_LOCK.lock().unwrap();
        let typography = Typography::new(1.25).expect("font cache");
        // No window, input injection or global setting: exercise only the real raster resources.
        let cycle = |samples: &mut Vec<f64>| {
            for step in (0..=16).chain((0..16).rev()) {
                let frame_started = std::time::Instant::now();
                let progress = step as f64 / 16.0;
                let (width, height, radius) = island_ui::dimensions(progress, 1.25);
                let mut surface = Surface::new(width, height).expect("DIB allocation");
                surface
                    .draw(radius, 1.25, progress, false, &typography)
                    .expect("native draw");
                drop(surface);
                samples.push(frame_started.elapsed().as_secs_f64() * 1000.0);
            }
        };
        cycle(&mut Vec::new()); // Warm up GDI/font caches before establishing the baseline.
        // SAFETY: pseudo-handle is valid for querying this test process; no ownership transfer.
        let counts = || unsafe {
            let process = GetCurrentProcess();
            (
                GetGuiResources(process, GR_GDIOBJECTS),
                GetGuiResources(process, GR_USEROBJECTS),
            )
        };
        let baseline = counts();
        assert!(baseline.0 > 0, "GDI resource counters unavailable");
        let started = std::time::Instant::now();
        let mut samples = Vec::with_capacity(3300);
        for checkpoint in 1..=4 {
            for _ in 0..25 {
                cycle(&mut samples);
            }
            let current = counts();
            println!(
                "raster cycles={} baseline={baseline:?} current={current:?}",
                checkpoint * 25
            );
            assert_eq!(current, baseline, "GDI/USER resources leaked");
        }
        println!(
            "100 raster cycles elapsed={:?}; no window presentation measured",
            started.elapsed()
        );
        samples.sort_by(f64::total_cmp);
        println!(
            "raster allocation/draw/drop samples={} median_ms={:.3} p95_ms={:.3} max_ms={:.3}",
            samples.len(),
            samples[samples.len() / 2],
            samples[samples.len() * 95 / 100],
            samples[samples.len() - 1]
        );
    }
}
