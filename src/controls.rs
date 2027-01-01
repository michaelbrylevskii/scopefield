use std::{collections::BTreeMap, io};

use v4l::{
    Device,
    control::{Control as V4lControl, Value},
    v4l_sys::*,
    v4l2::{self, vidioc},
};

#[derive(Clone, Copy)]
pub enum Kind {
    Toggle,
    Integer,
    Menu(&'static [&'static str]),
}

const CONTROLS: &[(u32, &str, Kind)] = &[
    (
        V4L2_CID_EXPOSURE_AUTO,
        "Exposure mode",
        Kind::Menu(&[
            "Automatic",
            "Manual",
            "Shutter priority",
            "Aperture priority",
        ]),
    ),
    (V4L2_CID_EXPOSURE_ABSOLUTE, "Exposure time", Kind::Integer),
    (
        V4L2_CID_EXPOSURE_AUTO_PRIORITY,
        "Dynamic frame rate",
        Kind::Toggle,
    ),
    (V4L2_CID_AUTOGAIN, "Automatic gain", Kind::Toggle),
    (V4L2_CID_GAIN, "Gain", Kind::Integer),
    (
        V4L2_CID_AUTO_WHITE_BALANCE,
        "Automatic white balance",
        Kind::Toggle,
    ),
    (
        V4L2_CID_WHITE_BALANCE_TEMPERATURE,
        "White balance",
        Kind::Integer,
    ),
    (V4L2_CID_FOCUS_AUTO, "Autofocus", Kind::Toggle),
    (V4L2_CID_FOCUS_ABSOLUTE, "Focus", Kind::Integer),
    (
        V4L2_CID_POWER_LINE_FREQUENCY,
        "Flicker reduction",
        Kind::Menu(&["Off", "50 Hz", "60 Hz", "Automatic"]),
    ),
    (
        V4L2_CID_BACKLIGHT_COMPENSATION,
        "Backlight compensation",
        Kind::Integer,
    ),
    (V4L2_CID_BRIGHTNESS, "Brightness", Kind::Integer),
    (V4L2_CID_CONTRAST, "Contrast", Kind::Integer),
    (V4L2_CID_SHARPNESS, "Sharpness", Kind::Integer),
];

pub struct Control {
    pub id: u32,
    pub title: &'static str,
    pub kind: Kind,
    default: i64,
    pub min: i64,
    pub max: i64,
    pub step: i64,
    pub writable: bool,
    pub choices: Vec<(i64, &'static str)>,
}

impl Control {
    fn query(device: &Device, id: u32, title: &'static str, kind: Kind) -> Option<Self> {
        // The V4L2 query structs are integer/byte fields, with reserved fields set to zero.
        let mut query: v4l2_query_ext_ctrl = unsafe { std::mem::zeroed() };
        query.id = id;
        // The kernel receives a writable v4l2_query_ext_ctrl for this ioctl.
        unsafe {
            v4l2::ioctl(
                device.handle().fd(),
                vidioc::VIDIOC_QUERY_EXT_CTRL,
                (&raw mut query).cast(),
            )
        }
        .ok()?;
        if query.flags
            & (V4L2_CTRL_FLAG_DISABLED | V4L2_CTRL_FLAG_WRITE_ONLY | V4L2_CTRL_FLAG_READ_ONLY)
            != 0
        {
            return None;
        }
        let expected = match kind {
            Kind::Toggle => v4l2_ctrl_type_V4L2_CTRL_TYPE_BOOLEAN,
            Kind::Integer => v4l2_ctrl_type_V4L2_CTRL_TYPE_INTEGER,
            Kind::Menu(_) => v4l2_ctrl_type_V4L2_CTRL_TYPE_MENU,
        };
        if query.type_ != expected || query.maximum < query.minimum {
            return None;
        }
        let choices = match kind {
            Kind::Menu(names) => names
                .iter()
                .enumerate()
                .filter_map(|(index, &title)| {
                    let mut menu = v4l2_querymenu {
                        id,
                        index: index as u32,
                        __bindgen_anon_1: v4l2_querymenu__bindgen_ty_1 { name: [0; 32] },
                        reserved: 0,
                    };
                    // The kernel receives a writable v4l2_querymenu and reports sparse indices.
                    unsafe {
                        v4l2::ioctl(
                            device.handle().fd(),
                            vidioc::VIDIOC_QUERYMENU,
                            (&raw mut menu).cast(),
                        )
                    }
                    .ok()?;
                    Some((index as i64, title))
                })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        if matches!(kind, Kind::Menu(_)) && choices.is_empty() {
            return None;
        }
        Some(Self {
            id,
            title,
            kind,
            default: query.default_value,
            min: query.minimum,
            max: query.maximum,
            step: query.step.clamp(1, i32::MAX as u64) as i64,
            writable: query.flags & (V4L2_CTRL_FLAG_INACTIVE | V4L2_CTRL_FLAG_GRABBED) == 0,
            choices,
        })
    }

    pub fn read(&self, device: &Device) -> Option<i64> {
        match device.control(self.id).ok()?.value {
            Value::Integer(value) => Some(value),
            Value::Boolean(value) => Some(i64::from(value)),
            _ => None,
        }
    }

    fn accepts(&self, value: i64) -> bool {
        self.writable
            && match self.kind {
                Kind::Integer => {
                    (self.min..=self.max).contains(&value) && (value - self.min) % self.step == 0
                }
                Kind::Menu(_) => self.choices.iter().any(|(index, _)| *index == value),
                Kind::Toggle => matches!(value, 0 | 1),
            }
    }

    pub fn write(&self, device: &Device, value: i64) -> io::Result<()> {
        if !self.accepts(value) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Unsupported camera control value",
            ));
        }
        let value = match self.kind {
            Kind::Toggle => Value::Boolean(value != 0),
            _ => Value::Integer(value),
        };
        device.set_control(V4lControl { id: self.id, value })
    }
}

pub fn list(device: &Device) -> Vec<Control> {
    CONTROLS
        .iter()
        .filter_map(|&(id, title, kind)| Control::query(device, id, title, kind))
        .collect()
}

pub fn find(device: &Device, id: u32) -> Option<Control> {
    let &(_, title, kind) = CONTROLS.iter().find(|item| item.0 == id)?;
    Control::query(device, id, title, kind)
}

// The open file descriptor stays tied to the original camera even when its
// /dev/videoN node is reused. Only settings written in this session are undone.
pub struct Adjustments<D: Backend = Device> {
    device: D,
    changes: BTreeMap<u32, Change>,
}

struct Change {
    original: i64,
    applied: i64,
}

pub trait Backend {
    fn control(&self, id: u32) -> Option<Control>;
    fn read(&self, control: &Control) -> Option<i64>;
    fn write(&self, control: &Control, value: i64) -> io::Result<()>;
}

impl Backend for Device {
    fn control(&self, id: u32) -> Option<Control> {
        find(self, id)
    }

    fn read(&self, control: &Control) -> Option<i64> {
        control.read(self)
    }

    fn write(&self, control: &Control, value: i64) -> io::Result<()> {
        control.write(self, value)
    }
}

fn dependent(id: u32) -> Option<u32> {
    match id {
        V4L2_CID_EXPOSURE_AUTO => Some(V4L2_CID_EXPOSURE_ABSOLUTE),
        V4L2_CID_AUTOGAIN => Some(V4L2_CID_GAIN),
        V4L2_CID_AUTO_WHITE_BALANCE => Some(V4L2_CID_WHITE_BALANCE_TEMPERATURE),
        V4L2_CID_FOCUS_AUTO => Some(V4L2_CID_FOCUS_ABSOLUTE),
        _ => None,
    }
}

impl<D: Backend> Adjustments<D> {
    pub fn new(device: D) -> Self {
        Self {
            device,
            changes: BTreeMap::new(),
        }
    }

    pub fn device(&self) -> &D {
        &self.device
    }

    fn change(&mut self, id: u32, value: i64) -> io::Result<i64> {
        let control = self.device.control(id).ok_or(io::ErrorKind::NotFound)?;
        let before = self
            .device
            .read(&control)
            .ok_or(io::ErrorKind::NotConnected)?;
        if value == before {
            return Ok(value);
        }
        if let Some(manual) = dependent(id) {
            // An automatic mode can make the old manual value inaccessible.
            self.restore_one(manual);
        }
        self.device.write(&control, value)?;
        let applied = self.device.read(&control).unwrap_or(value);
        let change = self.changes.entry(id).or_insert(Change {
            original: before,
            applied: before,
        });
        if change.applied != before {
            change.original = before;
        }
        change.applied = applied;
        Ok(applied)
    }

    pub fn apply(&mut self, saved: &BTreeMap<u32, i64>) -> bool {
        // Query after each automatic setting because it can enable a manual control.
        let mut complete = true;
        for &(id, _, _) in CONTROLS {
            if let Some(&value) = saved.get(&id)
                && let Some(control) = self.device.control(id)
                && control.writable
            {
                complete &= control.accepts(value) && self.change(id, value).is_ok();
            }
        }
        complete
    }

    pub fn change_with_dependencies(
        &mut self,
        id: u32,
        value: i64,
        saved: &BTreeMap<u32, i64>,
    ) -> io::Result<(i64, bool)> {
        let applied = self.change(id, value)?;
        if let Some(manual) = dependent(id)
            && let Some(&value) = saved.get(&manual)
            && self
                .device
                .control(manual)
                .is_some_and(|control| control.accepts(value))
        {
            return Ok((applied, self.change(manual, value).is_ok()));
        }
        Ok((applied, true))
    }

    pub fn reset(&mut self) -> (BTreeMap<u32, i64>, bool) {
        let mut defaults = BTreeMap::new();
        let mut complete = true;
        for &(id, _, _) in CONTROLS {
            let Some(control) = self.device.control(id) else {
                continue;
            };
            if control.writable {
                match self.change(id, control.default) {
                    Ok(value) => {
                        defaults.insert(id, value);
                    }
                    Err(_) => complete = false,
                }
            }
        }
        (defaults, complete)
    }

    fn restore_one(&mut self, id: u32) {
        let Some(change) = self.changes.get(&id) else {
            return;
        };
        let Some(control) = self.device.control(id) else {
            return;
        };
        if !control.writable {
            return;
        }
        if self.device.read(&control) == Some(change.applied)
            && change.original != change.applied
            && self.device.write(&control, change.original).is_err()
        {
            return;
        }
        self.changes.remove(&id);
    }
}

impl<D: Backend> Drop for Adjustments<D> {
    fn drop(&mut self) {
        // First restore manual values while writable. Then restore automation
        // and retry any manual controls made writable by that transition.
        for _ in 0..2 {
            for &(id, _, _) in CONTROLS.iter().rev() {
                self.restore_one(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::cell::RefCell;

    struct CameraStub {
        values: RefCell<BTreeMap<u32, i64>>,
    }

    impl CameraStub {
        fn new() -> Self {
            Self {
                values: RefCell::new(BTreeMap::from([
                    (V4L2_CID_EXPOSURE_AUTO, 3),
                    (V4L2_CID_EXPOSURE_ABSOLUTE, 125),
                    (V4L2_CID_BRIGHTNESS, 110),
                ])),
            }
        }
    }

    impl Backend for &CameraStub {
        fn control(&self, id: u32) -> Option<Control> {
            let values = self.values.borrow();
            let default = match id {
                V4L2_CID_EXPOSURE_AUTO => 3,
                V4L2_CID_EXPOSURE_ABSOLUTE => 156,
                V4L2_CID_BRIGHTNESS => 128,
                _ => return None,
            };
            Some(Control {
                id,
                title: "Test",
                kind: Kind::Integer,
                default,
                min: 0,
                max: 255,
                step: 1,
                writable: id != V4L2_CID_EXPOSURE_ABSOLUTE || values[&V4L2_CID_EXPOSURE_AUTO] == 1,
                choices: vec![],
            })
        }

        fn read(&self, control: &Control) -> Option<i64> {
            self.values.borrow().get(&control.id).copied()
        }

        fn write(&self, control: &Control, value: i64) -> io::Result<()> {
            assert!(control.accepts(value));
            self.values.borrow_mut().insert(control.id, value);
            Ok(())
        }
    }

    #[test]
    fn camera_switch_restores_manual_controls_before_automatic_exposure() {
        let camera = CameraStub::new();
        let original = camera.values.borrow().clone();
        {
            let mut adjustments = Adjustments::new(&camera);
            assert!(adjustments.apply(&BTreeMap::from([
                (V4L2_CID_EXPOSURE_AUTO, 1),
                (V4L2_CID_EXPOSURE_ABSOLUTE, 23),
            ])));
            assert_eq!(camera.values.borrow()[&V4L2_CID_EXPOSURE_ABSOLUTE], 23);
            adjustments.change(V4L2_CID_BRIGHTNESS, 12).unwrap();
            adjustments.change(V4L2_CID_BRIGHTNESS, 42).unwrap();
        }
        assert_eq!(*camera.values.borrow(), original);
    }

    #[test]
    fn defaults_follow_the_driver_and_preserve_later_external_changes() {
        let camera = CameraStub::new();
        camera.values.borrow_mut().insert(V4L2_CID_EXPOSURE_AUTO, 1);
        {
            let mut adjustments = Adjustments::new(&camera);
            let (defaults, complete) = adjustments.reset();
            assert!(complete);
            assert_eq!(defaults[&V4L2_CID_BRIGHTNESS], 128);
            assert_eq!(defaults[&V4L2_CID_EXPOSURE_AUTO], 3);
            assert!(!defaults.contains_key(&V4L2_CID_EXPOSURE_ABSOLUTE));
            camera.values.borrow_mut().insert(V4L2_CID_BRIGHTNESS, 190);
        }
        assert_eq!(camera.values.borrow()[&V4L2_CID_BRIGHTNESS], 190);
        assert_eq!(camera.values.borrow()[&V4L2_CID_EXPOSURE_AUTO], 1);
    }

    #[test]
    fn switching_back_to_auto_restores_the_manual_value_while_it_is_writable() {
        let camera = CameraStub::new();
        let original = camera.values.borrow().clone();
        let mut changes = Adjustments::new(&camera);
        changes.change(V4L2_CID_EXPOSURE_AUTO, 1).unwrap();
        changes.change(V4L2_CID_EXPOSURE_ABSOLUTE, 20).unwrap();
        changes.change(V4L2_CID_EXPOSURE_AUTO, 3).unwrap();
        assert_eq!(*camera.values.borrow(), original);
    }

    #[test]
    fn changes_from_another_application_update_the_restore_point() {
        let camera = CameraStub::new();
        {
            let mut adjustments = Adjustments::new(&camera);
            adjustments.change(V4L2_CID_BRIGHTNESS, 145).unwrap();
            camera.values.borrow_mut().insert(V4L2_CID_BRIGHTNESS, 134);
            adjustments.change(V4L2_CID_BRIGHTNESS, 140).unwrap();
        }
        assert_eq!(camera.values.borrow()[&V4L2_CID_BRIGHTNESS], 134);
    }

    #[test]
    fn an_empty_profile_does_not_touch_the_camera() {
        let camera = CameraStub::new();
        let mut adjustments = Adjustments::new(&camera);
        assert!(adjustments.apply(&BTreeMap::new()));
        assert!(adjustments.changes.is_empty());
        camera.values.borrow_mut().remove(&V4L2_CID_BRIGHTNESS);
        assert!(adjustments.change(V4L2_CID_BRIGHTNESS, 42).is_err());
        assert!(adjustments.changes.is_empty());
    }

    #[test]
    fn control_values_respect_step_and_sparse_menu() {
        let mut control = Control {
            id: 1,
            title: "Test",
            kind: Kind::Integer,
            default: 3,
            min: 3,
            max: 15,
            step: 4,
            writable: true,
            choices: vec![],
        };
        assert!(control.accepts(3) && control.accepts(15));
        assert!(!control.accepts(12) && !control.accepts(1));
        control.kind = Kind::Menu(&["Off", "First", "Second"]);
        control.choices = vec![(0, "Off"), (2, "Second")];
        assert!(control.accepts(2) && !control.accepts(1));
        control.writable = false;
        assert!(!control.accepts(2));
    }
}
