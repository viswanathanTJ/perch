//! The sidebar's pages.
use perch_proto::CardKind;

/// In the order of the sidebar, which Ctrl+1..9, Ctrl+0 and Ctrl+- follow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Page {
    #[default]
    Overview,
    Apps,
    Processes,
    Startup,
    Installed,
    Cpu,
    Memory,
    Gpu,
    Disk,
    Network,
    Temperature,
    Battery,
}

impl Page {
    pub const ALL: [Page; 12] = [
        Page::Overview,
        Page::Apps,
        Page::Processes,
        Page::Startup,
        Page::Installed,
        Page::Cpu,
        Page::Memory,
        Page::Gpu,
        Page::Disk,
        Page::Network,
        Page::Temperature,
        Page::Battery,
    ];

    pub fn index(self) -> usize {
        self as usize
    }

    /// What `--tab` takes.
    pub fn name(self) -> &'static str {
        match self {
            Page::Overview => "overview",
            Page::Apps => "apps",
            Page::Processes => "processes",
            Page::Startup => "startup",
            Page::Installed => "installed",
            Page::Cpu => "cpu",
            Page::Memory => "memory",
            Page::Gpu => "gpu",
            Page::Disk => "disk",
            Page::Network => "network",
            Page::Temperature => "temperature",
            Page::Battery => "battery",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Apps => "Apps",
            Page::Processes => "Processes",
            Page::Startup => "Startup",
            Page::Installed => "Installed",
            Page::Cpu => "CPU",
            Page::Memory => "Memory",
            Page::Gpu => "GPU",
            Page::Disk => "Disk",
            Page::Network => "Network",
            Page::Temperature => "Temperature",
            Page::Battery => "Battery",
        }
    }

    pub fn icon(self) -> String {
        format!("perch-{}-symbolic", self.name())
    }

    /// Takes the older names too, which scripts and launchers may still use.
    pub fn from_name(name: &str) -> Option<Page> {
        match name {
            "dashboard" => Some(Page::Overview),
            "idle" => Some(Page::Apps),
            name => Page::ALL.into_iter().find(|p| p.name() == name),
        }
    }

    /// The part of the machine the page is about, which only resource pages have.
    pub fn resource(self) -> Option<CardKind> {
        match self {
            Page::Cpu => Some(CardKind::Cpu),
            Page::Memory => Some(CardKind::Memory),
            Page::Gpu => Some(CardKind::Gpu),
            Page::Disk => Some(CardKind::Disk),
            Page::Network => Some(CardKind::Network),
            Page::Temperature => Some(CardKind::Temperature),
            Page::Battery => Some(CardKind::Battery),
            Page::Overview | Page::Apps | Page::Processes | Page::Startup | Page::Installed => None,
        }
    }

    pub fn of_resource(kind: CardKind) -> Page {
        match kind {
            CardKind::Cpu => Page::Cpu,
            CardKind::Memory => Page::Memory,
            CardKind::Gpu => Page::Gpu,
            CardKind::Disk => Page::Disk,
            CardKind::Network => Page::Network,
            CardKind::Temperature => Page::Temperature,
            CardKind::Battery => Page::Battery,
            CardKind::Apps => Page::Apps,
        }
    }

    /// The page `steps` after this one among `shown`, wrapping at both ends.
    pub fn step(self, steps: isize, shown: &[Page]) -> Page {
        let at = shown.iter().position(|&p| p == self).unwrap_or(0) as isize;
        let len = shown.len().max(1) as isize;
        shown
            .get((at + steps).rem_euclid(len) as usize)
            .copied()
            .unwrap_or(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_page_is_found_by_its_name_and_its_place() {
        for (i, page) in Page::ALL.into_iter().enumerate() {
            assert_eq!(
                (Page::from_name(page.name()), page.index()),
                (Some(page), i)
            );
            if let Some(kind) = page.resource() {
                assert_eq!(Page::of_resource(kind), page);
            }
        }
    }

    #[test]
    fn stepping_skips_hidden_pages_and_wraps() {
        let shown = [Page::Overview, Page::Memory, Page::Battery];
        assert_eq!(Page::Memory.step(1, &shown), Page::Battery);
        assert_eq!(Page::Battery.step(1, &shown), Page::Overview);
        assert_eq!(Page::Overview.step(-1, &shown), Page::Battery);
    }
}
