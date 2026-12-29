//! Which kanata a change is for ([ADR 0029](../../../docs/adr/0029-a-preset-per-keyboard.md)): the default instance, which
//! runs on every keyboard with no preset of its own, or a claimed keyboard's, named by the number the app gave it at the
//! claim. The id names the unit (`kanata-gui-kanata@<id>.service`) and the generated config (`active@<id>.kbd`); a
//! keyboard's name never does, since it is untrusted text of any length.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The instance's name in the default instance's unit and files.
const DEFAULT: &str = "default";

/// One kanata instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
pub enum InstanceId {
    /// The default instance: every keyboard that has no claim.
    #[default]
    Default,
    /// The instance of a claimed keyboard, numbered from 1.
    Keyboard(u32),
}

impl InstanceId {
    /// What follows the `@` of its unit: `default` or the number.
    #[must_use]
    pub fn key(self) -> String {
        match self {
            Self::Default => DEFAULT.to_owned(),
            Self::Keyboard(n) => n.to_string(),
        }
    }

    /// The instance a [`InstanceId::key`] names; `None` for any other text, a number of 0 among it.
    #[must_use]
    pub fn parse(key: &str) -> Option<Self> {
        if key == DEFAULT {
            return Some(Self::Default);
        }
        // a number as the app writes it: digits only, with no sign or leading zero
        if key.starts_with('0') || !key.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        key.parse().ok().map(Self::Keyboard)
    }

    /// Whether it is a claimed keyboard's.
    #[must_use]
    pub const fn is_keyboard(self) -> bool {
        matches!(self, Self::Keyboard(_))
    }
}

impl fmt::Display for InstanceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.key())
    }
}

impl Serialize for InstanceId {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.key())
    }
}

impl<'de> Deserialize<'de> for InstanceId {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let key = String::deserialize(deserializer)?;
        Self::parse(&key)
            .ok_or_else(|| serde::de::Error::custom(format!("{key:?} is not an instance")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_odd_ones_are_refused() {
        for id in [
            InstanceId::Default,
            InstanceId::Keyboard(1),
            InstanceId::Keyboard(42),
        ] {
            assert_eq!(InstanceId::parse(&id.key()), Some(id));
        }
        for bad in ["", "0", "01", "-1", "+1", "x", "default ", "4294967296"] {
            assert_eq!(InstanceId::parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn it_is_a_string_in_toml() {
        #[derive(Serialize, Deserialize, PartialEq, Debug)]
        struct Holder {
            instance: InstanceId,
        }
        let text = toml::to_string(&Holder {
            instance: InstanceId::Keyboard(3),
        })
        .unwrap();
        assert_eq!(text, "instance = \"3\"\n");
        let back: Holder = toml::from_str("instance = \"default\"").unwrap();
        assert_eq!(back.instance, InstanceId::Default);
        assert!(toml::from_str::<Holder>("instance = \"0\"").is_err());
    }
}
