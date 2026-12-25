//! Explicit host-side negotiation for external, planar full-sphere fields.
//!
//! This descriptor is for an external block of f32 samples. It is **not**
//! added to an existing ABI struct. The `manifold-node-v1` wire, including
//! meter, export and Wasm buffers, remains four packed ACN/SN3D channels.
//! A host may keep all 16 third-order planes externally or negotiate a
//! lossy first-order projection before entering that wire. Never pass a
//! padded or higher-order slab directly to a v1 node.

use crate::{FOA_CHANNELS, SignalKind, custom_node::CustomProcessCtx};

/// Version of the host descriptor, independent of the node ABI version.
pub const VERSION: u32 = 1;
/// Ambisonic Channel Number, first planes W, Y, Z, X.
pub const ACN: u32 = 1;
/// Schmidt semi-normalized spherical harmonics.
pub const SN3D: u32 = 1;

/// Six unsigned fields with no pointers or platform-sized lengths. Validate
/// before allocating or reading any samples. Unknown tags fail closed.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldDescriptor {
    pub version: u32,
    /// Supported orders are one through three, inclusive.
    pub order: u32,
    pub channel_order: u32,
    pub normalization: u32,
    pub frames: u32,
    /// Plane start to next plane start, in f32 samples. The final plane
    /// includes the same padding as every other plane.
    pub stride: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldError {
    Version,
    ChannelOrder,
    Normalization,
    Order,
    Stride,
    SizeOverflow,
    ShortBuffer,
    WrongPort,
    FrameMismatch,
    HigherOrderUnsupported,
}

/// Higher-order reduction is always an explicit caller choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallback {
    Reject,
    KeepFirstOrder,
}

/// What the negotiated route will deliver to a v1 node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Exact,
    /// W, Y, Z and X survive unchanged. Higher bands are discarded, without
    /// energy compensation or a change in normalization.
    FirstOrder {
        discarded_planes: usize,
    },
}

/// A checked view that retains the entire external field.
#[derive(Clone, Copy, Debug)]
pub struct FieldBlock<'a> {
    descriptor: FieldDescriptor,
    samples: &'a [f32],
}

impl FieldDescriptor {
    pub const fn acn_sn3d(order: u32, frames: u32, stride: u32) -> Self {
        Self {
            version: VERSION,
            order,
            channel_order: ACN,
            normalization: SN3D,
            frames,
            stride,
        }
    }

    /// Full external storage requirement including padding, in f32 samples.
    /// The checked byte size also has to fit a Rust slice on this target.
    pub fn storage_floats(self) -> Result<usize, FieldError> {
        if self.version != VERSION {
            return Err(FieldError::Version);
        }
        if self.channel_order != ACN {
            return Err(FieldError::ChannelOrder);
        }
        if self.normalization != SN3D {
            return Err(FieldError::Normalization);
        }
        if !(1..=3).contains(&self.order) {
            return Err(FieldError::Order);
        }
        if self.stride < self.frames {
            return Err(FieldError::Stride);
        }
        let planes = (self.order as usize + 1).pow(2);
        let size = planes
            .checked_mul(self.stride as usize)
            .ok_or(FieldError::SizeOverflow)?;
        if size > isize::MAX as usize / size_of::<f32>() {
            return Err(FieldError::SizeOverflow);
        }
        Ok(size)
    }

    /// Negotiate before scheduling any copy into a v1 signal buffer.
    pub fn negotiate(self, port: SignalKind, fallback: Fallback) -> Result<Delivery, FieldError> {
        self.storage_floats()?;
        if port != SignalKind::Ambisonics {
            return Err(FieldError::WrongPort);
        }
        if self.order == 1 {
            Ok(Delivery::Exact)
        } else if fallback == Fallback::KeepFirstOrder {
            Ok(Delivery::FirstOrder {
                discarded_planes: (self.order as usize + 1).pow(2) - FOA_CHANNELS,
            })
        } else {
            Err(FieldError::HigherOrderUnsupported)
        }
    }

    /// Bind a complete block. Even a lossy route requires all declared planes.
    pub fn bind(self, samples: &[f32]) -> Result<FieldBlock<'_>, FieldError> {
        let len = self.storage_floats()?;
        let samples = samples.get(..len).ok_or(FieldError::ShortBuffer)?;
        Ok(FieldBlock {
            descriptor: self,
            samples,
        })
    }
}

impl<'a> FieldBlock<'a> {
    pub fn planes(self) -> usize {
        (self.descriptor.order as usize + 1).pow(2)
    }

    /// Borrow any ACN plane, without its padding.
    pub fn plane(self, index: usize) -> Option<&'a [f32]> {
        if index >= self.planes() {
            return None;
        }
        let start = index * self.descriptor.stride as usize;
        Some(&self.samples[start..start + self.descriptor.frames as usize])
    }

    /// Copy into a typed v1 node output, including non-primary output ports.
    /// On failure the output is unchanged. Never allocates.
    pub fn write_output(
        self,
        context: &mut CustomProcessCtx<'_>,
        port: usize,
        fallback: Fallback,
    ) -> Result<Delivery, FieldError> {
        let signal = context.output_signal(port).ok_or(FieldError::WrongPort)?;
        let delivery = self.descriptor.negotiate(signal, fallback)?;
        if self.descriptor.frames as usize != context.frames() {
            return Err(FieldError::FrameMismatch);
        }
        let planes = context
            .output_ambisonics(port)
            .ok_or(FieldError::ShortBuffer)?;
        for (i, dst) in planes.into_iter().enumerate() {
            let offset = i * self.descriptor.stride as usize;
            dst.copy_from_slice(&self.samples[offset..offset + dst.len()]);
        }
        Ok(delivery)
    }
}
