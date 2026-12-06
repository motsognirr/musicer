//! Built-in devices (spec §7.9–§7.10) and the registry that creates them.

pub mod analog;
pub mod compressor;
pub mod delay;
pub mod eq;
mod fx;
pub mod reverb;
pub mod sine;
pub mod utility;

use musicer_engine_api::{DeviceDescriptor, Processor};

// Device tests run with the allocation checker, like the engine's.
#[cfg(all(test, debug_assertions))]
#[global_allocator]
static ALLOC: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

/// Every built-in device type.
pub fn descriptors() -> &'static [&'static DeviceDescriptor] {
    static ALL: [&DeviceDescriptor; 7] = [
        &analog::DESCRIPTOR,
        &sine::DESCRIPTOR,
        &eq::DESCRIPTOR,
        &compressor::DESCRIPTOR,
        &delay::DESCRIPTOR,
        &reverb::DESCRIPTOR,
        &utility::DESCRIPTOR,
    ];
    &ALL
}

pub fn descriptor(type_id: &str) -> Option<&'static DeviceDescriptor> {
    descriptors().iter().copied().find(|d| d.type_id == type_id)
}

/// Creates a processor with default parameter values.
pub fn create(type_id: &str) -> Option<Box<dyn Processor>> {
    match type_id {
        analog::TYPE_ID => Some(Box::new(analog::AnalogSynth::new())),
        sine::TYPE_ID => Some(Box::new(sine::SineSynth::new())),
        compressor::TYPE_ID => Some(Box::new(compressor::Compressor::new())),
        delay::TYPE_ID => Some(Box::new(delay::Delay::new())),
        eq::TYPE_ID => Some(Box::new(eq::Eq::new())),
        reverb::TYPE_ID => Some(Box::new(reverb::Reverb::new())),
        utility::TYPE_ID => Some(Box::new(utility::Utility::new())),
        _ => None,
    }
}
