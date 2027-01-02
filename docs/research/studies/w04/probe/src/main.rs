// Actual Linux VST3 ABI host. No Manifold DSP crates or project files are linked.
use serde_json::{Value, json};
use std::{
    ffi::{CStr, CString, c_void},
    path::Path,
    ptr::null_mut,
};
use vst3::{ComPtr, Interface, Steinberg::Vst::*, Steinberg::*};

struct Module(*mut c_void);
impl Module {
    fn new(path: &Path) -> Self {
        let name = CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
        unsafe {
            let m = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if m.is_null() {
                panic!("{}: {:?}", path.display(), CStr::from_ptr(libc::dlerror()))
            }
            let ptr = libc::dlsym(m, c"ModuleEntry".as_ptr());
            assert!(!ptr.is_null());
            let init: unsafe extern "system" fn(*mut c_void) -> bool = std::mem::transmute(ptr);
            assert!(init(m), "ModuleEntry");
            Self(m)
        }
    }
    fn factory(&self) -> ComPtr<IPluginFactory> {
        unsafe {
            let ptr = libc::dlsym(self.0, c"GetPluginFactory".as_ptr());
            assert!(!ptr.is_null());
            let call: unsafe extern "system" fn() -> *mut IPluginFactory = std::mem::transmute(ptr);
            ComPtr::from_raw(call()).expect("GetPluginFactory failed")
        }
    }
}
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            let ptr = libc::dlsym(self.0, c"ModuleExit".as_ptr());
            assert!(!ptr.is_null());
            let exit: unsafe extern "system" fn() -> bool = std::mem::transmute(ptr);
            assert!(exit(), "ModuleExit");
            assert_eq!(libc::dlclose(self.0), 0);
        }
    }
}
fn chars(s: &[i8]) -> String {
    String::from_utf8_lossy(
        &s.iter()
            .take_while(|&&x| x != 0)
            .map(|&x| x as u8)
            .collect::<Vec<_>>(),
    )
    .into_owned()
}
fn ok(r: tresult, step: &str) {
    assert_eq!(r, kResultOk, "{step}")
}
pub fn instantiate<T: Interface>(factory: &ComPtr<IPluginFactory>, cid: &TUID) -> ComPtr<T> {
    let mut object = null_mut();
    assert_eq!(
        unsafe { factory.createInstance(cid.as_ptr().cast(), T::IID.as_ptr().cast(), &mut object) },
        kResultOk
    );
    unsafe { ComPtr::from_raw(object.cast()) }.unwrap()
}
fn run(mode: &str, rate: usize, blocks: &[usize], mute: bool) -> (Vec<Vec<f32>>, Value) {
    let pair = mode == "pairs";
    let wire = mode == "wire";
    let m = Module::new(Path::new(&format!(
        "{mode}/W04-{mode}.vst3/Contents/x86_64-linux/W04-{mode}.so"
    )));
    let f = m.factory();
    unsafe {
        let mut info: PClassInfo = std::mem::zeroed();
        ok(f.getClassInfo(0, &mut info), "class");
        assert_eq!(chars(&info.category), "Audio Module Class");
        let c: ComPtr<IComponent> = instantiate(&f, &info.cid);
        ok(c.initialize(null_mut()), "initialize");
        let a = c.cast::<IAudioProcessor>().unwrap();
        let mut input = if wire {
            vec![1, 2, 4, 8, 16, 32]
        } else {
            vec![1, 2, 4, 16, 32]
        };
        let mut output = if pair {
            vec![3, 12, 48]
        } else {
            vec![1, 2, 4, 8, 16, 32]
        };
        let mut ports = vec![];
        for (dir, requested) in [(0, &input), (1, &output)] {
            assert_eq!(c.getBusCount(0, dir), requested.len() as i32);
            for (i, mask) in requested.iter().enumerate() {
                let mut bus: BusInfo = std::mem::zeroed();
                ok(c.getBusInfo(0, dir, i as i32, &mut bus), "getBusInfo");
                let name = String::from_utf16_lossy(
                    &bus.name[..bus
                        .name
                        .iter()
                        .position(|x| *x == 0)
                        .unwrap_or(bus.name.len())],
                );
                let mut actual = 0;
                ok(
                    a.getBusArrangement(dir, i as i32, &mut actual),
                    "getBusArrangement",
                );
                assert_eq!(bus.channelCount, if dir == 1 && pair { 2 } else { 1 });
                assert_eq!(
                    actual,
                    if bus.channelCount == 1 {
                        SpeakerArr::kMono
                    } else {
                        SpeakerArr::kStereo
                    }
                );
                ports.push(
                    json!({"direction":dir,"port":i,"name":name,"width":bus.channelCount,
                    "bus_type":bus.busType,"default":actual,"requested":mask}),
                );
            }
        }
        ok(
            a.setBusArrangements(
                input.as_mut_ptr(),
                input.len() as i32,
                output.as_mut_ptr(),
                output.len() as i32,
            ),
            "negotiate speaker masks",
        );
        let mut packed = SpeakerArr::k51;
        assert_eq!(
            a.setBusArrangements(input.as_mut_ptr(), input.len() as i32, &mut packed, 1),
            kResultFalse,
            "packed 5.1 should be rejected"
        );
        let mut wrong = output.clone();
        wrong[0] = if pair { 4 } else { 3 };
        assert_eq!(
            a.setBusArrangements(
                input.as_mut_ptr(),
                input.len() as i32,
                wrong.as_mut_ptr(),
                wrong.len() as i32
            ),
            kResultFalse
        );
        for (dir, requested) in [(0, &input), (1, &output)] {
            for (i, mask) in requested.iter().enumerate() {
                let mut actual = 0;
                ok(
                    a.getBusArrangement(dir, i as i32, &mut actual),
                    "post-rejection arrangement",
                );
                assert_eq!(actual, *mask);
                let active = !(mute && dir == 0 && i == 2);
                ok(c.activateBus(0, dir, i as i32, active as u8), "activate");
            }
        }
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: 0,
            maxSamplesPerBlock: *blocks.iter().max().unwrap() as i32,
            sampleRate: rate as f64,
        };
        ok(a.setupProcessing(&mut setup), "setupProcessing");
        ok(c.setActive(1), "setActive");
        ok(a.setProcessing(1), "setProcessing");
        let stride = rate / 8;
        let pre = rate / 2 + 17;
        let n = pre + input.len() * stride;
        let mut x = vec![vec![0f32; n]; input.len()];
        let mut y = vec![vec![f32::NAN; n]; 6];
        for (i, s) in x.iter_mut().enumerate() {
            if !wire {
                s[..rate / 4].fill(0.0002);
            }
            s[pre + i * stride] = 0.25;
        }
        let mut offset = 0;
        let mut index = 0;
        while offset < n {
            let len = blocks[index % blocks.len()].min(n - offset);
            let mut ins = x
                .iter_mut()
                .map(|s| s.as_mut_ptr().add(offset))
                .collect::<Vec<_>>();
            let mut outs = y
                .iter_mut()
                .map(|s| s.as_mut_ptr().add(offset))
                .collect::<Vec<_>>();
            if mute {
                ins[2] = null_mut();
            }
            let bus = |channels: &mut [*mut f32]| AudioBusBuffers {
                numChannels: channels.len() as i32,
                silenceFlags: 0,
                __field0: AudioBusBuffers__type0 {
                    channelBuffers32: channels.as_mut_ptr(),
                },
            };
            let mut ib = ins.chunks_mut(1).map(bus).collect::<Vec<_>>();
            let mut ob = outs
                .chunks_mut(if pair { 2 } else { 1 })
                .map(bus)
                .collect::<Vec<_>>();
            let mut data: ProcessData = std::mem::zeroed();
            data.numSamples = len as i32;
            data.numInputs = ib.len() as i32;
            data.numOutputs = ob.len() as i32;
            data.inputs = ib.as_mut_ptr();
            data.outputs = ob.as_mut_ptr();
            ok(a.process(&mut data), "process");
            index += 1;
            offset += len;
        }
        ok(a.setProcessing(0), "stop");
        ok(c.setActive(0), "deactivate");
        ok(c.terminate(), "terminate");
        assert!(y.iter().flatten().all(|s| s.is_finite()));
        let mut matrix = vec![];
        let mut lfe = vec![];
        for i in 0..input.len() {
            let t = pre + i * stride;
            let values = y.iter().map(|s| s[t]).collect::<Vec<_>>();
            matrix.push(values);
            if !wire {
                let v = &y[3][t..t + stride];
                let amplitude = |hz: f64| {
                    let (mut real, mut imag) = (0., 0.);
                    for (k, a) in v.iter().enumerate() {
                        let theta = std::f64::consts::TAU * hz * k as f64 / rate as f64;
                        real += *a as f64 * theta.cos();
                        imag += *a as f64 * theta.sin();
                    }
                    real.hypot(imag)
                };
                lfe.push(json!({"peak":maxabs(v),"dc":amplitude(0.),"hz60":amplitude(60.),"hz1000":amplitude(1000.)}));
            }
        }
        if wire {
            if mute {
                x[2].fill(0.);
            }
            assert_eq!(delta(&x, &y), 0.);
        }
        let report = json!({"mode":mode,"rate":rate,"blocks":blocks,"mute_center_input":mute,
            "ports":ports,"rejected_packed_51":true,"rejected_wrong_width":true,
            "preserved_arrangement":true,"speakers":["L","R","C","LFE","Ls","Rs"],
            "matrix":matrix,"lfe":lfe});
        (y, report)
    }
}
fn maxabs(x: &[f32]) -> f32 {
    x.iter().map(|s| s.abs()).fold(0f32, f32::max)
}
fn delta(x: &[Vec<f32>], y: &[Vec<f32>]) -> f32 {
    x.iter()
        .flatten()
        .zip(y.iter().flatten())
        .map(|(a, b)| (a - b).abs())
        .fold(0f32, f32::max)
}
fn main() {
    let args = std::env::args().collect::<Vec<_>>();
    let mode = args[1].as_str();
    let rate = args[2].parse::<usize>().unwrap();
    let blocks = if args[3] == "large" {
        vec![4096]
    } else if let Ok(n) = args[3].parse::<usize>() {
        vec![n]
    } else {
        vec![47, 128, 97, 512, 64, 11, 251]
    };
    let (y, report) = run(mode, rate, &blocks, args.len() > 4);
    println!("{report}");
    let samples = y
        .iter()
        .flatten()
        .flat_map(|x| x.to_le_bytes())
        .collect::<Vec<_>>();
    std::fs::write(
        format!("{mode}-{rate}-{}-{}.f32", args[3], args.len() > 4),
        samples,
    )
    .unwrap();
}
