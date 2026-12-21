#[cfg(feature = "image")]
pub mod image;
#[cfg(feature = "image")]
pub use image::*;

pub mod markup;

use cosmic::widget::{Icon, icon};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap, convert::Infallible, fmt, path::PathBuf, str::FromStr, time::SystemTime,
};

/// The most action buttons a card shows.
pub const MAX_BUTTONS: usize = 3;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<(ActionId, String)>,
    pub hints: Vec<Hint>,
    pub expire_timeout: i32,
    pub time: SystemTime,
}

impl Notification {
    #[allow(clippy::too_many_arguments)]
    #[cfg(feature = "zbus_notifications")]
    pub fn new(
        app_name: &str,
        id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<&str>,
        hints: HashMap<&str, zbus::zvariant::Value<'_>>,
        expire_timeout: i32,
    ) -> Self {
        let actions = actions
            .chunks_exact(2)
            .map(|a| (a[0].parse().unwrap(), a[1].to_string()))
            .collect();

        let hints = hints
            .into_iter()
            .filter_map(|(k, v)| match k {
                "action-icons" => bool::try_from(v).map(Hint::ActionIcons).ok(),
                "category" => String::try_from(v).map(Hint::Category).ok(),
                "desktop-entry" => String::try_from(v).map(Hint::DesktopEntry).ok(),
                "resident" => bool::try_from(v).map(Hint::Resident).ok(),
                "sound-file" => String::try_from(v)
                    .map(|s| Hint::SoundFile(PathBuf::from(s)))
                    .ok(),
                "sound-name" => String::try_from(v).map(Hint::SoundName).ok(),
                "suppress-sound" => bool::try_from(v).map(Hint::SuppressSound).ok(),
                "transient" => bool::try_from(v).map(Hint::Transient).ok(),
                "x" => i32::try_from(v).map(Hint::X).ok(),
                "y" => i32::try_from(v).map(Hint::Y).ok(),
                "urgency" => u8::try_from(v).map(Hint::Urgency).ok(),
                "image-path" | "image_path" => String::try_from(v).ok().map(|s| {
                    Hint::Image(
                        url::Url::parse(&s)
                            .ok()
                            .and_then(|u| u.to_file_path().ok())
                            .map_or(Image::Name(s), Image::File),
                    )
                }),
                "image-data" | "image_data" | "icon_data" => match v {
                    zbus::zvariant::Value::Structure(v) => match ImageData::try_from(v) {
                        Ok(mut image) => Some({
                            image = image.into_rgba();
                            Hint::Image(Image::Data {
                                width: image.width,
                                height: image.height,
                                data: image.data,
                            })
                        }),
                        Err(err) => {
                            tracing::warn!("Invalid image data: {}", err);
                            None
                        }
                    },
                    _ => {
                        tracing::warn!("Invalid value for hint: {}", k);
                        None
                    }
                },
                _ => {
                    tracing::warn!("Unknown hint: {}", k);
                    None
                }
            })
            .collect();

        Notification {
            id,
            app_name: app_name.to_string(),
            app_icon: app_icon.to_string(),
            summary: summary.to_string(),
            body: body.to_string(),
            actions,
            hints,
            expire_timeout,
            time: SystemTime::now(),
        }
    }

    /// The actions drawn as buttons under the text. `default` is not among them: it is what
    /// a click on the card itself does. Unlabelled actions have nothing to show, and more
    /// than three buttons would not fit the card.
    pub fn buttons(&self) -> impl Iterator<Item = &(ActionId, String)> {
        self.actions
            .iter()
            .filter(|(id, label)| *id != ActionId::Default && !label.is_empty())
            .take(MAX_BUTTONS)
    }

    pub fn transient(&self) -> bool {
        self.hints.contains(&Hint::Transient(true))
    }

    /// WMDE: the `suppress-sound` hint: the sender plays its own sound, or wants none.
    pub fn suppress_sound(&self) -> bool {
        self.hints.contains(&Hint::SuppressSound(true))
    }

    /// WMDE: the sound the sender asked for, `sound-file` before `sound-name`: an absolute
    /// path or a name in the sound theme.
    pub fn sound(&self) -> Option<String> {
        let file = self.hints.iter().find_map(|h| match h {
            Hint::SoundFile(path) => Some(path.to_string_lossy().into_owned()),
            _ => None,
        });
        file.or_else(|| {
            self.hints.iter().find_map(|h| match h {
                Hint::SoundName(name) => Some(name.clone()),
                _ => None,
            })
        })
    }

    pub fn category(&self) -> Option<&str> {
        self.hints.iter().find_map(|h| match h {
            Hint::Category(s) => Some(s.as_str()),
            _ => None,
        })
    }

    pub fn desktop_entry(&self) -> Option<&str> {
        self.hints.iter().find_map(|h| match h {
            Hint::DesktopEntry(s) => Some(s.as_str()),
            _ => None,
        })
    }

    pub fn urgency(&self) -> u8 {
        self.hints
            .iter()
            .find_map(|h| match h {
                Hint::Urgency(u) => Some(*u),
                _ => None,
            })
            .unwrap_or(1)
    }

    pub fn image(&self) -> Option<&Image> {
        self.hints.iter().find_map(|h| match h {
            Hint::Image(i) => Some(i),
            _ => None,
        })
    }

    pub fn notification_icon(&self) -> Option<Icon> {
        match self.image() {
            Some(Image::File(path)) => Some(icon::from_path(PathBuf::from(path)).icon()),
            Some(Image::Name(name)) => Some(icon::from_name(name.as_str()).icon()),
            Some(Image::Data {
                width,
                height,
                data,
            }) => Some(icon::from_raster_pixels(*width, *height, data.clone()).icon()),
            None => {
                if !self.app_icon.is_empty() {
                    // Handle file:// URLs in app_icon
                    if self.app_icon.starts_with("file://")
                        && let Ok(url) = url::Url::parse(&self.app_icon)
                        && let Ok(path) = url.to_file_path()
                    {
                        return Some(icon::from_path(path).icon());
                    }
                    // Otherwise treat as icon name
                    Some(icon::from_name(self.app_icon.as_str()).icon())
                } else {
                    None
                }
            }
        }
    }

    pub fn duration_since(&self) -> Option<std::time::Duration> {
        SystemTime::now().duration_since(self.time).ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ActionId {
    Default,
    Custom(String),
}

impl fmt::Display for ActionId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ActionId::Default => write!(f, "default"),
            ActionId::Custom(value) => write!(f, "{}", value),
        }
    }
}

impl FromStr for ActionId {
    type Err = Infallible;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "default" => ActionId::Default,
            s => ActionId::Custom(s.to_string()),
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Hint {
    ActionIcons(bool),
    Category(String),
    DesktopEntry(String),
    Image(Image),
    IconData(Vec<u8>),
    Resident(bool),
    SoundFile(PathBuf),
    SoundName(String),
    SuppressSound(bool),
    Transient(bool),
    Urgency(u8),
    X(i32),
    Y(i32),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]

pub enum Image {
    Name(String),
    File(PathBuf),
    /// RGBA
    Data {
        width: u32,
        height: u32,
        data: Vec<u8>,
    },
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CloseReason {
    Expired = 1,
    Dismissed = 2,
    CloseNotification = 3,
    Undefined = 4,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_actions(actions: &[(&str, &str)]) -> Notification {
        Notification {
            id: 1,
            app_name: String::new(),
            app_icon: String::new(),
            summary: String::new(),
            body: String::new(),
            actions: actions
                .iter()
                .map(|(id, label)| (id.parse().unwrap(), (*label).to_string()))
                .collect(),
            hints: Vec::new(),
            expire_timeout: -1,
            time: SystemTime::UNIX_EPOCH,
        }
    }

    fn labels(notification: &Notification) -> Vec<&str> {
        notification
            .buttons()
            .map(|(_, label)| label.as_str())
            .collect()
    }

    /// The default action stays on the card, the others become buttons in their order.
    #[test]
    fn the_default_action_is_not_a_button() {
        let n = with_actions(&[("default", "Open"), ("open", "Open"), ("eject", "Eject")]);
        assert_eq!(labels(&n), ["Open", "Eject"]);
    }

    #[test]
    fn an_unlabelled_action_is_not_a_button() {
        let n = with_actions(&[("open", ""), ("eject", "Eject")]);
        assert_eq!(labels(&n), ["Eject"]);
    }

    #[test]
    fn no_more_than_three_buttons() {
        let n = with_actions(&[("a", "A"), ("b", "B"), ("c", "C"), ("d", "D")]);
        assert_eq!(labels(&n), ["A", "B", "C"]);
    }
}
