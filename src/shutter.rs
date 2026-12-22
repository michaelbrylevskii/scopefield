use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime},
};

use evdev::{Device, EventSummary, KeyCode};
use serde::{Deserialize, Serialize};

const DOUBLE: Duration = Duration::from_millis(280);
const HOLD: Duration = Duration::from_millis(550);

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub enum Action {
    Off,
    Photo,
    ToggleVideo,
    WhileHeld,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Button {
    device: String,
    code: u16,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(default)]
pub struct Shutter {
    pub single: Action,
    pub double: Action,
    pub long: Action,
    pub button: Option<Button>,
}

impl Default for Shutter {
    fn default() -> Self {
        Self {
            single: Action::Photo,
            double: Action::ToggleVideo,
            long: Action::WhileHeld,
            button: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Run(Action),
    Released,
}

#[derive(Default)]
pub struct Gesture {
    down: Option<Instant>,
    single_due: Option<Instant>,
    second: bool,
    held: bool,
}

impl Gesture {
    pub fn edge(&mut self, now: Instant, pressed: bool, bindings: &Shutter) -> Vec<Command> {
        let mut commands = self.tick(now, bindings);
        if pressed {
            if self.down.is_none() {
                self.down = Some(now);
                self.second = self.single_due.is_some();
            }
        } else if self.down.take().is_some() {
            if self.held {
                self.held = false;
                if bindings.long == Action::WhileHeld {
                    commands.push(Command::Released);
                }
            } else if self.second {
                self.single_due = None;
                push(&mut commands, bindings.double);
            } else if bindings.double == Action::Off {
                push(&mut commands, bindings.single);
            } else {
                self.single_due = Some(now + DOUBLE);
            }
            self.second = false;
        }
        commands
    }

    pub fn tick(&mut self, now: Instant, bindings: &Shutter) -> Vec<Command> {
        let mut commands = Vec::new();
        if let Some(down) = self.down {
            if !self.held
                && bindings.long != Action::Off
                && now.saturating_duration_since(down) >= HOLD
            {
                if self.single_due.take().is_some() {
                    push(&mut commands, bindings.single);
                }
                self.held = true;
                push(&mut commands, bindings.long);
            }
        } else if self.single_due.is_some_and(|due| now >= due) {
            self.single_due = None;
            push(&mut commands, bindings.single);
        }
        commands
    }
}

fn push(commands: &mut Vec<Command>, action: Action) {
    if action != Action::Off {
        commands.push(Command::Run(action));
    }
}

pub struct Edge {
    pub at: Instant,
    pub pressed: bool,
    pub button: Button,
}

#[derive(Default)]
pub struct Devices {
    devices: Vec<Device>,
    pub permission_denied: bool,
}

impl Devices {
    pub fn open(video: &Path) -> Self {
        let Some(name) = video.file_name() else {
            return Self::default();
        };
        let link = Path::new("/sys/class/video4linux")
            .join(name)
            .join("device");
        let Ok(location) = link.canonicalize() else {
            return Self::default();
        };
        let Some(usb) = location
            .ancestors()
            .find(|path| path.join("idVendor").is_file() && path.join("idProduct").is_file())
        else {
            return Self::default();
        };
        let locations = fs::read_dir("/sys/class/input")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                name.to_str()?.strip_prefix("event")?.parse::<u32>().ok()?;
                entry
                    .path()
                    .canonicalize()
                    .ok()?
                    .starts_with(usb)
                    .then(|| PathBuf::from("/dev/input").join(name))
            })
            .collect::<std::collections::BTreeSet<_>>();

        let mut result = Self::default();
        for path in locations {
            let device = Device::open(path).and_then(|device| {
                device.set_nonblocking(true)?;
                Ok(device)
            });
            match device {
                Ok(device) if device.supported_keys().is_some() => result.devices.push(device),
                Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                    result.permission_denied = true;
                }
                _ => {}
            }
        }
        result
    }

    pub fn has_buttons(&self) -> bool {
        !self.devices.is_empty()
    }

    pub fn has_binding(&self, selected: Option<&Button>) -> bool {
        self.devices
            .iter()
            .any(|dev| route(dev, selected).is_some())
    }

    pub fn events(&mut self, selected: Option<&Button>, learning: bool) -> (Vec<Edge>, bool) {
        let active = self
            .devices
            .iter()
            .position(|dev| route(dev, selected).is_some());
        let now = Instant::now();
        let wall = SystemTime::now();
        let mut index = 0;
        let mut disconnected = false;
        let mut edges = Vec::new();

        self.devices.retain_mut(|device| {
            let current = index;
            index += 1;
            let key = route(device, selected);
            let name = device.name().unwrap_or_default().to_owned();
            match device.fetch_events() {
                Ok(events) => {
                    for event in events {
                        let EventSummary::Key(_, code, value @ (0 | 1)) = event.destructure()
                        else {
                            continue;
                        };
                        if learning || (active == Some(current) && key == Some(code)) {
                            let elapsed =
                                wall.duration_since(event.timestamp()).unwrap_or_default();
                            edges.push(Edge {
                                at: now.checked_sub(elapsed).unwrap_or(now),
                                pressed: value == 1,
                                button: Button {
                                    device: name.clone(),
                                    code: code.0,
                                },
                            });
                        }
                    }
                    true
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => true,
                Err(_) => {
                    disconnected |= active == Some(current);
                    false
                }
            }
        });
        edges.sort_by_key(|edge| edge.at);
        (edges, disconnected)
    }
}

fn route(device: &Device, selected: Option<&Button>) -> Option<KeyCode> {
    let code = match selected {
        Some(button) if device.name().unwrap_or_default() == button.device => KeyCode(button.code),
        Some(_) => return None,
        None => KeyCode::KEY_CAMERA,
    };
    device.supported_keys()?.contains(code).then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_press_does_not_also_take_a_photo() {
        let bindings = Shutter::default();
        let mut gesture = Gesture::default();
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        assert!(gesture.edge(at(0), true, &bindings).is_empty());
        assert!(gesture.edge(at(30), false, &bindings).is_empty());
        assert!(gesture.edge(at(160), true, &bindings).is_empty());
        assert_eq!(
            gesture.edge(at(180), false, &bindings),
            [Command::Run(Action::ToggleVideo)]
        );
        assert!(gesture.tick(at(600), &bindings).is_empty());
    }

    #[test]
    fn holding_uses_press_and_release_without_a_short_action() {
        let bindings = Shutter::default();
        let mut gesture = Gesture::default();
        let now = Instant::now();
        assert!(gesture.edge(now, true, &bindings).is_empty());
        assert_eq!(
            gesture.tick(now + HOLD, &bindings),
            [Command::Run(Action::WhileHeld)]
        );
        assert!(gesture.edge(now + HOLD, true, &bindings).is_empty());
        assert_eq!(
            gesture.edge(now + HOLD + DOUBLE, false, &bindings),
            [Command::Released]
        );
    }

    #[test]
    fn single_press_is_immediate_when_double_is_disabled() {
        let bindings = Shutter {
            double: Action::Off,
            ..Shutter::default()
        };
        let mut gesture = Gesture::default();
        let now = Instant::now();
        assert!(gesture.edge(now, true, &bindings).is_empty());
        assert_eq!(
            gesture.edge(now + Duration::from_millis(30), false, &bindings),
            [Command::Run(Action::Photo)]
        );
    }

    #[test]
    fn single_press_waits_for_the_double_press_window() {
        let bindings = Shutter::default();
        let mut gesture = Gesture::default();
        let now = Instant::now();
        let release = now + Duration::from_millis(10);
        gesture.edge(now, true, &bindings);
        assert!(gesture.edge(release, false, &bindings).is_empty());
        assert!(
            gesture
                .tick(release + DOUBLE - Duration::from_millis(1), &bindings)
                .is_empty()
        );
        assert_eq!(
            gesture.tick(release + DOUBLE, &bindings),
            [Command::Run(Action::Photo)]
        );
    }
}
