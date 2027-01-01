//! Buffers made with something in them.

use wgpu::util::BufferInitDescriptor;
use wgpu::{Buffer, BufferDescriptor, COPY_BUFFER_ALIGNMENT, Device};

/// A buffer holding what `init` says, as wgpu's `create_buffer_init` makes.
///
/// But that panics when the device has been lost, which a game may be about to put
/// right: from this comes a buffer that's no use, as wgpu's others are then.
pub fn filled_buffer(device: &Device, init: &BufferInitDescriptor) -> Buffer {
    let size = init.contents.len();
    let buffer = device.create_buffer(&BufferDescriptor {
        label: init.label,
        size: (size as u64).next_multiple_of(COPY_BUFFER_ALIGNMENT),
        usage: init.usage,
        mapped_at_creation: size > 0,
    });
    if size > 0 {
        if let Ok(mut view) = buffer.get_mapped_range_mut(..) {
            view.slice(..size).copy_from_slice(init.contents);
        }
        buffer.unmap();
    }
    buffer
}
