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
    (V4L2_CID_BRIGHTNESS, "Brightness", Kind::Integer),
    (V4L2_CID_CONTRAST, "Contrast", Kind::Integer),
    (V4L2_CID_SHARPNESS, "Sharpness", Kind::Integer),
];

pub struct Control {
    pub id: u32,
    pub title: &'static str,
    pub kind: Kind,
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

pub fn restore(device: &Device, saved: &BTreeMap<u32, i64>) -> bool {
    let mut complete = true;
    for &(id, title, kind) in CONTROLS {
        if let Some(&value) = saved.get(&id)
            && let Some(control) = Control::query(device, id, title, kind)
            && control.accepts(value)
            && control.read(device) != Some(value)
        {
            complete &= control.write(device, value).is_ok();
        }
    }
    complete
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_values_respect_step_and_sparse_menu() {
        let mut control = Control {
            id: 1,
            title: "Test",
            kind: Kind::Integer,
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
