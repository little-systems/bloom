//! Connected-device battery snapshots fed by the embedding shell (Bloom's Bluetooth worker).

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BudsLevels {
    pub left: Option<u8>,
    pub right: Option<u8>,
    pub case: Option<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DeviceBattery {
    pub name: String,
    /// "earbuds", "headphones", "speaker", "mouse", "keyboard", "gamepad", "phone", "watch",
    /// "computer" or "other".
    pub kind: String,
    /// Percent reported by Windows, when known.
    pub level: Option<u8>,
    pub charging: bool,
    /// Individual earbud/case levels when Bloom's buds worker reported them.
    pub buds: Option<BudsLevels>,
}

impl DeviceBattery {
    /// A single representative percent for the gauge: the device level or the average of the
    /// known bud/case parts.
    pub fn gauge_level(&self) -> Option<u8> {
        if let Some(level) = self.level {
            return Some(level.min(100));
        }
        let Some(buds) = &self.buds else {
            return None;
        };
        let parts: Vec<u8> = [buds.left, buds.right, buds.case]
            .into_iter()
            .flatten()
            .map(|value| value.min(100))
            .collect();
        if parts.is_empty() {
            None
        } else {
            Some((parts.iter().map(|v| *v as u32).sum::<u32>() / parts.len() as u32) as u8)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauge_level_prefers_device_level_then_averages_buds() {
        let mut device = DeviceBattery::default();
        assert_eq!(device.gauge_level(), None);
        device.buds = Some(BudsLevels {
            left: Some(80),
            right: Some(90),
            case: None,
        });
        assert_eq!(device.gauge_level(), Some(85));
        device.level = Some(64);
        assert_eq!(device.gauge_level(), Some(64));
    }
}
