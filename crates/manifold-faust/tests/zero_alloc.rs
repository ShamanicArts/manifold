use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use manifold_core::graph::{Connection, GraphDescription, NodeKind, NodeSpec};
use manifold_faust::{FaustDsp, FaustNodeFactory, FaustUi};
use manifold_node::custom_node::{CustomNodeConfig, CustomNodeFactory, NodeRegistry};
use std::sync::Arc;

struct CountingAlloc;

static TRACKING: AtomicBool = AtomicBool::new(false);
static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for CountingAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if TRACKING.load(Ordering::Relaxed) {
            ALLOC_COUNT.fetch_add(1, Ordering::Relaxed);
        }
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static GLOBAL: CountingAlloc = CountingAlloc;

struct FaustOnePole {
    sr: f32,
    cutoff: f32,
    z_l: f32,
    z_r: f32,
}

impl FaustOnePole {
    fn new() -> Self {
        Self {
            sr: 48_000.0,
            cutoff: 1200.0,
            z_l: 0.0,
            z_r: 0.0,
        }
    }
}

impl FaustDsp for FaustOnePole {
    fn get_num_inputs(&self) -> i32 {
        2
    }
    fn get_num_outputs(&self) -> i32 {
        2
    }
    fn init(&mut self, sample_rate: i32) {
        self.sr = sample_rate as f32;
        self.z_l = 0.0;
        self.z_r = 0.0;
    }
    fn instance_clear(&mut self) {
        self.z_l = 0.0;
        self.z_r = 0.0;
    }
    fn instance_reset_user_interface(&mut self) {
        self.cutoff = 1200.0;
    }
    fn build_user_interface(&mut self, ui: &mut dyn FaustUi) {
        ui.add_horizontal_slider("Cutoff", 0, 1200.0, 20.0, 20_000.0, 1.0);
    }
    fn get_param(&self, index: usize) -> Option<f32> {
        (index == 0).then_some(self.cutoff)
    }
    fn set_param(&mut self, index: usize, value: f32) {
        if index == 0 {
            self.cutoff = value;
        }
    }
    fn compute(&mut self, count: i32, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        let a = (-std::f32::consts::TAU * self.cutoff / self.sr).exp();
        let b = 1.0 - a;
        for i in 0..count as usize {
            self.z_l = b * inputs[0][i] + a * self.z_l;
            self.z_r = b * inputs[1][i] + a * self.z_r;
            outputs[0][i] = self.z_l;
            outputs[1][i] = self.z_r;
        }
    }
}

#[test]
fn faust_adapter_process_is_strictly_zero_alloc() {
    let factory =
        FaustNodeFactory::new("faust/one-pole", "Faust LP", "1.0.0", FaustOnePole::new).unwrap();
    let spec = factory.spec().clone();
    let mut registry = NodeRegistry::new();
    registry.register(factory).unwrap();

    let g = GraphDescription {
        nodes: vec![
            NodeSpec {
                id: 1,
                kind: NodeKind::InputRaw,
            },
            NodeSpec {
                id: 2,
                kind: NodeKind::Custom {
                    spec: Arc::new(spec),
                    config: CustomNodeConfig::new(),
                },
            },
            NodeSpec {
                id: 3,
                kind: NodeKind::Output,
            },
        ],
        connections: vec![
            Connection {
                from: 1,
                output_port: 0,
                to: 2,
                input_port: 0,
            },
            Connection {
                from: 2,
                output_port: 0,
                to: 3,
                input_port: 0,
            },
        ],
    };

    let mut plan = g
        .compile_with_registry(48_000.0, 128, false, None, &registry)
        .unwrap();
    let in_l = [0.75_f32; 128];
    let in_r = [-0.75_f32; 128];
    let mut out_l = [0.0_f32; 128];
    let mut out_r = [0.0_f32; 128];

    ALLOC_COUNT.store(0, Ordering::SeqCst);
    TRACKING.store(true, Ordering::SeqCst);
    for _ in 0..32 {
        plan.set_parameter(2, 0, 2400.0);
        plan.process([&in_l, &in_r], [&mut out_l, &mut out_r]);
    }
    TRACKING.store(false, Ordering::SeqCst);

    let allocs = ALLOC_COUNT.load(Ordering::SeqCst);
    assert_eq!(
        allocs, 0,
        "FaustNodeAdapter allocated {allocs} times on the audio thread"
    );
    assert!(out_l[127] > 0.5 && out_r[127] < -0.5);
}
