use manifold_blood::abi::BloodLoadError;
#[cfg(feature = "lowerer")]
use manifold_blood::lowerer::{LowerConfig, LowerResourceSpec, lower_rust_dsp_to_blood};
use manifold_blood::pack_loader::BloodPromotionPack;
use manifold_blood::promotion::DeploymentTarget;
#[cfg(feature = "lowerer")]
use manifold_node::{CustomNodeSpec, CustomParamSpec, CustomPortSpec};
use std::fs;

#[cfg(feature = "lowerer")]
const MINIMAL_RES_DSP: &str = r#"
pub struct ResEcho {
    gain: f32,
}

impl ResEcho {
    pub fn new(_sample_rate: f32) -> Self {
        Self { gain: 1.0 }
    }

    pub fn set_parameter(&mut self, id: u32, value: f32) -> bool {
        if id == 0 && value.is_finite() {
            self.gain = value.clamp(0.0, 2.0);
            return true;
        }
        false
    }

    pub fn target_parameter(&self, id: u32) -> Option<f32> {
        if id == 0 { Some(self.gain) } else { None }
    }

    pub fn reset(&mut self) {}

    pub fn load_table(&mut self, data: &[f32]) -> bool {
        !data.is_empty()
    }

    pub fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2] {
        [input[0] * self.gain, input[1] * self.gain]
    }

    pub fn process_planar(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2]) {
        let frames = input[0].len();
        for i in 0..frames {
            output[0][i] = input[0][i] * self.gain;
            output[1][i] = input[1][i] * self.gain;
        }
    }
}
"#;

#[cfg(feature = "lowerer")]
#[test]
fn wave5_blood_emits_resource_buffer_export_for_wasm_abi_v1() {
    let spec = CustomNodeSpec {
        type_id: "test/res-echo".into(),
        display_name: "Res Echo".into(),
        version: "0.1.0".into(),
        inputs: vec![CustomPortSpec::audio("in")],
        outputs: vec![CustomPortSpec::audio("out")],
        parameters: vec![CustomParamSpec::float(
            0, "gain", "Gain", 0.0, 2.0, 1.0, "x",
        )],
    };
    let mut cfg = LowerConfig::for_spec("res_echo", &spec);
    cfg.struct_name = Some("ResEcho");
    cfg.resource_receivers.push(LowerResourceSpec {
        slot: 0,
        kind: 7,
        method: "load_table".into(),
    });
    let lowered = lower_rust_dsp_to_blood(MINIMAL_RES_DSP, &cfg)
        .expect("minimal resource-accepting DSP should lower to Blood");
    assert!(
        lowered
            .lib_blood
            .contains("@export(\"manifold_node_resource_buffer\")"),
        "Blood ABI v1 must export `manifold_node_resource_buffer` so Wasm bridges can stage resources"
    );
    assert!(
        lowered.lib_blood.contains("57601024"),
        "Blood `manifold_node_resource_buffer` must enforce MAX_RESOURCE_STAGING_FLOATS (57_601_024) cap"
    );
}

#[test]
fn wave5_pack_loader_refuses_tampered_sha256_before_dlopen() {
    let host = DeploymentTarget::current_host();
    if !host.blood_supported() {
        return;
    }
    let tmp = std::env::temp_dir().join(format!("manifold-wave5-pack-sha-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();
    let fake_lib = tmp.join("fake_pack.so");
    fs::write(&fake_lib, b"not-even-an-elf-binary-tampered-bytes").unwrap();

    let manifest = serde_json::json!({
        "schemaVersion": 1,
        "entries": [
            {
                "typeId": "manifold/compressor",
                "target": host.as_str(),
                "backend": "blood",
                "artifact": "fake_pack.so",
                "sha256": "0000000000000000000000000000000000000000000000000000000000000000"
            }
        ]
    });
    fs::write(
        tmp.join("promotion-manifest.json"),
        serde_json::to_string_pretty(&manifest).unwrap(),
    )
    .unwrap();

    let res = unsafe { BloodPromotionPack::open_dir(&tmp) };
    let _ = fs::remove_dir_all(&tmp);
    match res {
        Err(BloodLoadError::ChecksumMismatch { .. }) => {}
        Err(other) => {
            panic!("expected BloodLoadError::ChecksumMismatch before dlopen, got: {other:?}")
        }
        Ok(_) => panic!("tampered artifact with wrong sha256 must never load"),
    }
}
