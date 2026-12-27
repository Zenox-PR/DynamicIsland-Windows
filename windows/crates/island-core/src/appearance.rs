//! User-facing display preferences. Plain values, validated on load.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Accent {
    #[default]
    Ice,
    Mint,
    Amber,
    Violet,
    White,
}
impl Accent {
    pub const ALL: [Self; 5] = [
        Self::Ice,
        Self::Mint,
        Self::Amber,
        Self::Violet,
        Self::White,
    ];
    pub fn color(self) -> u32 {
        match self {
            Self::Ice => 0x0a84ff,
            Self::Mint => 0x63e6e2,
            Self::Amber => 0xff9f0a,
            Self::Violet => 0xbf5af2,
            Self::White => 0xd1d1d6,
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Ice => "ice",
            Self::Mint => "mint",
            Self::Amber => "amber",
            Self::Violet => "violet",
            Self::White => "white",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Ice => "Bleu",
            Self::Mint => "Menthe",
            Self::Amber => "Orange",
            Self::Violet => "Violet",
            Self::White => "Graphite",
        }
    }
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == key)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    #[default]
    Normal,
    Fast,
    Off,
}
impl Motion {
    pub const ALL: [Self; 3] = [Self::Normal, Self::Fast, Self::Off];
    pub fn key(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Fast => "fast",
            Self::Off => "off",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normales",
            Self::Fast => "Rapides",
            Self::Off => "Désactivées",
        }
    }
    pub fn parse(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|m| m.key() == key)
    }
}

/// Size of the whole island, as a percentage of the reference dimensions.
pub const ZOOMS: [u32; 4] = [90, 100, 115, 130];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Appearance {
    pub zoom: u32,
    pub accent: Accent,
    pub motion: Motion,
    /// Internal banners and the timer notification; false is the silent mode.
    pub alerts: bool,
    /// Resting the pointer on the compact island opens it.
    pub hover_open: bool,
    /// Clicks on the closed island reach the window behind; resting on it opens it.
    pub click_through: bool,
    /// The compact island shows the countdown, the music or the time.
    pub compact_info: bool,
    /// Full-screen player while the user is away and music plays.
    pub ambient: bool,
    /// Album cover as the Windows lock-screen picture while music plays. Off until asked.
    pub lock_cover: bool,
    /// Windows Hello before showing the clipboard and files pages.
    pub protect: bool,
}
impl Default for Appearance {
    fn default() -> Self {
        Self {
            zoom: 100,
            accent: Accent::default(),
            motion: Motion::default(),
            alerts: true,
            hover_open: true,
            click_through: true,
            compact_info: true,
            ambient: true,
            lock_cover: false,
            protect: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keys_roundtrip_and_defaults_match_the_validated_design() {
        for accent in Accent::ALL {
            assert_eq!(Accent::parse(accent.key()), Some(accent));
        }
        for motion in Motion::ALL {
            assert_eq!(Motion::parse(motion.key()), Some(motion));
        }
        assert!(Accent::parse("rouge").is_none() && Motion::parse("").is_none());
        let default = Appearance::default();
        assert_eq!((default.zoom, default.accent.color()), (100, 0x0a84ff));
        assert!(default.alerts && ZOOMS.contains(&default.zoom));
        assert!(
            !default.lock_cover,
            "the user's picture is never replaced unasked"
        );
    }
}
