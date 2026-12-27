//! Compile-time module catalog and navigation; no native resources or visibility changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModuleId {
    Media,
    Timer,
    Launcher,
    System,
    Clipboard,
    Files,
}
pub struct Descriptor {
    pub id: ModuleId,
    pub label: &'static str,
}
pub const CATALOG: &[Descriptor] = &[
    Descriptor {
        id: ModuleId::Media,
        label: "Multimédia",
    },
    Descriptor {
        id: ModuleId::Timer,
        label: "Pomodoro / Minuteur",
    },
    Descriptor {
        id: ModuleId::Launcher,
        label: "Raccourcis",
    },
    Descriptor {
        id: ModuleId::System,
        label: "Informations système",
    },
    Descriptor {
        id: ModuleId::Clipboard,
        label: "Presse-papiers",
    },
    Descriptor {
        id: ModuleId::Files,
        label: "Fichiers",
    },
];
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    Home,
    #[default]
    Media,
    Timer,
    Launcher,
    System,
    Clipboard,
    Files,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Modules {
    pub media_enabled: bool,
    pub timer_enabled: bool,
    pub launcher_enabled: bool,
    pub system_enabled: bool,
    /// Consent: false until the user explicitly accepts the clipboard history.
    pub clipboard_enabled: bool,
    pub files_enabled: bool,
    pub page: Page,
}
impl Default for Modules {
    fn default() -> Self {
        Self {
            media_enabled: true,
            timer_enabled: true,
            launcher_enabled: true,
            system_enabled: true,
            clipboard_enabled: false,
            files_enabled: true,
            page: Page::Media,
        }
    }
}
impl Modules {
    pub fn enabled(&self, id: ModuleId) -> bool {
        match id {
            ModuleId::Media => self.media_enabled,
            ModuleId::Timer => self.timer_enabled,
            ModuleId::Launcher => self.launcher_enabled,
            ModuleId::System => self.system_enabled,
            ModuleId::Clipboard => self.clipboard_enabled,
            ModuleId::Files => self.files_enabled,
        }
    }
    fn available(&self, page: Page) -> bool {
        match page {
            Page::Home => true,
            Page::Media => self.media_enabled,
            Page::Timer => self.timer_enabled,
            Page::Launcher => self.launcher_enabled,
            Page::System => self.system_enabled,
            Page::Clipboard => self.clipboard_enabled,
            Page::Files => self.files_enabled,
        }
    }
    /// Falls back to Home when the current page belongs to a disabled module.
    pub fn normalize(&mut self) {
        if !self.available(self.page) {
            self.page = Page::Home;
        }
    }
    pub fn navigate(&mut self, page: Page) -> bool {
        if !self.available(page) {
            return false;
        }
        let changed = self.page != page;
        self.page = page;
        changed
    }
    pub fn set_enabled(&mut self, id: ModuleId, enabled: bool) {
        match id {
            ModuleId::Media => self.media_enabled = enabled,
            ModuleId::Timer => self.timer_enabled = enabled,
            ModuleId::Launcher => self.launcher_enabled = enabled,
            ModuleId::System => self.system_enabled = enabled,
            ModuleId::Clipboard => self.clipboard_enabled = enabled,
            ModuleId::Files => self.files_enabled = enabled,
        }
        self.normalize();
    }
    pub fn media_visible(&self) -> bool {
        self.media_enabled && self.page == Page::Media
    }
    pub fn timer_visible(&self) -> bool {
        self.timer_enabled && self.page == Page::Timer
    }
    pub fn launcher_visible(&self) -> bool {
        self.launcher_enabled && self.page == Page::Launcher
    }
    pub fn system_visible(&self) -> bool {
        self.system_enabled && self.page == Page::System
    }
    pub fn clipboard_visible(&self) -> bool {
        self.clipboard_enabled && self.page == Page::Clipboard
    }
    pub fn files_visible(&self) -> bool {
        self.files_enabled && self.page == Page::Files
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn disable_falls_back_without_selecting_an_unavailable_module() {
        let mut modules = Modules::default();
        assert!(modules.media_visible());
        modules.set_enabled(ModuleId::Media, false);
        assert_eq!(modules.page, Page::Home);
        assert!(!modules.navigate(Page::Media));
        modules.set_enabled(ModuleId::Media, true);
        assert_eq!(modules.page, Page::Home); // activation never opens a module implicitly
        assert!(modules.navigate(Page::Media));
        assert_eq!(CATALOG.len(), 6);
        assert!(!modules.clipboard_enabled && !modules.navigate(Page::Clipboard)); // only implemented modules are advertised
        assert!(modules.navigate(Page::Timer));
        modules.set_enabled(ModuleId::Media, false);
        assert_eq!(modules.page, Page::Timer);
        modules.set_enabled(ModuleId::Timer, false);
        assert_eq!(modules.page, Page::Home);
        assert!(!modules.navigate(Page::Timer));
    }
}
