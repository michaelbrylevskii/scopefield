use anyhow::{Result, ensure};
use gst::prelude::*;

use super::options::AudioInput;
use crate::i18n::tr;

const TEST_INPUT_ID: &str = "test-tone";

pub struct Inputs {
    test: bool,
    provider: Option<gst::DeviceProvider>,
    started: bool,
    choices: Vec<(AudioInput, String)>,
}

impl Inputs {
    pub fn new(test: bool) -> Self {
        Self {
            test,
            provider: (!test)
                .then(|| gst::DeviceProviderFactory::by_name("pulsedeviceprovider"))
                .flatten(),
            started: false,
            choices: Vec::new(),
        }
    }

    pub fn refresh(&mut self) {
        if !self.started
            && let Some(provider) = &self.provider
        {
            self.started = provider.start().is_ok();
        }
        self.choices = self.discover();
    }

    pub fn choices(&self) -> &[(AudioInput, String)] {
        &self.choices
    }

    fn discover(&self) -> Vec<(AudioInput, String)> {
        if self.test {
            return vec![
                (AudioInput::System, tr("System default input").into()),
                (
                    AudioInput::Device(TEST_INPUT_ID.into()),
                    tr("Test tone").into(),
                ),
            ];
        }
        let Some(provider) = self.provider.as_ref().filter(|_| self.started) else {
            return Vec::new();
        };
        let mut devices = provider
            .devices()
            .iter()
            .filter(|device| device.has_classes("Audio/Source"))
            .filter_map(|device| {
                let source = device.create_element(None).ok()?;
                let id = source.property::<Option<String>>("device")?;
                (!id.ends_with(".monitor")).then(|| (id, device.display_name().to_string()))
            })
            .collect::<Vec<_>>();
        devices.sort_unstable_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let default =
            (!devices.is_empty()).then(|| (AudioInput::System, tr("System default input").into()));
        default
            .into_iter()
            .chain(
                devices
                    .into_iter()
                    .map(|(id, label)| (AudioInput::Device(id), label)),
            )
            .collect()
    }

    pub fn source(&self, input: &AudioInput) -> Result<gst::Element> {
        ensure!(
            self.choices.iter().any(|(choice, _)| choice == input),
            "{}",
            tr("Choose an available audio input or turn audio off")
        );
        if self.test {
            return Ok(gst::ElementFactory::make("audiotestsrc")
                .property("is-live", true)
                .build()?);
        }
        let mut source =
            gst::ElementFactory::make("pulsesrc").property("client-name", "Scopefield");
        if let AudioInput::Device(id) = input {
            source = source.property("device", id);
        }
        Ok(source.build()?)
    }
}

impl Drop for Inputs {
    fn drop(&mut self) {
        if self.started
            && let Some(provider) = &self.provider
        {
            provider.stop();
        }
    }
}
