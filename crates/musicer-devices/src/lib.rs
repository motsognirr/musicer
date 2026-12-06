//! Built-in devices (spec §7.9–§7.10) and the registry that creates them.

pub mod sine;

use musicer_engine_api::{DeviceDescriptor, Processor};

/// Every built-in device type.
pub fn descriptors() -> &'static [&'static DeviceDescriptor] {
    static ALL: [&DeviceDescriptor; 1] = [&sine::DESCRIPTOR];
    &ALL
}

pub fn descriptor(type_id: &str) -> Option<&'static DeviceDescriptor> {
    descriptors().iter().copied().find(|d| d.type_id == type_id)
}

/// Creates a processor with default parameter values.
pub fn create(type_id: &str) -> Option<Box<dyn Processor>> {
    match type_id {
        sine::TYPE_ID => Some(Box::new(sine::SineSynth::new())),
        _ => None,
    }
}
