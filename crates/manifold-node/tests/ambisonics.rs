use manifold_node::{
    FOA_CHANNELS, SignalKind,
    ambisonics::{Delivery, Fallback, FieldDescriptor, FieldError},
    custom_node::{CustomProcessCtx, MAX_CUSTOM_PORTS},
};

#[test]
fn version_one_sizes_and_foreign_tags() {
    assert_eq!(size_of::<FieldDescriptor>(), 24);
    for (order, bytes) in [(1, 2048), (2, 4608), (3, 8192)] {
        assert_eq!(
            FieldDescriptor::acn_sn3d(order, 128, 128)
                .storage_floats()
                .unwrap()
                * 4,
            bytes
        );
    }
    let d = FieldDescriptor::acn_sn3d(3, 128, 128);
    for (invalid, err) in [
        (FieldDescriptor { version: 2, ..d }, FieldError::Version),
        (
            FieldDescriptor {
                normalization: 0,
                ..d
            },
            FieldError::Normalization,
        ),
        (
            FieldDescriptor {
                channel_order: 5,
                ..d
            },
            FieldError::ChannelOrder,
        ),
        (FieldDescriptor { order: 0, ..d }, FieldError::Order),
        (
            FieldDescriptor {
                order: u32::MAX,
                ..d
            },
            FieldError::Order,
        ),
        (FieldDescriptor { stride: 127, ..d }, FieldError::Stride),
    ] {
        assert_eq!(invalid.storage_floats(), Err(err));
        assert_eq!(
            invalid.negotiate(SignalKind::Ambisonics, Fallback::KeepFirstOrder),
            Err(err)
        );
    }
    let large = FieldDescriptor::acn_sn3d(3, 1, u32::MAX);
    #[cfg(target_pointer_width = "32")]
    {
        assert_eq!(large.storage_floats(), Err(FieldError::SizeOverflow));
    }
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(large.storage_floats(), Ok(16 * u32::MAX as usize));
        assert_eq!(large.bind(&[]).unwrap_err(), FieldError::ShortBuffer);
    }
}

#[test]
fn padded_external_field_keeps_all_sixteen_planes() {
    let d = FieldDescriptor::acn_sn3d(3, 3, 5);
    let values: [f32; 80] = core::array::from_fn(|i| i as f32);
    assert_eq!(d.bind(&values[..79]).unwrap_err(), FieldError::ShortBuffer);
    let b = d.bind(&values).unwrap();
    assert_eq!(b.planes(), 16);
    for i in 0..16 {
        assert_eq!(b.plane(i), Some(&values[5 * i..5 * i + 3]));
    }
    assert_eq!(b.plane(16), None);
    assert_eq!(b.plane(usize::MAX), None);
    let empty = FieldDescriptor::acn_sn3d(2, 0, 0).bind(&[]).unwrap();
    assert_eq!(empty.plane(8), Some(&[][..]));
    assert_eq!(empty.plane(9), None);
    assert_eq!(
        FieldDescriptor::acn_sn3d(2, 1, 1)
            .negotiate(SignalKind::Ambisonics, Fallback::KeepFirstOrder),
        Ok(Delivery::FirstOrder {
            discarded_planes: 5
        })
    );
}

fn context<'a>(primary: &'a mut [f32], extra: &'a mut [Vec<f32>]) -> CustomProcessCtx<'a> {
    let mut signals = [SignalKind::Audio; MAX_CUSTOM_PORTS];
    signals[1] = SignalKind::Ambisonics;
    CustomProcessCtx::new(
        3,
        48000.0,
        128,
        0,
        signals,
        [&[]; MAX_CUSTOM_PORTS],
        [&[]; MAX_CUSTOM_PORTS],
        2,
        signals,
        primary,
        &mut [],
        extra,
    )
}

#[test]
fn v1_rejects_or_explicitly_copies_wyzx_to_a_typed_secondary_port() {
    let mut primary = [-1.; 3];
    let mut outputs = [vec![-2.; 3 * FOA_CHANNELS + 1]];
    let source: [f32; 80] = core::array::from_fn(|i| i as f32);
    let b = FieldDescriptor::acn_sn3d(3, 3, 5).bind(&source).unwrap();
    {
        let mut ctx = context(&mut primary, &mut outputs);
        for port in [0, 2, usize::MAX] {
            assert_eq!(
                b.write_output(&mut ctx, port, Fallback::KeepFirstOrder),
                Err(FieldError::WrongPort)
            );
        }
        assert_eq!(
            b.write_output(&mut ctx, 1, Fallback::Reject),
            Err(FieldError::HigherOrderUnsupported)
        );
        let bad = FieldDescriptor::acn_sn3d(1, 4, 4).bind(&source).unwrap();
        assert_eq!(
            bad.write_output(&mut ctx, 1, Fallback::Reject),
            Err(FieldError::FrameMismatch)
        );
    }
    assert!(outputs[0].iter().all(|x| *x == -2.));
    let mut ctx = context(&mut primary, &mut outputs);
    assert_eq!(
        b.write_output(&mut ctx, 1, Fallback::KeepFirstOrder),
        Ok(Delivery::FirstOrder {
            discarded_planes: 12
        })
    );
    assert_eq!(
        outputs[0],
        [0., 1., 2., 5., 6., 7., 10., 11., 12., 15., 16., 17., -2.]
    );
    assert_eq!(primary, [-1.; 3]);
}

#[test]
fn short_destination_stays_intact_and_first_order_is_lossless() {
    let mut primary = [-1.; 3];
    let mut outputs = [vec![-2.; 3 * FOA_CHANNELS - 1]];
    let source: [f32; 12] = core::array::from_fn(|i| i as f32);
    let b = FieldDescriptor::acn_sn3d(1, 3, 3).bind(&source).unwrap();
    let mut ctx = context(&mut primary, &mut outputs);
    assert_eq!(
        b.write_output(&mut ctx, 1, Fallback::Reject),
        Err(FieldError::ShortBuffer)
    );
    assert!(outputs[0].iter().all(|x| *x == -2.));
    outputs[0].push(-2.);
    let mut ctx = context(&mut primary, &mut outputs);
    assert_eq!(
        b.write_output(&mut ctx, 1, Fallback::Reject),
        Ok(Delivery::Exact)
    );
    assert_eq!(outputs[0], source);
}
