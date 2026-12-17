//! Scoped hardware denormal (subnormal) flushing guard for real-time audio callbacks.
//!
//! Sets Flush-To-Zero (FTZ) and Denormals-Are-Zero (DAZ) on x86/x86_64 (`MXCSR`)
//! and Flush-To-Zero (FZ) on aarch64 (`FPCR`), restoring the host's prior control
//! register when dropped. Zero-cost no-op on targets without hardware FTZ control
//! (such as `wasm32`).

/// RAII guard that enables hardware FTZ/DAZ for the duration of an audio callback
/// and restores the previous floating-point control register on drop.
pub struct NoDenormals {
    #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
    previous_mxcsr: u32,
    #[cfg(target_arch = "aarch64")]
    previous_fpcr: u64,
}

impl NoDenormals {
    /// Enable FTZ/DAZ for the current thread until the returned guard is dropped.
    #[inline]
    pub fn enter() -> Self {
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        {
            // FTZ (bit 15 = 0x8000) | DAZ (bit 6 = 0x0040).
            const FTZ_DAZ: u32 = 0x8040;
            let mut previous_mxcsr: u32 = 0;
            // SAFETY: MXCSR is a thread-local SSE control register available on all x86/x86_64 SSE targets.
            unsafe {
                std::arch::asm!("stmxcsr [{}]", in(reg) &mut previous_mxcsr, options(nostack));
                let next_mxcsr = previous_mxcsr | FTZ_DAZ;
                std::arch::asm!("ldmxcsr [{}]", in(reg) &next_mxcsr, options(nostack));
            }
            Self { previous_mxcsr }
        }
        #[cfg(target_arch = "aarch64")]
        {
            // FPCR.FZ (bit 24) flushes subnormal inputs and outputs to zero.
            const FZ: u64 = 1 << 24;
            let previous_fpcr: u64;
            // SAFETY: FPCR is a thread-local user-accessible floating-point control register.
            unsafe {
                std::arch::asm!("mrs {0}, fpcr", out(reg) previous_fpcr, options(nomem, nostack));
                std::arch::asm!("msr fpcr, {0}", in(reg) (previous_fpcr | FZ), options(nomem, nostack));
            }
            Self { previous_fpcr }
        }
        #[cfg(not(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64")))]
        {
            Self {}
        }
    }
}

impl Drop for NoDenormals {
    #[inline]
    fn drop(&mut self) {
        #[cfg(any(target_arch = "x86", target_arch = "x86_64"))]
        unsafe {
            std::arch::asm!("ldmxcsr [{}]", in(reg) &self.previous_mxcsr, options(nostack));
        }
        #[cfg(target_arch = "aarch64")]
        unsafe {
            std::arch::asm!("msr fpcr, {0}", in(reg) self.previous_fpcr, options(nomem, nostack));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NoDenormals;

    #[test]
    #[cfg(any(target_arch = "x86", target_arch = "x86_64", target_arch = "aarch64"))]
    fn flushes_subnormals_inside_scope_and_restores_register_on_drop() {
        let mut before = std::hint::black_box(1.0_f32);
        for _ in 0..140 {
            before = std::hint::black_box(before * std::hint::black_box(0.5_f32));
        }
        assert!(
            before != 0.0 && !before.is_normal(),
            "baseline host state should produce subnormal before guard"
        );

        {
            let _guard = NoDenormals::enter();
            let mut inside = std::hint::black_box(1.0_f32);
            for _ in 0..140 {
                inside = std::hint::black_box(inside * std::hint::black_box(0.5_f32));
            }
            assert_eq!(
                inside, 0.0,
                "subnormals must flush to exact zero under guard"
            );
        }

        // Verify host floating-point state was cleanly restored after Drop.
        let mut after = std::hint::black_box(1.0_f32);
        for _ in 0..140 {
            after = std::hint::black_box(after * std::hint::black_box(0.5_f32));
        }
        assert!(
            after != 0.0 && !after.is_normal(),
            "host FP control register should be restored on drop"
        );
    }
}
