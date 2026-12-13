use super::*;
use manifold_core::sample_analysis::{PEAK_BINS, analyze_stereo};
use manifold_core::spectral_targets::{WaveRecipe, build_wave_recipe, prepare_add_target, prepare_morph_target};
use manifold_core::temporal_partials::analyze_temporal_stereo;

/// Background-worker sample analysis ABI. This instance must not be the live audio worklet.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_begin(frames: u32, source_rate: f32) -> u32 {
    if frames == 0
        || !source_rate.is_finite()
        || !(8_000.0..=384_000.0).contains(&source_rate)
    {
        return 0;
    }
    let Ok(stereo) = prepare_planar_buffer(2, frames as usize) else {
        return 0;
    };
    ANALYSIS.with(|slot| {
        *slot.borrow_mut() = Some(AnalysisJob {
            source_rate,
            stereo,
            result: None,
            temporal: None,
            recipe: [1.0, 8.0, 0.0, 0.0, 0.5, 0.0, 0.5, 0.5, 2.0, 0.0, 0.0],
            target: None,
        });
    });
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_ptr() -> *mut f32 {
    ANALYSIS.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map_or(std::ptr::null_mut(), |job| job.stereo.as_mut_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_run() -> u32 {
    ANALYSIS.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |job| {
            job.result = analyze_stereo(&job.stereo, job.source_rate);
            job.temporal = None;
            job.target = None;
            job.stereo = Vec::new();
            u32::from(job.result.is_some())
        })
    })
}

/// Full source summary plus bounded source-region partial frames. Worker only.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_run_temporal(
    region_start: u32,
    region_end: u32,
    max_frames: u32,
) -> u32 {
    ANALYSIS.with(|slot| {
        slot.borrow_mut().as_mut().map_or(0, |job| {
            let Some(temporal) = analyze_temporal_stereo(
                &job.stereo,
                job.source_rate,
                region_start as usize..region_end as usize,
                max_frames as usize,
            ) else {
                return 0;
            };
            job.result = analyze_stereo(&job.stereo, job.source_rate);
            job.temporal = Some(temporal);
            job.target = None;
            job.stereo = Vec::new();
            u32::from(job.result.is_some())
        })
    })
}

/// Eleven f32 recipe fields: waveform, count, wave tilt, drift, pulse width,
/// Add flavor, Morph amount, Morph depth, Morph curve, stretch, tilt mode.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_recipe_ptr() -> *mut f32 {
    ANALYSIS.with(|slot| {
        slot.borrow_mut()
            .as_mut()
            .map_or(std::ptr::null_mut(), |job| job.recipe.as_mut_ptr())
    })
}

/// 0 = source frame, 1 = Add, 2 = Morph. Control/worker side only.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_prepare_target(
    mode: u32,
    position: f32,
    smooth: f32,
    contrast: f32,
) -> u32 {
    ANALYSIS.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(job) = slot.as_mut() else { return 0 };
        let Some(temporal) = job.temporal.as_ref() else {
            return 0;
        };
        if mode > 2
            || !position.is_finite()
            || !smooth.is_finite()
            || !contrast.is_finite()
            || job.recipe.iter().any(|value| !value.is_finite())
        {
            return 0;
        }
        let source = temporal.partials_at(position, smooth, contrast);
        let values = job.recipe;
        let waveform = values[0].round().clamp(0.0, 7.0) as u8;
        let shape = SpectralShape {
            stretch: values[9],
            tilt_mode: values[10].round().clamp(0.0, 2.0) as u8,
        };
        let target = match mode {
            0 => source,
            1 => prepare_add_target(
                &source,
                shape,
                if values[5] >= 0.5 {
                    AddFlavor::Driven {
                        waveform,
                        pulse_width: values[4],
                    }
                } else {
                    AddFlavor::SelfResynthesis
                },
            ),
            2 => {
                let wave = build_wave_recipe(WaveRecipe {
                    waveform,
                    count: values[1].round().clamp(1.0, MAX_PARTIALS as f32) as usize,
                    tilt: values[2],
                    drift: values[3],
                    pulse_width: values[4],
                });
                prepare_morph_target(
                    &wave,
                    &source,
                    MorphRecipe {
                        position: values[6],
                        depth: values[7],
                        curve: values[8].round().clamp(0.0, 2.0) as u8,
                    },
                    shape,
                )
            }
            _ => unreachable!(),
        };
        if !target.validate() {
            return 0;
        }
        job.target = Some(target);
        1
    })
}

/// Prepare an independent wave recipe target in the analysis worker. Callers
/// must copy the target before preparing another one on the same job.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_prepare_wave_target(
    waveform: u32,
    count: u32,
    tilt: f32,
    drift: f32,
    pulse_width: f32,
) -> u32 {
    if waveform > 7
        || !(1..=MAX_PARTIALS as u32).contains(&count)
        || !tilt.is_finite()
        || !drift.is_finite()
        || !pulse_width.is_finite()
    {
        return 0;
    }
    ANALYSIS.with(|slot| {
        let mut slot = slot.borrow_mut();
        let Some(job) = slot.as_mut() else { return 0 };
        if job.temporal.is_none() {
            return 0;
        }
        job.target = Some(build_wave_recipe(WaveRecipe {
            waveform: waveform as u8,
            count: count as usize,
            tilt,
            drift,
            pulse_width,
        }));
        1
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_target_count() -> u32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.target.as_ref())
            .map_or(0, |target| target.count as u32)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_target_fundamental() -> f32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.target.as_ref())
            .map_or(f32::NAN, |target| target.fundamental)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_target_ptr() -> *const f32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.target.as_ref())
            .map_or(std::ptr::null(), |target| target.partials.as_ptr().cast())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_temporal_count() -> u32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.temporal.as_ref())
            .map_or(0, |result| result.frames.len() as u32)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_temporal_global_count() -> u32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.temporal.as_ref())
            .map_or(0, |result| result.global_partials.count as u32)
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_temporal_global_ptr() -> *const f32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.temporal.as_ref())
            .map_or(std::ptr::null(), |result| {
                result.global_partials.partials.as_ptr().cast()
            })
    })
}

/// source rate, source frames, region bounds, global fundamental, confidence,
/// mode (0 harmonic, 1 peaks), window size, and hop size.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_temporal_meta(id: u32) -> f32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.temporal.as_ref())
            .map_or(f32::NAN, |result| match id {
                0 => result.source_rate,
                1 => result.source_frames as f32,
                2 => result.region.start as f32,
                3 => result.region.end as f32,
                4 => result.global_fundamental,
                5 => result.pitch_confidence,
                6 => match result.mode {
                    manifold_core::temporal_partials::ExtractionMode::HarmonicProjection => 0.0,
                    manifold_core::temporal_partials::ExtractionMode::SpectralPeaks => 1.0,
                },
                7 => result.window_size as f32,
                8 => result.hop_size as f32,
                _ => f32::NAN,
            })
    })
}

/// Position, absolute source start, RMS, brightness, fundamental, count.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_temporal_frame_field(frame: u32, field: u32) -> f32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.temporal.as_ref())
            .and_then(|result| result.frames.get(frame as usize))
            .map_or(f32::NAN, |frame| match field {
                0 => frame.position,
                1 => frame.source_start as f32,
                2 => frame.rms,
                3 => frame.brightness,
                4 => frame.partials.fundamental,
                5 => frame.partials.count as f32,
                _ => f32::NAN,
            })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_temporal_partials_ptr(frame: u32) -> *const f32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.temporal.as_ref())
            .and_then(|result| result.frames.get(frame as usize))
            .map_or(std::ptr::null(), |frame| {
                frame.partials.partials.as_ptr().cast()
            })
    })
}

/// Peak, RMS, pitch Hz (zero if unknown), confidence; NaN for invalid metric.
#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_metric(id: u32) -> f32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.result.as_ref())
            .map_or(f32::NAN, |result| match id {
                0 => result.peak,
                1 => result.rms,
                2 => result.pitch_hz.unwrap_or(0.0),
                3 => result.pitch_confidence,
                _ => f32::NAN,
            })
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_peaks_ptr() -> *const f32 {
    ANALYSIS.with(|slot| {
        slot.borrow()
            .as_ref()
            .and_then(|job| job.result.as_ref())
            .map_or(std::ptr::null(), |result| result.peaks.as_ptr())
    })
}

#[unsafe(no_mangle)]
pub extern "C" fn manifold_analysis_peaks_len() -> u32 {
    (PEAK_BINS * 2) as u32
}
