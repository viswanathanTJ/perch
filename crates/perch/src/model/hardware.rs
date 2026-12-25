//! What is known about the machine's parts, and so which pages it gets.
use super::Page;
use perch_proto::{Hardware, SensorKind, Totals};

#[derive(Debug, Default)]
pub enum HardwareState {
    /// Not answered yet.
    #[default]
    Waiting,
    Ready(Box<Hardware>),
    /// An older `perchd`, without `GetHardware`.
    Unsupported,
}

impl HardwareState {
    pub fn get(&self) -> Option<&Hardware> {
        match self {
            HardwareState::Ready(hardware) => Some(hardware),
            HardwareState::Waiting | HardwareState::Unsupported => None,
        }
    }

    /// A page for a part the machine lacks is left out. Until the machine has answered,
    /// only the page on screen stays, so that nothing appears and then goes.
    pub fn lists(&self, page: Page, totals: &Totals, current: Page) -> bool {
        let has = |test: fn(&Hardware) -> bool| match self {
            HardwareState::Waiting => page == current,
            HardwareState::Unsupported => false,
            HardwareState::Ready(hardware) => test(hardware),
        };
        match page {
            Page::Gpu => has(|h| !h.gpus.is_empty()),
            Page::Battery => totals.battery.is_some() || has(|h| !h.batteries.is_empty()),
            Page::Temperature => {
                totals.temp_c.is_some()
                    || has(|h| h.sensors.iter().any(|s| s.kind == SensorKind::Temperature))
            }
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use perch_proto::fixtures;

    #[test]
    fn a_part_the_machine_lacks_has_no_page() {
        let none = HardwareState::Ready(Box::default());
        let totals = Totals::default();
        for page in [Page::Gpu, Page::Battery, Page::Temperature] {
            assert!(!none.lists(page, &totals, page));
            assert!(!HardwareState::Waiting.lists(page, &totals, Page::Overview));
            assert!(HardwareState::Waiting.lists(page, &totals, page));
        }
        let all = HardwareState::Ready(Box::new(fixtures::hardware()));
        for page in Page::ALL {
            assert!(all.lists(page, &fixtures::totals(), Page::Overview));
        }
    }
}
