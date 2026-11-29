//! The displays Windows has, and which of them the dock belongs on.
//!
//! A display is remembered by the monitor itself (its device path), not by
//! its place in a list: plugging or unplugging another reorders the list.

/// A connected display.
#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    /// The monitor's device path, the same each time it is plugged in here.
    pub id: String,
    pub primary: bool,
    /// Left edge, for ordering.
    pub left: i32,
}

/// Where the dock was asked to be: 0 is whichever display is the main one;
/// otherwise the monitor with this id. (Before 0.2 only the place in the
/// list was kept; the id is learned from it.)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    pub index: usize,
    pub id: Option<String>,
}

/// The make and model part of a device path.
fn model(id: &str) -> Option<&str> {
    id.split('#').nth(1).filter(|m| !m.is_empty())
}

impl Target {
    /// Which of `displays` (main first) to use. A monitor that isn't
    /// connected leaves the dock on the main display until it is; the same
    /// model on another port counts as the same monitor when it is the only
    /// one of its kind.
    pub fn choose(&self, displays: &[Display]) -> usize {
        if self.index == 0 {
            return 0;
        }
        let Some(id) = self.id.as_deref() else {
            return if self.index < displays.len() {
                self.index
            } else {
                0
            };
        };
        if let Some(i) = displays.iter().position(|d| d.id == id) {
            return i;
        }
        let same: Vec<usize> = match model(id) {
            Some(m) => (0..displays.len())
                .filter(|i| model(&displays[*i].id) == Some(m))
                .collect(),
            None => Vec::new(),
        };
        match same[..] {
            [only] => only,
            _ => 0,
        }
    }

    /// The id to remember, when only a place in the list is known and that
    /// place exists now.
    pub fn learn(&self, displays: &[Display]) -> Option<String> {
        if self.index == 0 || self.id.is_some() {
            return None;
        }
        displays
            .get(self.index)
            .map(|d| d.id.clone())
            .filter(|id| !id.is_empty())
    }

    /// Whether the monitor asked for is connected.
    pub fn connected(&self, displays: &[Display]) -> bool {
        match (self.index, self.id.as_deref()) {
            (0, _) => true,
            (i, None) => i < displays.len(),
            (_, Some(id)) => {
                self.choose(displays) != 0 || displays.first().is_some_and(|d| d.id == id)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(id: &str, primary: bool) -> Display {
        Display {
            id: format!(r"\\?\DISPLAY#{id}#{{x}}"),
            primary,
            left: 0,
        }
    }

    fn path(id: &str) -> String {
        d(id, false).id
    }

    fn on(id: &str) -> Target {
        Target {
            index: 2,
            id: Some(path(id)),
        }
    }

    #[test]
    fn unplugging_falls_back_to_the_laptop_and_plugging_in_returns() {
        let t = on("DELB#5&UID3");
        let docked = [
            d("BOE#4&UID1", true),
            d("DELA#5&UID2", false),
            d("DELB#5&UID3", false),
        ];
        let laptop = [d("BOE#4&UID1", true)];
        assert_eq!(t.choose(&docked), 2);
        assert!(t.connected(&docked));
        assert_eq!(t.choose(&laptop), 0);
        assert!(!t.connected(&laptop));
        assert_eq!(t.choose(&docked), 2);
    }

    #[test]
    fn the_monitor_is_followed_when_the_list_reorders() {
        // Docked, the external became the main display and the laptop last.
        let t = on("DELB#5&UID3");
        let list = [d("DELB#5&UID3", true), d("BOE#4&UID1", false)];
        assert_eq!(t.choose(&list), 0);
        assert!(t.connected(&list));
        // Another monitor now sits where it used to be listed.
        let list = [
            d("BOE#4&UID1", true),
            d("DELB#5&UID3", false),
            d("LG#5&UID9", false),
        ];
        assert_eq!(t.choose(&list), 1);
    }

    #[test]
    fn another_port_is_the_same_monitor_unless_there_are_twins() {
        let t = on("DELB#5&UID3");
        assert_eq!(
            t.choose(&[d("BOE#4&UID1", true), d("DELB#7&UID8", false)]),
            1
        );
        let twins = [
            d("BOE#4&UID1", true),
            d("DELB#7&UID8", false),
            d("DELB#7&UID9", false),
        ];
        assert_eq!(t.choose(&twins), 0);
    }

    #[test]
    fn main_follows_the_main_display() {
        let t = Target::default();
        assert_eq!(
            t.choose(&[d("DELA#5&UID2", true), d("BOE#4&UID1", false)]),
            0
        );
        assert!(t.connected(&[]));
    }

    #[test]
    fn an_old_place_in_the_list_is_learned_once_it_exists() {
        let t = Target { index: 2, id: None };
        let laptop = [d("BOE#4&UID1", true)];
        assert_eq!((t.choose(&laptop), t.learn(&laptop)), (0, None));
        let docked = [
            d("BOE#4&UID1", true),
            d("DELA#5&UID2", false),
            d("DELB#5&UID3", false),
        ];
        assert_eq!(t.learn(&docked), Some(path("DELB#5&UID3")));
        assert_eq!(on("DELB#5&UID3").learn(&docked), None);
    }
}
