//! Deterministic Rust-DSP → Blood AST lowerer (`syn 2.0`).
//!
//! Translates real-time Rust DSP modules from `manifold-pack-fx` (including
//! fixed-size `[f32; N]` arrays, `manifold_node::dsp_math` fast math,
//! `SleepGate`, `DcBlocker`, `Clock`, and `Ring` delay lines) into complete,
//! freestanding Blood `manifold-node-v1` packages (`package.blood`,
//! `c/rt_mem.c`, `src/lib.blood`).
//!
//! Real-time safety by construction:
//! - `RtMem` (allocation) is ONLY granted to `dsp_new` / `dsp_drop` when a node
//!   owns `Ring` buffers. `dsp_process_planar` NEVER receives `RtMem`, making
//!   audio-thread allocation a Blood compile error.
//! - Every lowered package emits an automated `@budget(max_heap_allocs: 0, max_buffer_copies: 0)`
//!   Blood test verified by `blood test`.
//! - Any node using constructs outside the lowered subset (e.g. `Vec`, FFT plans,
//!   custom nested structs, `unsafe`) is cleanly rejected with [`LowerError`] so
//!   the promotion gate keeps it on Rust automatically.

mod runtime_prelude;

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use manifold_node::SignalKind;
use manifold_node::custom_node::CustomNodeSpec;
use serde_json::json;
use syn::{
    BinOp, Block, Expr, ExprAssign, ExprBinary, ExprBlock, ExprBreak, ExprCall, ExprCast,
    ExprClosure, ExprContinue, ExprField, ExprForLoop, ExprIf, ExprIndex, ExprLet, ExprLit,
    ExprMacro, ExprMatch, ExprMethodCall, ExprParen, ExprPath, ExprRange, ExprReference,
    ExprRepeat, ExprReturn, ExprStruct, ExprTuple, ExprUnary, Field, Fields, FnArg, ImplItem,
    ImplItemFn, Item, ItemConst, ItemFn, ItemImpl, ItemStruct, ItemUse, Lit, Local, Member, Pat,
    PatIdent, PatLit, PatOr, PatReference, PatSlice, PatTuple, PatTupleStruct, PatWild,
    RangeLimits, ReturnType, Stmt, Type, UnOp, UseTree,
};

use runtime_prelude::{
    BLOOD_OVERSAMPLE_HELPERS, BLOOD_RUNTIME_HELPERS, BLOOD_SIMD4_HELPERS, RT_MEM_C,
};

/// Reason the lowerer declined to lower a Rust DSP source file (keep on Rust).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LowerError {
    ParseFailed(String),
    MissingPrimaryStruct,
    MissingImplBlock(String),
    UnsupportedFieldType {
        struct_name: String,
        field: String,
        ty: String,
    },
    UnsupportedConstruct(String),
}

impl std::fmt::Display for LowerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ParseFailed(e) => write!(f, "Rust syntax parse failed: {e}"),
            Self::MissingPrimaryStruct => write!(f, "no public DSP struct found in Rust source"),
            Self::MissingImplBlock(s) => write!(f, "no `impl {s}` block found"),
            Self::UnsupportedFieldType {
                struct_name,
                field,
                ty,
            } => write!(
                f,
                "struct `{struct_name}` field `{field}` uses unsupported type `{ty}` (keep on Rust)"
            ),
            Self::UnsupportedConstruct(msg) => {
                write!(f, "unsupported Rust DSP construct: {msg} (keep on Rust)")
            }
        }
    }
}

impl std::error::Error for LowerError {}

/// Optional argument binding for `Struct::new(sample_rate, ...)` during `manifold_node_create`.
#[derive(Clone, Debug)]
pub struct CtorArgBinding {
    /// JSON config key to read (if present), or `None` to pass `default_blood` directly.
    pub config_key: Option<String>,
    /// Default value expression in Blood (e.g. `0u32`, `1.0f32`, `DEFAULTS`, `fn_defaults()`).
    pub default_blood: String,
    /// Blood target type (`u32`, `f32`, `f64`, `u64`, `bool`, `[f32; 4]`, etc.).
    pub blood_type: String,
    /// Clamp range for numeric config reads `(min, max)`.
    pub clamp_range: Option<(f32, f32)>,
}

/// Tail length reported by lowered `manifold_node_tail`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LowerTailSpec {
    /// Zero tail (`Some(0)`).
    #[default]
    Zero,
    /// Finite tail `(sample_rate.max(1.0) * seconds).ceil() as u32`
    /// matching `manifold_pack_fx::pack::tail_for_seconds`.
    Seconds(f64),
    /// Infinite tail (canonical `manifold-node-v1` `u32::MAX` sentinel -> `None`).
    Infinite,
}

/// Configuration for lowering one Rust DSP source file into a Blood `manifold-node-v1` package.
#[derive(Clone, Debug)]
pub struct LowerConfig<'a> {
    pub package_name: &'a str,
    pub struct_name: Option<&'a str>,
    pub spec: &'a CustomNodeSpec,
    /// Extra arguments after `sample_rate` passed to `Struct::new(sample_rate, ...)`.
    pub ctor_args: Vec<CtorArgBinding>,
    /// Optional method name on the struct returning `f32` for meter band 0.
    pub meter_method: Option<&'a str>,
    /// Tail length metadata emitted into `manifold_node_tail`.
    pub tail: LowerTailSpec,
}

/// Emitted freestanding Blood `manifold-node-v1` package files.
#[derive(Clone, Debug)]
pub struct LoweredBloodPackage {
    pub package_name: String,
    pub struct_name: String,
    pub package_blood: String,
    pub rt_mem_c: String,
    pub lib_blood: String,
}

impl LoweredBloodPackage {
    /// Materialize the Blood package directory (`package.blood`, `c/rt_mem.c`, `src/lib.blood`).
    pub fn write_to_dir(&self, dir: impl AsRef<Path>) -> std::io::Result<()> {
        let root = dir.as_ref();
        std::fs::create_dir_all(root.join("src"))?;
        std::fs::create_dir_all(root.join("c"))?;
        std::fs::write(root.join("package.blood"), &self.package_blood)?;
        std::fs::write(root.join("c/rt_mem.c"), &self.rt_mem_c)?;
        std::fs::write(root.join("src/lib.blood"), &self.lib_blood)?;
        Ok(())
    }
}

#[derive(Clone, Debug)]
struct HelperStructInfo {
    name: String,
    fields: Vec<(String, ValueType)>,
    field_types: HashMap<String, ValueType>,
    has_default: bool,
    consts: HashMap<String, ValueType>,
    method_mut_self: HashMap<String, bool>,
    method_param_types: HashMap<String, Vec<ValueType>>,
    method_param_mut: HashMap<String, Vec<bool>>,
    method_has_slice_io: HashSet<String>,
    method_return_types: HashMap<String, ValueType>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ElemType {
    F32,
    F64,
    U8,
    U32,
    I32,
    U64,
    Bool,
    Clock,
    SleepGate,
    DcBlocker,
    Ring,
    QuadraturePhasor,
    Simd4,
    Decimator2x,
    Decimator4x,
    Oversampler2x,
    Oversampler4x,
    Helper(usize),
}

impl ElemType {
    fn from_syn(ty: &Type, helper_map: &HashMap<String, usize>) -> Option<Self> {
        let Type::Path(tp) = ty else {
            return None;
        };
        if tp.qself.is_some() || tp.path.segments.len() != 1 {
            return None;
        }
        let seg = &tp.path.segments[0];
        if !matches!(seg.arguments, syn::PathArguments::None) {
            return None;
        }
        match seg.ident.to_string().as_str() {
            "f32" => Some(Self::F32),
            "f64" => Some(Self::F64),
            "u8" => Some(Self::U8),
            "u32" => Some(Self::U32),
            "i32" => Some(Self::I32),
            "usize" | "u64" => Some(Self::U64),
            "bool" => Some(Self::Bool),
            "Clock" => Some(Self::Clock),
            "SleepGate" => Some(Self::SleepGate),
            "DcBlocker" => Some(Self::DcBlocker),
            "Ring" => Some(Self::Ring),
            "QuadraturePhasor" => Some(Self::QuadraturePhasor),
            "Simd4" => Some(Self::Simd4),
            "Decimator2x" => Some(Self::Decimator2x),
            "Decimator4x" => Some(Self::Decimator4x),
            "Oversampler2x" => Some(Self::Oversampler2x),
            "Oversampler4x" => Some(Self::Oversampler4x),
            other => helper_map.get(other).copied().map(Self::Helper),
        }
    }

    fn blood_name(self, helpers: &[HelperStructInfo]) -> String {
        match self {
            Self::F32 => "f32".to_string(),
            Self::F64 => "f64".to_string(),
            Self::U8 => "u8".to_string(),
            Self::U32 => "u32".to_string(),
            Self::I32 => "i32".to_string(),
            Self::U64 => "u64".to_string(),
            Self::Bool => "bool".to_string(),
            Self::Clock => "Clock".to_string(),
            Self::SleepGate => "SleepGate".to_string(),
            Self::DcBlocker => "DcBlocker".to_string(),
            Self::Ring => "Ring".to_string(),
            Self::QuadraturePhasor => "QuadraturePhasor".to_string(),
            Self::Simd4 => "Simd4".to_string(),
            Self::Decimator2x => "Decimator2x".to_string(),
            Self::Decimator4x => "Decimator4x".to_string(),
            Self::Oversampler2x => "Oversampler2x".to_string(),
            Self::Oversampler4x => "Oversampler4x".to_string(),
            Self::Helper(idx) => helpers[idx].name.clone(),
        }
    }

    fn default_zero_blood(self, helpers: &[HelperStructInfo]) -> Option<String> {
        match self {
            Self::F32 => Some("0.0f32".to_string()),
            Self::F64 => Some("0.0".to_string()),
            Self::U8 => Some("0u8".to_string()),
            Self::U32 => Some("0u32".to_string()),
            Self::I32 => Some("0i32".to_string()),
            Self::U64 => Some("0u64".to_string()),
            Self::Bool => Some("false".to_string()),
            Self::Clock => Some("clock_default()".to_string()),
            Self::SleepGate => Some("sleep_gate_new()".to_string()),
            Self::Helper(idx) if helpers[idx].has_default => {
                Some(format!("h_{}_default()", helpers[idx].name))
            }
            Self::Simd4 => Some("simd4_zero()".to_string()),
            Self::DcBlocker
            | Self::Ring
            | Self::QuadraturePhasor
            | Self::Decimator2x
            | Self::Decimator4x
            | Self::Oversampler2x
            | Self::Oversampler4x
            | Self::Helper(_) => None,
        }
    }
}

#[derive(Clone, Debug)]
struct PortSlot {
    signal: SignalKind,
    slot_offset: usize,
    chan_count: usize,
    rust_param: String,
    blood_ptrs: Vec<String>,
}

#[derive(Clone, Debug)]
struct PortPlan {
    inputs: Vec<PortSlot>,
    outputs: Vec<PortSlot>,
    total_chans: usize,
    /// When `process_planar` bundles all `K` homogeneous input ports into a single
    /// array parameter `inputs: [Option<[&[f32]; N]>; K]`, records `(param_name, K, N)`.
    input_array_param: Option<(String, usize, usize)>,
}

fn rust_port_param_chan_count(ty: &Type, int_consts: &HashMap<String, usize>) -> Option<usize> {
    // Unwrap `Option<T>`
    let inner = if let Type::Path(tp) = ty
        && let Some(seg) = tp.path.segments.last()
        && seg.ident == "Option"
        && let syn::PathArguments::AngleBracketed(ab) = &seg.arguments
        && ab.args.len() == 1
        && let syn::GenericArgument::Type(inner_ty) = &ab.args[0]
    {
        inner_ty
    } else {
        ty
    };
    match inner {
        Type::Array(arr) => eval_const_usize(&arr.len, int_consts),
        Type::Reference(r) => match &*r.elem {
            Type::Slice(s) => match &*s.elem {
                // `&[&[f32]]` / `&mut [&mut [f32]]` represents a stereo planar audio port slice.
                Type::Reference(inner_r) if matches!(&*inner_r.elem, Type::Slice(_)) => Some(2),
                _ => Some(1),
            },
            _ => None,
        },
        _ => None,
    }
}

fn is_f32_slice_ref(ty: &Type, want_mut: bool) -> bool {
    matches!(
        ty,
        Type::Reference(r) if r.mutability.is_some() == want_mut && matches!(&*r.elem, Type::Slice(_))
    )
}

fn single_const_usize_generic(func: &ImplItemFn) -> Option<String> {
    if func.sig.generics.params.len() != 1 {
        return None;
    }
    if let syn::GenericParam::Const(cp) = &func.sig.generics.params[0] {
        Some(cp.ident.to_string())
    } else {
        None
    }
}

fn extract_method_turbofish_usize(
    mc: &ExprMethodCall,
    int_consts: &HashMap<String, usize>,
) -> Option<usize> {
    let tf = mc.turbofish.as_ref()?;
    if tf.args.len() != 1 {
        return None;
    }
    match &tf.args[0] {
        syn::GenericArgument::Const(e) => eval_const_usize(e, int_consts),
        syn::GenericArgument::Type(Type::Path(tp)) => {
            let id = tp.path.get_ident()?.to_string();
            int_consts.get(&id).copied()
        }
        _ => None,
    }
}

fn collect_method_turbofish_usizes(
    file: &syn::File,
    method_name: &str,
    int_consts: &HashMap<String, usize>,
    out: &mut Vec<usize>,
) {
    fn walk_expr(
        e: &Expr,
        method_name: &str,
        int_consts: &HashMap<String, usize>,
        out: &mut Vec<usize>,
    ) {
        match e {
            Expr::MethodCall(mc) => {
                if mc.method == method_name
                    && let Some(v) = extract_method_turbofish_usize(mc, int_consts)
                {
                    out.push(v);
                }
                walk_expr(&mc.receiver, method_name, int_consts, out);
                for a in &mc.args {
                    walk_expr(a, method_name, int_consts, out);
                }
            }
            Expr::Block(b) => walk_block(&b.block, method_name, int_consts, out),
            Expr::If(ei) => {
                walk_expr(&ei.cond, method_name, int_consts, out);
                walk_block(&ei.then_branch, method_name, int_consts, out);
                if let Some((_, eb)) = &ei.else_branch {
                    walk_expr(eb, method_name, int_consts, out);
                }
            }
            Expr::While(ew) => {
                walk_expr(&ew.cond, method_name, int_consts, out);
                walk_block(&ew.body, method_name, int_consts, out);
            }
            Expr::ForLoop(fl) => {
                walk_expr(&fl.expr, method_name, int_consts, out);
                walk_block(&fl.body, method_name, int_consts, out);
            }
            Expr::Match(m) => {
                walk_expr(&m.expr, method_name, int_consts, out);
                for arm in &m.arms {
                    walk_expr(&arm.body, method_name, int_consts, out);
                }
            }
            Expr::Call(c) => {
                walk_expr(&c.func, method_name, int_consts, out);
                for a in &c.args {
                    walk_expr(a, method_name, int_consts, out);
                }
            }
            Expr::Binary(b) => {
                walk_expr(&b.left, method_name, int_consts, out);
                walk_expr(&b.right, method_name, int_consts, out);
            }
            Expr::Unary(u) => walk_expr(&u.expr, method_name, int_consts, out),
            Expr::Paren(p) => walk_expr(&p.expr, method_name, int_consts, out),
            Expr::Assign(a) => {
                walk_expr(&a.left, method_name, int_consts, out);
                walk_expr(&a.right, method_name, int_consts, out);
            }
            Expr::Return(r) => {
                if let Some(re) = &r.expr {
                    walk_expr(re, method_name, int_consts, out);
                }
            }
            _ => {}
        }
    }
    fn walk_block(
        b: &Block,
        method_name: &str,
        int_consts: &HashMap<String, usize>,
        out: &mut Vec<usize>,
    ) {
        for st in &b.stmts {
            match st {
                Stmt::Local(l) => {
                    if let Some(init) = &l.init {
                        walk_expr(&init.expr, method_name, int_consts, out);
                        if let Some((_, div)) = &init.diverge {
                            walk_expr(div, method_name, int_consts, out);
                        }
                    }
                }
                Stmt::Expr(e, _) => walk_expr(e, method_name, int_consts, out),
                _ => {}
            }
        }
    }
    for item in &file.items {
        if let Item::Impl(imp) = item {
            for ii in &imp.items {
                if let ImplItem::Fn(f) = ii {
                    walk_block(&f.block, method_name, int_consts, out);
                }
            }
        }
    }
}

/// Detect a private stereo planar helper `fn helper(&mut self, input: [&[f32]; 2], output: [&mut [f32]; 2])`.
fn is_planar_stereo_helper_sig(
    func: &ImplItemFn,
    int_consts: &HashMap<String, usize>,
) -> Option<(String, String)> {
    let mut typed = Vec::new();
    for arg in &func.sig.inputs {
        if let FnArg::Typed(pt) = arg {
            let Pat::Ident(pi) = &*pt.pat else {
                return None;
            };
            typed.push((pi.ident.to_string(), &*pt.ty));
        }
    }
    if typed.len() != 2 || !matches!(func.sig.output, ReturnType::Default) {
        return None;
    }
    let is_slice_pair = |ty: &Type, want_mut: bool| -> bool {
        let Type::Array(arr) = ty else {
            return false;
        };
        if eval_const_usize(&arr.len, int_consts) != Some(2) {
            return false;
        }
        matches!(
            &*arr.elem,
            Type::Reference(r) if r.mutability.is_some() == want_mut && matches!(&*r.elem, Type::Slice(_))
        )
    };
    if is_slice_pair(typed[0].1, false) && is_slice_pair(typed[1].1, true) {
        Some((typed[0].0.clone(), typed[1].0.clone()))
    } else {
        None
    }
}

/// Detect `[Option<[&[f32]; N]>; K]` or `[[&[f32]; N]; K]` -> `Some((K, N))`.
fn rust_input_port_array_shape(
    ty: &Type,
    int_consts: &HashMap<String, usize>,
) -> Option<(usize, usize)> {
    let Type::Array(outer) = ty else {
        return None;
    };
    let port_count = eval_const_usize(&outer.len, int_consts)?;
    let chan_count = rust_port_param_chan_count(&outer.elem, int_consts)?;
    Some((port_count, chan_count))
}

impl PortPlan {
    fn build(
        spec: &CustomNodeSpec,
        process_planar_fn: &ImplItemFn,
        int_consts: &HashMap<String, usize>,
        struct_name: &str,
        planar_method_name: &str,
    ) -> Result<Self, LowerError> {
        struct RustPortParam {
            name: String,
            chan_count: Option<usize>,
            array_shape: Option<(usize, usize)>,
        }
        let mut rust_params: Vec<RustPortParam> = Vec::new();
        for arg in &process_planar_fn.sig.inputs {
            if let FnArg::Typed(pt) = arg {
                let name = match &*pt.pat {
                    Pat::Ident(pi) => pi.ident.to_string(),
                    _ => "_".to_string(),
                };
                rust_params.push(RustPortParam {
                    name,
                    chan_count: rust_port_param_chan_count(&pt.ty, int_consts),
                    array_shape: rust_input_port_array_shape(&pt.ty, int_consts),
                });
            }
        }
        let bundled_inputs = !spec.inputs.is_empty()
            && rust_params.len() == 1 + spec.outputs.len()
            && rust_params[0]
                .array_shape
                .is_some_and(|(k, _)| k == spec.inputs.len());
        let expected_params = if bundled_inputs {
            1 + spec.outputs.len()
        } else {
            spec.inputs.len() + spec.outputs.len()
        };
        if rust_params.len() != expected_params {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::{planar_method_name}` has {} non-self parameters, expected {expected_params} for spec ({} in, {} out)",
                rust_params.len(),
                spec.inputs.len(),
                spec.outputs.len(),
            )));
        }

        let mut next_slot = 0usize;
        let mut inputs = Vec::with_capacity(spec.inputs.len());
        let mut input_array_param = None;
        for (pidx, port) in spec.inputs.iter().enumerate() {
            let (chan_count, blood_ptrs) = match port.signal {
                SignalKind::Audio => {
                    let ptrs = if pidx == 0 {
                        vec!["in_l".to_string(), "in_r".to_string()]
                    } else if pidx == 1 {
                        vec!["sc_l".to_string(), "sc_r".to_string()]
                    } else {
                        vec![format!("in{pidx}_l"), format!("in{pidx}_r")]
                    };
                    (2, ptrs)
                }
                SignalKind::Ambisonics => {
                    let ptrs = if pidx == 0 {
                        vec![
                            "foa_in_0".to_string(),
                            "foa_in_1".to_string(),
                            "foa_in_2".to_string(),
                            "foa_in_3".to_string(),
                        ]
                    } else {
                        vec![
                            format!("foa_in{pidx}_0"),
                            format!("foa_in{pidx}_1"),
                            format!("foa_in{pidx}_2"),
                            format!("foa_in{pidx}_3"),
                        ]
                    };
                    (4, ptrs)
                }
                SignalKind::Control => {
                    let ptrs = if pidx == 0 {
                        vec!["cv_in".to_string()]
                    } else {
                        vec![format!("cv_in_{pidx}")]
                    };
                    (1, ptrs)
                }
                other => {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported input port signal `{other:?}` on `{struct_name}`"
                    )));
                }
            };
            if bundled_inputs {
                let (k, n) = rust_params[0].array_shape.unwrap();
                if n != chan_count {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "`{struct_name}::{planar_method_name}` bundled input param `{}` channel count {n} does not match spec signal `{:?}` ({chan_count} ch)",
                        rust_params[0].name, port.signal
                    )));
                }
                if pidx == 0 {
                    input_array_param = Some((rust_params[0].name.clone(), k, n));
                }
            } else if rust_params[pidx].chan_count != Some(chan_count) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "`{struct_name}::{planar_method_name}` input param `{}` channel count {:?} does not match spec signal `{:?}` ({chan_count} ch)",
                    rust_params[pidx].name, rust_params[pidx].chan_count, port.signal
                )));
            }
            let rparam = if bundled_inputs {
                format!("{}[{pidx}]", rust_params[0].name)
            } else {
                rust_params[pidx].name.clone()
            };
            inputs.push(PortSlot {
                signal: port.signal,
                slot_offset: next_slot,
                chan_count,
                rust_param: rparam,
                blood_ptrs,
            });
            next_slot += chan_count;
        }
        let _in_chans = next_slot;

        if spec.outputs.is_empty() {
            return Err(LowerError::UnsupportedConstruct(format!(
                "lowerer requires at least 1 output port for `{struct_name}`"
            )));
        }
        let out_param_base = if bundled_inputs { 1 } else { spec.inputs.len() };
        let mut outputs = Vec::with_capacity(spec.outputs.len());
        for (pidx, port) in spec.outputs.iter().enumerate() {
            let (chan_count, blood_ptrs) = match port.signal {
                SignalKind::Audio => {
                    let ptrs = if pidx == 0 {
                        vec!["out_l".to_string(), "out_r".to_string()]
                    } else {
                        vec![format!("out{pidx}_l"), format!("out{pidx}_r")]
                    };
                    (2, ptrs)
                }
                SignalKind::Ambisonics => {
                    let ptrs = if pidx == 0 {
                        vec![
                            "foa_out_0".to_string(),
                            "foa_out_1".to_string(),
                            "foa_out_2".to_string(),
                            "foa_out_3".to_string(),
                        ]
                    } else {
                        vec![
                            format!("foa_out{pidx}_0"),
                            format!("foa_out{pidx}_1"),
                            format!("foa_out{pidx}_2"),
                            format!("foa_out{pidx}_3"),
                        ]
                    };
                    (4, ptrs)
                }
                SignalKind::Control => {
                    let ptrs = if pidx == 1 && spec.outputs[0].signal == SignalKind::Audio {
                        vec!["cv_out".to_string()]
                    } else {
                        vec![format!("cv_out_{pidx}")]
                    };
                    (1, ptrs)
                }
                other => {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported output port signal `{other:?}` on `{struct_name}`"
                    )));
                }
            };
            let param_idx = out_param_base + pidx;
            if rust_params[param_idx].chan_count != Some(chan_count) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "`{struct_name}::{planar_method_name}` output param `{}` channel count {:?} does not match spec signal `{:?}` ({chan_count} ch)",
                    rust_params[param_idx].name, rust_params[param_idx].chan_count, port.signal
                )));
            }
            outputs.push(PortSlot {
                signal: port.signal,
                slot_offset: next_slot,
                chan_count,
                rust_param: rust_params[param_idx].name.clone(),
                blood_ptrs,
            });
            next_slot += chan_count;
        }

        Ok(Self {
            inputs,
            outputs,
            total_chans: next_slot,
            input_array_param,
        })
    }

    fn find_input_by_param(&self, name: &str) -> Option<&PortSlot> {
        self.inputs.iter().find(|p| p.rust_param == name)
    }

    fn find_output_by_param(&self, name: &str) -> Option<&PortSlot> {
        self.outputs.iter().find(|p| p.rust_param == name)
    }

    fn is_reserved_blood_ptr(&self, name: &str) -> bool {
        self.inputs
            .iter()
            .chain(self.outputs.iter())
            .any(|p| p.blood_ptrs.iter().any(|b| b == name))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueType {
    Elem(ElemType),
    Array(ElemType, usize),
    Array2D(ElemType, usize, usize),
    Array3D(ElemType, usize, usize, usize),
    ArrayTuple2(ElemType, ElemType, usize),
    Tuple2(ElemType, ElemType),
    Tuple3(ElemType, ElemType, ElemType),
    Tuple4(ElemType, ElemType, ElemType, ElemType),
    Tuple2Pairs(ElemType, ElemType, ElemType, ElemType),
    Tuple2Arr(ElemType, usize, ElemType, usize),
    OptHelper(usize),
}

impl ValueType {
    fn from_syn(
        ty: &Type,
        int_consts: &HashMap<String, usize>,
        helper_map: &HashMap<String, usize>,
    ) -> Option<Self> {
        if let Some(e) = ElemType::from_syn(ty, helper_map) {
            return Some(Self::Elem(e));
        }
        if let Type::Array(arr) = ty
            && let Some(n) = eval_const_usize(&arr.len, int_consts)
        {
            if let Some(e) = ElemType::from_syn(&arr.elem, helper_map) {
                return Some(Self::Array(e, n));
            }
            if let Type::Array(inner) = &*arr.elem
                && let Some(m) = eval_const_usize(&inner.len, int_consts)
            {
                if let Some(e) = ElemType::from_syn(&inner.elem, helper_map) {
                    return Some(Self::Array2D(e, m, n));
                }
                if let Type::Array(inner2) = &*inner.elem
                    && let Some(k) = eval_const_usize(&inner2.len, int_consts)
                    && let Some(e) = ElemType::from_syn(&inner2.elem, helper_map)
                {
                    return Some(Self::Array3D(e, k, m, n));
                }
            }
            if let Type::Tuple(tup) = &*arr.elem
                && tup.elems.len() == 2
                && let (Some(a), Some(b)) = (
                    ElemType::from_syn(&tup.elems[0], helper_map),
                    ElemType::from_syn(&tup.elems[1], helper_map),
                )
            {
                return Some(Self::ArrayTuple2(a, b, n));
            }
        }
        if let Type::Tuple(tup) = ty {
            if tup.elems.len() == 2
                && let (Some(a), Some(b)) = (
                    ElemType::from_syn(&tup.elems[0], helper_map),
                    ElemType::from_syn(&tup.elems[1], helper_map),
                )
            {
                return Some(Self::Tuple2(a, b));
            }
            if tup.elems.len() == 2
                && let (Type::Array(a0), Type::Array(a1)) = (&tup.elems[0], &tup.elems[1])
                && let (Some(n0), Some(n1)) = (
                    eval_const_usize(&a0.len, int_consts),
                    eval_const_usize(&a1.len, int_consts),
                )
                && let (Some(e0), Some(e1)) = (
                    ElemType::from_syn(&a0.elem, helper_map),
                    ElemType::from_syn(&a1.elem, helper_map),
                )
            {
                return Some(Self::Tuple2Arr(e0, n0, e1, n1));
            }
            if tup.elems.len() == 2
                && let (Type::Tuple(t0), Type::Tuple(t1)) = (&tup.elems[0], &tup.elems[1])
                && t0.elems.len() == 2
                && t1.elems.len() == 2
                && let (Some(a), Some(b), Some(c), Some(d)) = (
                    ElemType::from_syn(&t0.elems[0], helper_map),
                    ElemType::from_syn(&t0.elems[1], helper_map),
                    ElemType::from_syn(&t1.elems[0], helper_map),
                    ElemType::from_syn(&t1.elems[1], helper_map),
                )
            {
                return Some(Self::Tuple2Pairs(a, b, c, d));
            }
            if tup.elems.len() == 3
                && let (Some(a), Some(b), Some(c)) = (
                    ElemType::from_syn(&tup.elems[0], helper_map),
                    ElemType::from_syn(&tup.elems[1], helper_map),
                    ElemType::from_syn(&tup.elems[2], helper_map),
                )
            {
                return Some(Self::Tuple3(a, b, c));
            }
            if tup.elems.len() == 4
                && let (Some(a), Some(b), Some(c), Some(d)) = (
                    ElemType::from_syn(&tup.elems[0], helper_map),
                    ElemType::from_syn(&tup.elems[1], helper_map),
                    ElemType::from_syn(&tup.elems[2], helper_map),
                    ElemType::from_syn(&tup.elems[3], helper_map),
                )
            {
                return Some(Self::Tuple4(a, b, c, d));
            }
        }
        if let Type::Reference(r) = ty {
            return Self::from_syn(&r.elem, int_consts, helper_map);
        }
        None
    }

    fn blood_name(self, helpers: &[HelperStructInfo]) -> String {
        match self {
            Self::Elem(e) => e.blood_name(helpers),
            Self::Array(e, n) => format!("[{}; {n}]", e.blood_name(helpers)),
            Self::Array2D(e, m, n) => format!("[[{}; {m}]; {n}]", e.blood_name(helpers)),
            Self::Array3D(e, k, m, n) => {
                format!("[[[{}; {k}]; {m}]; {n}]", e.blood_name(helpers))
            }
            Self::ArrayTuple2(a, b, n) => {
                format!(
                    "[({}, {}); {n}]",
                    a.blood_name(helpers),
                    b.blood_name(helpers)
                )
            }
            Self::Tuple2(a, b) => format!("({}, {})", a.blood_name(helpers), b.blood_name(helpers)),
            Self::Tuple3(a, b, c) => format!(
                "({}, {}, {})",
                a.blood_name(helpers),
                b.blood_name(helpers),
                c.blood_name(helpers)
            ),
            Self::Tuple4(a, b, c, d) => format!(
                "({}, {}, {}, {})",
                a.blood_name(helpers),
                b.blood_name(helpers),
                c.blood_name(helpers),
                d.blood_name(helpers)
            ),
            Self::Tuple2Pairs(a, b, c, d) => format!(
                "(({}, {}), ({}, {}))",
                a.blood_name(helpers),
                b.blood_name(helpers),
                c.blood_name(helpers),
                d.blood_name(helpers)
            ),
            Self::Tuple2Arr(a, na, b, nb) => format!(
                "([{}; {na}], [{}; {nb}])",
                a.blood_name(helpers),
                b.blood_name(helpers)
            ),
            Self::OptHelper(hidx) => format!("(bool, {})", helpers[hidx].name),
        }
    }

    fn default_zero_blood(self, helpers: &[HelperStructInfo]) -> Option<String> {
        match self {
            Self::Elem(e) => e.default_zero_blood(helpers),
            Self::Array(e, n) => Some(format!("[{}; {n}]", e.default_zero_blood(helpers)?)),
            Self::Array2D(e, m, n) => {
                Some(format!("[[{}; {m}]; {n}]", e.default_zero_blood(helpers)?))
            }
            Self::Array3D(e, k, m, n) => Some(format!(
                "[[[{}; {k}]; {m}]; {n}]",
                e.default_zero_blood(helpers)?
            )),
            Self::ArrayTuple2(a, b, n) => Some(format!(
                "[({}, {}); {n}]",
                a.default_zero_blood(helpers)?,
                b.default_zero_blood(helpers)?
            )),
            Self::Tuple2(a, b) => Some(format!(
                "({}, {})",
                a.default_zero_blood(helpers)?,
                b.default_zero_blood(helpers)?
            )),
            Self::Tuple3(a, b, c) => Some(format!(
                "({}, {}, {})",
                a.default_zero_blood(helpers)?,
                b.default_zero_blood(helpers)?,
                c.default_zero_blood(helpers)?
            )),
            Self::Tuple4(a, b, c, d) => Some(format!(
                "({}, {}, {}, {})",
                a.default_zero_blood(helpers)?,
                b.default_zero_blood(helpers)?,
                c.default_zero_blood(helpers)?,
                d.default_zero_blood(helpers)?
            )),
            Self::Tuple2Pairs(a, b, c, d) => Some(format!(
                "(({}, {}), ({}, {}))",
                a.default_zero_blood(helpers)?,
                b.default_zero_blood(helpers)?,
                c.default_zero_blood(helpers)?,
                d.default_zero_blood(helpers)?
            )),
            Self::Tuple2Arr(a, na, b, nb) => Some(format!(
                "([{}; {na}], [{}; {nb}])",
                a.default_zero_blood(helpers)?,
                b.default_zero_blood(helpers)?
            )),
            Self::OptHelper(hidx) => {
                Some(format!("(false, {})", helper_zero_literal(hidx, helpers)?))
            }
        }
    }

    fn scalar(self) -> Option<ElemType> {
        match self {
            Self::Elem(e) => Some(e),
            Self::Array(_, _)
            | Self::Array2D(_, _, _)
            | Self::Array3D(_, _, _, _)
            | Self::ArrayTuple2(_, _, _)
            | Self::Tuple2(_, _)
            | Self::Tuple3(_, _, _)
            | Self::Tuple4(_, _, _, _)
            | Self::Tuple2Pairs(_, _, _, _)
            | Self::Tuple2Arr(_, _, _, _)
            | Self::OptHelper(_) => None,
        }
    }

    fn contains_ring(self) -> bool {
        matches!(
            self,
            Self::Elem(ElemType::Ring)
                | Self::Array(ElemType::Ring, _)
                | Self::Array2D(ElemType::Ring, _, _)
        )
    }
}

fn helper_zero_literal(hidx: usize, helpers: &[HelperStructInfo]) -> Option<String> {
    let h = &helpers[hidx];
    let mut parts = Vec::with_capacity(h.fields.len());
    for (fname, fty) in &h.fields {
        let z = fty.default_zero_blood(helpers)?;
        parts.push(format!("{fname}: {z}"));
    }
    Some(format!("{} {{ {} }}", h.name, parts.join(", ")))
}

fn use_tree_imports_const(
    tree: &UseTree,
    prefix: &mut Vec<String>,
    ty_mod: &str,
    const_name: &str,
) -> bool {
    match tree {
        UseTree::Path(up) => {
            prefix.push(up.ident.to_string());
            let found = use_tree_imports_const(&up.tree, prefix, ty_mod, const_name);
            prefix.pop();
            found
        }
        UseTree::Name(un) => {
            un.ident == const_name
                && prefix.len() >= 2
                && prefix[prefix.len() - 2] == ty_mod
                && prefix[prefix.len() - 1] == "consts"
        }
        UseTree::Group(ug) => ug
            .items
            .iter()
            .any(|t| use_tree_imports_const(t, prefix, ty_mod, const_name)),
        _ => false,
    }
}

fn struct_derives_default(item: &ItemStruct) -> bool {
    for attr in &item.attrs {
        if attr.path().is_ident("derive")
            && let Ok(list) = attr.meta.require_list()
            && list
                .tokens
                .to_string()
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .any(|tok| tok == "Default")
        {
            return true;
        }
    }
    false
}

/// Deterministically lower a Rust DSP source file into a freestanding Blood `manifold-node-v1` package.
pub fn lower_rust_dsp_to_blood(
    rust_source: &str,
    config: &LowerConfig<'_>,
) -> Result<LoweredBloodPackage, LowerError> {
    let file = syn::parse_file(rust_source).map_err(|e| LowerError::ParseFailed(e.to_string()))?;

    // 1. Collect top-level constants (resolving integer constants like `PARAM_COUNT` first),
    //    `use` imports (for `std::f64::consts::PI`), free helper functions, the primary DSP
    //    struct, and any same-file `Copy` helper structs.
    let mut consts: Vec<&ItemConst> = Vec::new();
    let mut free_fns: Vec<&ItemFn> = Vec::new();
    let mut int_consts: HashMap<String, usize> = HashMap::new();
    let mut all_structs: Vec<&ItemStruct> = Vec::new();
    let mut target_struct: Option<&ItemStruct> = None;
    let mut pi_is_f64 = false;
    let mut tau_is_f64 = false;
    let mut sqrt_2_is_f32 = false;

    for item in &file.items {
        match item {
            Item::Use(ItemUse { tree, .. }) => {
                let mut prefix = Vec::new();
                if use_tree_imports_const(tree, &mut prefix, "f64", "PI") {
                    pi_is_f64 = true;
                }
                prefix.clear();
                if use_tree_imports_const(tree, &mut prefix, "f64", "TAU") {
                    tau_is_f64 = true;
                }
                prefix.clear();
                if use_tree_imports_const(tree, &mut prefix, "f32", "SQRT_2") {
                    sqrt_2_is_f32 = true;
                }
            }
            Item::Const(c) => {
                if let Some(v) = eval_const_usize(&c.expr, &int_consts) {
                    int_consts.insert(c.ident.to_string(), v);
                }
                consts.push(c);
            }
            Item::Fn(f) => free_fns.push(f),
            Item::Struct(s) => {
                if matches!(s.vis, syn::Visibility::Public(_))
                    && config.struct_name.is_none_or(|wanted| s.ident == wanted)
                    && target_struct.is_none()
                {
                    target_struct = Some(s);
                } else {
                    all_structs.push(s);
                }
            }
            _ => {}
        }
    }

    let item_struct = target_struct.ok_or(LowerError::MissingPrimaryStruct)?;
    let struct_name = item_struct.ident.to_string();
    if !item_struct.generics.params.is_empty() {
        return Err(LowerError::UnsupportedConstruct(format!(
            "generic struct `{struct_name}`"
        )));
    }

    // Collect same-file pure-value (`Copy`, zero-`Ring`) helper structs in declaration order.
    // Non-primary structs containing `Vec`/FFT/generic fields are skipped; if the primary
    // struct references them, primary field validation below declines cleanly.
    let mut helpers: Vec<HelperStructInfo> = Vec::new();
    let mut helper_map: HashMap<String, usize> = HashMap::new();
    for hs in &all_structs {
        if !hs.generics.params.is_empty() {
            continue;
        }
        let Fields::Named(h_named) = &hs.fields else {
            continue;
        };
        let mut h_fields = Vec::new();
        let mut h_field_types = HashMap::new();
        let mut ok = true;
        for Field { ident, ty, .. } in &h_named.named {
            let Some(id) = ident else {
                ok = false;
                break;
            };
            let Some(vt) = ValueType::from_syn(ty, &int_consts, &helper_map) else {
                ok = false;
                break;
            };
            if vt.contains_ring() {
                ok = false;
                break;
            }
            let fname = id.to_string();
            h_field_types.insert(fname.clone(), vt);
            h_fields.push((fname, vt));
        }
        if ok {
            let idx = helpers.len();
            let hname = hs.ident.to_string();
            let has_default = struct_derives_default(hs)
                && h_fields
                    .iter()
                    .all(|(_, vt)| vt.default_zero_blood(&helpers).is_some());
            helper_map.insert(hname.clone(), idx);
            helpers.push(HelperStructInfo {
                name: hname,
                fields: h_fields,
                field_types: h_field_types,
                has_default,
                consts: HashMap::new(),
                method_mut_self: HashMap::new(),
                method_param_types: HashMap::new(),
                method_param_mut: HashMap::new(),
                method_has_slice_io: HashSet::new(),
                method_return_types: HashMap::new(),
            });
        }
    }

    // Collect `impl <Helper>` methods and associated constants for each accepted same-file helper struct.
    let mut helper_impl_fns: Vec<Vec<(String, &ImplItemFn)>> = vec![Vec::new(); helpers.len()];
    let mut helper_impl_consts: Vec<Vec<&syn::ImplItemConst>> = vec![Vec::new(); helpers.len()];
    for item in &file.items {
        if let Item::Impl(imp) = item
            && imp.trait_.is_none()
            && let Type::Path(tp) = &*imp.self_ty
            && let Some(seg) = tp.path.segments.last()
            && let Some(&hidx) = helper_map.get(&seg.ident.to_string())
        {
            for impl_item in &imp.items {
                if let ImplItem::Const(ic) = impl_item {
                    let cname = ic.ident.to_string();
                    let cty = if is_self_type(&ic.ty, &helpers[hidx].name) {
                        Some(ValueType::Elem(ElemType::Helper(hidx)))
                    } else {
                        ValueType::from_syn(&ic.ty, &int_consts, &helper_map)
                    };
                    if let Some(vt) = cty {
                        helpers[hidx].consts.insert(cname, vt);
                        helper_impl_consts[hidx].push(ic);
                    }
                }
                if let ImplItem::Fn(func) = impl_item {
                    let mname = func.sig.ident.to_string();
                    let is_mut = func.sig.inputs.first().is_some_and(
                        |arg| matches!(arg, FnArg::Receiver(r) if r.mutability.is_some()),
                    );
                    let mut ptypes = Vec::new();
                    let mut pmut = Vec::new();
                    let mut has_in_slice = false;
                    let mut has_out_slice = false;
                    for arg in &func.sig.inputs {
                        if let FnArg::Typed(pt) = arg {
                            if is_f32_slice_ref(&pt.ty, false) {
                                has_in_slice = true;
                                continue;
                            }
                            if is_f32_slice_ref(&pt.ty, true) {
                                has_out_slice = true;
                                continue;
                            }
                            pmut.push(
                                matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some()),
                            );
                            let inner_ty = match &*pt.ty {
                                Type::Reference(r) => &*r.elem,
                                other => other,
                            };
                            if is_self_type(inner_ty, &helpers[hidx].name) {
                                ptypes.push(ValueType::Elem(ElemType::Helper(hidx)));
                            } else if let Some(vt) =
                                ValueType::from_syn(&pt.ty, &int_consts, &helper_map)
                            {
                                ptypes.push(vt);
                            }
                        }
                    }
                    if has_in_slice && has_out_slice {
                        helpers[hidx].method_has_slice_io.insert(mname.clone());
                    }
                    helpers[hidx].method_mut_self.insert(mname.clone(), is_mut);
                    helpers[hidx]
                        .method_param_types
                        .insert(mname.clone(), ptypes);
                    helpers[hidx].method_param_mut.insert(mname.clone(), pmut);
                    if let ReturnType::Type(_, ty) = &func.sig.output {
                        if is_self_type(ty, &helpers[hidx].name) {
                            helpers[hidx]
                                .method_return_types
                                .insert(mname.clone(), ValueType::Elem(ElemType::Helper(hidx)));
                        } else if let Some(vt) = ValueType::from_syn(ty, &int_consts, &helper_map) {
                            helpers[hidx].method_return_types.insert(mname.clone(), vt);
                        }
                    }
                    helper_impl_fns[hidx].push((mname, func));
                }
            }
        }
    }

    let Fields::Named(named_fields) = &item_struct.fields else {
        return Err(LowerError::UnsupportedConstruct(format!(
            "tuple/unit struct `{struct_name}`"
        )));
    };

    let mut fields: Vec<(String, ValueType)> = Vec::new();
    let mut field_types: HashMap<String, ValueType> = HashMap::new();
    let mut ring_fields: Vec<(String, Option<usize>)> = Vec::new();
    for Field { ident, ty, .. } in &named_fields.named {
        let name = ident
            .as_ref()
            .ok_or_else(|| LowerError::UnsupportedConstruct("unnamed field".into()))?
            .to_string();
        let Some(vt) = ValueType::from_syn(ty, &int_consts, &helper_map) else {
            return Err(LowerError::UnsupportedFieldType {
                struct_name,
                field: name,
                ty: type_summary(ty),
            });
        };
        if vt.contains_ring() {
            match vt {
                ValueType::Elem(ElemType::Ring) => ring_fields.push((name.clone(), None)),
                ValueType::Array(ElemType::Ring, n) => ring_fields.push((name.clone(), Some(n))),
                _ => {}
            }
        }
        field_types.insert(name.clone(), vt);
        fields.push((name, vt));
    }
    let uses_ring = !ring_fields.is_empty();

    // 2. Locate `impl <Struct>` block.
    let mut impl_block: Option<&ItemImpl> = None;
    for item in &file.items {
        if let Item::Impl(imp) = item
            && imp.trait_.is_none()
            && let Type::Path(tp) = &*imp.self_ty
            && tp
                .path
                .segments
                .last()
                .is_some_and(|seg| seg.ident == struct_name)
        {
            impl_block = Some(imp);
            break;
        }
    }
    let imp = impl_block.ok_or_else(|| LowerError::MissingImplBlock(struct_name.clone()))?;

    let mut methods: HashMap<String, &ImplItemFn> = HashMap::new();
    let mut method_order: Vec<String> = Vec::new();
    for item in &imp.items {
        if let ImplItem::Fn(func) = item {
            let name = func.sig.ident.to_string();
            method_order.push(name.clone());
            methods.insert(name, func);
        }
    }

    let planar_method_name = if methods.contains_key("process_planar_with_sidechain") {
        "process_planar_with_sidechain"
    } else if methods.contains_key("process_planar") {
        "process_planar"
    } else if methods.contains_key("process_split") {
        "process_split"
    } else {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`impl {struct_name}` missing `process_planar`"
        )));
    };
    for req in ["new", "set_parameter", "reset"] {
        if !methods.contains_key(req) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`impl {struct_name}` missing required method `{req}`"
            )));
        }
    }
    let synth_target_from_snapshot =
        !methods.contains_key("target_parameter") && methods.contains_key("control_snapshot");
    if !methods.contains_key("target_parameter") && !synth_target_from_snapshot {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`impl {struct_name}` missing required method `target_parameter`"
        )));
    }

    let process_planar_fn = methods[planar_method_name];
    let port_plan = PortPlan::build(
        config.spec,
        process_planar_fn,
        &int_consts,
        &struct_name,
        planar_method_name,
    )?;
    let meter_takes_band = config
        .meter_method
        .is_some_and(|mm| methods.get(mm).is_some_and(|f| f.sig.inputs.len() >= 2));

    let mut free_fn_names: HashSet<String> = HashSet::new();
    let mut free_fn_mut_params: HashMap<String, Vec<bool>> = HashMap::new();
    let mut free_fn_param_types: HashMap<String, Vec<Option<ValueType>>> = HashMap::new();
    for f in &free_fns {
        let fname = f.sig.ident.to_string();
        let mut_flags: Vec<bool> = f
            .sig
            .inputs
            .iter()
            .map(|a| matches!(a, FnArg::Typed(pt) if matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some())))
            .collect();
        let param_tys: Vec<Option<ValueType>> = f
            .sig
            .inputs
            .iter()
            .map(|a| match a {
                FnArg::Typed(pt) => {
                    let inner_ty = match &*pt.ty {
                        Type::Reference(r) => &*r.elem,
                        other => other,
                    };
                    ValueType::from_syn(inner_ty, &int_consts, &helper_map)
                }
                _ => None,
            })
            .collect();
        free_fn_mut_params.insert(fname.clone(), mut_flags);
        free_fn_param_types.insert(fname.clone(), param_tys);
        free_fn_names.insert(fname);
    }

    let mut const_types: HashMap<String, ValueType> = HashMap::new();
    for c in &consts {
        if let Some(vt) = ValueType::from_syn(&c.ty, &int_consts, &helper_map) {
            const_types.insert(c.ident.to_string(), vt);
        }
    }

    let mut ctx = EmitCtx {
        struct_name: struct_name.clone(),
        field_types,
        helpers,
        helper_map,
        active_helper_struct: None,
        const_types,
        int_consts,
        method_mut_self: HashMap::new(),
        method_mut_params: HashMap::new(),
        method_return_types: HashMap::new(),
        known_methods: methods.keys().cloned().collect(),
        planar_helper_methods: HashSet::new(),
        free_fn_names,
        free_fn_mut_params,
        free_fn_param_types,
        free_fn_return_types: HashMap::new(),
        var_types: HashMap::new(),
        local_closures: HashMap::new(),
        input_buf_bindings: HashMap::new(),
        output_buf_bindings: HashMap::new(),
        subslice_input_bindings: HashMap::new(),
        subslice_output_bindings: HashMap::new(),
        deref_out_bindings: HashMap::new(),
        mut_ref_aliases: HashMap::new(),
        active_opt_input_port: None,
        active_opt_output_ports: HashMap::new(),
        opt_single_output_buf: HashMap::new(),
        zero_band_closures: HashSet::new(),
        chunk4_bufs: HashMap::new(),
        rem4_bufs: HashMap::new(),
        chunk4_cursor: HashMap::new(),
        local_self_vars: HashSet::new(),
        shadowed_planar_args: HashSet::new(),
        key_planar_active: false,
        binding_epochs: HashMap::new(),
        next_binding_epoch: 1,
        next_loop_id: 0,
        in_closure_expansion: false,
        current_fn_is_process_planar: false,
        port_plan: port_plan.clone(),
        uses_ring,
        pi_is_f64,
        tau_is_f64,
        sqrt_2_is_f32,
        loop_writeback: None,
    };
    for (name, f) in &methods {
        if *name != planar_method_name && is_planar_stereo_helper_sig(f, &ctx.int_consts).is_some()
        {
            ctx.planar_helper_methods.insert((*name).clone());
        }
        let is_mut = f
            .sig
            .inputs
            .first()
            .is_some_and(|arg| matches!(arg, FnArg::Receiver(r) if r.mutability.is_some()));
        let mut_params: Vec<bool> = f
            .sig
            .inputs
            .iter()
            .filter_map(|arg| match arg {
                FnArg::Typed(pt) => Some(matches!(
                    &*pt.ty,
                    Type::Reference(r) if r.mutability.is_some()
                )),
                FnArg::Receiver(_) => None,
            })
            .collect();
        ctx.method_mut_self.insert(name.clone(), is_mut);
        ctx.method_mut_params.insert(name.clone(), mut_params);
        if let ReturnType::Type(_, ty) = &f.sig.output
            && let Some(vt) = ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map)
        {
            ctx.method_return_types.insert(name.clone(), vt);
        }
    }
    for f in &free_fns {
        if let ReturnType::Type(_, ty) = &f.sig.output
            && let Some(vt) = ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map)
        {
            ctx.free_fn_return_types.insert(f.sig.ident.to_string(), vt);
        }
    }

    // 3. Emit Blood source file.
    let mut out = String::new();
    let pkg = config.package_name;
    writeln!(
        out,
        "/// Auto-lowered from Rust DSP (`{struct_name}`) into Blood `manifold-node-v1`."
    )
    .unwrap();
    writeln!(out, "namespace {pkg};\n").unwrap();

    let manifest_json = json!({
        "schemaVersion": 1,
        "nodes": [config.spec.to_json()],
    })
    .to_string();
    writeln!(out, "const TYPE_ID: str = {:?}", config.spec.type_id).unwrap();
    writeln!(out, "const MANIFEST: str = {manifest_json:?}").unwrap();
    writeln!(out, "const FRAC_1_SQRT_2: f32 = 0.7071067811865476f32").unwrap();
    writeln!(out, "const PI_F32: f32 = 3.141592653589793f32").unwrap();
    writeln!(out, "const TAU_F32: f32 = 6.283185307179586f32\n").unwrap();

    // Declare RtMem early so `ring_new` / `ring_free` in the runtime prelude resolve cleanly.
    out.push_str(
        r#"extern service RtMem {
    fn alloc(len: std.ffi.CSize, align: std.ffi.CSize) -> std.ffi.MutPtr<u8> = "manifold_blood_alloc"
    fn free(ptr: std.ffi.MutPtr<u8>, len: std.ffi.CSize) = "manifold_blood_free"
    fn scratch(len: std.ffi.CSize) -> std.ffi.MutPtr<u8> = "manifold_blood_scratch"
}
"#,
    );

    out.push_str(BLOOD_RUNTIME_HELPERS);
    if rust_source.contains("Simd4") {
        out.push_str(BLOOD_SIMD4_HELPERS);
    }
    if rust_source.contains("Decimator2x")
        || rust_source.contains("Decimator4x")
        || rust_source.contains("Oversampler2x")
        || rust_source.contains("Oversampler4x")
    {
        out.push_str(BLOOD_OVERSAMPLE_HELPERS);
    }

    // Emit same-file `Copy` helper struct declarations BEFORE top-level `const`s so
    // constant arrays of helper structs (e.g. `const GEOMETRIES: [ModeTable; 6]`) resolve.
    for hidx in 0..ctx.helpers.len() {
        let hname = ctx.helpers[hidx].name.clone();
        let hfields = ctx.helpers[hidx].fields.clone();
        writeln!(out, "@repr(C) @derive(Copy)").unwrap();
        writeln!(out, "pub struct {hname} {{").unwrap();
        for (fname, fty) in &hfields {
            writeln!(out, "    {fname}: {},", fty.blood_name(&ctx.helpers)).unwrap();
        }
        writeln!(out, "}}\n").unwrap();
    }

    // Emit top-level constants (scalar, fixed arrays, tuple arrays, and helper struct arrays).
    for c in &consts {
        let name = c.ident.to_string();
        if let Some(vt) = ValueType::from_syn(&c.ty, &ctx.int_consts, &ctx.helper_map) {
            let expr_s = lower_expr(&c.expr, &mut ctx, Some(vt))?;
            writeln!(
                out,
                "const {name}: {} = {expr_s}",
                vt.blood_name(&ctx.helpers)
            )
            .unwrap();
        }
    }
    writeln!(out).unwrap();

    // Emit helper struct associated constants, `default()`, and inherent methods.
    for hidx in 0..ctx.helpers.len() {
        let hname = ctx.helpers[hidx].name.clone();
        let hfields = ctx.helpers[hidx].fields.clone();
        let has_default = ctx.helpers[hidx].has_default;
        ctx.active_helper_struct = Some(hidx);
        for ic in &helper_impl_consts[hidx] {
            let cname = ic.ident.to_string();
            if let Some(&vt) = ctx.helpers[hidx].consts.get(&cname) {
                let expr_s = lower_expr(&ic.expr, &mut ctx, Some(vt))?;
                writeln!(
                    out,
                    "const h_{hname}_{cname}: {} = {expr_s}",
                    vt.blood_name(&ctx.helpers)
                )
                .unwrap();
            }
        }
        ctx.active_helper_struct = None;
        if has_default {
            let mut inits = Vec::with_capacity(hfields.len());
            for (fname, fty) in &hfields {
                let z = fty
                    .default_zero_blood(&ctx.helpers)
                    .expect("has_default checked");
                inits.push(format!("{fname}: {z}"));
            }
            writeln!(
                out,
                "@inline\nfn h_{hname}_default() -> {hname} {{\n    {hname} {{ {} }}\n}}\n",
                inits.join(", ")
            )
            .unwrap();
        }
        for (mname, func) in &helper_impl_fns[hidx] {
            if let Some(const_param) = single_const_usize_generic(func) {
                let mut vals: Vec<usize> = Vec::new();
                collect_method_turbofish_usizes(&file, mname, &ctx.int_consts, &mut vals);
                vals.sort_unstable();
                vals.dedup();
                for cval in vals {
                    let prev = ctx.int_consts.insert(const_param.clone(), cval);
                    let spec_name = format!("{mname}_{cval}");
                    let res = emit_helper_method(hidx, &spec_name, func, &mut ctx, &mut out);
                    if let Some(p) = prev {
                        ctx.int_consts.insert(const_param.clone(), p);
                    } else {
                        ctx.int_consts.remove(&const_param);
                    }
                    res?;
                }
            } else {
                emit_helper_method(hidx, mname, func, &mut ctx, &mut out)?;
            }
        }
    }

    // Emit top-level free helper functions (e.g. `defaults`, `set_value`, `poly_blep`).
    for f in &free_fns {
        emit_free_fn(f, &mut ctx, &mut out)?;
    }

    // Emit `@repr(C) @derive(Copy) struct <StructName>`.
    writeln!(out, "@repr(C) @derive(Copy)").unwrap();
    writeln!(out, "pub struct {struct_name} {{").unwrap();
    for (fname, fty) in &fields {
        writeln!(out, "    {fname}: {},", fty.blood_name(&ctx.helpers)).unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    writeln!(out, "@repr(C) @derive(Copy)").unwrap();
    writeln!(out, "pub struct Instance {{").unwrap();
    writeln!(out, "    dsp: {struct_name},").unwrap();
    writeln!(out, "    max_frames: u64,").unwrap();
    writeln!(out, "    tail_samples: u32,").unwrap();
    writeln!(out, "}}\n").unwrap();

    // Emit `dsp_is_valid` so `manifold_node_create` catches any failed Ring allocation
    // and unwinds partially allocated rings before publishing a handle.
    writeln!(out, "fn dsp_is_valid(s: {struct_name}) -> bool {{").unwrap();
    if ring_fields.is_empty() {
        writeln!(out, "    let _ = s").unwrap();
    } else {
        for (fname, arr_len) in &ring_fields {
            if let Some(n) = arr_len {
                for i in 0..*n {
                    writeln!(
                        out,
                        "    if !ring_is_valid(s.{fname}[{i}u64]) {{ return false }}"
                    )
                    .unwrap();
                }
            } else {
                writeln!(out, "    if !ring_is_valid(s.{fname}) {{ return false }}").unwrap();
            }
        }
    }
    writeln!(out, "    true\n}}\n").unwrap();

    // Emit `dsp_drop` to free any owned `Ring` buffers on destroy (zero leaks).
    writeln!(
        out,
        "fn dsp_drop(mut s: {struct_name}) needs {{ RtMem, std.Unsafe }} {{"
    )
    .unwrap();
    if ring_fields.is_empty() {
        writeln!(out, "    let _ = s").unwrap();
    } else {
        for (fname, arr_len) in &ring_fields {
            if let Some(n) = arr_len {
                for i in 0..*n {
                    writeln!(out, "    ring_free(mut s.{fname}[{i}u64])").unwrap();
                }
            } else {
                writeln!(out, "    ring_free(mut s.{fname})").unwrap();
            }
        }
    }
    writeln!(out, "}}\n").unwrap();

    // Emit lowered methods in declaration order (skipping wrapper `process_planar` if
    // `process_planar_with_sidechain` is the canonical implementation, and skipping
    // Rust-only cross-runtime snapshot methods not exposed by `manifold-node-v1`).
    for name in &method_order {
        if name == "process_planar" && planar_method_name == "process_planar_with_sidechain" {
            continue;
        }
        if matches!(
            name.as_str(),
            "transfer_processing_state_from"
                | "transfer_state_from"
                | "processing_state"
                | "restore_processing_state"
                | "set_custom_modes"
        ) {
            continue;
        }
        let func = methods[name];
        if name == planar_method_name {
            emit_process_planar(func, &mut ctx, &mut out)?;
        } else {
            emit_method(name, func, &mut ctx, &mut out)?;
        }
    }
    if synth_target_from_snapshot {
        let snap_len = match ctx.method_return_types.get("control_snapshot") {
            Some(ValueType::Array(ElemType::F32, n)) => *n,
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "`control_snapshot` must return `[f32; N]`".into(),
                ));
            }
        };
        writeln!(
            out,
            "fn dsp_target_parameter(__self: {struct_name}, id: u32) -> f32 {{\n\
             \x20   let snap: [f32; {snap_len}] = dsp_control_snapshot(__self)\n\
             \x20   if id.to_u64() < {snap_len}u64 {{ snap[id.to_u64()] }} else {{ 0.0f32 / 0.0f32 }}\n\
             }}\n"
        )
        .unwrap();
    }

    let has_latency_method = methods.contains_key("latency_samples");
    emit_abi_exports(
        config,
        &struct_name,
        &port_plan,
        meter_takes_band,
        has_latency_method,
        uses_ring,
        &mut out,
    );

    let package_blood = format!(
        r#"Package {{
    name: "{pkg}",
    entry: "{pkg}.root",
    caps: [],
    ffi: Ffi {{
        symbols: [
            "manifold_node_*",
            "manifold_blood_alloc",
            "manifold_blood_free",
            "manifold_blood_scratch",
        ],
        common: Link {{
            c_sources: ["c/rt_mem.c"],
        }},
    }},
}}
"#
    );

    Ok(LoweredBloodPackage {
        package_name: pkg.to_string(),
        struct_name,
        package_blood,
        rt_mem_c: RT_MEM_C.to_string(),
        lib_blood: out,
    })
}

#[derive(Clone)]
struct LocalClosure {
    params: Vec<(String, Option<ValueType>)>,
    body: Expr,
    captured_vars: HashMap<String, ValueType>,
    captured_in_bufs: HashMap<String, String>,
    captured_out_bufs: HashMap<String, String>,
    captured_shadowed_planar_args: HashSet<String>,
    captured_key_planar_active: bool,
    captured_epochs: HashMap<String, u64>,
}

struct EmitCtx {
    struct_name: String,
    field_types: HashMap<String, ValueType>,
    helpers: Vec<HelperStructInfo>,
    helper_map: HashMap<String, usize>,
    active_helper_struct: Option<usize>,
    const_types: HashMap<String, ValueType>,
    int_consts: HashMap<String, usize>,
    method_mut_self: HashMap<String, bool>,
    method_mut_params: HashMap<String, Vec<bool>>,
    method_return_types: HashMap<String, ValueType>,
    known_methods: HashSet<String>,
    planar_helper_methods: HashSet<String>,
    free_fn_names: HashSet<String>,
    free_fn_mut_params: HashMap<String, Vec<bool>>,
    free_fn_param_types: HashMap<String, Vec<Option<ValueType>>>,
    free_fn_return_types: HashMap<String, ValueType>,
    var_types: HashMap<String, ValueType>,
    local_closures: HashMap<String, LocalClosure>,
    input_buf_bindings: HashMap<String, String>,
    output_buf_bindings: HashMap<String, String>,
    subslice_input_bindings: HashMap<String, (String, String, String)>,
    subslice_output_bindings: HashMap<String, (String, String, String)>,
    deref_out_bindings: HashMap<String, (String, String)>,
    mut_ref_aliases: HashMap<String, (ValueType, String)>,
    active_opt_input_port: Option<(String, PortSlot)>,
    active_opt_output_ports: HashMap<String, PortSlot>,
    opt_single_output_buf: HashMap<String, String>,
    zero_band_closures: HashSet<String>,
    chunk4_bufs: HashMap<String, (bool, String)>,
    rem4_bufs: HashMap<String, (bool, String)>,
    chunk4_cursor: HashMap<String, (bool, String, String)>,
    local_self_vars: HashSet<String>,
    shadowed_planar_args: HashSet<String>,
    key_planar_active: bool,
    binding_epochs: HashMap<String, u64>,
    next_binding_epoch: u64,
    next_loop_id: usize,
    in_closure_expansion: bool,
    current_fn_is_process_planar: bool,
    port_plan: PortPlan,
    uses_ring: bool,
    pi_is_f64: bool,
    tau_is_f64: bool,
    sqrt_2_is_f32: bool,
    loop_writeback: Option<(String, String)>,
}

fn reject_reserved_ident(name: &str, ctx: &EmitCtx, kind: &str) -> Result<(), LowerError> {
    if name.starts_with("__") {
        return Err(LowerError::UnsupportedConstruct(format!(
            "{kind} `{name}` uses reserved `__` compiler temporary prefix"
        )));
    }
    if ctx.current_fn_is_process_planar
        && (is_reserved_planar_param(name) || ctx.port_plan.is_reserved_blood_ptr(name))
    {
        return Err(LowerError::UnsupportedConstruct(format!(
            "{kind} `{name}` shadows reserved audio ABI parameter"
        )));
    }
    Ok(())
}

impl EmitCtx {
    fn bump_binding_epoch(&mut self, name: &str) {
        let ep = self.next_binding_epoch;
        self.next_binding_epoch += 1;
        self.binding_epochs.insert(name.to_string(), ep);
    }

    fn alloc_loop_id(&mut self) -> usize {
        let id = self.next_loop_id;
        self.next_loop_id += 1;
        id
    }

    fn record_local_rebind(&mut self, name: &str) {
        self.input_buf_bindings.remove(name);
        self.output_buf_bindings.remove(name);
        self.subslice_input_bindings.remove(name);
        self.subslice_output_bindings.remove(name);
        self.deref_out_bindings.remove(name);
        self.mut_ref_aliases.remove(name);
        self.active_opt_output_ports.remove(name);
        self.opt_single_output_buf.remove(name);
        self.zero_band_closures.remove(name);
        self.chunk4_bufs.remove(name);
        self.rem4_bufs.remove(name);
        self.chunk4_cursor.remove(name);
        self.local_self_vars.remove(name);
        if self
            .active_opt_input_port
            .as_ref()
            .is_some_and(|(n, _)| n == name)
        {
            self.active_opt_input_port = None;
        }
        self.local_closures.remove(name);
        let is_port_arg = self.port_plan.find_input_by_param(name).is_some()
            || self.port_plan.find_output_by_param(name).is_some()
            || self
                .port_plan
                .input_array_param
                .as_ref()
                .is_some_and(|(n, _, _)| n == name);
        if is_port_arg
            || matches!(
                name,
                "input" | "output" | "sidechain" | "bus_b" | "key" | "cv_out" | "fm"
            )
        {
            self.shadowed_planar_args.insert(name.to_string());
        }
        if name == "key" {
            self.key_planar_active = false;
        }
        self.bump_binding_epoch(name);
    }

    fn snapshot_scope(&self) -> LexicalScopeSnapshot {
        LexicalScopeSnapshot {
            var_types: self.var_types.clone(),
            local_closures: self.local_closures.clone(),
            input_buf_bindings: self.input_buf_bindings.clone(),
            output_buf_bindings: self.output_buf_bindings.clone(),
            subslice_input_bindings: self.subslice_input_bindings.clone(),
            subslice_output_bindings: self.subslice_output_bindings.clone(),
            deref_out_bindings: self.deref_out_bindings.clone(),
            mut_ref_aliases: self.mut_ref_aliases.clone(),
            active_opt_input_port: self.active_opt_input_port.clone(),
            active_opt_output_ports: self.active_opt_output_ports.clone(),
            opt_single_output_buf: self.opt_single_output_buf.clone(),
            zero_band_closures: self.zero_band_closures.clone(),
            chunk4_bufs: self.chunk4_bufs.clone(),
            rem4_bufs: self.rem4_bufs.clone(),
            chunk4_cursor: self.chunk4_cursor.clone(),
            local_self_vars: self.local_self_vars.clone(),
            shadowed_planar_args: self.shadowed_planar_args.clone(),
            key_planar_active: self.key_planar_active,
            binding_epochs: self.binding_epochs.clone(),
        }
    }

    fn restore_scope(&mut self, snap: LexicalScopeSnapshot) {
        self.var_types = snap.var_types;
        self.local_closures = snap.local_closures;
        self.input_buf_bindings = snap.input_buf_bindings;
        self.output_buf_bindings = snap.output_buf_bindings;
        self.subslice_input_bindings = snap.subslice_input_bindings;
        self.subslice_output_bindings = snap.subslice_output_bindings;
        self.deref_out_bindings = snap.deref_out_bindings;
        self.mut_ref_aliases = snap.mut_ref_aliases;
        self.active_opt_input_port = snap.active_opt_input_port;
        self.active_opt_output_ports = snap.active_opt_output_ports;
        self.opt_single_output_buf = snap.opt_single_output_buf;
        self.zero_band_closures = snap.zero_band_closures;
        self.chunk4_bufs = snap.chunk4_bufs;
        self.rem4_bufs = snap.rem4_bufs;
        self.chunk4_cursor = snap.chunk4_cursor;
        self.local_self_vars = snap.local_self_vars;
        self.shadowed_planar_args = snap.shadowed_planar_args;
        self.key_planar_active = snap.key_planar_active;
        self.binding_epochs = snap.binding_epochs;
    }

    fn current_self_field_types(&self) -> &HashMap<String, ValueType> {
        if let Some(hidx) = self.active_helper_struct {
            &self.helpers[hidx].field_types
        } else {
            &self.field_types
        }
    }

    fn current_self_struct_name(&self) -> &str {
        if let Some(hidx) = self.active_helper_struct {
            &self.helpers[hidx].name
        } else {
            &self.struct_name
        }
    }
}

struct LexicalScopeSnapshot {
    var_types: HashMap<String, ValueType>,
    local_closures: HashMap<String, LocalClosure>,
    input_buf_bindings: HashMap<String, String>,
    output_buf_bindings: HashMap<String, String>,
    subslice_input_bindings: HashMap<String, (String, String, String)>,
    subslice_output_bindings: HashMap<String, (String, String, String)>,
    deref_out_bindings: HashMap<String, (String, String)>,
    mut_ref_aliases: HashMap<String, (ValueType, String)>,
    active_opt_input_port: Option<(String, PortSlot)>,
    active_opt_output_ports: HashMap<String, PortSlot>,
    opt_single_output_buf: HashMap<String, String>,
    zero_band_closures: HashSet<String>,
    chunk4_bufs: HashMap<String, (bool, String)>,
    rem4_bufs: HashMap<String, (bool, String)>,
    chunk4_cursor: HashMap<String, (bool, String, String)>,
    local_self_vars: HashSet<String>,
    shadowed_planar_args: HashSet<String>,
    key_planar_active: bool,
    binding_epochs: HashMap<String, u64>,
}

fn collect_free_idents_expr(expr: &Expr, bound: &HashSet<String>, out: &mut HashSet<String>) {
    match expr {
        Expr::Path(ep) => {
            if ep.qself.is_none() && ep.path.segments.len() == 1 {
                let name = ep.path.segments[0].ident.to_string();
                if name != "self" && !bound.contains(&name) {
                    out.insert(name);
                }
            }
        }
        Expr::Binary(eb) => {
            collect_free_idents_expr(&eb.left, bound, out);
            collect_free_idents_expr(&eb.right, bound, out);
        }
        Expr::Unary(eu) => collect_free_idents_expr(&eu.expr, bound, out),
        Expr::Paren(ep) => collect_free_idents_expr(&ep.expr, bound, out),
        Expr::Cast(ec) => collect_free_idents_expr(&ec.expr, bound, out),
        Expr::Reference(er) => collect_free_idents_expr(&er.expr, bound, out),
        Expr::Index(ei) => {
            collect_free_idents_expr(&ei.expr, bound, out);
            collect_free_idents_expr(&ei.index, bound, out);
        }
        Expr::Field(ef) => collect_free_idents_expr(&ef.base, bound, out),
        Expr::Assign(ea) => {
            collect_free_idents_expr(&ea.left, bound, out);
            collect_free_idents_expr(&ea.right, bound, out);
        }
        Expr::Call(ec) => {
            collect_free_idents_expr(&ec.func, bound, out);
            for arg in &ec.args {
                collect_free_idents_expr(arg, bound, out);
            }
        }
        Expr::MethodCall(mc) => {
            collect_free_idents_expr(&mc.receiver, bound, out);
            for arg in &mc.args {
                collect_free_idents_expr(arg, bound, out);
            }
        }
        Expr::If(ei) => {
            collect_free_idents_expr(&ei.cond, bound, out);
            collect_free_idents_block(&ei.then_branch, bound, out);
            if let Some((_, else_e)) = &ei.else_branch {
                collect_free_idents_expr(else_e, bound, out);
            }
        }
        Expr::Block(eb) => collect_free_idents_block(&eb.block, bound, out),
        Expr::Match(em) => {
            collect_free_idents_expr(&em.expr, bound, out);
            for arm in &em.arms {
                if let Some((_, guard)) = &arm.guard {
                    collect_free_idents_expr(guard, bound, out);
                }
                collect_free_idents_expr(&arm.body, bound, out);
            }
        }
        Expr::Range(er) => {
            if let Some(s) = &er.start {
                collect_free_idents_expr(s, bound, out);
            }
            if let Some(e) = &er.end {
                collect_free_idents_expr(e, bound, out);
            }
        }
        Expr::ForLoop(fl) => {
            collect_free_idents_expr(&fl.expr, bound, out);
            let mut inner_bound = bound.clone();
            collect_pat_idents(&fl.pat, &mut inner_bound);
            collect_free_idents_block(&fl.body, &inner_bound, out);
        }
        Expr::While(ew) => {
            collect_free_idents_expr(&ew.cond, bound, out);
            collect_free_idents_block(&ew.body, bound, out);
        }
        Expr::Array(ea) => {
            for e in &ea.elems {
                collect_free_idents_expr(e, bound, out);
            }
        }
        Expr::Repeat(er) => {
            collect_free_idents_expr(&er.expr, bound, out);
            collect_free_idents_expr(&er.len, bound, out);
        }
        Expr::Tuple(et) => {
            for e in &et.elems {
                collect_free_idents_expr(e, bound, out);
            }
        }
        Expr::Return(er) => {
            if let Some(e) = &er.expr {
                collect_free_idents_expr(e, bound, out);
            }
        }
        Expr::Closure(cl) => {
            let mut inner_bound = bound.clone();
            for p in &cl.inputs {
                collect_pat_idents(p, &mut inner_bound);
            }
            collect_free_idents_expr(&cl.body, &inner_bound, out);
        }
        _ => {}
    }
}

fn collect_free_idents_block(block: &Block, bound: &HashSet<String>, out: &mut HashSet<String>) {
    let mut local_bound = bound.clone();
    for stmt in &block.stmts {
        match stmt {
            Stmt::Local(local) => {
                if let Some(init) = &local.init {
                    collect_free_idents_expr(&init.expr, &local_bound, out);
                }
                collect_pat_idents(&local.pat, &mut local_bound);
            }
            Stmt::Expr(expr, _) => collect_free_idents_expr(expr, &local_bound, out),
            _ => {}
        }
    }
}

fn collect_pat_idents(pat: &Pat, out: &mut HashSet<String>) {
    match pat {
        Pat::Ident(pi) => {
            out.insert(pi.ident.to_string());
        }
        Pat::Type(pt) => collect_pat_idents(&pt.pat, out),
        Pat::Slice(ps) => {
            for e in &ps.elems {
                collect_pat_idents(e, out);
            }
        }
        Pat::Tuple(pt) => {
            for e in &pt.elems {
                collect_pat_idents(e, out);
            }
        }
        _ => {}
    }
}

fn emit_free_fn(func: &ItemFn, ctx: &mut EmitCtx, out: &mut String) -> Result<(), LowerError> {
    ctx.active_helper_struct = None;
    ctx.var_types.clear();
    ctx.local_closures.clear();
    ctx.deref_out_bindings.clear();
    ctx.mut_ref_aliases.clear();
    ctx.active_opt_input_port = None;
    ctx.shadowed_planar_args.clear();
    ctx.key_planar_active = false;
    ctx.binding_epochs.clear();
    ctx.in_closure_expansion = false;
    ctx.current_fn_is_process_planar = false;
    ctx.loop_writeback = None;
    let name = func.sig.ident.to_string();

    let mut params = Vec::new();
    for arg in &func.sig.inputs {
        let FnArg::Typed(pt) = arg else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "receiver in free fn `{name}`"
            )));
        };
        let Pat::Ident(pi) = &*pt.pat else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "complex param in free fn `{name}`"
            )));
        };
        let pname = pi.ident.to_string();
        reject_reserved_ident(&pname, ctx, "parameter")?;
        let is_mut = matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some());
        let Some(vt) = ValueType::from_syn(&pt.ty, &ctx.int_consts, &ctx.helper_map) else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "param `{pname}` in `{name}` has unsupported type `{}`",
                type_summary(&pt.ty)
            )));
        };
        ctx.var_types.insert(pname.clone(), vt);
        if is_mut {
            params.push(format!("mut {pname}: {}", vt.blood_name(&ctx.helpers)));
        } else {
            params.push(format!("{pname}: {}", vt.blood_name(&ctx.helpers)));
        }
    }

    let (ret_clause, ret_ty) = match &func.sig.output {
        ReturnType::Default => (String::new(), None),
        ReturnType::Type(_, ty) => {
            if is_option_f32(ty) {
                (" -> f32".to_string(), Some(ValueType::Elem(ElemType::F32)))
            } else if let Some(vt) = ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map) {
                (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "free fn `{name}` return type `{}`",
                    type_summary(ty)
                )));
            }
        }
    };

    writeln!(out, "@overflow(wrap)").unwrap();
    writeln!(out, "fn fn_{name}({}){ret_clause} {{", params.join(", ")).unwrap();
    let body = lower_block(&func.block, ctx, 1, ret_ty)?;
    out.push_str(&body);
    writeln!(out, "}}\n").unwrap();
    Ok(())
}

fn emit_helper_method(
    hidx: usize,
    name: &str,
    func: &ImplItemFn,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.active_helper_struct = Some(hidx);
    ctx.var_types.clear();
    ctx.local_closures.clear();
    ctx.deref_out_bindings.clear();
    ctx.mut_ref_aliases.clear();
    ctx.active_opt_input_port = None;
    ctx.shadowed_planar_args.clear();
    ctx.key_planar_active = false;
    ctx.binding_epochs.clear();
    ctx.in_closure_expansion = false;
    ctx.current_fn_is_process_planar = false;
    ctx.loop_writeback = None;

    let hname = ctx.helpers[hidx].name.clone();
    let mut params: Vec<String> = Vec::new();
    let mut has_slice_io = false;
    ctx.input_buf_bindings.clear();
    ctx.output_buf_bindings.clear();
    ctx.subslice_input_bindings.clear();
    ctx.subslice_output_bindings.clear();
    for arg in &func.sig.inputs {
        match arg {
            FnArg::Receiver(r) => {
                if r.mutability.is_some() {
                    params.push(format!("mut __self: {hname}"));
                } else {
                    params.push(format!("__self: {hname}"));
                }
            }
            FnArg::Typed(pt) => {
                let Pat::Ident(pi) = &*pt.pat else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "complex param pattern in `{hname}::{name}`"
                    )));
                };
                let pname = pi.ident.to_string();
                reject_reserved_ident(&pname, ctx, "parameter")?;
                if is_f32_slice_ref(&pt.ty, false) {
                    has_slice_io = true;
                    ctx.input_buf_bindings.insert(pname.clone(), pname.clone());
                    params.push(format!("{pname}: std.ffi.Ptr<f32>"));
                    continue;
                }
                if is_f32_slice_ref(&pt.ty, true) {
                    has_slice_io = true;
                    ctx.output_buf_bindings.insert(pname.clone(), pname.clone());
                    params.push(format!("{pname}: std.ffi.MutPtr<f32>"));
                    continue;
                }
                let is_mut = matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some());
                let inner_ty = match &*pt.ty {
                    Type::Reference(r) => &*r.elem,
                    other => other,
                };
                let vt = if is_self_type(inner_ty, &hname) {
                    ValueType::Elem(ElemType::Helper(hidx))
                } else {
                    let Some(v) = ValueType::from_syn(&pt.ty, &ctx.int_consts, &ctx.helper_map)
                    else {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "unsupported param type `{}` in `{hname}::{name}`",
                            type_summary(&pt.ty)
                        )));
                    };
                    v
                };
                ctx.var_types.insert(pname.clone(), vt);
                if is_mut {
                    params.push(format!("mut {pname}: {}", vt.blood_name(&ctx.helpers)));
                } else {
                    params.push(format!("{pname}: {}", vt.blood_name(&ctx.helpers)));
                }
            }
        }
    }
    if has_slice_io {
        params.push("frames: u64".to_string());
        ctx.current_fn_is_process_planar = true;
    }

    let (ret_clause, ret_ty) = match &func.sig.output {
        ReturnType::Default => (String::new(), None),
        ReturnType::Type(_, ty) => {
            if is_self_type(ty, &hname) {
                (
                    format!(" -> {hname}"),
                    Some(ValueType::Elem(ElemType::Helper(hidx))),
                )
            } else if let Some(vt) = ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map) {
                (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "unsupported return type `{}` in `{hname}::{name}`",
                    type_summary(ty)
                )));
            }
        }
    };

    let needs_clause = if has_slice_io {
        " needs { std.Unsafe }"
    } else {
        ""
    };
    writeln!(out, "@inline @overflow(wrap)").unwrap();
    writeln!(
        out,
        "fn h_{hname}_{name}({}){ret_clause}{needs_clause} {{",
        params.join(", ")
    )
    .unwrap();
    let body_res = lower_block(&func.block, ctx, 1, ret_ty);
    ctx.active_helper_struct = None;
    ctx.current_fn_is_process_planar = false;
    ctx.input_buf_bindings.clear();
    ctx.output_buf_bindings.clear();
    let body = body_res?;
    out.push_str(&body);
    writeln!(out, "}}\n").unwrap();
    Ok(())
}

fn emit_method(
    name: &str,
    func: &ImplItemFn,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.active_helper_struct = None;
    ctx.var_types.clear();
    ctx.local_closures.clear();
    ctx.deref_out_bindings.clear();
    ctx.mut_ref_aliases.clear();
    ctx.active_opt_input_port = None;
    ctx.shadowed_planar_args.clear();
    ctx.key_planar_active = false;
    ctx.binding_epochs.clear();
    ctx.in_closure_expansion = false;
    ctx.current_fn_is_process_planar = false;
    ctx.loop_writeback = None;

    if let Some((in_param, out_param)) = is_planar_stereo_helper_sig(func, &ctx.int_consts) {
        let saved_port_plan = ctx.port_plan.clone();
        if let Some(inp) = ctx.port_plan.inputs.first_mut() {
            inp.rust_param = in_param;
        }
        if let Some(outp) = ctx.port_plan.outputs.first_mut() {
            outp.rust_param = out_param;
        }
        ctx.current_fn_is_process_planar = true;
        ctx.input_buf_bindings.clear();
        ctx.output_buf_bindings.clear();
        writeln!(out, "@overflow(wrap)").unwrap();
        writeln!(
            out,
            "fn dsp_{name}(mut __self: {}, in_l: std.ffi.Ptr<f32>, in_r: std.ffi.Ptr<f32>, out_l: std.ffi.MutPtr<f32>, out_r: std.ffi.MutPtr<f32>, frames: u64) needs {{ std.Unsafe }} {{",
            ctx.struct_name
        )
        .unwrap();
        let body_res = lower_block(&func.block, ctx, 1, None);
        ctx.current_fn_is_process_planar = false;
        ctx.port_plan = saved_port_plan;
        let body = body_res?;
        out.push_str(&body);
        writeln!(out, "}}\n").unwrap();
        return Ok(());
    }

    let mut params: Vec<String> = Vec::new();
    for arg in &func.sig.inputs {
        match arg {
            FnArg::Receiver(r) => {
                if r.mutability.is_some() {
                    params.push(format!("mut __self: {}", ctx.struct_name));
                } else {
                    params.push(format!("__self: {}", ctx.struct_name));
                }
            }
            FnArg::Typed(pt) => {
                let pname = match &*pt.pat {
                    Pat::Ident(pi) => pi.ident.to_string(),
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "complex param pattern in `{name}`"
                        )));
                    }
                };
                reject_reserved_ident(&pname, ctx, "parameter")?;
                let is_mut_param = matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some());
                if let Some(vt) = ValueType::from_syn(&pt.ty, &ctx.int_consts, &ctx.helper_map) {
                    ctx.var_types.insert(pname.clone(), vt);
                    if is_mut_param {
                        params.push(format!("mut {pname}: {}", vt.blood_name(&ctx.helpers)));
                    } else {
                        params.push(format!("{pname}: {}", vt.blood_name(&ctx.helpers)));
                    }
                } else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported param type `{}` in `{name}`",
                        type_summary(&pt.ty)
                    )));
                }
            }
        }
    }

    let (ret_clause, ret_ty) = match &func.sig.output {
        ReturnType::Default => (String::new(), None),
        ReturnType::Type(_, ty) => {
            if is_self_type(ty, &ctx.struct_name) {
                (format!(" -> {}", ctx.struct_name), None)
            } else if let Some(vt) = ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map) {
                (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
            } else if is_option_f32(ty) {
                (" -> f32".to_string(), Some(ValueType::Elem(ElemType::F32)))
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "unsupported return type `{}` in `{name}`",
                    type_summary(ty)
                )));
            }
        }
    };

    let needs_clause = if ctx.uses_ring && name == "new" {
        " needs { RtMem, std.Unsafe }"
    } else if ctx.uses_ring && !matches!(name, "set_parameter" | "target_parameter") {
        " needs { std.Unsafe }"
    } else {
        ""
    };

    if matches!(name, "process_sample" | "step_attractor") {
        writeln!(out, "@inline @overflow(wrap)").unwrap();
    } else {
        writeln!(out, "@overflow(wrap)").unwrap();
    }
    writeln!(
        out,
        "fn dsp_{name}({}){ret_clause}{needs_clause} {{",
        params.join(", ")
    )
    .unwrap();
    let body = lower_block(&func.block, ctx, 1, ret_ty)?;
    out.push_str(&body);
    writeln!(out, "}}\n").unwrap();
    Ok(())
}

fn emit_process_planar(
    func: &ImplItemFn,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.active_helper_struct = None;
    ctx.var_types.clear();
    ctx.local_closures.clear();
    ctx.input_buf_bindings.clear();
    ctx.output_buf_bindings.clear();
    ctx.deref_out_bindings.clear();
    ctx.mut_ref_aliases.clear();
    ctx.active_opt_input_port = None;
    ctx.shadowed_planar_args.clear();
    ctx.key_planar_active = false;
    ctx.binding_epochs.clear();
    ctx.in_closure_expansion = false;
    ctx.loop_writeback = None;
    for inp in &ctx.port_plan.inputs {
        for ptr_name in &inp.blood_ptrs {
            ctx.input_buf_bindings
                .insert(ptr_name.clone(), ptr_name.clone());
        }
    }
    for outp in &ctx.port_plan.outputs {
        for ptr_name in &outp.blood_ptrs {
            ctx.output_buf_bindings
                .insert(ptr_name.clone(), ptr_name.clone());
        }
    }
    ctx.current_fn_is_process_planar = true;
    ctx.var_types
        .insert("frames".into(), ValueType::Elem(ElemType::U64));

    let mut params = vec![format!("mut __self: {}", ctx.struct_name)];
    for inp in &ctx.port_plan.inputs {
        for ptr_name in &inp.blood_ptrs {
            params.push(format!("{ptr_name}: std.ffi.Ptr<f32>"));
        }
    }
    for outp in &ctx.port_plan.outputs {
        for ptr_name in &outp.blood_ptrs {
            params.push(format!("{ptr_name}: std.ffi.MutPtr<f32>"));
        }
    }
    params.push("frames: u64".to_string());

    writeln!(out, "@overflow(wrap)").unwrap();
    writeln!(
        out,
        "fn dsp_process_planar({}) needs {{ std.Unsafe }} {{",
        params.join(", ")
    )
    .unwrap();
    let body = lower_block(&func.block, ctx, 1, None)?;
    out.push_str(&body);
    writeln!(out, "}}\n").unwrap();
    ctx.current_fn_is_process_planar = false;
    Ok(())
}

fn lower_block(
    block: &Block,
    ctx: &mut EmitCtx,
    indent: usize,
    expected_tail: Option<ValueType>,
) -> Result<String, LowerError> {
    // Snapshot lexical scopes so inner declarations and shadowing never leak out
    // of blocks (`if`, `else`, `match`, `for`, nested `{ ... }`).
    let snap = ctx.snapshot_scope();
    let res = lower_block_inner(block, ctx, indent, expected_tail);
    ctx.restore_scope(snap);
    res
}

fn infer_unsuffixed_local_from_stmts(
    vname: &str,
    is_float: bool,
    stmts: &[Stmt],
    ctx: &EmitCtx,
) -> Option<ValueType> {
    fn accepts(vt: ValueType, is_float: bool) -> bool {
        matches!(
            (is_float, vt),
            (true, ValueType::Elem(ElemType::F32 | ElemType::F64))
                | (
                    false,
                    ValueType::Elem(ElemType::U64 | ElemType::U32 | ElemType::I32 | ElemType::U8,)
                )
        )
    }
    fn scan_expr(vname: &str, is_float: bool, expr: &Expr, ctx: &EmitCtx) -> Option<ValueType> {
        match expr {
            Expr::Binary(ExprBinary {
                left,
                op:
                    BinOp::AddAssign(_)
                    | BinOp::SubAssign(_)
                    | BinOp::MulAssign(_)
                    | BinOp::DivAssign(_),
                right,
                ..
            }) if expr_ident_name(left).as_deref() == Some(vname) => {
                if let Some(vt) = infer_expr_type(right, ctx)
                    && accepts(vt, is_float)
                {
                    return Some(vt);
                }
            }
            Expr::Binary(ExprBinary {
                left,
                op:
                    BinOp::Lt(_)
                    | BinOp::Le(_)
                    | BinOp::Gt(_)
                    | BinOp::Ge(_)
                    | BinOp::Eq(_)
                    | BinOp::Ne(_)
                    | BinOp::Add(_)
                    | BinOp::Sub(_)
                    | BinOp::Mul(_)
                    | BinOp::Div(_)
                    | BinOp::Rem(_),
                right,
                ..
            }) => {
                if expr_ident_name(left).as_deref() == Some(vname)
                    && let Some(vt) = infer_expr_type(right, ctx)
                    && accepts(vt, is_float)
                {
                    return Some(vt);
                }
                if expr_ident_name(right).as_deref() == Some(vname)
                    && let Some(vt) = infer_expr_type(left, ctx)
                    && accepts(vt, is_float)
                {
                    return Some(vt);
                }
                if let Some(vt) = scan_expr(vname, is_float, left, ctx) {
                    return Some(vt);
                }
                if let Some(vt) = scan_expr(vname, is_float, right, ctx) {
                    return Some(vt);
                }
            }
            Expr::Assign(ExprAssign { left, right, .. })
                if expr_ident_name(left).as_deref() == Some(vname) =>
            {
                if let Some(vt) = infer_expr_type(right, ctx)
                    && accepts(vt, is_float)
                {
                    return Some(vt);
                }
            }
            Expr::Index(ei) => {
                if !is_float && expr_ident_name(&ei.index).as_deref() == Some(vname) {
                    return Some(ValueType::Elem(ElemType::U64));
                }
                if let Some(vt) = scan_expr(vname, is_float, &ei.expr, ctx) {
                    return Some(vt);
                }
                if let Some(vt) = scan_expr(vname, is_float, &ei.index, ctx) {
                    return Some(vt);
                }
            }
            Expr::Paren(ep) => {
                return scan_expr(vname, is_float, &ep.expr, ctx);
            }
            Expr::MethodCall(mc) => {
                if let Some(vt) = scan_expr(vname, is_float, &mc.receiver, ctx) {
                    return Some(vt);
                }
                for a in &mc.args {
                    if let Some(vt) = scan_expr(vname, is_float, a, ctx) {
                        return Some(vt);
                    }
                }
            }
            Expr::Call(ec) => {
                for a in &ec.args {
                    if let Some(vt) = scan_expr(vname, is_float, a, ctx) {
                        return Some(vt);
                    }
                }
            }
            Expr::ForLoop(fl) => {
                if let Some(vt) = scan_expr(vname, is_float, &fl.expr, ctx) {
                    return Some(vt);
                }
                return infer_unsuffixed_local_from_stmts(vname, is_float, &fl.body.stmts, ctx);
            }
            Expr::While(ew) => {
                if let Some(vt) = scan_expr(vname, is_float, &ew.cond, ctx) {
                    return Some(vt);
                }
                return infer_unsuffixed_local_from_stmts(vname, is_float, &ew.body.stmts, ctx);
            }
            Expr::If(ei) => {
                if let Some(vt) = scan_expr(vname, is_float, &ei.cond, ctx) {
                    return Some(vt);
                }
                if let Some(vt) =
                    infer_unsuffixed_local_from_stmts(vname, is_float, &ei.then_branch.stmts, ctx)
                {
                    return Some(vt);
                }
                if let Some((_, else_e)) = &ei.else_branch {
                    return scan_expr(vname, is_float, else_e, ctx);
                }
            }
            Expr::Block(eb) => {
                return infer_unsuffixed_local_from_stmts(vname, is_float, &eb.block.stmts, ctx);
            }
            _ => {}
        }
        None
    }
    for st in stmts {
        match st {
            Stmt::Expr(e, _) => {
                if let Some(vt) = scan_expr(vname, is_float, e, ctx) {
                    return Some(vt);
                }
            }
            Stmt::Local(loc) => {
                if let Some(init) = &loc.init
                    && let Some(vt) = scan_expr(vname, is_float, &init.expr, ctx)
                {
                    return Some(vt);
                }
            }
            _ => {}
        }
    }
    None
}

fn lower_block_inner(
    block: &Block,
    ctx: &mut EmitCtx,
    indent: usize,
    expected_tail: Option<ValueType>,
) -> Result<String, LowerError> {
    let mut s = String::new();
    let pad = "    ".repeat(indent);
    let len = block.stmts.len();
    for (idx, stmt) in block.stmts.iter().enumerate() {
        let is_last = idx + 1 == len;
        match stmt {
            Stmt::Local(local) => {
                if let Some(line) = lower_local(local, &block.stmts[idx + 1..], ctx, indent)? {
                    s.push_str(&line);
                }
            }
            Stmt::Expr(expr, semi) => {
                let tail_ty = if is_last && semi.is_none() {
                    expected_tail
                } else {
                    None
                };
                if let Some(stmt_code) = lower_stmt_expr(expr, ctx, indent, tail_ty)? {
                    s.push_str(&stmt_code);
                } else {
                    let e = lower_expr(expr, ctx, tail_ty)?;
                    writeln!(s, "{pad}{e}").unwrap();
                }
            }
            Stmt::Macro(sm) => {
                let mname = sm
                    .mac
                    .path
                    .segments
                    .last()
                    .map(|seg| seg.ident.to_string())
                    .unwrap_or_default();
                if mname == "assert" {
                    let arg: Expr = syn::parse2(sm.mac.tokens.clone())
                        .map_err(|e| LowerError::ParseFailed(e.to_string()))?;
                    let e = lower_expr(&arg, ctx, Some(ValueType::Elem(ElemType::Bool)))?;
                    writeln!(s, "{pad}let _ = {e}").unwrap();
                } else if mname == "assert_eq" {
                    let args: AssertEqArgs = syn::parse2(sm.mac.tokens.clone())
                        .map_err(|e| LowerError::ParseFailed(e.to_string()))?;
                    let ty = infer_expr_type(&args.left, ctx)
                        .or_else(|| infer_expr_type(&args.right, ctx));
                    let l = lower_expr(&args.left, ctx, ty)?;
                    let r = lower_expr(&args.right, ctx, ty)?;
                    writeln!(s, "{pad}let _ = ({l} == {r})").unwrap();
                } else if matches!(
                    mname.as_str(),
                    "debug_assert" | "debug_assert_eq" | "debug_assert_ne"
                ) {
                    // Elided in release builds (matches Rust `--release`).
                } else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "statement macro `{mname}!`"
                    )));
                }
            }
            Stmt::Item(Item::Const(c)) => {
                let cname = c.ident.to_string();
                reject_reserved_ident(&cname, ctx, "local const")?;
                let Some(vt) = ValueType::from_syn(&c.ty, &ctx.int_consts, &ctx.helper_map) else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "local const `{cname}` has unsupported type `{}`",
                        type_summary(&c.ty)
                    )));
                };
                let expr_s = lower_expr(&c.expr, ctx, Some(vt))?;
                ctx.record_local_rebind(&cname);
                ctx.var_types.insert(cname.clone(), vt);
                writeln!(
                    s,
                    "{pad}let {cname}: {} = {expr_s}",
                    vt.blood_name(&ctx.helpers)
                )
                .unwrap();
            }
            Stmt::Item(_) => {
                return Err(LowerError::UnsupportedConstruct(
                    "nested item inside function body".into(),
                ));
            }
        }
    }
    Ok(s)
}

fn lower_local(
    local: &Local,
    remaining_stmts: &[Stmt],
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<Option<String>, LowerError> {
    let pad = "    ".repeat(indent);
    let Some(init) = &local.init else {
        return Err(LowerError::UnsupportedConstruct(
            "uninitialized `let`".into(),
        ));
    };

    // Optional stereo output zeroing closure: `let zero_band = |band: &mut Option<&mut [&mut [f32]]>| { ... };`
    if ctx.current_fn_is_process_planar
        && let Pat::Ident(PatIdent { ident, .. }) = &local.pat
        && let Expr::Closure(ec) = &*init.expr
        && ec.inputs.len() == 1
        && let Pat::Type(pt) = &ec.inputs[0]
        && let Type::Reference(r) = &*pt.ty
        && r.mutability.is_some()
        && let Type::Path(tp) = &*r.elem
        && tp.path.segments.last().is_some_and(|s| s.ident == "Option")
    {
        let vname = ident.to_string();
        reject_reserved_ident(&vname, ctx, "zero_band closure")?;
        ctx.record_local_rebind(&vname);
        ctx.zero_band_closures.insert(vname);
        return Ok(None);
    }

    // `let (o_chunks, o_rem) = out.as_chunks_mut::<4>();` / `let (i_chunks, i_rem) = inp.as_chunks::<4>();`
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &local.pat
        && elems.len() == 2
        && let (Pat::Ident(pc), Pat::Ident(pr)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc) = &*init.expr
        && matches!(
            mc.method.to_string().as_str(),
            "as_chunks" | "as_chunks_mut"
        )
        && extract_method_turbofish_usize(mc, &ctx.int_consts) == Some(4)
    {
        let is_mut = mc.method == "as_chunks_mut";
        let buf_opt = if is_mut {
            map_output_buf(&mc.receiver, ctx)
        } else {
            map_input_buf(&mc.receiver, ctx)
        };
        if let Some(ptr) = buf_opt {
            let cname = pc.ident.to_string();
            let rname = pr.ident.to_string();
            reject_reserved_ident(&cname, ctx, "as_chunks binding")?;
            reject_reserved_ident(&rname, ctx, "as_chunks remainder binding")?;
            ctx.record_local_rebind(&cname);
            ctx.record_local_rebind(&rname);
            ctx.chunk4_bufs.insert(cname, (is_mut, ptr.clone()));
            ctx.rem4_bufs.insert(rname, (is_mut, ptr));
            return Ok(None);
        }
    }

    // Record simple local closures (1+ scalar or planar `&[f32]` args) and inline-expand calls.
    if let Pat::Ident(PatIdent { ident, .. }) = &local.pat
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &*init.expr
        && !inputs.is_empty()
    {
        let mut parsed_params: Vec<(String, Option<ValueType>)> = Vec::with_capacity(inputs.len());
        let mut ok = true;
        for inp in inputs {
            match inp {
                Pat::Ident(pi) => {
                    parsed_params
                        .push((pi.ident.to_string(), Some(ValueType::Elem(ElemType::F32))));
                }
                Pat::Type(pt) => {
                    let is_f32_slice = matches!(
                        &*pt.ty,
                        Type::Reference(r) if matches!(&*r.elem, Type::Slice(_))
                    );
                    let pty = if is_f32_slice {
                        None
                    } else {
                        Some(
                            ValueType::from_syn(&pt.ty, &ctx.int_consts, &ctx.helper_map)
                                .unwrap_or(ValueType::Elem(ElemType::F32)),
                        )
                    };
                    match &*pt.pat {
                        Pat::Ident(pi) => parsed_params.push((pi.ident.to_string(), pty)),
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            return Err(LowerError::UnsupportedConstruct(
                "complex closure param".into(),
            ));
        }
        let cname = ident.to_string();
        reject_reserved_ident(&cname, ctx, "closure")?;
        for (pname, _) in &parsed_params {
            reject_reserved_ident(pname, ctx, "closure parameter")?;
        }
        let captured_vars = ctx.var_types.clone();
        let captured_in_bufs = ctx.input_buf_bindings.clone();
        let captured_out_bufs = ctx.output_buf_bindings.clone();
        let captured_shadowed_planar_args = ctx.shadowed_planar_args.clone();
        let captured_key_planar_active = ctx.key_planar_active;
        let captured_epochs = ctx.binding_epochs.clone();
        ctx.record_local_rebind(&cname);
        ctx.var_types.remove(&cname);
        ctx.local_closures.insert(
            cname,
            LocalClosure {
                params: parsed_params,
                body: (**body).clone(),
                captured_vars,
                captured_in_bufs,
                captured_out_bufs,
                captured_shadowed_planar_args,
                captured_key_planar_active,
                captured_epochs,
            },
        );
        return Ok(None);
    }

    if ctx.current_fn_is_process_planar {
        if let Pat::Slice(PatSlice { elems, .. }) = &local.pat {
            if let Some(rhs_name) = expr_ident_name(&init.expr)
                && !ctx.shadowed_planar_args.contains(&rhs_name)
            {
                let port_match = ctx
                    .port_plan
                    .find_input_by_param(&rhs_name)
                    .map(|p| (true, p.blood_ptrs.clone()))
                    .or_else(|| {
                        ctx.port_plan
                            .find_output_by_param(&rhs_name)
                            .map(|p| (false, p.blood_ptrs.clone()))
                    });
                if let Some((is_input, ptrs)) = port_match {
                    if elems.len() != ptrs.len() {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "planar slice destructuring of `{rhs_name}` must bind exactly {} channels",
                            ptrs.len()
                        )));
                    }
                    for (pat, target) in elems.iter().zip(ptrs) {
                        match pat {
                            Pat::Ident(pi) => {
                                let name = pi.ident.to_string();
                                if name.starts_with("__") {
                                    return Err(LowerError::UnsupportedConstruct(format!(
                                        "destructuring binding `{name}` uses reserved `__` compiler temporary prefix"
                                    )));
                                }
                                ctx.local_closures.remove(&name);
                                ctx.var_types.remove(&name);
                                ctx.deref_out_bindings.remove(&name);
                                ctx.mut_ref_aliases.remove(&name);
                                ctx.bump_binding_epoch(&name);
                                if is_input {
                                    ctx.output_buf_bindings.remove(&name);
                                    ctx.input_buf_bindings.insert(name, target);
                                } else {
                                    ctx.input_buf_bindings.remove(&name);
                                    ctx.output_buf_bindings.insert(name, target);
                                }
                            }
                            Pat::Wild(_) => {}
                            _ => {
                                return Err(LowerError::UnsupportedConstruct(
                                    "complex pattern in planar slice destructuring".into(),
                                ));
                            }
                        }
                    }
                    return Ok(None);
                }
            }
            // Validate exact `let [a, b] = if <cond> { sidechain.unwrap_or(input) } else { input };`
            if !ctx.shadowed_planar_args.contains("sidechain")
                && !ctx.shadowed_planar_args.contains("input")
                && let Some(cond_expr) = match_sidechain_select_if(&init.expr)
            {
                if elems.len() != 2 {
                    return Err(LowerError::UnsupportedConstruct(
                        "sidechain destructuring must bind exactly 2 channels".into(),
                    ));
                }
                for (pat, target) in elems.iter().zip(["key_l", "key_r"]) {
                    match pat {
                        Pat::Ident(pi) => {
                            let name = pi.ident.to_string();
                            if name.starts_with("__") {
                                return Err(LowerError::UnsupportedConstruct(format!(
                                    "sidechain binding `{name}` uses reserved `__` compiler temporary prefix"
                                )));
                            }
                            ctx.local_closures.remove(&name);
                            ctx.var_types.remove(&name);
                            ctx.deref_out_bindings.remove(&name);
                            ctx.mut_ref_aliases.remove(&name);
                            ctx.bump_binding_epoch(&name);
                            ctx.output_buf_bindings.remove(&name);
                            ctx.input_buf_bindings.insert(name, target.to_string());
                        }
                        Pat::Wild(_) => {}
                        _ => {
                            return Err(LowerError::UnsupportedConstruct(
                                "complex pattern in sidechain destructuring".into(),
                            ));
                        }
                    }
                }
                let cond_s = lower_expr(cond_expr, ctx, Some(ValueType::Elem(ElemType::Bool)))?;
                return Ok(Some(format!(
                    "{pad}let key_l: std.ffi.Ptr<f32> = if ({cond_s}) && !sc_l.is_null() {{ sc_l }} else {{ in_l }}\n\
                     {pad}let key_r: std.ffi.Ptr<f32> = if ({cond_s}) && !sc_r.is_null() {{ sc_r }} else {{ in_r }}\n"
                )));
            }
        }
        // Split-at-mut stereo output destructuring:
        // `let (out_l, mut out_r) = if stereo_out { let (first, rest) = output.split_at_mut(1); ... } else { ... };`
        if let Pat::Tuple(PatTuple { elems, .. }) = &local.pat
            && elems.len() == 2
            && let (Pat::Ident(pl), Pat::Ident(pr)) = (&elems[0], &elems[1])
            && let Expr::If(ei) = &*init.expr
            && ei.then_branch.stmts.len() == 2
            && let Stmt::Local(split_loc) = &ei.then_branch.stmts[0]
            && let Some(split_init) = &split_loc.init
            && let Expr::MethodCall(mc_split) = &*split_init.expr
            && mc_split.method == "split_at_mut"
            && let Some(port_name) = expr_ident_name(&mc_split.receiver)
            && !ctx.shadowed_planar_args.contains(&port_name)
            && let Some(slot) = ctx.port_plan.find_output_by_param(&port_name).cloned()
            && slot.chan_count == 2
        {
            let lname = pl.ident.to_string();
            let rname = pr.ident.to_string();
            if lname.starts_with("__") || rname.starts_with("__") {
                return Err(LowerError::UnsupportedConstruct(
                    "split_at_mut output binding uses reserved `__` prefix".into(),
                ));
            }
            ctx.record_local_rebind(&lname);
            ctx.record_local_rebind(&rname);
            ctx.var_types.remove(&lname);
            ctx.var_types.remove(&rname);
            ctx.output_buf_bindings
                .insert(lname, slot.blood_ptrs[0].clone());
            ctx.opt_single_output_buf
                .insert(rname, slot.blood_ptrs[1].clone());
            return Ok(None);
        }
        if let Pat::Ident(PatIdent { ident, .. }) = &local.pat {
            let vname = ident.to_string();
            // Only elide `let frames = <buffer_len_min_chain>;` when the RHS genuinely computes
            // the input/output slice frame count — never silently drop arbitrary `let frames = ...`.
            if vname == "frames" && is_frames_len_init(&init.expr, ctx) {
                return Ok(None);
            }
            // Planar channel alias: `let in_l = input[0];`
            if let Some(ptr) = map_input_buf(&init.expr, ctx) {
                if vname.starts_with("__") {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "input alias `{vname}` uses reserved `__` compiler temporary prefix"
                    )));
                }
                ctx.record_local_rebind(&vname);
                ctx.var_types.remove(&vname);
                ctx.input_buf_bindings.insert(vname, ptr);
                return Ok(None);
            }
            // Mono-to-stereo fallback alias: `let in_r = if input.len() > 1 { input[1] } else { input[0] };`
            if let Expr::If(ei) = &*init.expr
                && ei.then_branch.stmts.len() == 1
                && let Stmt::Expr(then_e, None) = &ei.then_branch.stmts[0]
                && let Some(p1) = map_input_buf(then_e, ctx)
                && let Some((_, else_e)) = &ei.else_branch
                && let Expr::Block(eb) = &**else_e
                && eb.block.stmts.len() == 1
                && let Stmt::Expr(el_e, None) = &eb.block.stmts[0]
                && map_input_buf(el_e, ctx).is_some()
            {
                if vname.starts_with("__") {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "input alias `{vname}` uses reserved `__` compiler temporary prefix"
                    )));
                }
                ctx.record_local_rebind(&vname);
                ctx.var_types.remove(&vname);
                ctx.input_buf_bindings.insert(vname, p1);
                return Ok(None);
            }
            // Optional stereo output zeroing closure: `let zero_band = |band: &mut Option<&mut [&mut [f32]]>| { ... };`
            if let Expr::Closure(ec) = &*init.expr
                && ec.inputs.len() == 1
                && let Pat::Type(pt) = &ec.inputs[0]
                && let Type::Reference(r) = &*pt.ty
                && r.mutability.is_some()
                && let Type::Path(tp) = &*r.elem
                && tp.path.segments.last().is_some_and(|s| s.ident == "Option")
            {
                reject_reserved_ident(&vname, ctx, "zero_band closure")?;
                ctx.record_local_rebind(&vname);
                ctx.zero_band_closures.insert(vname);
                return Ok(None);
            }
            // Full-frames planar stereo re-slice: `let input = [&input[0][..frames], &input[1][..frames]];`
            if let Expr::Array(arr) = &*init.expr
                && arr.elems.len() == 2
                && let (Some(p0), Some(p1)) = (
                    map_full_input_buf_or_slice(&arr.elems[0], ctx),
                    map_full_input_buf_or_slice(&arr.elems[1], ctx),
                )
                && let Some(slot) = ctx.port_plan.find_input_by_param(&vname)
                && slot.chan_count == 2
                && slot.blood_ptrs[0] == p0
                && slot.blood_ptrs[1] == p1
            {
                return Ok(None);
            }
            // Sub-block slice of a planar audio buffer:
            // `let input = &input[channel][start..end];` or `let output = &mut output[start..end];`
            if let Expr::Reference(ExprReference {
                mutability,
                expr: inner,
                ..
            }) = &*init.expr
                && let Expr::Index(ExprIndex {
                    expr: base, index, ..
                }) = &**inner
                && let Expr::Range(ExprRange {
                    start: Some(st_e),
                    limits: RangeLimits::HalfOpen(_),
                    end: Some(en_e),
                    ..
                }) = &**index
            {
                let is_mut_ref = mutability.is_some();
                let resolved_ptr: Option<(bool, String)> = if is_mut_ref {
                    map_output_buf(base, ctx).map(|p| (false, p))
                } else if let Some(p) = map_input_buf(base, ctx) {
                    Some((true, p))
                } else if let Expr::Index(ExprIndex {
                    expr: port_base,
                    index: ch_idx,
                    ..
                }) = &**base
                    && let Some(pname) = expr_ident_name(port_base)
                    && !ctx.shadowed_planar_args.contains(&pname)
                    && let Some(slot) = ctx.port_plan.find_input_by_param(&pname)
                    && slot.chan_count == 2
                {
                    let p0 = slot.blood_ptrs[0].clone();
                    let p1 = slot.blood_ptrs[1].clone();
                    let ch_s = lower_expr(ch_idx, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    Some((
                        true,
                        format!("(if ({ch_s}) == 0u64 {{ {p0} }} else {{ {p1} }})"),
                    ))
                } else {
                    None
                };
                if let Some((is_in, ptr_expr)) = resolved_ptr {
                    reject_reserved_ident(&vname, ctx, "subslice binding")?;
                    let st_s = lower_expr(st_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let en_s = lower_expr(en_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let lid = ctx.alloc_loop_id();
                    let ptr_tmp = format!("__sp_{lid}");
                    let st_tmp = format!("__ss_{lid}");
                    let len_tmp = format!("__sl_{lid}");
                    ctx.record_local_rebind(&vname);
                    ctx.var_types.remove(&vname);
                    if is_in {
                        ctx.subslice_input_bindings
                            .insert(vname, (ptr_tmp.clone(), st_tmp.clone(), len_tmp.clone()));
                        return Ok(Some(format!(
                            "{pad}let {st_tmp}: u64 = {st_s}\n\
                             {pad}let {len_tmp}: u64 = ({en_s}) - {st_tmp}\n\
                             {pad}let {ptr_tmp}: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(({ptr_expr}).raw() + {st_tmp} * 4u64)\n"
                        )));
                    } else {
                        ctx.subslice_output_bindings
                            .insert(vname, (ptr_tmp.clone(), st_tmp.clone(), len_tmp.clone()));
                        return Ok(Some(format!(
                            "{pad}let {st_tmp}: u64 = {st_s}\n\
                             {pad}let {len_tmp}: u64 = ({en_s}) - {st_tmp}\n\
                             {pad}let {ptr_tmp}: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(({ptr_expr}).raw() + {st_tmp} * 4u64)\n"
                        )));
                    }
                }
            }
            // Validate exact `let key = if <cond> { sidechain.unwrap_or(input) } else { input };`
            if vname == "key"
                && !ctx.shadowed_planar_args.contains("sidechain")
                && !ctx.shadowed_planar_args.contains("input")
                && let Some(cond_expr) = match_sidechain_select_if(&init.expr)
            {
                let cond_s = lower_expr(cond_expr, ctx, Some(ValueType::Elem(ElemType::Bool)))?;
                ctx.shadowed_planar_args.remove("key");
                ctx.key_planar_active = true;
                ctx.bump_binding_epoch("key");
                return Ok(Some(format!(
                    "{pad}let key_l: std.ffi.Ptr<f32> = if ({cond_s}) && !sc_l.is_null() {{ sc_l }} else {{ in_l }}\n\
                     {pad}let key_r: std.ffi.Ptr<f32> = if ({cond_s}) && !sc_r.is_null() {{ sc_r }} else {{ in_r }}\n"
                )));
            }
        }
    }

    // Handle `let Some(&(low, high)) = ARR.get(idx) else { ... };` cleanly.
    // Any other `let ... else` is rejected rather than silently dropping its diverge block.
    if let Some((_, diverge_expr)) = &init.diverge {
        if let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &local.pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Expr::MethodCall(mc_get) = &*init.expr
            && mc_get.method == "get"
            && mc_get.args.len() == 1
            && let Some(ValueType::ArrayTuple2(ta, tb, arr_len)) =
                infer_expr_type(&mc_get.receiver, ctx)
        {
            let inner_pat = match &elems[0] {
                Pat::Reference(PatReference { pat, .. }) => &**pat,
                other => other,
            };
            if let Pat::Tuple(PatTuple {
                elems: tup_elems, ..
            }) = inner_pat
                && tup_elems.len() == 2
                && let (Pat::Ident(a_pat), Pat::Ident(b_pat)) = (&tup_elems[0], &tup_elems[1])
            {
                let a_name = a_pat.ident.to_string();
                let b_name = b_pat.ident.to_string();
                reject_reserved_ident(&a_name, ctx, "let-else binding")?;
                reject_reserved_ident(&b_name, ctx, "let-else binding")?;
                let arr_s = lower_expr(&mc_get.receiver, ctx, None)?;
                let idx_s = lower_expr(&mc_get.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let diverge_body = match &**diverge_expr {
                    Expr::Block(ExprBlock { block, .. }) => {
                        lower_block(block, ctx, indent + 1, None)?
                    }
                    other => {
                        if let Some(st) = lower_stmt_expr(other, ctx, indent + 1, None)? {
                            st
                        } else {
                            let e = lower_expr(other, ctx, None)?;
                            format!("{pad}    {e}\n")
                        }
                    }
                };
                let lid = ctx.alloc_loop_id();
                ctx.record_local_rebind(&a_name);
                ctx.record_local_rebind(&b_name);
                ctx.var_types.insert(a_name.clone(), ValueType::Elem(ta));
                ctx.var_types.insert(b_name.clone(), ValueType::Elem(tb));
                return Ok(Some(format!(
                    "{pad}let __gi_{lid}: u64 = {idx_s}\n\
                     {pad}if __gi_{lid} >= {arr_len}u64 {{\n\
                     {diverge_body}\
                     {pad}}}\n\
                     {pad}let __gt_{lid}: ({}, {}) = {arr_s}[__gi_{lid}]\n\
                     {pad}let {a_name}: {} = __gt_{lid}.0\n\
                     {pad}let {b_name}: {} = __gt_{lid}.1\n",
                    ta.blood_name(&ctx.helpers),
                    tb.blood_name(&ctx.helpers),
                    ta.blood_name(&ctx.helpers),
                    tb.blood_name(&ctx.helpers),
                )));
            }
        }
        return Err(LowerError::UnsupportedConstruct(
            "unsupported `let ... else` pattern".into(),
        ));
    }

    match &local.pat {
        Pat::Ident(PatIdent { ident, .. }) => {
            let vname = ident.to_string();
            reject_reserved_ident(&vname, ctx, "local")?;
            // Mutable place alias: `let st = &mut self.states[channel];` or `let h = &mut self.tp_hist[ch];`
            if let Expr::Reference(ExprReference {
                mutability: Some(_),
                expr: target,
                ..
            }) = &*init.expr
            {
                if let Expr::Index(ExprIndex {
                    expr: base, index, ..
                }) = &**target
                    && let Some(place_ty) = infer_expr_type(target, ctx)
                {
                    let base_s = lower_expr(base, ctx, None)?;
                    let idx_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let lid = ctx.alloc_loop_id();
                    let idx_tmp = format!("__mr_{lid}");
                    ctx.record_local_rebind(&vname);
                    ctx.var_types.insert(vname.clone(), place_ty);
                    ctx.mut_ref_aliases
                        .insert(vname, (place_ty, format!("{base_s}[{idx_tmp}]")));
                    return Ok(Some(format!("{pad}let {idx_tmp}: u64 = {idx_s}\n")));
                }
                if let Some(place_ty) = infer_expr_type(target, ctx) {
                    let place_s = lower_expr(target, ctx, Some(place_ty))?;
                    ctx.record_local_rebind(&vname);
                    ctx.var_types.insert(vname.clone(), place_ty);
                    ctx.mut_ref_aliases.insert(vname, (place_ty, place_s));
                    return Ok(None);
                }
            }
            let inferred = infer_expr_type(&init.expr, ctx).or_else(|| match &*init.expr {
                Expr::Lit(ExprLit {
                    lit: Lit::Float(lf),
                    ..
                }) if lf.suffix().is_empty() => {
                    infer_unsuffixed_local_from_stmts(&vname, true, remaining_stmts, ctx)
                }
                Expr::Lit(ExprLit {
                    lit: Lit::Int(li), ..
                }) if li.suffix().is_empty() => {
                    infer_unsuffixed_local_from_stmts(&vname, false, remaining_stmts, ctx)
                }
                _ => {
                    // Infer `let bands = std::array::from_fn(Band::new);` from subsequent struct init `Self { field: bands, .. }`
                    if let Expr::Call(ExprCall { func, .. }) = &*init.expr
                        && let Expr::Path(ep) = &**func
                        && ep
                            .path
                            .segments
                            .last()
                            .is_some_and(|s| s.ident == "from_fn")
                    {
                        let mut found_ty = None;
                        for st in remaining_stmts {
                            if let Stmt::Local(loc) = st
                                && let Some(li) = &loc.init
                                && let Expr::Struct(es) = &*li.expr
                            {
                                for fv in &es.fields {
                                    if expr_ident_name(&fv.expr).as_deref() == Some(vname.as_str())
                                        && let Member::Named(fid) = &fv.member
                                    {
                                        found_ty = ctx
                                            .current_self_field_types()
                                            .get(&fid.to_string())
                                            .copied();
                                    }
                                }
                            }
                        }
                        found_ty
                    } else {
                        None
                    }
                }
            });
            let rhs = lower_expr(&init.expr, ctx, inferred)?;
            let is_self_init = matches!(
                &*init.expr,
                Expr::Struct(ExprStruct { path, .. })
                    if path
                        .segments
                        .last()
                        .is_some_and(|s| s.ident == "Self" || s.ident == ctx.struct_name)
            );
            // Invalidate any prior buffer/closure alias with the same name AFTER lowering the RHS.
            ctx.record_local_rebind(&vname);
            if is_self_init && ctx.active_helper_struct.is_none() {
                ctx.local_self_vars.insert(vname.clone());
            }
            if let Some(vt) = inferred {
                ctx.var_types.insert(vname.clone(), vt);
                Ok(Some(format!(
                    "{pad}let {vname}: {} = {rhs}\n",
                    vt.blood_name(&ctx.helpers)
                )))
            } else {
                ctx.var_types.remove(&vname);
                Ok(Some(format!("{pad}let {vname} = {rhs}\n")))
            }
        }
        Pat::Type(pt) => {
            let Pat::Ident(PatIdent { ident, .. }) = &*pt.pat else {
                return Err(LowerError::UnsupportedConstruct(
                    "complex typed `let` pattern".into(),
                ));
            };
            let vname = ident.to_string();
            reject_reserved_ident(&vname, ctx, "local")?;
            let Some(vt) = ValueType::from_syn(&pt.ty, &ctx.int_consts, &ctx.helper_map) else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "local `{vname}` has unsupported type `{}`",
                    type_summary(&pt.ty)
                )));
            };
            let rhs = lower_expr(&init.expr, ctx, Some(vt))?;
            let is_self_init = matches!(
                &*init.expr,
                Expr::Struct(ExprStruct { path, .. })
                    if path
                        .segments
                        .last()
                        .is_some_and(|s| s.ident == "Self" || s.ident == ctx.struct_name)
            );
            // Invalidate any prior buffer/closure alias with the same name AFTER lowering the RHS.
            ctx.record_local_rebind(&vname);
            if is_self_init && ctx.active_helper_struct.is_none() {
                ctx.local_self_vars.insert(vname.clone());
            }
            ctx.var_types.insert(vname.clone(), vt);
            Ok(Some(format!(
                "{pad}let {vname}: {} = {rhs}\n",
                vt.blood_name(&ctx.helpers)
            )))
        }
        Pat::Slice(PatSlice { elems, .. }) => {
            // `let [a, _, c, d] = arr;` -> bind each named element with its inferred type.
            let names: Vec<Option<String>> = elems
                .iter()
                .map(|p| match p {
                    Pat::Ident(pi) => Ok(Some(pi.ident.to_string())),
                    Pat::Wild(_) => Ok(None),
                    _ => Err(LowerError::UnsupportedConstruct(
                        "nested slice pattern".into(),
                    )),
                })
                .collect::<Result<_, _>>()?;
            let elem_ty = match infer_expr_type(&init.expr, ctx) {
                Some(ValueType::Array(e, _)) => e,
                _ => ElemType::F32,
            };
            let rhs = lower_expr(&init.expr, ctx, None)?;
            let mut lines = String::new();
            let tmp = format!("__arr_{}", ctx.alloc_loop_id());
            writeln!(lines, "{pad}let {tmp} = {rhs}").unwrap();
            for (idx, maybe_name) in names.iter().enumerate() {
                if let Some(n) = maybe_name {
                    reject_reserved_ident(n, ctx, "slice binding")?;
                    ctx.record_local_rebind(n);
                    ctx.var_types.insert(n.clone(), ValueType::Elem(elem_ty));
                    writeln!(
                        lines,
                        "{pad}let {n}: {} = {tmp}[{idx}u64]",
                        elem_ty.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
            }
            Ok(Some(lines))
        }
        Pat::Tuple(PatTuple { elems, .. }) if (2..=4).contains(&elems.len()) => {
            let names: Vec<Option<String>> = elems
                .iter()
                .map(|p| match p {
                    Pat::Ident(pi) => Ok(Some(pi.ident.to_string())),
                    Pat::Wild(_) => Ok(None),
                    _ => Err(LowerError::UnsupportedConstruct(
                        "nested tuple pattern".into(),
                    )),
                })
                .collect::<Result<_, _>>()?;
            let rhs_ty = infer_expr_type(&init.expr, ctx);
            let rhs = lower_expr(&init.expr, ctx, rhs_ty)?;
            let elem_tys: Vec<ValueType> = match (elems.len(), rhs_ty) {
                (2, Some(ValueType::Tuple2(a, b))) => {
                    vec![ValueType::Elem(a), ValueType::Elem(b)]
                }
                (2, Some(ValueType::Tuple2Pairs(a, b, c, d))) => {
                    vec![ValueType::Tuple2(a, b), ValueType::Tuple2(c, d)]
                }
                (2, Some(ValueType::Tuple2Arr(a, na, b, nb))) => {
                    vec![ValueType::Array(a, na), ValueType::Array(b, nb)]
                }
                (3, Some(ValueType::Tuple3(a, b, c))) => {
                    vec![ValueType::Elem(a), ValueType::Elem(b), ValueType::Elem(c)]
                }
                (4, Some(ValueType::Tuple4(a, b, c, d))) => vec![
                    ValueType::Elem(a),
                    ValueType::Elem(b),
                    ValueType::Elem(c),
                    ValueType::Elem(d),
                ],
                (n, _) => vec![ValueType::Elem(ElemType::F32); n],
            };
            let lid = ctx.alloc_loop_id();
            let tmp = format!("__tup_{lid}");
            let mut lines = String::new();
            let tup_ty_s: Vec<String> = elem_tys
                .iter()
                .map(|t| t.blood_name(&ctx.helpers))
                .collect();
            writeln!(lines, "{pad}let {tmp}: ({}) = {rhs}", tup_ty_s.join(", ")).unwrap();
            for (idx, (maybe_name, elem_ty)) in names.iter().zip(elem_tys).enumerate() {
                if let Some(n) = maybe_name {
                    reject_reserved_ident(n, ctx, "tuple binding")?;
                    ctx.record_local_rebind(n);
                    ctx.var_types.insert(n.clone(), elem_ty);
                    writeln!(
                        lines,
                        "{pad}let {n}: {} = {tmp}.{idx}",
                        elem_ty.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
            }
            Ok(Some(lines))
        }
        Pat::Wild(_) => {
            let inferred = infer_expr_type(&init.expr, ctx);
            let rhs = lower_expr(&init.expr, ctx, inferred)?;
            Ok(Some(format!("{pad}let _ = {rhs}\n")))
        }
        _ => Err(LowerError::UnsupportedConstruct(
            "unsupported `let` pattern".into(),
        )),
    }
}

fn lower_stmt_expr(
    expr: &Expr,
    ctx: &mut EmitCtx,
    indent: usize,
    tail_ty: Option<ValueType>,
) -> Result<Option<String>, LowerError> {
    let pad = "    ".repeat(indent);
    match expr {
        Expr::Assign(ExprAssign { left, right, .. }) => {
            // Tuple destructuring assignment: `(l, r) = self.hpf.process(l, r);`
            if let Expr::Tuple(ExprTuple { elems, .. }) = &**left
                && (2..=4).contains(&elems.len())
            {
                let lhs_tys: Vec<Option<ValueType>> =
                    elems.iter().map(|e| infer_expr_type(e, ctx)).collect();
                let exp_rhs = match lhs_tys.as_slice() {
                    [Some(ValueType::Elem(a)), Some(ValueType::Elem(b))] => {
                        Some(ValueType::Tuple2(*a, *b))
                    }
                    [
                        Some(ValueType::Elem(a)),
                        Some(ValueType::Elem(b)),
                        Some(ValueType::Elem(c)),
                    ] => Some(ValueType::Tuple3(*a, *b, *c)),
                    [
                        Some(ValueType::Elem(a)),
                        Some(ValueType::Elem(b)),
                        Some(ValueType::Elem(c)),
                        Some(ValueType::Elem(d)),
                    ] => Some(ValueType::Tuple4(*a, *b, *c, *d)),
                    _ => infer_expr_type(right, ctx),
                };
                let rhs_s = lower_expr(right, ctx, exp_rhs)?;
                let lid = ctx.alloc_loop_id();
                let tmp = format!("__ta_{lid}");
                let mut out = format!("{pad}let {tmp} = {rhs_s}\n");
                for (i, (lhs_e, lhs_t)) in elems.iter().zip(lhs_tys).enumerate() {
                    if matches!(lhs_e, Expr::Infer(_)) {
                        continue;
                    }
                    let lhs_s = lower_expr(lhs_e, ctx, lhs_t)?;
                    writeln!(out, "{pad}{lhs_s} = {tmp}.{i}").unwrap();
                }
                return Ok(Some(out));
            }
            if ctx.current_fn_is_process_planar
                && let Some(lhs_buf) = map_output_buf(left, ctx)
                && let Expr::Reference(ExprReference {
                    mutability: Some(_),
                    expr: rhs_inner,
                    ..
                }) = &**right
                && map_full_output_buf_or_slice(rhs_inner, ctx).as_deref() == Some(lhs_buf.as_str())
            {
                // Full-frames self-re-slice `out_l = &mut out_l[..frames];` is a no-op.
                return Ok(Some(String::new()));
            }
            if ctx.current_fn_is_process_planar
                && let Expr::Unary(ExprUnary {
                    op: UnOp::Deref(_),
                    expr: inner,
                    ..
                }) = &**left
                && let Some(ident) = expr_ident_name(inner)
                && let Some((buf, idx_s)) = ctx.deref_out_bindings.get(&ident).cloned()
            {
                let val = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(Some(format!("{pad}{buf}.write_at({idx_s}, {val})\n")));
            }
            if ctx.current_fn_is_process_planar
                && let Expr::Index(ExprIndex {
                    expr: arr, index, ..
                }) = &**left
            {
                if let Some(buf) = map_output_buf(arr, ctx) {
                    let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let val = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    return Ok(Some(format!("{pad}{buf}.write_at({idx}, {val})\n")));
                }
                // Dynamic 2-channel output indexing: `output[channel][frame] = y;`
                if let Expr::Index(ExprIndex {
                    expr: port_base,
                    index: ch_idx,
                    ..
                }) = &**arr
                    && let Some(pname) = expr_ident_name(port_base)
                    && !ctx.shadowed_planar_args.contains(&pname)
                    && let Some(slot) = ctx.port_plan.find_output_by_param(&pname)
                    && slot.chan_count == 2
                {
                    let p0 = slot.blood_ptrs[0].clone();
                    let p1 = slot.blood_ptrs[1].clone();
                    let ch_s = lower_expr(ch_idx, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let fr_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let val_s = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    let lid = ctx.alloc_loop_id();
                    return Ok(Some(format!(
                        "{pad}let __oc_{lid}: u64 = {ch_s}\n\
                         {pad}if __oc_{lid} == 0u64 {{ {p0}.write_at({fr_s}, {val_s}) }} else {{ {p1}.write_at({fr_s}, {val_s}) }}\n"
                    )));
                }
            }
            let target_ty = infer_expr_type(left, ctx);
            let lhs = lower_expr(left, ctx, target_ty)?;
            let rhs = lower_expr(right, ctx, target_ty)?;
            Ok(Some(format!("{pad}{lhs} = {rhs}\n")))
        }
        Expr::Binary(ExprBinary {
            left,
            op:
                op @ (BinOp::AddAssign(_)
                | BinOp::SubAssign(_)
                | BinOp::MulAssign(_)
                | BinOp::DivAssign(_)
                | BinOp::BitXorAssign(_)),
            right,
            ..
        }) => {
            // Compound assignment onto planar output buffer: `ow[i] += bw[i] * g;`
            if ctx.current_fn_is_process_planar
                && !matches!(op, BinOp::BitXorAssign(_))
                && let Expr::Index(ExprIndex {
                    expr: arr, index, ..
                }) = &**left
                && let Some(buf) = map_output_buf(arr, ctx)
            {
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let val = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let bin_op = match op {
                    BinOp::AddAssign(_) => "+",
                    BinOp::SubAssign(_) => "-",
                    BinOp::MulAssign(_) => "*",
                    BinOp::DivAssign(_) => "/",
                    _ => unreachable!(),
                };
                let lid = ctx.alloc_loop_id();
                return Ok(Some(format!(
                    "{pad}let __oi_{lid}: u64 = {idx}\n\
                     {pad}{buf}.write_at(__oi_{lid}, {buf}.read_at(__oi_{lid}) {bin_op} ({val}))\n"
                )));
            }
            let target_ty = infer_expr_type(left, ctx);
            let lhs = lower_expr(left, ctx, target_ty)?;
            let rhs = lower_expr(right, ctx, target_ty)?;
            let op_s = match op {
                BinOp::AddAssign(_) => "+=",
                BinOp::SubAssign(_) => "-=",
                BinOp::MulAssign(_) => "*=",
                BinOp::DivAssign(_) => "/=",
                BinOp::BitXorAssign(_) => "^=",
                _ => unreachable!(),
            };
            if matches!(op, BinOp::BitXorAssign(_)) {
                return Ok(Some(format!("{pad}{lhs} = ({lhs} ^ {rhs})\n")));
            }
            Ok(Some(format!("{pad}{lhs} {op_s} {rhs}\n")))
        }
        Expr::Break(ExprBreak {
            label: None,
            expr: None,
            ..
        }) => {
            if let Some((dst, src)) = &ctx.loop_writeback {
                Ok(Some(format!("{pad}{dst} = {src}\n{pad}break\n")))
            } else {
                Ok(Some(format!("{pad}break\n")))
            }
        }
        Expr::Continue(ExprContinue { label: None, .. }) => {
            if let Some((dst, src)) = &ctx.loop_writeback {
                Ok(Some(format!("{pad}{dst} = {src}\n{pad}continue\n")))
            } else {
                Ok(Some(format!("{pad}continue\n")))
            }
        }
        Expr::ForLoop(fl) => Ok(Some(lower_for_loop(fl, ctx, indent)?)),
        Expr::While(ew) if ew.label.is_none() => {
            let cond_s = lower_expr(&ew.cond, ctx, Some(ValueType::Elem(ElemType::Bool)))?;
            let saved_writeback = ctx.loop_writeback.take();
            let body_res = lower_block(&ew.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            let body_s = body_res?;
            Ok(Some(format!("{pad}while {cond_s} {{\n{body_s}{pad}}}\n")))
        }
        Expr::Return(ExprReturn { expr: val, .. }) => {
            if let Some(v) = val {
                let e = lower_expr(v, ctx, tail_ty)?;
                Ok(Some(format!("{pad}return {e}\n")))
            } else {
                Ok(Some(format!("{pad}return\n")))
            }
        }
        Expr::If(if_expr) if tail_ty.is_none() => Ok(Some(format!(
            "{pad}{}\n",
            lower_if(if_expr, ctx, indent, None)?
        ))),
        Expr::Match(m) if tail_ty.is_none() => Ok(Some(lower_match_stmt(m, ctx, indent, None)?)),
        Expr::Call(ExprCall { func, args, .. }) => {
            // `zero_band(&mut low_out)` -> zero optional stereo output port if connected
            if ctx.current_fn_is_process_planar
                && let Some(fname) = expr_ident_name(func)
                && ctx.zero_band_closures.contains(&fname)
                && args.len() == 1
                && let Expr::Reference(ExprReference {
                    mutability: Some(_),
                    expr: inner,
                    ..
                }) = &args[0]
                && let Some(pname) = expr_ident_name(inner)
                && !ctx.shadowed_planar_args.contains(&pname)
                && let Some(slot) = ctx.port_plan.find_output_by_param(&pname).cloned()
                && slot.chan_count == 2
            {
                let p0 = &slot.blood_ptrs[0];
                let p1 = &slot.blood_ptrs[1];
                return Ok(Some(format!(
                    "{pad}if !{p0}.is_null() && !{p1}.is_null() {{\n\
                     {pad}    fill_buf({p0}, frames, 0.0f32)\n\
                     {pad}    fill_buf({p1}, frames, 0.0f32)\n\
                     {pad}}}\n"
                )));
            }
            // `glide(&mut lhs, target, coeff, snap)` -> `{lhs} = glide_step({lhs}, {target}, {coeff}, {snap})`
            if expr_ident_name(func).as_deref() == Some("glide") && args.len() == 4 {
                let lhs_inner = match &args[0] {
                    Expr::Reference(ExprReference {
                        mutability: Some(_),
                        expr: inner,
                        ..
                    }) => &**inner,
                    other => other,
                };
                let lhs = lower_expr(lhs_inner, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let target = lower_expr(&args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let coeff = lower_expr(&args[2], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let snap = lower_expr(&args[3], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(Some(format!(
                    "{pad}{lhs} = glide_step({lhs}, {target}, {coeff}, {snap})\n"
                )));
            }
            // `std::mem::swap(&mut a, &mut b)`
            if let Expr::Path(ExprPath { path, .. }) = &**func {
                let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
                if segs.ends_with(&["mem".to_string(), "swap".to_string()]) && args.len() == 2 {
                    let a_ty = infer_expr_type(&args[0], ctx);
                    let a_s = lower_expr(&args[0], ctx, a_ty)?;
                    let b_s = lower_expr(&args[1], ctx, a_ty)?;
                    let ty_s = a_ty
                        .map(|vt| vt.blood_name(&ctx.helpers))
                        .unwrap_or_else(|| "f32".to_string());
                    let lid = ctx.alloc_loop_id();
                    return Ok(Some(format!(
                        "{pad}let __sw_{lid}: {ty_s} = {a_s}\n\
                         {pad}{a_s} = {b_s}\n\
                         {pad}{b_s} = __sw_{lid}\n"
                    )));
                }
            }
            Ok(None)
        }
        Expr::MethodCall(mc) => {
            // `self.a.iter_mut().chain(&mut self.b).for_each(DcBlocker::reset)`
            if mc.method == "for_each"
                && mc.args.len() == 1
                && let Expr::MethodCall(mc_chain) = &*mc.receiver
                && mc_chain.method == "chain"
                && mc_chain.args.len() == 1
                && let Expr::MethodCall(mc_im) = &*mc_chain.receiver
                && mc_im.method == "iter_mut"
                && mc_im.args.is_empty()
                && let Some(ValueType::Array(elem_a, na)) = infer_expr_type(&mc_im.receiver, ctx)
                && let Some(ValueType::Array(elem_b, nb)) = infer_expr_type(&mc_chain.args[0], ctx)
                && elem_a == elem_b
                && let Expr::Path(ExprPath { path, .. }) = &mc.args[0]
            {
                let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
                let rhs_inner = match &mc_chain.args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                if segs.as_slice() == ["DcBlocker", "reset"] && elem_a == ElemType::DcBlocker {
                    let arr_a = lower_expr(&mc_im.receiver, ctx, None)?;
                    let arr_b = lower_expr(rhs_inner, ctx, None)?;
                    let mut out = String::new();
                    for i in 0..na {
                        writeln!(out, "{pad}dc_blocker_reset(mut {arr_a}[{i}u64])").unwrap();
                    }
                    for i in 0..nb {
                        writeln!(out, "{pad}dc_blocker_reset(mut {arr_b}[{i}u64])").unwrap();
                    }
                    return Ok(Some(out));
                }
                if segs.len() == 2
                    && let ElemType::Helper(hidx) = elem_a
                    && ctx.helpers[hidx].name == segs[0]
                    && ctx.helpers[hidx].method_mut_self.get(&segs[1]) == Some(&true)
                {
                    let arr_a = lower_expr(&mc_im.receiver, ctx, None)?;
                    let arr_b = lower_expr(rhs_inner, ctx, None)?;
                    let hname = &ctx.helpers[hidx].name;
                    let mname = &segs[1];
                    let mut out = String::new();
                    for i in 0..na {
                        writeln!(out, "{pad}h_{hname}_{mname}(mut {arr_a}[{i}u64])").unwrap();
                    }
                    for i in 0..nb {
                        writeln!(out, "{pad}h_{hname}_{mname}(mut {arr_b}[{i}u64])").unwrap();
                    }
                    return Ok(Some(out));
                }
            }

            // `self.dc.iter_mut().for_each(DcBlocker::reset)` or `self.side_hp.iter_mut().for_each(HpStage::reset)`
            if mc.method == "for_each"
                && mc.args.len() == 1
                && let Expr::MethodCall(mc_im) = &*mc.receiver
                && mc_im.method == "iter_mut"
                && mc_im.args.is_empty()
                && let Some(ValueType::Array(elem_ty, n)) = infer_expr_type(&mc_im.receiver, ctx)
                && let Expr::Path(ExprPath { path, .. }) = &mc.args[0]
            {
                let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
                if elem_ty == ElemType::DcBlocker
                    && segs.ends_with(&["DcBlocker".to_string(), "reset".to_string()])
                {
                    let arr = lower_expr(&mc_im.receiver, ctx, None)?;
                    let mut out = String::new();
                    for i in 0..n {
                        writeln!(out, "{pad}dc_blocker_reset(mut {arr}[{i}u64])").unwrap();
                    }
                    return Ok(Some(out));
                }
                if let ElemType::Helper(hidx) = elem_ty
                    && segs.len() >= 2
                    && segs[segs.len() - 2] == ctx.helpers[hidx].name
                {
                    let mname = &segs[segs.len() - 1];
                    if ctx.helpers[hidx].method_mut_self.contains_key(mname)
                        && ctx.helpers[hidx]
                            .method_param_types
                            .get(mname)
                            .is_some_and(Vec::is_empty)
                    {
                        let hname = ctx.helpers[hidx].name.clone();
                        let is_mut = ctx.helpers[hidx]
                            .method_mut_self
                            .get(mname)
                            .copied()
                            .unwrap_or(false);
                        let arr = lower_expr(&mc_im.receiver, ctx, None)?;
                        let mut out = String::new();
                        for i in 0..n {
                            if is_mut {
                                writeln!(out, "{pad}h_{hname}_{mname}(mut {arr}[{i}u64])").unwrap();
                            } else {
                                writeln!(out, "{pad}h_{hname}_{mname}({arr}[{i}u64])").unwrap();
                            }
                        }
                        return Ok(Some(out));
                    }
                }
            }
            if ctx.current_fn_is_process_planar && mc.method == "fill" && mc.args.len() == 1 {
                if let Some(buf) = map_full_output_buf_or_slice(&mc.receiver, ctx) {
                    let v = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    return Ok(Some(format!("{pad}fill_buf({buf}, frames, {v})\n")));
                }
                return Err(LowerError::UnsupportedConstruct(
                    "partial or non-output `.fill()` is not supported".into(),
                ));
            }
            if mc.method == "copy_from_slice" && mc.args.len() == 1 {
                if ctx.current_fn_is_process_planar
                    && let (Some(dst_buf), Some(src_buf)) = (
                        map_full_output_buf_or_slice(&mc.receiver, ctx),
                        map_full_input_buf_or_slice(&mc.args[0], ctx),
                    )
                {
                    let lid = ctx.alloc_loop_id();
                    return Ok(Some(format!(
                        "{pad}let __ci_{lid}: u64 = 0u64\n\
                         {pad}while __ci_{lid} < frames {{ {dst_buf}.write_at(__ci_{lid}, {src_buf}.read_at(__ci_{lid})); __ci_{lid} += 1u64 }}\n"
                    )));
                }
                // Fixed-size array copy: `dst_arr[..N].copy_from_slice(&src_arr[..N])` or `dst_arr.copy_from_slice(&src_arr)`
                if let Some((dst_base, dst_elem, dst_len)) =
                    extract_fixed_array_slice_any(&mc.receiver, ctx)
                {
                    let src_inner = match &mc.args[0] {
                        Expr::Reference(r) => &*r.expr,
                        other => other,
                    };
                    if let Some((src_base, src_len)) =
                        extract_fixed_array_prefix(src_inner, dst_elem, ctx)
                        && src_len == dst_len
                    {
                        let dst_s = lower_expr(dst_base, ctx, None)?;
                        let src_s = lower_expr(src_base, ctx, None)?;
                        let lid = ctx.alloc_loop_id();
                        return Ok(Some(format!(
                            "{pad}let __ci_{lid}: u64 = 0u64\n\
                             {pad}while __ci_{lid} < {dst_len}u64 {{ {dst_s}[__ci_{lid}] = {src_s}[__ci_{lid}]; __ci_{lid} += 1u64 }}\n"
                        )));
                    }
                }
                return Err(LowerError::UnsupportedConstruct(
                    "partial or unsupported `.copy_from_slice()` is not supported".into(),
                ));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn lower_for_loop(
    fl: &ExprForLoop,
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<String, LowerError> {
    let pad = "    ".repeat(indent);

    // Pattern 0: `for (bus_idx, bus) in inputs.iter().enumerate() { ... }` over bundled input port array
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(id_pat), Pat::Ident(bus_pat)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_iter) = &*mc_enum.receiver
        && (mc_iter.method == "iter" || mc_iter.method == "into_iter")
        && let Some(arr_name) = expr_ident_name(&mc_iter.receiver)
        && !ctx.shadowed_planar_args.contains(&arr_name)
        && let Some((param_name, port_count, _)) = ctx.port_plan.input_array_param.clone()
        && arr_name == param_name
    {
        let id_name = id_pat.ident.to_string();
        let bus_name = bus_pat.ident.to_string();
        reject_reserved_ident(&id_name, ctx, "bus index")?;
        reject_reserved_ident(&bus_name, ctx, "bus binding")?;
        let mut s = String::new();
        for bus_idx in 0..port_count {
            let slot = ctx.port_plan.inputs[bus_idx].clone();
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.take();
            ctx.record_local_rebind(&id_name);
            ctx.record_local_rebind(&bus_name);
            ctx.var_types
                .insert(id_name.clone(), ValueType::Elem(ElemType::U64));
            ctx.active_opt_input_port = Some((bus_name.clone(), slot));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            writeln!(s, "{pad}{{").unwrap();
            writeln!(s, "{pad}    let {id_name}: u64 = {bus_idx}u64").unwrap();
            s.push_str(&inner);
            writeln!(s, "{pad}}}").unwrap();
        }
        return Ok(s);
    }

    // Pattern 0b-chunk4: `for (o, x) in o_chunks.iter_mut().zip(i_chunks.iter()) { ... }`
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(op), Pat::Ident(xp)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_om) = &*mc_zip.receiver
        && mc_om.method == "iter_mut"
        && let Some(oname_c) = expr_ident_name(&mc_om.receiver)
        && let Some((true, out_ptr)) = ctx.chunk4_bufs.get(&oname_c).cloned()
        && let Some(xname_c) = match &mc_zip.args[0] {
            Expr::MethodCall(mc_i) if mc_i.method == "iter" => expr_ident_name(&mc_i.receiver),
            other => expr_ident_name(other),
        }
        && let Some((false, in_ptr)) = ctx.chunk4_bufs.get(&xname_c).cloned()
    {
        let oname = op.ident.to_string();
        let xname = xp.ident.to_string();
        reject_reserved_ident(&oname, ctx, "chunk4 out var")?;
        reject_reserved_ident(&xname, ctx, "chunk4 in var")?;
        let lid = ctx.alloc_loop_id();
        let idx_v = format!("__c4_{lid}");
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&oname);
        ctx.record_local_rebind(&xname);
        ctx.chunk4_cursor
            .insert(oname, (true, out_ptr, idx_v.clone()));
        ctx.chunk4_cursor
            .insert(xname, (false, in_ptr, idx_v.clone()));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(format!(
            "{pad}let {idx_v}: u64 = 0u64\n\
             {pad}while {idx_v} + 4u64 <= frames {{\n\
             {inner}\
             {pad}    {idx_v} += 4u64\n\
             {pad}}}\n"
        ));
    }

    // Pattern 0b-rem4: `for (sample, &x) in o_rem.iter_mut().zip(i_rem.iter()) { ... }`
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(sp) = &elems[0]
        && let Some(xp) = match &elems[1] {
            Pat::Ident(pi) => Some(pi),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi),
                _ => None,
            },
            _ => None,
        }
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_om) = &*mc_zip.receiver
        && mc_om.method == "iter_mut"
        && let Some(oname_r) = expr_ident_name(&mc_om.receiver)
        && let Some((true, out_ptr)) = ctx.rem4_bufs.get(&oname_r).cloned()
        && let Some(xname_r) = match &mc_zip.args[0] {
            Expr::MethodCall(mc_i) if mc_i.method == "iter" => expr_ident_name(&mc_i.receiver),
            other => expr_ident_name(other),
        }
        && let Some((false, in_ptr)) = ctx.rem4_bufs.get(&xname_r).cloned()
    {
        let sname = sp.ident.to_string();
        let xname = xp.ident.to_string();
        reject_reserved_ident(&sname, ctx, "rem4 out var")?;
        reject_reserved_ident(&xname, ctx, "rem4 in var")?;
        let lid = ctx.alloc_loop_id();
        let idx_v = format!("__r4_{lid}");
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&sname);
        ctx.record_local_rebind(&xname);
        ctx.var_types
            .insert(sname.clone(), ValueType::Elem(ElemType::F32));
        ctx.var_types
            .insert(xname.clone(), ValueType::Elem(ElemType::F32));
        ctx.deref_out_bindings
            .insert(sname.clone(), (out_ptr.clone(), idx_v.clone()));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(format!(
            "{pad}let {idx_v}: u64 = (frames / 4u64) * 4u64\n\
             {pad}while {idx_v} < frames {{\n\
             {pad}    let {sname}: f32 = {out_ptr}.read_at({idx_v})\n\
             {pad}    let {xname}: f32 = {in_ptr}.read_at({idx_v})\n\
             {inner}\
             {pad}    {idx_v} += 1u64\n\
             {pad}}}\n"
        ));
    }

    // Pattern 0b-pair: `for (inp, out) in [(in_l, &mut *out_l), (in_r, &mut *out_r)]`
    // and `for (ch, (inp, out)) in [(in_l, &mut *out_l), (in_r, &mut *out_r)].into_iter().enumerate()`
    if ctx.current_fn_is_process_planar {
        let pair_loop = match (&*fl.pat, &*fl.expr) {
            (Pat::Tuple(PatTuple { elems, .. }), Expr::Array(arr))
                if elems.len() == 2 && arr.elems.len() == 2 =>
            {
                if let (Pat::Ident(ip), Pat::Ident(op)) = (&elems[0], &elems[1]) {
                    Some((None, ip.ident.to_string(), op.ident.to_string(), arr))
                } else {
                    None
                }
            }
            (Pat::Tuple(PatTuple { elems, .. }), Expr::MethodCall(mc_en))
                if elems.len() == 2
                    && mc_en.method == "enumerate"
                    && let Pat::Ident(chp) = &elems[0]
                    && let Pat::Tuple(PatTuple { elems: pe, .. }) = &elems[1]
                    && pe.len() == 2
                    && let (Pat::Ident(ip), Pat::Ident(op)) = (&pe[0], &pe[1])
                    && let Expr::MethodCall(mc_it) = &*mc_en.receiver
                    && matches!(mc_it.method.to_string().as_str(), "into_iter" | "iter")
                    && let Expr::Array(arr) = &*mc_it.receiver
                    && arr.elems.len() == 2 =>
            {
                Some((
                    Some(chp.ident.to_string()),
                    ip.ident.to_string(),
                    op.ident.to_string(),
                    arr,
                ))
            }
            _ => None,
        };
        if let Some((ch_opt, in_bname, out_bname, arr)) = pair_loop {
            fn unwrap_ref(e: &Expr) -> &Expr {
                match e {
                    Expr::Reference(r) => match &*r.expr {
                        Expr::Unary(ExprUnary {
                            op: UnOp::Deref(_),
                            expr: d,
                            ..
                        }) => d,
                        other => other,
                    },
                    other => other,
                }
            }
            // Case 1: buffer pairs `[(in_l, &mut *out_l), (in_r, &mut *out_r)]`
            let buf_pairs: Option<Vec<(String, String)>> = arr
                .elems
                .iter()
                .map(|el| {
                    if let Expr::Tuple(t) = el
                        && t.elems.len() == 2
                    {
                        let ib = map_input_buf(unwrap_ref(&t.elems[0]), ctx)?;
                        let ob = map_output_buf(unwrap_ref(&t.elems[1]), ctx)?;
                        Some((ib, ob))
                    } else {
                        None
                    }
                })
                .collect();
            if let Some(pairs) = buf_pairs {
                if let Some(ch) = &ch_opt {
                    reject_reserved_ident(ch, ctx, "pair channel index")?;
                }
                reject_reserved_ident(&in_bname, ctx, "pair input buffer")?;
                reject_reserved_ident(&out_bname, ctx, "pair output buffer")?;
                let mut s = String::new();
                for (ch_idx, (ib, ob)) in pairs.into_iter().enumerate() {
                    let snap = ctx.snapshot_scope();
                    let saved_writeback = ctx.loop_writeback.take();
                    if let Some(ch) = &ch_opt {
                        ctx.record_local_rebind(ch);
                        ctx.var_types
                            .insert(ch.clone(), ValueType::Elem(ElemType::U64));
                    }
                    ctx.record_local_rebind(&in_bname);
                    ctx.record_local_rebind(&out_bname);
                    ctx.var_types.remove(&in_bname);
                    ctx.var_types.remove(&out_bname);
                    ctx.input_buf_bindings.insert(in_bname.clone(), ib);
                    ctx.output_buf_bindings.insert(out_bname.clone(), ob);
                    let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                    ctx.loop_writeback = saved_writeback;
                    ctx.restore_scope(snap);
                    let inner = inner_res?;
                    writeln!(s, "{pad}{{").unwrap();
                    if let Some(ch) = &ch_opt {
                        writeln!(s, "{pad}    let {ch}: u64 = {ch_idx}u64").unwrap();
                    }
                    s.push_str(&inner);
                    writeln!(s, "{pad}}}").unwrap();
                }
                return Ok(s);
            }
            // Case 2: per-sample pairs `[(in_l[i], &mut out_l[i]), (in_r[i], &mut out_r[i])]`
            let sample_pairs: Option<Vec<(&Expr, String, &Expr)>> = arr
                .elems
                .iter()
                .map(|el| {
                    if let Expr::Tuple(t) = el
                        && t.elems.len() == 2
                        && let Expr::Reference(ExprReference {
                            mutability: Some(_),
                            expr: out_idx_expr,
                            ..
                        }) = &t.elems[1]
                        && let Expr::Index(ExprIndex {
                            expr: ob_expr,
                            index: idx_expr,
                            ..
                        }) = &**out_idx_expr
                        && let Some(ob) = map_output_buf(ob_expr, ctx)
                    {
                        Some((&t.elems[0], ob, &**idx_expr))
                    } else {
                        None
                    }
                })
                .collect();
            if let Some(pairs) = sample_pairs {
                if let Some(ch) = &ch_opt {
                    reject_reserved_ident(ch, ctx, "sample pair channel")?;
                }
                reject_reserved_ident(&in_bname, ctx, "sample pair input")?;
                reject_reserved_ident(&out_bname, ctx, "sample pair output")?;
                let mut s = String::new();
                for (ch_idx, (dry_e, ob, idx_e)) in pairs.into_iter().enumerate() {
                    let dry_s = lower_expr(dry_e, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    let idx_s = lower_expr(idx_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let snap = ctx.snapshot_scope();
                    let saved_writeback = ctx.loop_writeback.take();
                    if let Some(ch) = &ch_opt {
                        ctx.record_local_rebind(ch);
                        ctx.var_types
                            .insert(ch.clone(), ValueType::Elem(ElemType::U64));
                    }
                    ctx.record_local_rebind(&in_bname);
                    ctx.record_local_rebind(&out_bname);
                    ctx.var_types
                        .insert(in_bname.clone(), ValueType::Elem(ElemType::F32));
                    ctx.var_types
                        .insert(out_bname.clone(), ValueType::Elem(ElemType::F32));
                    ctx.deref_out_bindings
                        .insert(out_bname.clone(), (ob, idx_s));
                    let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                    ctx.loop_writeback = saved_writeback;
                    ctx.restore_scope(snap);
                    let inner = inner_res?;
                    writeln!(s, "{pad}{{").unwrap();
                    if let Some(ch) = &ch_opt {
                        writeln!(s, "{pad}    let {ch}: u64 = {ch_idx}u64").unwrap();
                    }
                    writeln!(s, "{pad}    let {in_bname}: f32 = {dry_s}").unwrap();
                    s.push_str(&inner);
                    writeln!(s, "{pad}}}").unwrap();
                }
                return Ok(s);
            }
        }
    }

    // Pattern 0b: `for (ch, (inp, out)) in input.into_iter().zip(output).enumerate() { ... }`
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(ch_pat) = &elems[0]
        && let Pat::Tuple(PatTuple {
            elems: pair_elems, ..
        }) = &elems[1]
        && pair_elems.len() == 2
        && let (Pat::Ident(in_pat), Pat::Ident(out_pat)) = (&pair_elems[0], &pair_elems[1])
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_zip) = &*mc_enum.receiver
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_into) = &*mc_zip.receiver
        && matches!(mc_into.method.to_string().as_str(), "into_iter" | "iter")
        && let Some(in_pname) = expr_ident_name(&mc_into.receiver)
        && let Some(out_pname) = expr_ident_name(&mc_zip.args[0])
        && !ctx.shadowed_planar_args.contains(&in_pname)
        && !ctx.shadowed_planar_args.contains(&out_pname)
        && let Some(in_slot) = ctx.port_plan.find_input_by_param(&in_pname).cloned()
        && let Some(out_slot) = ctx.port_plan.find_output_by_param(&out_pname).cloned()
        && in_slot.chan_count == out_slot.chan_count
    {
        let ch_name = ch_pat.ident.to_string();
        let in_bname = in_pat.ident.to_string();
        let out_bname = out_pat.ident.to_string();
        reject_reserved_ident(&ch_name, ctx, "zip channel index")?;
        reject_reserved_ident(&in_bname, ctx, "zip input buffer")?;
        reject_reserved_ident(&out_bname, ctx, "zip output buffer")?;
        let mut s = String::new();
        for ch in 0..in_slot.chan_count {
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.take();
            ctx.record_local_rebind(&ch_name);
            ctx.record_local_rebind(&in_bname);
            ctx.record_local_rebind(&out_bname);
            ctx.var_types
                .insert(ch_name.clone(), ValueType::Elem(ElemType::U64));
            ctx.input_buf_bindings
                .insert(in_bname.clone(), in_slot.blood_ptrs[ch].clone());
            ctx.output_buf_bindings
                .insert(out_bname.clone(), out_slot.blood_ptrs[ch].clone());
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            writeln!(s, "{pad}{{").unwrap();
            writeln!(s, "{pad}    let {ch_name}: u64 = {ch}u64").unwrap();
            s.push_str(&inner);
            writeln!(s, "{pad}}}").unwrap();
        }
        return Ok(s);
    }

    // Pattern 0c: `for (a, b) in arr_a.iter().zip(&mut arr_b) { ... }` (fixed-array zip with writeback)
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(a_pat), Pat::Ident(b_pat)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_iter) = &*mc_zip.receiver
        && matches!(mc_iter.method.to_string().as_str(), "iter" | "into_iter")
        && let Some(ValueType::Array(elem_a, len_a)) = infer_expr_type(&mc_iter.receiver, ctx)
        && let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: rhs_inner,
            ..
        }) = &mc_zip.args[0]
        && let Some(ValueType::Array(elem_b, len_b)) = infer_expr_type(rhs_inner, ctx)
    {
        let aname = a_pat.ident.to_string();
        let bname = b_pat.ident.to_string();
        reject_reserved_ident(&aname, ctx, "zip elem")?;
        reject_reserved_ident(&bname, ctx, "zip mut elem")?;
        let n = len_a.min(len_b);
        let arr_a = lower_expr(&mc_iter.receiver, ctx, None)?;
        let arr_b = lower_expr(rhs_inner, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx
            .loop_writeback
            .replace((format!("{arr_b}[__zcur_{lid}]"), bname.clone()));
        ctx.record_local_rebind(&aname);
        ctx.record_local_rebind(&bname);
        ctx.var_types.insert(aname.clone(), ValueType::Elem(elem_a));
        ctx.var_types.insert(bname.clone(), ValueType::Elem(elem_b));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(format!(
            "{pad}let __zi_{lid}: u64 = 0u64\n\
             {pad}while __zi_{lid} < {n}u64 {{\n\
             {pad}    let __zcur_{lid}: u64 = __zi_{lid}\n\
             {pad}    __zi_{lid} += 1u64\n\
             {pad}    let {aname}: {} = {arr_a}[__zcur_{lid}]\n\
             {pad}    let {bname}: {} = {arr_b}[__zcur_{lid}]\n\
             {inner}\
             {pad}    {arr_b}[__zcur_{lid}] = {bname}\n\
             {pad}}}\n",
            elem_a.blood_name(&ctx.helpers),
            elem_b.blood_name(&ctx.helpers),
        ));
    }

    // Pattern 0d: `for sample in output.iter_mut() { ... }` on 1D planar output buffer
    if ctx.current_fn_is_process_planar
        && let Pat::Ident(s_pat) = &*fl.pat
        && let Expr::MethodCall(mc_im) = &*fl.expr
        && mc_im.method == "iter_mut"
        && mc_im.args.is_empty()
        && let Some(out_buf) = map_output_buf(&mc_im.receiver, ctx)
    {
        let sname = s_pat.ident.to_string();
        reject_reserved_ident(&sname, ctx, "output iter_mut elem")?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&sname);
        ctx.var_types
            .insert(sname.clone(), ValueType::Elem(ElemType::F32));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(format!(
            "{pad}let __oi_{lid}: u64 = 0u64\n\
             {pad}while __oi_{lid} < frames {{\n\
             {pad}    let {sname}: f32 = {out_buf}.read_at(__oi_{lid})\n\
             {inner}\
             {pad}    {out_buf}.write_at(__oi_{lid}, {sname})\n\
             {pad}    __oi_{lid} += 1u64\n\
             {pad}}}\n"
        ));
    }

    // Pattern 0e: `for (out, &inp) in output.iter_mut().zip(input) { ... }` on 1D planar buffers
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(out_pat) = &elems[0]
        && let Some(in_pat) = match &elems[1] {
            Pat::Ident(pi) => Some(pi),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi),
                _ => None,
            },
            _ => None,
        }
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_im) = &*mc_zip.receiver
        && mc_im.method == "iter_mut"
        && mc_im.args.is_empty()
        && let Some(out_buf) = map_output_buf(&mc_im.receiver, ctx)
        && let Some(in_buf) =
            map_input_buf(&mc_zip.args[0], ctx).or_else(|| map_output_buf(&mc_zip.args[0], ctx))
    {
        let oname = out_pat.ident.to_string();
        let iname = in_pat.ident.to_string();
        reject_reserved_ident(&oname, ctx, "zip output sample")?;
        reject_reserved_ident(&iname, ctx, "zip input sample")?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&oname);
        ctx.record_local_rebind(&iname);
        ctx.var_types
            .insert(oname.clone(), ValueType::Elem(ElemType::F32));
        ctx.var_types
            .insert(iname.clone(), ValueType::Elem(ElemType::F32));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(format!(
            "{pad}let __oi_{lid}: u64 = 0u64\n\
             {pad}while __oi_{lid} < frames {{\n\
             {pad}    let {oname}: f32 = {out_buf}.read_at(__oi_{lid})\n\
             {pad}    let {iname}: f32 = {in_buf}.read_at(__oi_{lid})\n\
             {inner}\
             {pad}    {out_buf}.write_at(__oi_{lid}, {oname})\n\
             {pad}    __oi_{lid} += 1u64\n\
             {pad}}}\n"
        ));
    }

    // Pattern 0f: `for (channel, output) in [&mut *out_l, &mut *out_r].into_iter().enumerate() { ... }`
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(ch_pat), Pat::Ident(out_pat)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_into) = &*mc_enum.receiver
        && matches!(mc_into.method.to_string().as_str(), "into_iter" | "iter")
        && let Expr::Array(arr) = &*mc_into.receiver
        && arr.elems.len() == 2
    {
        let resolve_out = |el: &Expr| -> Option<String> {
            let inner = match el {
                Expr::Reference(r) => match &*r.expr {
                    Expr::Unary(ExprUnary {
                        op: UnOp::Deref(_),
                        expr: d,
                        ..
                    }) => &**d,
                    other => other,
                },
                other => other,
            };
            map_output_buf(inner, ctx)
        };
        if let (Some(p0), Some(p1)) = (resolve_out(&arr.elems[0]), resolve_out(&arr.elems[1])) {
            let ch_name = ch_pat.ident.to_string();
            let out_bname = out_pat.ident.to_string();
            reject_reserved_ident(&ch_name, ctx, "stereo out enum index")?;
            reject_reserved_ident(&out_bname, ctx, "stereo out enum buffer")?;
            let mut s = String::new();
            for (ch, ptr) in [(0usize, p0), (1usize, p1)] {
                let snap = ctx.snapshot_scope();
                let saved_writeback = ctx.loop_writeback.take();
                ctx.record_local_rebind(&ch_name);
                ctx.record_local_rebind(&out_bname);
                ctx.var_types
                    .insert(ch_name.clone(), ValueType::Elem(ElemType::U64));
                ctx.output_buf_bindings.insert(out_bname.clone(), ptr);
                let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.loop_writeback = saved_writeback;
                ctx.restore_scope(snap);
                let inner = inner_res?;
                writeln!(s, "{pad}{{").unwrap();
                writeln!(s, "{pad}    let {ch_name}: u64 = {ch}u64").unwrap();
                s.push_str(&inner);
                writeln!(s, "{pad}}}").unwrap();
            }
            return Ok(s);
        }
    }

    // Pattern 0g: `for id in [0, 1, 3, 4] { ... }` over a fixed-size array literal
    if let Pat::Ident(PatIdent { ident, .. }) = &*fl.pat
        && let Expr::Array(arr) = &*fl.expr
        && !arr.elems.is_empty()
        && let Some(ValueType::Array(elem_ty, n)) = infer_expr_type(&fl.expr, ctx)
    {
        let vname = ident.to_string();
        reject_reserved_ident(&vname, ctx, "array literal loop variable")?;
        let arr_s = lower_expr(&fl.expr, ctx, Some(ValueType::Array(elem_ty, n)))?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&vname);
        ctx.var_types
            .insert(vname.clone(), ValueType::Elem(elem_ty));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(format!(
            "{pad}let __al_{lid}: [{}; {n}] = {arr_s}\n\
             {pad}let __ai_{lid}: u64 = 0u64\n\
             {pad}while __ai_{lid} < {n}u64 {{\n\
             {pad}    let {vname}: {} = __al_{lid}[__ai_{lid}]\n\
             {pad}    __ai_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n",
            elem_ty.blood_name(&ctx.helpers),
            elem_ty.blood_name(&ctx.helpers),
        ));
    }

    // Pattern 1a: `for (b, &(bl, br)) in arr.iter().enumerate()` over `ArrayTuple2`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(id_pat) = &elems[0]
        && let Some((pa, pb)) = match &elems[1] {
            Pat::Tuple(PatTuple { elems: te, .. }) if te.len() == 2 => match (&te[0], &te[1]) {
                (Pat::Ident(a), Pat::Ident(b)) => Some((a, b)),
                _ => None,
            },
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Tuple(PatTuple { elems: te, .. }) if te.len() == 2 => match (&te[0], &te[1]) {
                    (Pat::Ident(a), Pat::Ident(b)) => Some((a, b)),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        }
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_into) = &*mc_enum.receiver
        && matches!(mc_into.method.to_string().as_str(), "into_iter" | "iter")
        && let Some(ValueType::ArrayTuple2(ea, eb, arr_len)) =
            infer_expr_type(&mc_into.receiver, ctx)
    {
        let arr_expr = lower_expr(&mc_into.receiver, ctx, None)?;
        let id_name = id_pat.ident.to_string();
        let a_name = pa.ident.to_string();
        let b_name = pb.ident.to_string();
        reject_reserved_ident(&id_name, ctx, "enumerate index")?;
        reject_reserved_ident(&a_name, ctx, "enumerate tuple elem")?;
        reject_reserved_ident(&b_name, ctx, "enumerate tuple elem")?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&id_name);
        ctx.record_local_rebind(&a_name);
        ctx.record_local_rebind(&b_name);
        ctx.var_types
            .insert(id_name.clone(), ValueType::Elem(ElemType::U64));
        ctx.var_types.insert(a_name.clone(), ValueType::Elem(ea));
        ctx.var_types.insert(b_name.clone(), ValueType::Elem(eb));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(format!(
            "{pad}let __enum_arr_{lid} = {arr_expr}\n\
             {pad}let __idx_{lid}: u64 = 0u64\n\
             {pad}while __idx_{lid} < {arr_len}u64 {{\n\
             {pad}    let {id_name}: u64 = __idx_{lid}\n\
             {pad}    let __et_{lid} = __enum_arr_{lid}[__idx_{lid}]\n\
             {pad}    let {a_name}: {} = __et_{lid}.0\n\
             {pad}    let {b_name}: {} = __et_{lid}.1\n\
             {pad}    __idx_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n",
            ea.blood_name(&ctx.helpers),
            eb.blood_name(&ctx.helpers),
        ));
    }

    // Pattern 1b: `for (idx, row) in arr2d.iter().enumerate()` / `iter_mut().enumerate()` over `Array2D`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(id_pat), Pat::Ident(val_pat)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_into) = &*mc_enum.receiver
        && matches!(
            mc_into.method.to_string().as_str(),
            "into_iter" | "iter" | "iter_mut"
        )
        && let Some(ValueType::Array2D(elem_ty, inner_m, arr_len)) =
            infer_expr_type(&mc_into.receiver, ctx)
    {
        let is_mut_iter = mc_into.method == "iter_mut";
        let arr_expr = lower_expr(&mc_into.receiver, ctx, None)?;
        let id_name = id_pat.ident.to_string();
        let val_name = val_pat.ident.to_string();
        reject_reserved_ident(&id_name, ctx, "enumerate index")?;
        reject_reserved_ident(&val_name, ctx, "enumerate row")?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&id_name);
        ctx.record_local_rebind(&val_name);
        ctx.var_types
            .insert(id_name.clone(), ValueType::Elem(ElemType::U64));
        ctx.var_types
            .insert(val_name.clone(), ValueType::Array(elem_ty, inner_m));
        if is_mut_iter {
            ctx.mut_ref_aliases.insert(
                val_name.clone(),
                (
                    ValueType::Array(elem_ty, inner_m),
                    format!("{arr_expr}[__cur_{lid}]"),
                ),
            );
        }
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        if is_mut_iter {
            return Ok(format!(
                "{pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {arr_len}u64 {{\n\
                 {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {pad}    let {id_name}: u64 = __cur_{lid}\n\
                 {inner}\
                 {pad}}}\n"
            ));
        }
        return Ok(format!(
            "{pad}let __enum_arr_{lid} = {arr_expr}\n\
             {pad}let __idx_{lid}: u64 = 0u64\n\
             {pad}while __idx_{lid} < {arr_len}u64 {{\n\
             {pad}    let {id_name}: u64 = __idx_{lid}\n\
             {pad}    let {val_name}: [{}; {inner_m}] = __enum_arr_{lid}[__idx_{lid}]\n\
             {pad}    __idx_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n",
            elem_ty.blood_name(&ctx.helpers)
        ));
    }

    // Pattern 1: `for (id, value) in arr.into_iter().enumerate()` / `iter().enumerate()` / `iter_mut().enumerate()`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(id_pat) = &elems[0]
        && let Some(val_pat) = match &elems[1] {
            Pat::Ident(pi) => Some(pi),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi),
                _ => None,
            },
            _ => None,
        }
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_into) = &*mc_enum.receiver
        && matches!(
            mc_into.method.to_string().as_str(),
            "into_iter" | "iter" | "iter_mut"
        )
        && let Some(ValueType::Array(elem_ty, arr_len)) = infer_expr_type(&mc_into.receiver, ctx)
    {
        let is_mut_iter = mc_into.method == "iter_mut";
        let arr_expr = lower_expr(&mc_into.receiver, ctx, None)?;
        let id_name = id_pat.ident.to_string();
        let val_name = val_pat.ident.to_string();
        reject_reserved_ident(&id_name, ctx, "enumerate index")?;
        reject_reserved_ident(&val_name, ctx, "enumerate value")?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&id_name);
        ctx.record_local_rebind(&val_name);
        ctx.var_types
            .insert(id_name.clone(), ValueType::Elem(ElemType::U64));
        ctx.var_types
            .insert(val_name.clone(), ValueType::Elem(elem_ty));
        let saved_writeback = if is_mut_iter {
            ctx.loop_writeback
                .replace((format!("{arr_expr}[__cur_{lid}]"), val_name.clone()))
        } else {
            ctx.loop_writeback.take()
        };
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        if is_mut_iter {
            return Ok(format!(
                "{pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {arr_len}u64 {{\n\
                 {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {pad}    let {id_name}: u64 = __cur_{lid}\n\
                 {pad}    let {val_name}: {} = {arr_expr}[__cur_{lid}]\n\
                 {inner}\
                 {pad}    {arr_expr}[__cur_{lid}] = {val_name}\n\
                 {pad}}}\n",
                elem_ty.blood_name(&ctx.helpers)
            ));
        }
        return Ok(format!(
            "{pad}let __enum_arr_{lid} = {arr_expr}\n\
             {pad}let __idx_{lid}: u64 = 0u64\n\
             {pad}while __idx_{lid} < {arr_len}u64 {{\n\
             {pad}    let {id_name}: u64 = __idx_{lid}\n\
             {pad}    let {val_name}: {} = __enum_arr_{lid}[__idx_{lid}]\n\
             {pad}    __idx_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n",
            elem_ty.blood_name(&ctx.helpers)
        ));
    }

    // Pattern 2b: `for (item, &c) in self.a.iter_mut().zip(&COEFF_A) { ... }` (general mutable-alias zip over any fixed arrays)
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(cur_pat) = &elems[0]
        && let Some(tgt_pat) = match &elems[1] {
            Pat::Ident(pi) => Some(pi),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi),
                _ => None,
            },
            _ => None,
        }
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_im) = &*mc_zip.receiver
        && mc_im.method == "iter_mut"
        && let Some(ValueType::Array(lhs_elem, lhs_len)) = infer_expr_type(&mc_im.receiver, ctx)
        && lhs_elem != ElemType::F32
        && let Some(ValueType::Array(rhs_elem, rhs_len)) = infer_expr_type(
            match &mc_zip.args[0] {
                Expr::Reference(r) => &r.expr,
                other => other,
            },
            ctx,
        )
    {
        let zip_len = lhs_len.min(rhs_len);
        let lhs_arr = lower_expr(&mc_im.receiver, ctx, None)?;
        let rhs_inner = match &mc_zip.args[0] {
            Expr::Reference(r) => &r.expr,
            other => other,
        };
        let rhs_arr = lower_expr(rhs_inner, ctx, None)?;
        let cur_name = cur_pat.ident.to_string();
        let tgt_name = tgt_pat.ident.to_string();
        reject_reserved_ident(&cur_name, ctx, "zip lhs")?;
        reject_reserved_ident(&tgt_name, ctx, "zip rhs")?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&cur_name);
        ctx.record_local_rebind(&tgt_name);
        ctx.var_types
            .insert(cur_name.clone(), ValueType::Elem(lhs_elem));
        ctx.var_types
            .insert(tgt_name.clone(), ValueType::Elem(rhs_elem));
        ctx.mut_ref_aliases.insert(
            cur_name.clone(),
            (ValueType::Elem(lhs_elem), format!("{lhs_arr}[__zc_{lid}]")),
        );
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(format!(
            "{pad}let __zi_{lid}: u64 = 0u64\n\
             {pad}while __zi_{lid} < {zip_len}u64 {{\n\
             {pad}    let __zc_{lid}: u64 = __zi_{lid}\n\
             {pad}    __zi_{lid} += 1u64\n\
             {pad}    let {tgt_name}: {} = {rhs_arr}[__zc_{lid}]\n\
             {inner}\
             {pad}}}\n",
            rhs_elem.blood_name(&ctx.helpers)
        ));
    }

    // Pattern 2c: `for b in self.a.iter().chain(&self.b).chain(&self.c)... { ... }`
    if let Pat::Ident(PatIdent { ident, .. }) = &*fl.pat
        && let Expr::MethodCall(mc_top) = &*fl.expr
        && mc_top.method == "chain"
    {
        let mut chain_exprs: Vec<&Expr> = Vec::new();
        let mut cur: &Expr = &fl.expr;
        let mut ok = true;
        while let Expr::MethodCall(mc) = cur {
            if mc.method == "chain" && mc.args.len() == 1 {
                let arg = match &mc.args[0] {
                    Expr::Reference(r) => &r.expr,
                    other => other,
                };
                chain_exprs.push(arg);
                cur = &mc.receiver;
            } else if matches!(mc.method.to_string().as_str(), "iter" | "into_iter")
                && mc.args.is_empty()
            {
                chain_exprs.push(&mc.receiver);
                break;
            } else {
                ok = false;
                break;
            }
        }
        if ok && chain_exprs.len() >= 2 {
            chain_exprs.reverse();
            let mut typed_arrays: Vec<(String, ElemType, usize)> = Vec::new();
            let mut common_elem: Option<ElemType> = None;
            for ce in &chain_exprs {
                if let Some(ValueType::Array(el, n)) = infer_expr_type(ce, ctx) {
                    if common_elem.is_none() || common_elem == Some(el) {
                        common_elem = Some(el);
                        typed_arrays.push((lower_expr(ce, ctx, None)?, el, n));
                    } else {
                        ok = false;
                        break;
                    }
                } else {
                    ok = false;
                    break;
                }
            }
            if ok && let Some(elem_ty) = common_elem {
                let vname = ident.to_string();
                reject_reserved_ident(&vname, ctx, "chained array loop variable")?;
                let mut out = String::new();
                for (arr_s, _, arr_len) in typed_arrays {
                    let lid = ctx.alloc_loop_id();
                    let snap = ctx.snapshot_scope();
                    let saved_writeback = ctx.loop_writeback.take();
                    ctx.record_local_rebind(&vname);
                    ctx.var_types
                        .insert(vname.clone(), ValueType::Elem(elem_ty));
                    let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                    ctx.loop_writeback = saved_writeback;
                    ctx.restore_scope(snap);
                    let inner = inner_res?;
                    write!(
                        out,
                        "{pad}let __ci_{lid}: u64 = 0u64\n\
                         {pad}while __ci_{lid} < {arr_len}u64 {{\n\
                         {pad}    let {vname}: {} = {arr_s}[__ci_{lid}]\n\
                         {pad}    __ci_{lid} += 1u64\n\
                         {inner}\
                         {pad}}}\n",
                        elem_ty.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
                return Ok(out);
            }
        }
    }

    // Pattern 2: `for (current, target) in self.current.iter_mut().zip(rhs_arr) { ... }`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(cur_pat), Pat::Ident(tgt_pat)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_im) = &*mc_zip.receiver
        && mc_im.method == "iter_mut"
        && let Some(ValueType::Array(ElemType::F32, lhs_len)) =
            infer_expr_type(&mc_im.receiver, ctx)
        && let Some(ValueType::Array(rhs_elem, rhs_len)) = infer_expr_type(&mc_zip.args[0], ctx)
    {
        let zip_len = lhs_len.min(rhs_len);
        let lhs_arr = lower_expr(&mc_im.receiver, ctx, None)?;
        let rhs_arr = lower_expr(&mc_zip.args[0], ctx, None)?;
        let cur_name = cur_pat.ident.to_string();
        let tgt_name = tgt_pat.ident.to_string();
        reject_reserved_ident(&cur_name, ctx, "zip lhs")?;
        reject_reserved_ident(&tgt_name, ctx, "zip rhs")?;
        let lid = ctx.alloc_loop_id();

        let saved_vars = ctx.var_types.clone();
        let saved_closures = ctx.local_closures.clone();
        let saved_in_bufs = ctx.input_buf_bindings.clone();
        let saved_out_bufs = ctx.output_buf_bindings.clone();
        let saved_deref_outs = ctx.deref_out_bindings.clone();
        let saved_shadowed = ctx.shadowed_planar_args.clone();
        let saved_key_active = ctx.key_planar_active;
        let saved_epochs = ctx.binding_epochs.clone();
        ctx.record_local_rebind(&cur_name);
        ctx.record_local_rebind(&tgt_name);
        ctx.var_types
            .insert(cur_name.clone(), ValueType::Elem(ElemType::F32));
        ctx.var_types
            .insert(tgt_name.clone(), ValueType::Elem(rhs_elem));

        let zip_res: Result<Option<String>, LowerError> = (|| {
            // Inspect single-statement body strictly: ONLY `*cur += ...` or `glide(cur, tgt, coeff, snap)`.
            if fl.body.stmts.len() == 1
                && let Stmt::Expr(body_expr, _) = &fl.body.stmts[0]
            {
                if rhs_elem == ElemType::F32
                    && let Expr::Call(ExprCall { func, args, .. }) = body_expr
                    && expr_ident_name(func).as_deref() == Some("glide")
                    && args.len() == 4
                    && expr_ident_name(&args[0]).as_deref() == Some(cur_name.as_str())
                    && expr_ident_name(&args[1]).as_deref() == Some(tgt_name.as_str())
                {
                    let coeff = lower_expr(&args[2], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    let snap = lower_expr(&args[3], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    return Ok(Some(format!(
                        "{pad}let __zi_{lid}: u64 = 0u64\n\
                         {pad}while __zi_{lid} < {zip_len}u64 {{\n\
                         {pad}    {lhs_arr}[__zi_{lid}] = glide_step({lhs_arr}[__zi_{lid}], {rhs_arr}[__zi_{lid}], {coeff}, {snap})\n\
                         {pad}    __zi_{lid} += 1u64\n\
                         {pad}}}\n"
                    )));
                }
                if let Expr::Binary(ExprBinary {
                    left,
                    op: BinOp::AddAssign(_),
                    right,
                    ..
                }) = body_expr
                    && is_deref_of_ident(left, &cur_name)
                {
                    let rhs_e = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    let rhs_ty_s = rhs_elem.blood_name(&ctx.helpers);
                    return Ok(Some(format!(
                        "{pad}let __zi_{lid}: u64 = 0u64\n\
                         {pad}while __zi_{lid} < {zip_len}u64 {{\n\
                         {pad}    let {cur_name}: f32 = {lhs_arr}[__zi_{lid}]\n\
                         {pad}    let {tgt_name}: {rhs_ty_s} = {rhs_arr}[__zi_{lid}]\n\
                         {pad}    {lhs_arr}[__zi_{lid}] = {cur_name} + ({rhs_e})\n\
                         {pad}    __zi_{lid} += 1u64\n\
                         {pad}}}\n"
                    )));
                }
            }
            Ok(None)
        })();

        ctx.var_types = saved_vars;
        ctx.local_closures = saved_closures;
        ctx.input_buf_bindings = saved_in_bufs;
        ctx.output_buf_bindings = saved_out_bufs;
        ctx.deref_out_bindings = saved_deref_outs;
        ctx.shadowed_planar_args = saved_shadowed;
        ctx.key_planar_active = saved_key_active;
        ctx.binding_epochs = saved_epochs;

        if let Some(code) = zip_res? {
            return Ok(code);
        }
        return Err(LowerError::UnsupportedConstruct(
            "unsupported `.iter_mut().zip()` loop body".into(),
        ));
    }

    // Pattern 3: `for <var> in &mut self.lines { <var>.seal(<clock>); }`
    //         or `for <var> in &mut self.grains { ... }` (same-file Copy helper struct array with writeback)
    //         or `for <var> in self.a.iter_mut().chain(self.b.iter_mut()) { <var>.seal(<clock>); }`
    if let Pat::Ident(PatIdent { ident, .. }) = &*fl.pat {
        let loop_var = ident.to_string();
        if let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: inner,
            ..
        }) = &*fl.expr
            && let Some(ValueType::Array(elem_ty, n)) = infer_expr_type(inner, ctx)
            && !matches!(elem_ty, ElemType::Ring)
        {
            reject_reserved_ident(&loop_var, ctx, "mut-iter loop variable")?;
            let arr = lower_expr(inner, ctx, None)?;
            let ety_name = elem_ty.blood_name(&ctx.helpers);
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx
                .loop_writeback
                .replace((format!("{arr}[__cur_{lid}]"), loop_var.clone()));

            ctx.record_local_rebind(&loop_var);
            ctx.var_types
                .insert(loop_var.clone(), ValueType::Elem(elem_ty));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);

            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner_body = inner_res?;
            return Ok(format!(
                "{pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {n}u64 {{\n\
                 {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {pad}    let {loop_var}: {ety_name} = {arr}[__cur_{lid}]\n\
                 {inner_body}\
                 {pad}    {arr}[__cur_{lid}] = {loop_var}\n\
                 {pad}}}\n"
            ));
        }
        // `for value in arr3d.as_flattened_mut().as_flattened_mut() { ... }`
        if let Expr::MethodCall(mc_outer) = &*fl.expr
            && mc_outer.method == "as_flattened_mut"
            && mc_outer.args.is_empty()
            && let Expr::MethodCall(mc_inner) = &*mc_outer.receiver
            && mc_inner.method == "as_flattened_mut"
            && mc_inner.args.is_empty()
            && let Some(ValueType::Array3D(elem_ty, k, m, n)) =
                infer_expr_type(&mc_inner.receiver, ctx)
        {
            reject_reserved_ident(&loop_var, ctx, "flattened loop variable")?;
            let arr = lower_expr(&mc_inner.receiver, ctx, None)?;
            let ety_name = elem_ty.blood_name(&ctx.helpers);
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.replace((
                format!("{arr}[__fi0_{lid}][__fi1_{lid}][__fi2_{lid}]"),
                loop_var.clone(),
            ));
            ctx.record_local_rebind(&loop_var);
            ctx.var_types
                .insert(loop_var.clone(), ValueType::Elem(elem_ty));
            let inner_res = lower_block(&fl.body, ctx, indent + 3, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner_body = inner_res?;
            return Ok(format!(
                "{pad}let __fi0_{lid}: u64 = 0u64\n\
                 {pad}while __fi0_{lid} < {n}u64 {{\n\
                 {pad}    let __fi1_{lid}: u64 = 0u64\n\
                 {pad}    while __fi1_{lid} < {m}u64 {{\n\
                 {pad}        let __fi2_{lid}: u64 = 0u64\n\
                 {pad}        while __fi2_{lid} < {k}u64 {{\n\
                 {pad}            let {loop_var}: {ety_name} = {arr}[__fi0_{lid}][__fi1_{lid}][__fi2_{lid}]\n\
                 {inner_body}\
                 {pad}            {arr}[__fi0_{lid}][__fi1_{lid}][__fi2_{lid}] = {loop_var}\n\
                 {pad}            __fi2_{lid} += 1u64\n\
                 {pad}        }}\n\
                 {pad}        __fi1_{lid} += 1u64\n\
                 {pad}    }}\n\
                 {pad}    __fi0_{lid} += 1u64\n\
                 {pad}}}\n"
            ));
        }
        if let Expr::Reference(ExprReference { expr: inner, .. }) = &*fl.expr
            && let Some(ValueType::Array(ElemType::Ring, n)) = infer_expr_type(inner, ctx)
        {
            let Some(clock_expr) = match_ring_seal_body(&fl.body, &loop_var) else {
                return Err(LowerError::UnsupportedConstruct(
                    "unsupported Ring `for` loop body (only `<line>.seal(<clock>)` is lowered)"
                        .into(),
                ));
            };
            let arr = lower_expr(inner, ctx, None)?;
            let clock_s = lower_expr(clock_expr, ctx, None)?;
            let mut s = String::new();
            for i in 0..n {
                writeln!(s, "{pad}ring_seal({arr}[{i}u64], {clock_s})").unwrap();
            }
            return Ok(s);
        }
        if let Expr::MethodCall(mc_chain) = &*fl.expr
            && mc_chain.method == "chain"
            && mc_chain.args.len() == 1
            && let Expr::MethodCall(a_im) = &*mc_chain.receiver
            && a_im.method == "iter_mut"
            && let Expr::MethodCall(b_im) = &mc_chain.args[0]
            && b_im.method == "iter_mut"
            && let Some(ValueType::Array(ElemType::Ring, na)) = infer_expr_type(&a_im.receiver, ctx)
            && let Some(ValueType::Array(ElemType::Ring, nb)) = infer_expr_type(&b_im.receiver, ctx)
        {
            let Some(clock_expr) = match_ring_seal_body(&fl.body, &loop_var) else {
                return Err(LowerError::UnsupportedConstruct(
                    "unsupported chained Ring `for` loop body (only `<line>.seal(<clock>)` is lowered)".into(),
                ));
            };
            let arr_a = lower_expr(&a_im.receiver, ctx, None)?;
            let arr_b = lower_expr(&b_im.receiver, ctx, None)?;
            let clock_s = lower_expr(clock_expr, ctx, None)?;
            let mut s = String::new();
            for i in 0..na {
                writeln!(s, "{pad}ring_seal({arr_a}[{i}u64], {clock_s})").unwrap();
            }
            for i in 0..nb {
                writeln!(s, "{pad}ring_seal({arr_b}[{i}u64], {clock_s})").unwrap();
            }
            return Ok(s);
        }
    }

    // Pattern 4: `for (ch, inp, dst) in [(0, in_l[frame], &mut out_l[frame]), (1, in_r[frame], &mut out_r[frame])] { ... }`
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 3
        && let (Pat::Ident(ch_pat), Pat::Ident(in_pat), Pat::Ident(dst_pat)) =
            (&elems[0], &elems[1], &elems[2])
        && let Expr::Array(arr) = &*fl.expr
        && arr.elems.len() == 2
        && let (Expr::Tuple(t0), Expr::Tuple(t1)) = (&arr.elems[0], &arr.elems[1])
        && t0.elems.len() == 3
        && t1.elems.len() == 3
        && eval_const_usize(&t0.elems[0], &ctx.int_consts) == Some(0)
        && eval_const_usize(&t1.elems[0], &ctx.int_consts) == Some(1)
        && let Expr::Index(in0_idx) = &t0.elems[1]
        && let Expr::Index(in1_idx) = &t1.elems[1]
        && let (Some(in0_buf), Some(in1_buf)) = (
            map_input_buf(&in0_idx.expr, ctx),
            map_input_buf(&in1_idx.expr, ctx),
        )
        && let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: out0_e,
            ..
        }) = &t0.elems[2]
        && let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: out1_e,
            ..
        }) = &t1.elems[2]
        && let Expr::Index(out0_idx) = &**out0_e
        && let Expr::Index(out1_idx) = &**out1_e
        && let (Some(out0_buf), Some(out1_buf)) = (
            map_output_buf(&out0_idx.expr, ctx),
            map_output_buf(&out1_idx.expr, ctx),
        )
    {
        let ch_name = ch_pat.ident.to_string();
        let in_name = in_pat.ident.to_string();
        let dst_name = dst_pat.ident.to_string();
        reject_reserved_ident(&ch_name, ctx, "stereo loop channel")?;
        reject_reserved_ident(&in_name, ctx, "stereo loop input")?;
        reject_reserved_ident(&dst_name, ctx, "stereo loop output")?;
        let in0_i = lower_expr(&in0_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let in1_i = lower_expr(&in1_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let out0_i = lower_expr(&out0_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let out1_i = lower_expr(&out1_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let lid = ctx.alloc_loop_id();
        let mut s = String::new();
        for (ch_val, in_buf, in_i, out_buf, out_i) in [
            (0usize, in0_buf, in0_i, out0_buf, out0_i),
            (1usize, in1_buf, in1_i, out1_buf, out1_i),
        ] {
            let saved_vars = ctx.var_types.clone();
            let saved_closures = ctx.local_closures.clone();
            let saved_in_bufs = ctx.input_buf_bindings.clone();
            let saved_out_bufs = ctx.output_buf_bindings.clone();
            let saved_deref_outs = ctx.deref_out_bindings.clone();
            let saved_shadowed = ctx.shadowed_planar_args.clone();
            let saved_key_active = ctx.key_planar_active;
            let saved_epochs = ctx.binding_epochs.clone();

            ctx.record_local_rebind(&ch_name);
            ctx.record_local_rebind(&in_name);
            ctx.record_local_rebind(&dst_name);
            ctx.var_types
                .insert(ch_name.clone(), ValueType::Elem(ElemType::U64));
            ctx.var_types
                .insert(in_name.clone(), ValueType::Elem(ElemType::F32));
            let oidx_var = format!("__st_oi_{lid}_{ch_val}");
            ctx.deref_out_bindings
                .insert(dst_name.clone(), (out_buf, oidx_var.clone()));

            let body_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.var_types = saved_vars;
            ctx.local_closures = saved_closures;
            ctx.input_buf_bindings = saved_in_bufs;
            ctx.output_buf_bindings = saved_out_bufs;
            ctx.deref_out_bindings = saved_deref_outs;
            ctx.shadowed_planar_args = saved_shadowed;
            ctx.key_planar_active = saved_key_active;
            ctx.binding_epochs = saved_epochs;
            let body = body_res?;
            writeln!(s, "{pad}{{").unwrap();
            writeln!(s, "{pad}    let {ch_name}: u64 = {ch_val}u64").unwrap();
            writeln!(s, "{pad}    let {in_name}: f32 = {in_buf}.read_at({in_i})").unwrap();
            writeln!(s, "{pad}    let {oidx_var}: u64 = {out_i}").unwrap();
            s.push_str(&body);
            writeln!(s, "{pad}}}").unwrap();
        }
        return Ok(s);
    }

    // Pattern 4b: unrolled 2-tuple array literal `for (ch, s) in [(0usize, l), (1usize, r)] { ... }`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(a_pat), Pat::Ident(b_pat)) = (&elems[0], &elems[1])
        && let Expr::Array(arr) = &*fl.expr
        && !arr.elems.is_empty()
        && arr.elems.len() <= 4
        && arr
            .elems
            .iter()
            .all(|el| matches!(el, Expr::Tuple(t) if t.elems.len() == 2))
    {
        let a_name = a_pat.ident.to_string();
        let b_name = b_pat.ident.to_string();
        reject_reserved_ident(&a_name, ctx, "tuple loop binding")?;
        reject_reserved_ident(&b_name, ctx, "tuple loop binding")?;
        let mut s = String::new();
        for el in &arr.elems {
            let Expr::Tuple(tup) = el else { unreachable!() };
            let ta = infer_expr_type(&tup.elems[0], ctx).unwrap_or(ValueType::Elem(ElemType::U64));
            let tb = infer_expr_type(&tup.elems[1], ctx).unwrap_or(ValueType::Elem(ElemType::F32));
            let ea = lower_expr(&tup.elems[0], ctx, Some(ta))?;
            let eb = lower_expr(&tup.elems[1], ctx, Some(tb))?;
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.take();
            ctx.record_local_rebind(&a_name);
            ctx.record_local_rebind(&b_name);
            ctx.var_types.insert(a_name.clone(), ta);
            ctx.var_types.insert(b_name.clone(), tb);
            let body_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let body = body_res?;
            writeln!(s, "{pad}{{").unwrap();
            writeln!(
                s,
                "{pad}    let {a_name}: {} = {ea}",
                ta.blood_name(&ctx.helpers)
            )
            .unwrap();
            writeln!(
                s,
                "{pad}    let {b_name}: {} = {eb}",
                tb.blood_name(&ctx.helpers)
            )
            .unwrap();
            s.push_str(&body);
            writeln!(s, "{pad}}}").unwrap();
        }
        return Ok(s);
    }

    // Pattern 5: `for var in [c0, c1, ...] { ... }` over a constant integer or float array literal
    if let Pat::Ident(PatIdent { ident, .. }) = &*fl.pat
        && let Expr::Array(arr) = &*fl.expr
        && !arr.elems.is_empty()
    {
        let mut consts = Vec::with_capacity(arr.elems.len());
        let mut all_const_int = true;
        for el in &arr.elems {
            if let Some(v) = eval_const_usize(el, &ctx.int_consts) {
                consts.push(v);
            } else {
                all_const_int = false;
                break;
            }
        }
        if all_const_int {
            let var = ident.to_string();
            reject_reserved_ident(&var, ctx, "loop variable")?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&var);
            ctx.var_types
                .insert(var.clone(), ValueType::Elem(ElemType::U64));
            let saved_writeback = ctx.loop_writeback.take();
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            let n = consts.len();
            let elems_s = consts
                .iter()
                .map(|v| format!("{v}u64"))
                .collect::<Vec<_>>()
                .join(", ");
            return Ok(format!(
                "{pad}let __vals_{lid}: [u64; {n}] = [{elems_s}]\n\
                 {pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {n}u64 {{\n\
                 {pad}    let {var}: u64 = __vals_{lid}[__idx_{lid}]\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {inner}\
                 {pad}}}\n"
            ));
        }

        // Float/scalar array literal: `for q in [0.25_f32, 0.5, 0.75] { ... }`
        let elem_ty = arr
            .elems
            .iter()
            .find_map(|el| infer_expr_type(el, ctx).and_then(ValueType::scalar))
            .unwrap_or(ElemType::F32);
        let mut lowered_elems = Vec::with_capacity(arr.elems.len());
        let mut all_ok = true;
        for el in &arr.elems {
            match lower_expr(el, ctx, Some(ValueType::Elem(elem_ty))) {
                Ok(es) => lowered_elems.push(es),
                Err(_) => {
                    all_ok = false;
                    break;
                }
            }
        }
        if all_ok {
            let var = ident.to_string();
            reject_reserved_ident(&var, ctx, "loop variable")?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&var);
            ctx.var_types.insert(var.clone(), ValueType::Elem(elem_ty));
            let saved_writeback = ctx.loop_writeback.take();
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            let n = lowered_elems.len();
            let ty_s = elem_ty.blood_name(&ctx.helpers);
            return Ok(format!(
                "{pad}let __vals_{lid}: [{ty_s}; {n}] = [{}]\n\
                 {pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {n}u64 {{\n\
                 {pad}    let {var}: {ty_s} = __vals_{lid}[__idx_{lid}]\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {inner}\
                 {pad}}}\n",
                lowered_elems.join(", ")
            ));
        }
    }

    // Pattern 6: `for start in (lo..hi).step_by(step) { ... }`
    if let Expr::MethodCall(mc_step) = &*fl.expr
        && mc_step.method == "step_by"
        && mc_step.args.len() == 1
        && let Expr::Paren(ExprParen { expr: inner, .. }) = &*mc_step.receiver
        && let Expr::Range(ExprRange {
            start: Some(start),
            limits: RangeLimits::HalfOpen(_),
            end: Some(end),
            ..
        }) = &**inner
    {
        let var_opt: Option<String> = match &*fl.pat {
            Pat::Ident(PatIdent { ident, .. }) => Some(ident.to_string()),
            Pat::Wild(_) => None,
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex `for ... step_by` pattern".into(),
                ));
            }
        };
        let start_s = lower_expr(start, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let end_s = if ctx.current_fn_is_process_planar && is_frames_len_init(end, ctx) {
            "frames".to_string()
        } else {
            lower_expr(end, ctx, Some(ValueType::Elem(ElemType::U64)))?
        };
        let step_s = lower_expr(&mc_step.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
        if let Some(var) = &var_opt {
            reject_reserved_ident(var, ctx, "step_by loop variable")?;
        }
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        if let Some(var) = &var_opt {
            ctx.record_local_rebind(var);
            ctx.var_types
                .insert(var.clone(), ValueType::Elem(ElemType::U64));
        }
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        let bind_line = match &var_opt {
            Some(var) => format!("{pad}    let {var}: u64 = __idx_{lid}\n"),
            None => String::new(),
        };
        return Ok(format!(
            "{pad}let __start_{lid}: u64 = {start_s}\n\
             {pad}let __end_{lid}: u64 = {end_s}\n\
             {pad}let __step_{lid}: u64 = {step_s}\n\
             {pad}let __idx_{lid}: u64 = __start_{lid}\n\
             {pad}while __idx_{lid} < __end_{lid} {{\n\
             {bind_line}\
             {pad}    __idx_{lid} += __step_{lid}\n\
             {inner}\
             {pad}}}\n"
        ));
    }

    // Standard `for var in start..end { ... }`, `for _ in start..end { ... }`, and `start..=end`
    let var_opt: Option<String> = match &*fl.pat {
        Pat::Ident(PatIdent { ident, .. }) => Some(ident.to_string()),
        Pat::Wild(_) => None,
        _ => {
            return Err(LowerError::UnsupportedConstruct(
                "complex `for` loop pattern".into(),
            ));
        }
    };
    let Expr::Range(ExprRange {
        start: Some(start),
        limits,
        end: Some(end),
        ..
    }) = &*fl.expr
    else {
        return Err(LowerError::UnsupportedConstruct(
            "non-range `for` loop".into(),
        ));
    };
    let start_s = lower_expr(start, ctx, Some(ValueType::Elem(ElemType::U64)))?;
    let end_s = if ctx.current_fn_is_process_planar && is_frames_len_init(end, ctx) {
        "frames".to_string()
    } else {
        lower_expr(end, ctx, Some(ValueType::Elem(ElemType::U64)))?
    };
    if let Some(var) = &var_opt {
        reject_reserved_ident(var, ctx, "loop variable")?;
    }
    let lid = ctx.alloc_loop_id();
    let saved_vars = ctx.var_types.clone();
    let saved_closures = ctx.local_closures.clone();
    let saved_in_bufs = ctx.input_buf_bindings.clone();
    let saved_out_bufs = ctx.output_buf_bindings.clone();
    let saved_shadowed_args = ctx.shadowed_planar_args.clone();
    let saved_key_active = ctx.key_planar_active;
    let saved_epochs = ctx.binding_epochs.clone();
    let saved_writeback = ctx.loop_writeback.take();
    if let Some(var) = &var_opt {
        ctx.record_local_rebind(var);
        ctx.var_types
            .insert(var.clone(), ValueType::Elem(ElemType::U64));
    }
    let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
    ctx.loop_writeback = saved_writeback;
    ctx.var_types = saved_vars;
    ctx.local_closures = saved_closures;
    ctx.input_buf_bindings = saved_in_bufs;
    ctx.output_buf_bindings = saved_out_bufs;
    ctx.shadowed_planar_args = saved_shadowed_args;
    ctx.key_planar_active = saved_key_active;
    ctx.binding_epochs = saved_epochs;
    let inner = inner_res?;
    let bind_line = match &var_opt {
        Some(var) => format!("{pad}    let {var}: u64 = __idx_{lid}\n"),
        None => String::new(),
    };
    // Evaluate `start` BEFORE `end` in the ENCLOSING environment into collision-free
    // temporaries (`__start_<id>`, `__end_<id>`), advance a private counter `__idx_<id>`
    // BEFORE running the body (so body-local shadowing of `{var}` cannot corrupt it),
    // and scope `{var}` strictly to the loop body.
    match limits {
        RangeLimits::HalfOpen(_) => Ok(format!(
            "{pad}let __start_{lid}: u64 = {start_s}\n\
             {pad}let __end_{lid}: u64 = {end_s}\n\
             {pad}let __idx_{lid}: u64 = __start_{lid}\n\
             {pad}while __idx_{lid} < __end_{lid} {{\n\
             {bind_line}\
             {pad}    __idx_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n"
        )),
        RangeLimits::Closed(_) => Ok(format!(
            "{pad}let __start_{lid}: u64 = {start_s}\n\
             {pad}let __end_{lid}: u64 = {end_s}\n\
             {pad}let __idx_{lid}: u64 = __start_{lid}\n\
             {pad}let __more_{lid}: bool = __start_{lid} <= __end_{lid}\n\
             {pad}while __more_{lid} {{\n\
             {bind_line}\
             {pad}    if __idx_{lid} == __end_{lid} {{ __more_{lid} = false }} else {{ __idx_{lid} += 1u64 }}\n\
             {inner}\
             {pad}}}\n"
        )),
    }
}

fn lower_if(
    if_expr: &ExprIf,
    ctx: &mut EmitCtx,
    indent: usize,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    let pad = "    ".repeat(indent);

    // Handle `if let Some(ref mut cv) = cv_out`, `if let Some([ref mut al, ref mut ar]) = aux_a`,
    // OR `if let Some([bl, br]) = bus` (bundled optional input port) inside `process_planar`.
    if let Expr::Let(ExprLet { pat, expr, .. }) = &*if_expr.cond {
        if ctx.current_fn_is_process_planar
            && let Some(port_name) = expr_ident_name(expr)
            && !ctx.shadowed_planar_args.contains(&port_name)
            && let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &**pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
        {
            let opt_slot: Option<(bool, PortSlot)> = ctx
                .port_plan
                .find_output_by_param(&port_name)
                .cloned()
                .map(|s| (false, s))
                .or_else(|| {
                    ctx.active_opt_input_port
                        .as_ref()
                        .filter(|(n, _)| n == &port_name)
                        .map(|(_, s)| (true, s.clone()))
                })
                .or_else(|| {
                    ctx.port_plan
                        .find_input_by_param(&port_name)
                        .cloned()
                        .map(|s| (true, s))
                });
            if let Some(ptr) = ctx.opt_single_output_buf.get(&port_name).cloned()
                && let Pat::Ident(out_pat) = &elems[0]
            {
                let oname = out_pat.ident.to_string();
                reject_reserved_ident(&oname, ctx, "optional single output binding")?;
                let snap = ctx.snapshot_scope();
                ctx.record_local_rebind(&oname);
                ctx.var_types.remove(&oname);
                ctx.output_buf_bindings.insert(oname, ptr.clone());
                let then_res = lower_block(&if_expr.then_branch, ctx, indent + 1, expected);
                ctx.restore_scope(snap);
                let then_body = then_res?;
                if let Some((_, else_expr)) = &if_expr.else_branch {
                    let else_str = match &**else_expr {
                        Expr::Block(eb) => {
                            let eb_s = lower_block(&eb.block, ctx, indent + 1, expected)?;
                            format!(" else {{\n{eb_s}{pad}}}")
                        }
                        Expr::If(ei) => format!(" else {}", lower_if(ei, ctx, indent, expected)?),
                        _ => {
                            return Err(LowerError::UnsupportedConstruct(
                                "unsupported else branch in optional single output `if let`".into(),
                            ));
                        }
                    };
                    return Ok(format!(
                        "if !{ptr}.is_null() {{\n{then_body}{pad}}}{else_str}"
                    ));
                }
                return Ok(format!("if !{ptr}.is_null() {{\n{then_body}{pad}}}"));
            }
            if let Some((is_input, slot)) = opt_slot {
                // `if let Some(ref mut out) = low_out` where `low_out` is a 2-ch stereo output port
                if !is_input
                    && slot.chan_count == 2
                    && let Pat::Ident(out_pat) = &elems[0]
                {
                    let oname = out_pat.ident.to_string();
                    reject_reserved_ident(&oname, ctx, "optional output port binding")?;
                    let snap = ctx.snapshot_scope();
                    ctx.record_local_rebind(&oname);
                    ctx.var_types.remove(&oname);
                    ctx.active_opt_output_ports
                        .insert(oname.clone(), slot.clone());
                    let then_res = lower_block(&if_expr.then_branch, ctx, indent + 1, expected);
                    ctx.restore_scope(snap);
                    let then_body = then_res?;
                    let cond_check = slot
                        .blood_ptrs
                        .iter()
                        .map(|p| format!("!{p}.is_null()"))
                        .collect::<Vec<_>>()
                        .join(" && ");
                    if let Some((_, else_expr)) = &if_expr.else_branch {
                        let else_str = match &**else_expr {
                            Expr::Block(eb) => {
                                let eb_s = lower_block(&eb.block, ctx, indent + 1, expected)?;
                                format!(" else {{\n{eb_s}{pad}}}")
                            }
                            Expr::If(ei) => {
                                format!(" else {}", lower_if(ei, ctx, indent, expected)?)
                            }
                            _ => {
                                return Err(LowerError::UnsupportedConstruct(
                                    "unsupported else branch in optional output `if let`".into(),
                                ));
                            }
                        };
                        return Ok(format!("if {cond_check} {{\n{then_body}{pad}}}{else_str}"));
                    }
                    return Ok(format!("if {cond_check} {{\n{then_body}{pad}}}"));
                }
                let bindings: Option<Vec<(String, String)>> = match (&elems[0], slot.chan_count) {
                    (Pat::Ident(cv_pat), 1) => {
                        Some(vec![(cv_pat.ident.to_string(), slot.blood_ptrs[0].clone())])
                    }
                    (
                        Pat::Slice(PatSlice {
                            elems: slice_elems, ..
                        }),
                        n,
                    ) if slice_elems.len() == n => {
                        let mut out = Vec::with_capacity(n);
                        let mut ok = true;
                        for (sp, ptr) in slice_elems.iter().zip(&slot.blood_ptrs) {
                            match sp {
                                Pat::Ident(pi) => out.push((pi.ident.to_string(), ptr.clone())),
                                Pat::Wild(_) => {}
                                _ => {
                                    ok = false;
                                    break;
                                }
                            }
                        }
                        ok.then_some(out)
                    }
                    _ => None,
                };
                if let Some(bindings) = bindings {
                    for (bname, _) in &bindings {
                        reject_reserved_ident(bname, ctx, "optional port binding")?;
                    }
                    let snap = ctx.snapshot_scope();
                    for (bname, ptr) in &bindings {
                        ctx.record_local_rebind(bname);
                        ctx.var_types.remove(bname);
                        if is_input {
                            ctx.input_buf_bindings.insert(bname.clone(), ptr.clone());
                        } else {
                            ctx.output_buf_bindings.insert(bname.clone(), ptr.clone());
                        }
                    }
                    let then_res = lower_block(&if_expr.then_branch, ctx, indent + 1, expected);
                    ctx.restore_scope(snap);
                    let then_body = then_res?;
                    let cond_check = slot
                        .blood_ptrs
                        .iter()
                        .map(|p| format!("!{p}.is_null()"))
                        .collect::<Vec<_>>()
                        .join(" && ");
                    let mut s = format!("if {cond_check} {{\n{then_body}{pad}}}");
                    if let Some((_, else_branch)) = &if_expr.else_branch {
                        match &**else_branch {
                            Expr::If(nested) => {
                                let nested_s = lower_if(nested, ctx, indent, expected)?;
                                write!(s, " else {nested_s}").unwrap();
                            }
                            Expr::Block(ExprBlock { block, .. }) => {
                                let eb = lower_block(block, ctx, indent + 1, expected)?;
                                write!(s, " else {{\n{eb}{pad}}}").unwrap();
                            }
                            other => {
                                let e = lower_expr(other, ctx, expected)?;
                                write!(s, " else {{ {e} }}").unwrap();
                            }
                        }
                    }
                    return Ok(s);
                }
            }
        }
        return Err(LowerError::UnsupportedConstruct(
            "unsupported `if let` pattern".into(),
        ));
    }

    let cond = lower_expr(&if_expr.cond, ctx, Some(ValueType::Elem(ElemType::Bool)))?;
    let then_body = lower_block(&if_expr.then_branch, ctx, indent + 1, expected)?;
    let mut s = format!("if {cond} {{\n{then_body}{pad}}}");
    if let Some((_, else_branch)) = &if_expr.else_branch {
        match &**else_branch {
            Expr::If(nested) => {
                let nested_s = lower_if(nested, ctx, indent, expected)?;
                write!(s, " else {nested_s}").unwrap();
            }
            Expr::Block(ExprBlock { block, .. }) => {
                let eb = lower_block(block, ctx, indent + 1, expected)?;
                write!(s, " else {{\n{eb}{pad}}}").unwrap();
            }
            other => {
                let e = lower_expr(other, ctx, expected)?;
                write!(s, " else {{ {e} }}").unwrap();
            }
        }
    }
    Ok(s)
}

fn lower_match_stmt(
    m: &ExprMatch,
    ctx: &mut EmitCtx,
    indent: usize,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    let pad = "    ".repeat(indent);

    // Optional stereo/FOA input port match:
    // `match fm { Some([a, b]) => ..., None => ... }`
    if ctx.current_fn_is_process_planar
        && let Some(port_name) = expr_ident_name(&m.expr)
        && !ctx.shadowed_planar_args.contains(&port_name)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&port_name).cloned()
        && m.arms.len() == 2
        && m.arms.iter().all(|a| a.guard.is_none())
    {
        let mut some_arm: Option<(Vec<(String, String)>, &Expr)> = None;
        let mut none_arm: Option<&Expr> = None;
        for arm in &m.arms {
            match &arm.pat {
                Pat::TupleStruct(PatTupleStruct { path, elems, .. })
                    if path.segments.last().is_some_and(|s| s.ident == "Some")
                        && elems.len() == 1 =>
                {
                    let bindings: Option<Vec<(String, String)>> = match (&elems[0], slot.chan_count)
                    {
                        (Pat::Ident(pi), 1) => {
                            Some(vec![(pi.ident.to_string(), slot.blood_ptrs[0].clone())])
                        }
                        (Pat::Slice(PatSlice { elems: se, .. }), n) if se.len() == n => {
                            let mut out = Vec::with_capacity(n);
                            let mut ok = true;
                            for (sp, ptr) in se.iter().zip(&slot.blood_ptrs) {
                                match sp {
                                    Pat::Ident(pi) => out.push((pi.ident.to_string(), ptr.clone())),
                                    Pat::Wild(_) => {}
                                    _ => {
                                        ok = false;
                                        break;
                                    }
                                }
                            }
                            ok.then_some(out)
                        }
                        _ => None,
                    };
                    if let Some(b) = bindings {
                        some_arm = Some((b, &*arm.body));
                    }
                }
                Pat::Ident(PatIdent {
                    ident,
                    subpat: None,
                    ..
                }) if ident == "None" => {
                    none_arm = Some(&*arm.body);
                }
                Pat::Path(pp) if pp.path.is_ident("None") => {
                    none_arm = Some(&*arm.body);
                }
                Pat::Wild(_) => {
                    none_arm = Some(&*arm.body);
                }
                _ => {}
            }
        }
        if let (Some((bindings, some_body)), Some(none_body)) = (some_arm, none_arm) {
            for (bname, _) in &bindings {
                reject_reserved_ident(bname, ctx, "optional input binding")?;
            }
            let cond = slot
                .blood_ptrs
                .iter()
                .map(|p| format!("!{p}.is_null()"))
                .collect::<Vec<_>>()
                .join(" && ");
            let snap = ctx.snapshot_scope();
            for (bname, ptr) in &bindings {
                ctx.record_local_rebind(bname);
                ctx.var_types.remove(bname);
                ctx.input_buf_bindings.insert(bname.clone(), ptr.clone());
            }
            let some_code = match some_body {
                Expr::Block(ExprBlock { block, .. }) => {
                    lower_block(block, ctx, indent + 1, expected)?
                }
                other => {
                    if let Some(st) = lower_stmt_expr(other, ctx, indent + 1, expected)? {
                        st
                    } else {
                        let e = lower_expr(other, ctx, expected)?;
                        format!("{pad}    {e}\n")
                    }
                }
            };
            ctx.restore_scope(snap);
            let none_code = match none_body {
                Expr::Block(ExprBlock { block, .. }) => {
                    lower_block(block, ctx, indent + 1, expected)?
                }
                other => {
                    if let Some(st) = lower_stmt_expr(other, ctx, indent + 1, expected)? {
                        st
                    } else {
                        let e = lower_expr(other, ctx, expected)?;
                        format!("{pad}    {e}\n")
                    }
                }
            };
            return Ok(format!(
                "{pad}if {cond} {{\n{some_code}{pad}}} else {{\n{none_code}{pad}}}\n"
            ));
        }
    }

    let mut s = String::new();
    let (scr, scr_ty) = if let Expr::Tuple(ExprTuple { elems, .. }) = &*m.expr
        && elems.len() == 2
    {
        let t0 = infer_expr_type(&elems[0], ctx);
        let t1 = infer_expr_type(&elems[1], ctx);
        let e0 = lower_expr(&elems[0], ctx, t0)?;
        let e1 = lower_expr(&elems[1], ctx, t1)?;
        let lid = ctx.alloc_loop_id();
        let tmp = format!("__mscr_{lid}");
        writeln!(s, "{pad}let {tmp} = ({e0}, {e1})").unwrap();
        let tup_ty = match (
            t0.and_then(ValueType::scalar),
            t1.and_then(ValueType::scalar),
        ) {
            (Some(a), Some(b)) => Some(ValueType::Tuple2(a, b)),
            _ => None,
        };
        (tmp, tup_ty)
    } else {
        let ty = infer_expr_type(&m.expr, ctx);
        let e = lower_expr(&m.expr, ctx, ty)?;
        (e, ty)
    };
    for (idx, arm) in m.arms.iter().enumerate() {
        let catch_all_bind: Option<String> = match &arm.pat {
            Pat::Ident(PatIdent {
                ident,
                subpat: None,
                ..
            }) if !ctx.const_types.contains_key(&ident.to_string()) => Some(ident.to_string()),
            _ => None,
        };
        if let Some(bname) = &catch_all_bind {
            reject_reserved_ident(bname, ctx, "match binding")?;
        }
        let pat_cond = if catch_all_bind.is_some() {
            None
        } else {
            match_pat_condition(&arm.pat, &scr, scr_ty, ctx)?
        };
        let snap = ctx.snapshot_scope();
        if let Some(bname) = &catch_all_bind {
            ctx.record_local_rebind(bname);
            if let Some(st) = scr_ty {
                ctx.var_types.insert(bname.clone(), st);
            }
        }
        let guard_cond = match &arm.guard {
            Some((_, g)) => Some(lower_expr(g, ctx, Some(ValueType::Elem(ElemType::Bool)))?),
            None => None,
        };
        let full_cond = match (pat_cond, guard_cond) {
            (Some(p), Some(g)) => Some(format!("({p}) && ({g})")),
            (Some(p), None) => Some(p),
            (None, Some(g)) => Some(g),
            (None, None) => None,
        };

        if idx == 0 {
            if let Some(c) = full_cond {
                writeln!(s, "{pad}if {c} {{").unwrap();
            } else {
                writeln!(s, "{pad}{{").unwrap();
            }
        } else if let Some(c) = full_cond {
            writeln!(s, "{pad}}} else if {c} {{").unwrap();
        } else {
            writeln!(s, "{pad}}} else {{").unwrap();
        }

        if let Some(bname) = &catch_all_bind {
            if let Some(st) = scr_ty {
                writeln!(
                    s,
                    "{pad}    let {bname}: {} = {scr}",
                    st.blood_name(&ctx.helpers)
                )
                .unwrap();
            } else {
                writeln!(s, "{pad}    let {bname} = {scr}").unwrap();
            }
        }
        let body_res: Result<(), LowerError> = match &*arm.body {
            Expr::Block(ExprBlock { block, .. }) => {
                s.push_str(&lower_block(block, ctx, indent + 1, expected)?);
                Ok(())
            }
            other => {
                if let Some(stmt_code) = lower_stmt_expr(other, ctx, indent + 1, expected)? {
                    s.push_str(&stmt_code);
                } else {
                    let e = lower_expr(other, ctx, expected)?;
                    writeln!(s, "{pad}    {e}").unwrap();
                }
                Ok(())
            }
        };
        ctx.restore_scope(snap);
        body_res?;
    }
    writeln!(s, "{pad}}}").unwrap();
    Ok(s)
}

fn match_pat_condition(
    pat: &Pat,
    scr: &str,
    scr_ty: Option<ValueType>,
    ctx: &EmitCtx,
) -> Result<Option<String>, LowerError> {
    match pat {
        Pat::Wild(PatWild { .. }) => Ok(None),
        Pat::Lit(PatLit { lit, .. }) => {
            let l = lower_lit(lit, scr_ty.and_then(ValueType::scalar))?;
            Ok(Some(format!("{scr} == {l}")))
        }
        Pat::Range(ExprRange {
            start: Some(lo),
            limits,
            end: Some(hi),
            ..
        }) => {
            let scalar = scr_ty.and_then(ValueType::scalar);
            let lo_s = match &**lo {
                Expr::Lit(ExprLit { lit, .. }) => lower_lit(lit, scalar)?,
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "non-literal range pattern start".into(),
                    ));
                }
            };
            let hi_s = match &**hi {
                Expr::Lit(ExprLit { lit, .. }) => lower_lit(lit, scalar)?,
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "non-literal range pattern end".into(),
                    ));
                }
            };
            let op = match limits {
                RangeLimits::Closed(_) => "<=",
                RangeLimits::HalfOpen(_) => "<",
            };
            Ok(Some(format!("({scr} >= {lo_s} && {scr} {op} {hi_s})")))
        }
        Pat::Ident(PatIdent {
            ident,
            subpat: None,
            ..
        }) if ctx.const_types.contains_key(&ident.to_string()) => {
            Ok(Some(format!("{scr} == {ident}")))
        }
        Pat::Path(pp)
            if pp.qself.is_none()
                && pp.path.segments.len() == 1
                && ctx
                    .const_types
                    .contains_key(&pp.path.segments[0].ident.to_string()) =>
        {
            let cname = &pp.path.segments[0].ident;
            Ok(Some(format!("{scr} == {cname}")))
        }
        Pat::Or(PatOr { cases, .. }) => {
            let mut parts = Vec::new();
            for c in cases {
                if let Some(cond) = match_pat_condition(c, scr, scr_ty, ctx)? {
                    parts.push(cond);
                }
            }
            Ok(Some(parts.join(" || ")))
        }
        Pat::Tuple(PatTuple { elems, .. }) if elems.len() == 2 => {
            let (t0, t1) = match scr_ty {
                Some(ValueType::Tuple2(a, b)) => {
                    (Some(ValueType::Elem(a)), Some(ValueType::Elem(b)))
                }
                _ => (None, None),
            };
            let c0 = match_pat_condition(&elems[0], &format!("{scr}.0"), t0, ctx)?;
            let c1 = match_pat_condition(&elems[1], &format!("{scr}.1"), t1, ctx)?;
            match (c0, c1) {
                (Some(a), Some(b)) => Ok(Some(format!("({a}) && ({b})"))),
                (Some(a), None) => Ok(Some(a)),
                (None, Some(b)) => Ok(Some(b)),
                (None, None) => Ok(None),
            }
        }
        _ => Err(LowerError::UnsupportedConstruct(
            "unsupported `match` pattern".into(),
        )),
    }
}

fn lower_expr(
    expr: &Expr,
    ctx: &mut EmitCtx,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    let exp_scalar = expected.and_then(ValueType::scalar);
    match expr {
        Expr::Lit(ExprLit { lit, .. }) => lower_lit(lit, exp_scalar),
        Expr::Path(ExprPath { path, .. }) => {
            let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
            let joined = segs.join("::");
            match joined.as_str() {
                "self" => Ok("__self".to_string()),
                "None" => {
                    if let Some(ValueType::OptHelper(hidx)) = expected {
                        let zero = helper_zero_literal(hidx, &ctx.helpers).ok_or_else(|| {
                            LowerError::UnsupportedConstruct(format!(
                                "Option<{}> cannot synthesize zero placeholder",
                                ctx.helpers[hidx].name
                            ))
                        })?;
                        Ok(format!("(false, {zero})"))
                    } else {
                        Ok("(0.0f32 / 0.0f32)".to_string())
                    }
                }
                "std::f32::consts::FRAC_1_SQRT_2" | "FRAC_1_SQRT_2" => Ok("FRAC_1_SQRT_2".into()),
                "std::f32::consts::FRAC_1_PI" | "FRAC_1_PI" => Ok("FRAC_1_PI_F32".into()),
                "std::f32::consts::FRAC_2_PI" | "FRAC_2_PI" => Ok("FRAC_2_PI_F32".into()),
                "std::f32::consts::FRAC_PI_2" | "FRAC_PI_2" => Ok("FRAC_PI_2_F32".into()),
                "std::f32::consts::FRAC_PI_4" | "FRAC_PI_4" => Ok("FRAC_PI_4_F32".into()),
                "f32::NAN" => Ok("(0.0f32 / 0.0f32)".into()),
                "f64::NAN" => Ok("(0.0 / 0.0)".into()),
                "f32::INFINITY" => Ok("(1.0f32 / 0.0f32)".into()),
                "f64::INFINITY" => Ok("(1.0 / 0.0)".into()),
                "std::f32::consts::TAU" => Ok("TAU_F32".into()),
                "TAU" => {
                    if ctx.tau_is_f64 || exp_scalar == Some(ElemType::F64) {
                        Ok("TAU_F64".into())
                    } else {
                        Ok("TAU_F32".into())
                    }
                }
                "std::f32::consts::PI" => Ok("PI_F32".into()),
                "std::f64::consts::PI" => Ok("PI_F64".into()),
                "std::f64::consts::TAU" => Ok("TAU_F64".into()),
                "std::f32::consts::SQRT_2" => Ok("SQRT_2_F32".into()),
                "std::f64::consts::SQRT_2" => Ok("SQRT_2_F64".into()),
                "SQRT_2" => {
                    if ctx.sqrt_2_is_f32 || exp_scalar == Some(ElemType::F32) {
                        Ok("SQRT_2_F32".into())
                    } else {
                        Ok("SQRT_2_F64".into())
                    }
                }
                "PI" => {
                    if ctx.pi_is_f64 || exp_scalar == Some(ElemType::F64) {
                        Ok("PI_F64".into())
                    } else {
                        Ok("PI_F32".into())
                    }
                }
                "SILENCE" => {
                    if ctx.const_types.contains_key("SILENCE") {
                        Ok("SILENCE".into())
                    } else {
                        Ok("TAIL_SILENCE".into())
                    }
                }
                _ => {
                    if segs.len() == 2 {
                        let hidx_opt = if segs[0] == "Self" {
                            ctx.active_helper_struct
                        } else {
                            ctx.helper_map.get(&segs[0]).copied()
                        };
                        if let Some(hidx) = hidx_opt
                            && ctx.helpers[hidx].consts.contains_key(&segs[1])
                        {
                            return Ok(format!("h_{}_{}", ctx.helpers[hidx].name, segs[1]));
                        }
                    }
                    if segs.len() == 1
                        && let Some((_, place_expr)) = ctx.mut_ref_aliases.get(&segs[0])
                    {
                        return Ok(place_expr.clone());
                    }
                    Ok(segs.last().cloned().unwrap_or(joined))
                }
            }
        }
        Expr::Field(ExprField { base, member, .. }) => {
            let b = lower_expr(base, ctx, None)?;
            match member {
                Member::Named(id) => Ok(format!("{b}.{id}")),
                Member::Unnamed(idx) => Ok(format!("{b}.{}", idx.index)),
            }
        }
        Expr::Paren(ExprParen { expr: inner, .. }) => {
            Ok(format!("({})", lower_expr(inner, ctx, expected)?))
        }
        Expr::Reference(ExprReference { expr: inner, .. }) => lower_expr(inner, ctx, expected),
        Expr::Unary(ExprUnary {
            op, expr: inner, ..
        }) => match op {
            UnOp::Deref(_) => lower_expr(inner, ctx, expected),
            UnOp::Neg(_) => {
                if let Expr::Lit(ExprLit { lit, .. }) = &**inner {
                    let l = lower_lit(lit, exp_scalar)?;
                    return Ok(format!("-{l}"));
                }
                let e = lower_expr(inner, ctx, expected)?;
                match exp_scalar.or_else(|| infer_expr_type(inner, ctx).and_then(ValueType::scalar))
                {
                    Some(ElemType::F32) => Ok(format!("(0.0f32 - ({e}))")),
                    Some(ElemType::F64) => Ok(format!("(0.0 - ({e}))")),
                    _ => Ok(format!("(-({e}))")),
                }
            }
            UnOp::Not(_) => {
                let not_ty =
                    exp_scalar.or_else(|| infer_expr_type(inner, ctx).and_then(ValueType::scalar));
                match not_ty {
                    Some(ElemType::U64) => Ok(format!(
                        "(({}) ^ 0xffff_ffff_ffff_ffffu64)",
                        lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::U64)))?
                    )),
                    Some(ElemType::U32) => Ok(format!(
                        "(({}) ^ 0xffff_ffffu32)",
                        lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::U32)))?
                    )),
                    Some(ElemType::U8) => Ok(format!(
                        "(({}) ^ 255u8)",
                        lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::U8)))?
                    )),
                    Some(ElemType::I32) => Ok(format!(
                        "(({}) ^ (-1i32))",
                        lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::I32)))?
                    )),
                    _ => Ok(format!(
                        "!({})",
                        lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::Bool)))?
                    )),
                }
            }
            _ => Err(LowerError::UnsupportedConstruct(
                "unsupported unary operator".into(),
            )),
        },
        Expr::Binary(ExprBinary {
            left, op, right, ..
        }) => {
            // Array literal equality / inequality: `[a, b, c] != [d, e, f]`
            if matches!(op, BinOp::Eq(_) | BinOp::Ne(_))
                && let Expr::Array(la) = &**left
                && let Expr::Array(ra) = &**right
                && la.elems.len() == ra.elems.len()
                && !la.elems.is_empty()
            {
                let cmp = if matches!(op, BinOp::Ne(_)) {
                    "!="
                } else {
                    "=="
                };
                let join = if matches!(op, BinOp::Ne(_)) {
                    " || "
                } else {
                    " && "
                };
                let mut parts = Vec::with_capacity(la.elems.len());
                for (le, re) in la.elems.iter().zip(&ra.elems) {
                    let ty = infer_expr_type(le, ctx).or_else(|| infer_expr_type(re, ctx));
                    let ls = lower_expr(le, ctx, ty)?;
                    let rs = lower_expr(re, ctx, ty)?;
                    parts.push(format!("(({ls}) {cmp} ({rs}))"));
                }
                return Ok(format!("({})", parts.join(join)));
            }
            // Fixed-size array equality / inequality: `self.current[..] != self.target[..12]` or `a != b`
            if matches!(op, BinOp::Eq(_) | BinOp::Ne(_))
                && let Some((lhs_base, lhs_elem, lhs_len)) =
                    extract_fixed_array_slice_any(left, ctx)
                && let Some((rhs_base, rhs_elem, rhs_len)) =
                    extract_fixed_array_slice_any(right, ctx)
                && lhs_elem == rhs_elem
                && lhs_len == rhs_len
            {
                let l_s = lower_expr(lhs_base, ctx, None)?;
                let r_s = lower_expr(rhs_base, ctx, None)?;
                let lid = ctx.alloc_loop_id();
                let res = if matches!(op, BinOp::Ne(_)) {
                    format!("!__aeq_{lid}")
                } else {
                    format!("__aeq_{lid}")
                };
                return Ok(format!(
                    "{{ let __aeq_{lid}: bool = true\n\
                     let __ai_{lid}: u64 = 0u64\n\
                     while __ai_{lid} < {lhs_len}u64 {{ if {l_s}[__ai_{lid}] != {r_s}[__ai_{lid}] {{ __aeq_{lid} = false; break }}; __ai_{lid} += 1u64 }}\n\
                     {res} }}"
                ));
            }
            let is_cmp_or_logic = matches!(
                op,
                BinOp::Eq(_)
                    | BinOp::Ne(_)
                    | BinOp::Lt(_)
                    | BinOp::Le(_)
                    | BinOp::Gt(_)
                    | BinOp::Ge(_)
                    | BinOp::And(_)
                    | BinOp::Or(_)
            );
            let operand_ty = if matches!(op, BinOp::And(_) | BinOp::Or(_)) {
                Some(ValueType::Elem(ElemType::Bool))
            } else if is_cmp_or_logic {
                infer_expr_type(left, ctx).or_else(|| infer_expr_type(right, ctx))
            } else {
                expected
                    .or_else(|| infer_expr_type(left, ctx))
                    .or_else(|| infer_expr_type(right, ctx))
            };
            let l = lower_expr(left, ctx, operand_ty)?;
            let r = lower_expr(right, ctx, operand_ty)?;
            if operand_ty == Some(ValueType::Elem(ElemType::Simd4)) {
                return match op {
                    BinOp::Add(_) => Ok(format!("simd4_add({l}, {r})")),
                    BinOp::Sub(_) => Ok(format!("simd4_sub({l}, {r})")),
                    BinOp::Mul(_) => Ok(format!("simd4_mul({l}, {r})")),
                    _ => Err(LowerError::UnsupportedConstruct(
                        "unsupported Simd4 binary operator".into(),
                    )),
                };
            }
            let op_s = match op {
                BinOp::Add(_) => "+",
                BinOp::Sub(_) => "-",
                BinOp::Mul(_) => "*",
                BinOp::Div(_) => "/",
                BinOp::Rem(_) => "%",
                BinOp::BitXor(_) => "^",
                BinOp::BitAnd(_) => "&",
                BinOp::BitOr(_) => "|",
                BinOp::Shl(_) => "<<",
                BinOp::Shr(_) => ">>",
                BinOp::Eq(_) => "==",
                BinOp::Ne(_) => "!=",
                BinOp::Lt(_) => "<",
                BinOp::Le(_) => "<=",
                BinOp::Gt(_) => ">",
                BinOp::Ge(_) => ">=",
                BinOp::And(_) => "&&",
                BinOp::Or(_) => "||",
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "unsupported binary operator".into(),
                    ));
                }
            };
            Ok(format!("({l} {op_s} {r})"))
        }
        Expr::Cast(ExprCast {
            expr: inner, ty, ..
        }) => {
            let Some(dst) = ElemType::from_syn(ty, &ctx.helper_map) else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "cast to unsupported type `{}`",
                    type_summary(ty)
                )));
            };
            let src_ty = infer_expr_type(inner, ctx);
            let e = lower_expr(inner, ctx, src_ty)?;
            if src_ty == Some(ValueType::Elem(dst)) {
                return Ok(e);
            }
            let conv = match dst {
                ElemType::F32 => "to_f32",
                ElemType::F64 => "to_f64",
                ElemType::U8 => "to_u8",
                ElemType::U32 => "to_u32",
                ElemType::I32 => "to_i32",
                ElemType::U64 => "to_u64",
                _ => {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "cast to `{}`",
                        dst.blood_name(&ctx.helpers)
                    )));
                }
            };
            Ok(format!("({e}).{conv}()"))
        }
        Expr::If(if_expr) => lower_if(if_expr, ctx, 1, expected),
        Expr::Match(m) => Ok(format!(
            "{{\n{}    }}",
            lower_match_stmt(m, ctx, 2, expected)?
        )),
        Expr::Struct(ExprStruct { path, fields, .. }) => {
            let target_seg = path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default();
            let (target_name, target_fields) = if target_seg == "Self" {
                (
                    ctx.current_self_struct_name().to_string(),
                    ctx.current_self_field_types().clone(),
                )
            } else if target_seg == ctx.struct_name {
                (ctx.struct_name.clone(), ctx.field_types.clone())
            } else if let Some(&hidx) = ctx.helper_map.get(&target_seg) {
                (
                    ctx.helpers[hidx].name.clone(),
                    ctx.helpers[hidx].field_types.clone(),
                )
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "struct literal `{target_seg}`"
                )));
            };
            let mut parts = Vec::new();
            for fv in fields {
                let Member::Named(id) = &fv.member else {
                    return Err(LowerError::UnsupportedConstruct(
                        "unnamed struct field init".into(),
                    ));
                };
                let fname = id.to_string();
                let fty = target_fields.get(&fname).copied();
                let val = lower_expr(&fv.expr, ctx, fty)?;
                parts.push(format!("{fname}: {val}"));
            }
            Ok(format!("{target_name} {{ {} }}", parts.join(", ")))
        }
        Expr::Array(arr) => {
            let elem_ty = match expected {
                Some(ValueType::Array(e, _)) => Some(ValueType::Elem(e)),
                Some(ValueType::Array2D(e, inner_n, _)) => Some(ValueType::Array(e, inner_n)),
                Some(ValueType::ArrayTuple2(a, b, _)) => Some(ValueType::Tuple2(a, b)),
                _ => arr
                    .elems
                    .first()
                    .and_then(|e| infer_expr_type(e, ctx))
                    .or(Some(ValueType::Elem(ElemType::F32))),
            };
            let mut elems = Vec::with_capacity(arr.elems.len());
            for el in &arr.elems {
                elems.push(lower_expr(el, ctx, elem_ty)?);
            }
            Ok(format!("[{}]", elems.join(", ")))
        }
        Expr::Repeat(ExprRepeat { expr: val, len, .. }) => {
            let elem_ty = match expected {
                Some(ValueType::Array(e, _)) => Some(ValueType::Elem(e)),
                Some(ValueType::Array2D(e, inner_n, _)) => Some(ValueType::Array(e, inner_n)),
                Some(ValueType::Array3D(e, k, m, _)) => Some(ValueType::Array2D(e, k, m)),
                Some(ValueType::ArrayTuple2(a, b, _)) => Some(ValueType::Tuple2(a, b)),
                _ => infer_expr_type(val, ctx),
            };
            let n = eval_const_usize(len, &ctx.int_consts).ok_or_else(|| {
                LowerError::UnsupportedConstruct("non-constant array repeat length".into())
            })?;
            let v = lower_expr(val, ctx, elem_ty)?;
            Ok(format!("[{v}; {n}]"))
        }
        Expr::Tuple(ExprTuple { elems, .. }) => {
            let mut items = Vec::with_capacity(elems.len());
            for (idx, el) in elems.iter().enumerate() {
                let exp_i = match (expected, idx) {
                    (Some(ValueType::Tuple2(a, _)), 0) => Some(ValueType::Elem(a)),
                    (Some(ValueType::Tuple2(_, b)), 1) => Some(ValueType::Elem(b)),
                    (Some(ValueType::Tuple3(a, _, _)), 0) => Some(ValueType::Elem(a)),
                    (Some(ValueType::Tuple3(_, b, _)), 1) => Some(ValueType::Elem(b)),
                    (Some(ValueType::Tuple3(_, _, c)), 2) => Some(ValueType::Elem(c)),
                    (Some(ValueType::Tuple4(a, _, _, _)), 0) => Some(ValueType::Elem(a)),
                    (Some(ValueType::Tuple4(_, b, _, _)), 1) => Some(ValueType::Elem(b)),
                    (Some(ValueType::Tuple4(_, _, c, _)), 2) => Some(ValueType::Elem(c)),
                    (Some(ValueType::Tuple4(_, _, _, d)), 3) => Some(ValueType::Elem(d)),
                    (Some(ValueType::Tuple2Pairs(a, b, _, _)), 0) => Some(ValueType::Tuple2(a, b)),
                    (Some(ValueType::Tuple2Pairs(_, _, c, d)), 1) => Some(ValueType::Tuple2(c, d)),
                    (Some(ValueType::Tuple2Arr(a, na, _, _)), 0) => Some(ValueType::Array(a, na)),
                    (Some(ValueType::Tuple2Arr(_, _, b, nb)), 1) => Some(ValueType::Array(b, nb)),
                    _ => None,
                };
                items.push(lower_expr(el, ctx, exp_i)?);
            }
            Ok(format!("({})", items.join(", ")))
        }
        Expr::Index(ExprIndex {
            expr: base, index, ..
        }) => {
            if ctx.current_fn_is_process_planar {
                if let Some(buf) = map_input_buf(base, ctx) {
                    let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    return Ok(format!("{buf}.read_at({idx})"));
                }
                if let Some(buf) = map_output_buf(base, ctx) {
                    let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    return Ok(format!("{buf}.read_at({idx})"));
                }
                // Dynamic 2-channel input indexing: `input[channel][frame]`
                if let Expr::Index(ExprIndex {
                    expr: port_base,
                    index: ch_idx,
                    ..
                }) = &**base
                    && let Some(pname) = expr_ident_name(port_base)
                    && !ctx.shadowed_planar_args.contains(&pname)
                    && let Some(slot) = ctx.port_plan.find_input_by_param(&pname)
                    && slot.chan_count == 2
                {
                    let p0 = slot.blood_ptrs[0].clone();
                    let p1 = slot.blood_ptrs[1].clone();
                    let ch_s = lower_expr(ch_idx, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let fr_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    return Ok(format!(
                        "(if ({ch_s}) == 0u64 {{ {p0}.read_at({fr_s}) }} else {{ {p1}.read_at({fr_s}) }})"
                    ));
                }
            }
            let b = lower_expr(base, ctx, None)?;
            let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            Ok(format!("{b}[{idx}]"))
        }
        Expr::Call(ExprCall { func, args, .. }) => lower_call(func, args, ctx, expected),
        Expr::MethodCall(mc) => lower_method_call(mc, ctx, expected),
        Expr::Macro(ExprMacro { mac, .. }) => {
            let mname = mac
                .path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default();
            if mname == "unreachable" {
                Ok("0.0f32".to_string())
            } else if mname == "matches" {
                let parsed = syn::parse2::<MatchesMacroArgs>(mac.tokens.clone())
                    .map_err(|e| LowerError::ParseFailed(e.to_string()))?;
                let scr_ty = infer_expr_type(&parsed.expr, ctx);
                let scr = lower_expr(&parsed.expr, ctx, scr_ty)?;
                let lid = ctx.alloc_loop_id();
                let tmp = format!("__mat_{lid}");
                let cond = match_pat_condition(&parsed.pat, &tmp, scr_ty, ctx)?
                    .unwrap_or_else(|| "true".to_string());
                Ok(format!("{{ let {tmp} = {scr}\n ({cond}) }}"))
            } else {
                Err(LowerError::UnsupportedConstruct(format!(
                    "expression macro `{mname}!`"
                )))
            }
        }
        Expr::Block(ExprBlock { block, .. }) => {
            let body = lower_block(block, ctx, 2, expected)?;
            Ok(format!("{{\n{body}    }}"))
        }
        _ => Err(LowerError::UnsupportedConstruct(
            "expression variant not in lowered DSP subset".to_string(),
        )),
    }
}

fn lower_call(
    func: &Expr,
    args: &syn::punctuated::Punctuated<Expr, syn::token::Comma>,
    ctx: &mut EmitCtx,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    let Expr::Path(ExprPath { path, .. }) = func else {
        return Err(LowerError::UnsupportedConstruct(
            "indirect function call".into(),
        ));
    };
    let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();

    // Check local inline closure expansion (1+ scalar or planar audio buffer args)
    if segs.len() == 1
        && let Some(cl) = ctx.local_closures.get(&segs[0]).cloned()
    {
        if ctx.in_closure_expansion {
            return Err(LowerError::UnsupportedConstruct(format!(
                "nested local closure expansion `{}` is not supported",
                segs[0]
            )));
        }
        if args.len() != cl.params.len() {
            return Err(LowerError::UnsupportedConstruct(
                "local closure call with wrong arity".into(),
            ));
        }
        let mut bound = HashSet::new();
        for (pname, _) in &cl.params {
            bound.insert(pname.clone());
        }
        let mut free_idents = HashSet::new();
        collect_free_idents_expr(&cl.body, &bound, &mut free_idents);
        for ident in &free_idents {
            if ctx.binding_epochs.get(ident) != cl.captured_epochs.get(ident) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "closure `{}` captures `{ident}` which was shadowed before the call site",
                    segs[0]
                )));
            }
        }

        let mut scalar_lets = String::new();
        let mut buf_binds: Vec<(String, String)> = Vec::new();
        for ((pname, pty_opt), arg) in cl.params.iter().zip(args.iter()) {
            if let Some(pty) = pty_opt {
                let arg_val = lower_expr(arg, ctx, Some(*pty))?;
                writeln!(
                    scalar_lets,
                    "let {pname}: {} = {arg_val}",
                    pty.blood_name(&ctx.helpers)
                )
                .unwrap();
            } else {
                let ptr = map_input_buf(arg, ctx)
                    .or_else(|| map_output_buf(arg, ctx))
                    .ok_or_else(|| {
                        LowerError::UnsupportedConstruct(format!(
                            "closure `{}` slice arg must be a planar audio buffer",
                            segs[0]
                        ))
                    })?;
                buf_binds.push((pname.clone(), ptr));
            }
        }

        let saved_vars = std::mem::replace(&mut ctx.var_types, cl.captured_vars);
        let saved_in_bufs = std::mem::replace(&mut ctx.input_buf_bindings, cl.captured_in_bufs);
        let saved_out_bufs = std::mem::replace(&mut ctx.output_buf_bindings, cl.captured_out_bufs);
        let saved_shadowed = std::mem::replace(
            &mut ctx.shadowed_planar_args,
            cl.captured_shadowed_planar_args,
        );
        let saved_key_active =
            std::mem::replace(&mut ctx.key_planar_active, cl.captured_key_planar_active);
        let saved_epochs = ctx.binding_epochs.clone();
        let saved_in_closure = std::mem::replace(&mut ctx.in_closure_expansion, true);
        for (pname, pty_opt) in &cl.params {
            ctx.input_buf_bindings.remove(pname);
            ctx.output_buf_bindings.remove(pname);
            if let Some(pty) = pty_opt {
                ctx.var_types.insert(pname.clone(), *pty);
            } else {
                ctx.var_types.remove(pname);
            }
        }
        for (pname, ptr) in buf_binds {
            ctx.input_buf_bindings.insert(pname, ptr);
        }
        let body_res = lower_expr(&cl.body, ctx, expected);
        ctx.var_types = saved_vars;
        ctx.input_buf_bindings = saved_in_bufs;
        ctx.output_buf_bindings = saved_out_bufs;
        ctx.shadowed_planar_args = saved_shadowed;
        ctx.key_planar_active = saved_key_active;
        ctx.binding_epochs = saved_epochs;
        ctx.in_closure_expansion = saved_in_closure;
        let body_s = body_res?;
        if scalar_lets.is_empty() {
            return Ok(format!("{{ {body_s} }}"));
        }
        return Ok(format!("{{ {scalar_lets} {body_s} }}"));
    }

    // Check top-level free functions in the same file (`defaults()`, `set_value(...)`, `quantize_code(...)`)
    if segs.len() == 1 && ctx.free_fn_names.contains(&segs[0]) {
        let fname = &segs[0];
        let mut_flags = ctx
            .free_fn_mut_params
            .get(fname)
            .cloned()
            .unwrap_or_default();
        let param_tys = ctx
            .free_fn_param_types
            .get(fname)
            .cloned()
            .unwrap_or_default();
        let mut lowered = Vec::new();
        for (idx, a) in args.iter().enumerate() {
            let ty = param_tys
                .get(idx)
                .copied()
                .flatten()
                .or_else(|| infer_expr_type(a, ctx));
            let e = lower_expr(a, ctx, ty)?;
            if mut_flags.get(idx).copied().unwrap_or(false) {
                lowered.push(format!("mut {e}"));
            } else {
                lowered.push(e);
            }
        }
        return Ok(format!("fn_{fname}({})", lowered.join(", ")));
    }

    // `std::array::from_fn(Helper::ctor)` -> unrolled `[h_Helper_ctor(0u64), ..., h_Helper_ctor(N-1)]`
    if segs.ends_with(&["array".to_string(), "from_fn".to_string()])
        && args.len() == 1
        && let Expr::Path(ExprPath { path: fn_path, .. }) = &args[0]
        && fn_path.segments.len() == 2
        && let Some(&hidx) = ctx.helper_map.get(&fn_path.segments[0].ident.to_string())
    {
        let hname = ctx.helpers[hidx].name.clone();
        let mname = fn_path.segments[1].ident.to_string();
        let n = extract_from_fn_len(path, &ctx.int_consts)
            .or(match expected {
                Some(ValueType::Array(_, n)) => Some(n),
                _ => None,
            })
            .ok_or_else(|| {
                LowerError::UnsupportedConstruct(
                    "`std::array::from_fn(Helper::fn)` requires constant array length".into(),
                )
            })?;
        if n > 32 {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`std::array::from_fn` length {n} exceeds unroll limit 32"
            )));
        }
        let elems: Vec<String> = (0..n)
            .map(|i| format!("h_{hname}_{mname}({i}u64)"))
            .collect();
        return Ok(format!("[{}]", elems.join(", ")));
    }

    // `std::array::from_fn::<_, N, _>(|id| body)` -> unrolled array literal `[...]`
    if segs.ends_with(&["array".to_string(), "from_fn".to_string()])
        && args.len() == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &args[0]
        && inputs.len() == 1
    {
        let pname = match &inputs[0] {
            Pat::Ident(pi) => pi.ident.to_string(),
            Pat::Type(pt) => match &*pt.pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `from_fn`".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param in `from_fn`".into(),
                ));
            }
        };
        reject_reserved_ident(&pname, ctx, "from_fn closure param")?;
        let n = extract_from_fn_len(path, &ctx.int_consts)
            .or(match expected {
                Some(ValueType::Array(_, n)) => Some(n),
                _ => None,
            })
            .ok_or_else(|| {
                LowerError::UnsupportedConstruct(
                    "`std::array::from_fn` requires constant array length".into(),
                )
            })?;
        if n > 32 {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`std::array::from_fn` length {n} exceeds unroll limit 32"
            )));
        }
        let elem_exp = match expected {
            Some(ValueType::Array(e, _)) => Some(ValueType::Elem(e)),
            _ => None,
        };
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&pname);
        ctx.var_types
            .insert(pname.clone(), ValueType::Elem(ElemType::U64));
        let body_res = lower_expr(body, ctx, elem_exp);
        ctx.restore_scope(snap);
        let body_s = body_res?;
        let items: Vec<String> = (0..n)
            .map(|i| format!("{{ let {pname}: u64 = {i}u64\n {body_s} }}"))
            .collect();
        return Ok(format!("[{}]", items.join(", ")));
    }

    match segs.as_slice() {
        [single] if single == "Some" && args.len() == 1 => {
            if let Some(ValueType::OptHelper(hidx)) = expected {
                let inner =
                    lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::Helper(hidx))))?;
                return Ok(format!("(true, {inner})"));
            }
            if let Some(ValueType::Elem(ElemType::Helper(hidx))) = infer_expr_type(&args[0], ctx) {
                let inner =
                    lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::Helper(hidx))))?;
                return Ok(format!("(true, {inner})"));
            }
            lower_expr(
                &args[0],
                ctx,
                expected.or(Some(ValueType::Elem(ElemType::F32))),
            )
        }
        [single] if single == "block_peak" => {
            // Detect whether argument references output (`left`/`out_l`) vs input (`input`/`in_l`)!
            let is_out = args.first().is_some_and(|a| expr_mentions_output(a, ctx));
            if is_out {
                Ok("block_peak_mut_buf(out_l, out_r, frames)".to_string())
            } else {
                Ok("block_peak_buf(in_l, in_r, frames)".to_string())
            }
        }
        [single]
            if matches!(
                single.as_str(),
                "fast_exp2"
                    | "fast_log2"
                    | "fast_db_to_lin"
                    | "fast_lin_to_db"
                    | "fast_tanh"
                    | "fast_tan"
                    | "fast_sin_unit"
                    | "flush_denormal"
            ) =>
        {
            let a = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            Ok(format!("{single}({a})"))
        }
        [.., last]
            if matches!(
                last.as_str(),
                "fast_exp2"
                    | "fast_log2"
                    | "fast_db_to_lin"
                    | "fast_lin_to_db"
                    | "fast_tanh"
                    | "fast_tan"
                    | "fast_sin_unit"
                    | "flush_denormal"
                    | "wrap_unit_f32"
            ) =>
        {
            let a = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            Ok(format!("{last}({a})"))
        }
        [.., last] if matches!(last.as_str(), "wrap_unit_f64" | "wrap_tau_f64") => {
            let a = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F64)))?;
            Ok(format!("{last}({a})"))
        }
        [.., a, b] if a == "mem" && b == "replace" && args.len() == 2 => {
            let place_expr = match &args[0] {
                Expr::Reference(r) => &*r.expr,
                other => other,
            };
            let place_ty = infer_expr_type(place_expr, ctx).or(expected);
            let place_s = lower_expr(place_expr, ctx, place_ty)?;
            let val_s = lower_expr(&args[1], ctx, place_ty)?;
            let lid = ctx.alloc_loop_id();
            Ok(format!(
                "{{ let __mr_{lid} = {place_s}\n {place_s} = {val_s}\n __mr_{lid} }}"
            ))
        }
        [ty, method] if ty == "QuadraturePhasor" && method == "new" && args.len() == 2 => {
            let p = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F64)))?;
            let inc = lower_expr(&args[1], ctx, Some(ValueType::Elem(ElemType::F64)))?;
            Ok(format!("quad_phasor_new({p}, {inc})"))
        }
        [ty, method] if ty == "Decimator2x" && method == "new" && args.is_empty() => {
            Ok("decimator2x_new()".to_string())
        }
        [ty, method] if ty == "Decimator4x" && method == "new" && args.is_empty() => {
            Ok("decimator4x_new()".to_string())
        }
        [ty, method] if ty == "Oversampler2x" && method == "new" && args.is_empty() => {
            Ok("oversampler2x_new()".to_string())
        }
        [ty, method] if ty == "Oversampler4x" && method == "new" && args.is_empty() => {
            Ok("oversampler4x_new()".to_string())
        }
        [ty, method] if ty == "Simd4" => match (method.as_str(), args.len()) {
            ("zero", 0) => Ok("simd4_zero()".to_string()),
            ("splat", 1) => {
                let x = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                Ok(format!("simd4_splat({x})"))
            }
            ("new", 4) => {
                let a = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let b = lower_expr(&args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let c = lower_expr(&args[2], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let d = lower_expr(&args[3], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                Ok(format!("simd4_new({a}, {b}, {c}, {d})"))
            }
            ("load", 1) => {
                let inner = match &args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                if let Some(cname) = expr_ident_name(inner)
                    && let Some((_, ptr, off)) = ctx.chunk4_cursor.get(&cname).cloned()
                {
                    return Ok(format!(
                        "simd4_new({ptr}.read_at({off}), {ptr}.read_at({off} + 1u64), {ptr}.read_at({off} + 2u64), {ptr}.read_at({off} + 3u64))"
                    ));
                }
                let src = lower_expr(inner, ctx, Some(ValueType::Array(ElemType::F32, 4)))?;
                Ok(format!("simd4_load({src})"))
            }
            _ => Err(LowerError::UnsupportedConstruct(format!(
                "unsupported Simd4::{method}"
            ))),
        },
        [single] if single == "glide_coefficient" && args.len() == 2 => {
            let sr = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            let sec = lower_expr(&args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            Ok(format!("glide_coefficient({sr}, {sec})"))
        }
        [single] if single == "soft_ceiling" && args.len() == 3 => {
            let x = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            let k = lower_expr(&args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            let c = lower_expr(&args[2], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            Ok(format!("soft_ceiling({x}, {k}, {c})"))
        }
        [ty, method] if ty == "u8" && method == "from" && args.len() == 1 => {
            let cond = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::Bool)))?;
            Ok(format!("(if {cond} {{ 1u8 }} else {{ 0u8 }})"))
        }
        [ty, method] if ty == "f32" && method == "from" && args.len() == 1 => {
            let cond = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::Bool)))?;
            Ok(format!("(if {cond} {{ 1.0f32 }} else {{ 0.0f32 }})"))
        }
        [ty, method] if ty == "f64" && method == "from" && args.len() == 1 => {
            let a_ty = infer_expr_type(&args[0], ctx);
            let a = lower_expr(&args[0], ctx, a_ty)?;
            if a_ty == Some(ValueType::Elem(ElemType::F64)) {
                Ok(a)
            } else {
                Ok(format!("({a}).to_f64()"))
            }
        }
        [ty, method] if ty == "Ring" && method == "new" && args.len() == 1 => {
            let n = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            Ok(format!("ring_new({n})"))
        }
        [ty, method] if ty == "Clock" && method == "default" => Ok("clock_default()".to_string()),
        [ty, method] if ty == "SleepGate" && method == "new" => Ok("sleep_gate_new()".to_string()),
        [ty, method] if ty == "DcBlocker" && method == "new" && args.len() == 2 => {
            let sr = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            let hz = lower_expr(&args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            Ok(format!("dc_blocker_new({sr}, {hz})"))
        }
        [ty, method] if ctx.helper_map.contains_key(ty) => {
            let hidx = ctx.helper_map[ty];
            let hname = ctx.helpers[hidx].name.clone();
            if method == "default" && args.is_empty() && ctx.helpers[hidx].has_default {
                return Ok(format!("h_{hname}_default()"));
            }
            if ctx.helpers[hidx].method_mut_self.contains_key(method) {
                let ptypes = ctx.helpers[hidx]
                    .method_param_types
                    .get(method)
                    .cloned()
                    .unwrap_or_default();
                let mut lowered = Vec::with_capacity(args.len());
                for (idx, a) in args.iter().enumerate() {
                    let ty_hint = ptypes
                        .get(idx)
                        .copied()
                        .or_else(|| infer_expr_type(a, ctx))
                        .or(Some(ValueType::Elem(ElemType::F32)));
                    lowered.push(lower_expr(a, ctx, ty_hint)?);
                }
                return Ok(format!("h_{hname}_{method}({})", lowered.join(", ")));
            }
            Err(LowerError::UnsupportedConstruct(format!(
                "call to `{ty}::{method}`"
            )))
        }
        [prefix, method] if prefix == "Self" || prefix == &ctx.struct_name => {
            if let Some(hidx) = ctx.active_helper_struct {
                let hname = ctx.helpers[hidx].name.clone();
                if method == "default" && args.is_empty() && ctx.helpers[hidx].has_default {
                    return Ok(format!("h_{hname}_default()"));
                }
                let mut lowered = Vec::new();
                for a in args {
                    let ty = infer_expr_type(a, ctx).or(Some(ValueType::Elem(ElemType::F32)));
                    lowered.push(lower_expr(a, ctx, ty)?);
                }
                return Ok(format!("h_{hname}_{method}({})", lowered.join(", ")));
            }
            let mut_flags = ctx
                .method_mut_params
                .get(method)
                .cloned()
                .unwrap_or_default();
            let has_mut = mut_flags.iter().any(|&m| m);
            let lid = if has_mut { ctx.alloc_loop_id() } else { 0 };
            let mut lets = String::new();
            let mut lowered = Vec::with_capacity(args.len());
            for (idx, a) in args.iter().enumerate() {
                let ty = infer_expr_type(a, ctx).or(Some(ValueType::Elem(ElemType::F32)));
                let e = lower_expr(a, ctx, ty)?;
                if mut_flags.get(idx).copied().unwrap_or(false) {
                    lowered.push(format!("mut {e}"));
                } else if has_mut {
                    let tmp = format!("__ma_{lid}_{idx}");
                    writeln!(lets, "let {tmp} = {e}").unwrap();
                    lowered.push(tmp);
                } else {
                    lowered.push(e);
                }
            }
            if lets.is_empty() {
                Ok(format!("dsp_{method}({})", lowered.join(", ")))
            } else {
                Ok(format!("{{ {lets} dsp_{method}({}) }}", lowered.join(", ")))
            }
        }
        _ => Err(LowerError::UnsupportedConstruct(format!(
            "call to `{}`",
            segs.join("::")
        ))),
    }
}

fn lower_method_call(
    mc: &ExprMethodCall,
    ctx: &mut EmitCtx,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    let method = mc.method.to_string();

    // `opt_cv.map(|b| b.iter().take(frames).any(|v| pred)).unwrap_or(false)` on optional mono Control port
    if ctx.current_fn_is_process_planar
        && method == "unwrap_or"
        && mc.args.len() == 1
        && let Expr::MethodCall(mc_map) = &*mc.receiver
        && mc_map.method == "map"
        && mc_map.args.len() == 1
        && let Some(port_name) = expr_ident_name(&mc_map.receiver)
        && !ctx.shadowed_planar_args.contains(&port_name)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&port_name).cloned()
        && slot.chan_count == 1
        && let Expr::Closure(ExprClosure {
            inputs: map_in,
            body: map_body,
            ..
        }) = &mc_map.args[0]
        && map_in.len() == 1
        && let Pat::Ident(b_pat) = &map_in[0]
        && let Expr::MethodCall(mc_any) = &**map_body
        && mc_any.method == "any"
        && mc_any.args.len() == 1
        && let Expr::Closure(ExprClosure {
            inputs: any_in,
            body: any_body,
            ..
        }) = &mc_any.args[0]
        && any_in.len() == 1
    {
        let v_ident = match &any_in[0] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                _ => None,
            },
            _ => None,
        };
        let b_name = b_pat.ident.to_string();
        let iter_base_ok = match &*mc_any.receiver {
            Expr::MethodCall(mc_take) if mc_take.method == "take" => {
                matches!(&*mc_take.receiver, Expr::MethodCall(mc_it) if mc_it.method == "iter" && expr_ident_name(&mc_it.receiver).as_deref() == Some(b_name.as_str()))
            }
            Expr::MethodCall(mc_it) if mc_it.method == "iter" => {
                expr_ident_name(&mc_it.receiver).as_deref() == Some(b_name.as_str())
            }
            _ => false,
        };
        if iter_base_ok && let Some(vname) = v_ident {
            reject_reserved_ident(&vname, ctx, "cv any closure param")?;
            let ptr = slot.blood_ptrs[0].clone();
            let def_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::Bool)))?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&vname);
            ctx.var_types
                .insert(vname.clone(), ValueType::Elem(ElemType::F32));
            let pred_res = lower_expr(any_body, ctx, Some(ValueType::Elem(ElemType::Bool)));
            ctx.restore_scope(snap);
            let pred_s = pred_res?;
            return Ok(format!(
                "{{ if !{ptr}.is_null() {{\n\
                 let __ca_{lid}: bool = false\n\
                 let __ci_{lid}: u64 = 0u64\n\
                 while __ci_{lid} < frames {{\n\
                 let {vname}: f32 = {ptr}.read_at(__ci_{lid})\n\
                 if {pred_s} {{ __ca_{lid} = true; break }}\n\
                 __ci_{lid} += 1u64\n\
                 }}\n\
                 __ca_{lid} }} else {{ {def_s} }} }}"
            ));
        }
    }

    // `buf.get(i).copied().unwrap_or(default)` on a planar input buffer
    if ctx.current_fn_is_process_planar
        && method == "unwrap_or"
        && mc.args.len() == 1
        && let Expr::MethodCall(mc_copied) = &*mc.receiver
        && mc_copied.method == "copied"
        && mc_copied.args.is_empty()
        && let Expr::MethodCall(mc_get) = &*mc_copied.receiver
        && mc_get.method == "get"
        && mc_get.args.len() == 1
        && let Some(buf) = map_input_buf(&mc_get.receiver, ctx)
    {
        let idx = lower_expr(&mc_get.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let def = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
        return Ok(format!(
            "(if ({idx}) < frames {{ {buf}.read_at({idx}) }} else {{ {def} }})"
        ));
    }

    // `opt_helper.unwrap_or_else(|| fallback)` on `OptHelper(hidx)` represented as `(bool, Helper)`
    if method == "unwrap_or_else"
        && mc.args.len() == 1
        && let Some(ValueType::OptHelper(hidx)) = infer_expr_type(&mc.receiver, ctx)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.is_empty()
    {
        let recv_s = lower_expr(&mc.receiver, ctx, Some(ValueType::OptHelper(hidx)))?;
        let fb_s = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Helper(hidx))))?;
        let lid = ctx.alloc_loop_id();
        return Ok(format!(
            "{{ let __oh_{lid} = {recv_s}\n if __oh_{lid}.0 {{ __oh_{lid}.1 }} else {{ {fb_s} }} }}"
        ));
    }

    // `inputs[idx].map_or(default, |[l, r]| body)` on bundled input port array `[Option<[&[f32]; N]>; K]`
    if ctx.current_fn_is_process_planar
        && method == "map_or"
        && mc.args.len() == 2
        && let Expr::Index(ExprIndex {
            expr: base, index, ..
        }) = &*mc.receiver
        && let Some(arr_name) = expr_ident_name(base)
        && !ctx.shadowed_planar_args.contains(&arr_name)
        && let Some((param_name, port_count, chan_count)) = ctx.port_plan.input_array_param.clone()
        && arr_name == param_name
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
        && inputs.len() == 1
        && let Pat::Slice(PatSlice {
            elems: slice_elems, ..
        }) = &inputs[0]
        && slice_elems.len() == chan_count
    {
        let bind_names: Vec<Option<String>> = slice_elems
            .iter()
            .map(|p| match p {
                Pat::Ident(pi) => Ok(Some(pi.ident.to_string())),
                Pat::Wild(_) => Ok(None),
                _ => Err(LowerError::UnsupportedConstruct(
                    "complex slice pattern in bundled input `.map_or()`".into(),
                )),
            })
            .collect::<Result<_, _>>()?;
        for n in bind_names.iter().flatten() {
            reject_reserved_ident(n, ctx, "map_or input binding")?;
        }
        let idx_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let def_ty = infer_expr_type(&mc.args[0], ctx).or(expected);
        let def_s = lower_expr(&mc.args[0], ctx, def_ty)?;
        let lid = ctx.alloc_loop_id();
        let mut out = format!("{{ let __bi_{lid}: u64 = {idx_s}\n");
        for pidx in 0..port_count {
            let slot = ctx.port_plan.inputs[pidx].clone();
            let snap = ctx.snapshot_scope();
            for (bopt, ptr) in bind_names.iter().zip(&slot.blood_ptrs) {
                if let Some(bname) = bopt {
                    ctx.record_local_rebind(bname);
                    ctx.var_types.remove(bname);
                    ctx.input_buf_bindings.insert(bname.clone(), ptr.clone());
                }
            }
            let body_res = lower_expr(body, ctx, def_ty);
            ctx.restore_scope(snap);
            let body_s = body_res?;
            let null_chk = slot
                .blood_ptrs
                .iter()
                .map(|p| format!("!{p}.is_null()"))
                .collect::<Vec<_>>()
                .join(" && ");
            let kw = if pidx == 0 { "if" } else { "else if" };
            writeln!(
                out,
                "{kw} __bi_{lid} == {pidx}u64 && {null_chk} {{ {body_s} }}"
            )
            .unwrap();
        }
        write!(out, "else {{ {def_s} }} }}").unwrap();
        return Ok(out);
    }

    // `opt_port.map_or(default, |[l, r]| body)` or `opt_cv.map_or(default, |b| body)` on optional input port
    if ctx.current_fn_is_process_planar
        && method == "map_or"
        && mc.args.len() == 2
        && let Some(port_name) = expr_ident_name(&mc.receiver)
        && !ctx.shadowed_planar_args.contains(&port_name)
        && let Some(slot) = ctx
            .active_opt_input_port
            .as_ref()
            .filter(|(n, _)| n == &port_name)
            .map(|(_, s)| s.clone())
            .or_else(|| ctx.port_plan.find_input_by_param(&port_name).cloned())
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
        && inputs.len() == 1
    {
        let bind_names: Option<Vec<Option<String>>> = match (&inputs[0], slot.chan_count) {
            (Pat::Ident(pi), 1) => Some(vec![Some(pi.ident.to_string())]),
            (Pat::Wild(_), 1) => Some(vec![None]),
            (
                Pat::Slice(PatSlice {
                    elems: slice_elems, ..
                }),
                n,
            ) if slice_elems.len() == n => {
                let mut v = Vec::with_capacity(n);
                let mut ok = true;
                for p in slice_elems {
                    match p {
                        Pat::Ident(pi) => v.push(Some(pi.ident.to_string())),
                        Pat::Wild(_) => v.push(None),
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
                ok.then_some(v)
            }
            _ => None,
        };
        if let Some(bind_names) = bind_names {
            for n in bind_names.iter().flatten() {
                reject_reserved_ident(n, ctx, "map_or input binding")?;
            }
            let def_ty = infer_expr_type(&mc.args[0], ctx).or(expected);
            let def_s = lower_expr(&mc.args[0], ctx, def_ty)?;
            let snap = ctx.snapshot_scope();
            for (bopt, ptr) in bind_names.iter().zip(&slot.blood_ptrs) {
                if let Some(bname) = bopt {
                    ctx.record_local_rebind(bname);
                    ctx.var_types.remove(bname);
                    ctx.input_buf_bindings.insert(bname.clone(), ptr.clone());
                }
            }
            let body_res = lower_expr(body, ctx, def_ty);
            ctx.restore_scope(snap);
            let body_s = body_res?;
            let null_chk = slot
                .blood_ptrs
                .iter()
                .map(|p| format!("!{p}.is_null()"))
                .collect::<Vec<_>>()
                .join(" && ");
            return Ok(format!("(if {null_chk} {{ {body_s} }} else {{ {def_s} }})"));
        }
    }

    // `arr.map(|x| body)` or `arr2d.map(|[a, b]| body)` on fixed-size arrays
    if method == "map"
        && mc.args.len() == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        if let Some(ValueType::Array(in_elem, n)) = infer_expr_type(&mc.receiver, ctx)
            && let Pat::Ident(pi) = &inputs[0]
        {
            let xname = pi.ident.to_string();
            reject_reserved_ident(&xname, ctx, "array map param")?;
            let arr_s = lower_expr(&mc.receiver, ctx, Some(ValueType::Array(in_elem, n)))?;
            let out_elem_ty = match expected {
                Some(ValueType::Array(e, _)) => Some(ValueType::Elem(e)),
                Some(ValueType::Array2D(e, m, _)) => Some(ValueType::Array(e, m)),
                _ => None,
            };
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&xname);
            ctx.var_types
                .insert(xname.clone(), ValueType::Elem(in_elem));
            let inferred_out = out_elem_ty
                .or_else(|| infer_expr_type(body, ctx))
                .unwrap_or(ValueType::Elem(in_elem));
            let body_res = lower_expr(body, ctx, Some(inferred_out));
            ctx.restore_scope(snap);
            let body_s = body_res?;
            let lid = ctx.alloc_loop_id();
            let zero = inferred_out
                .default_zero_blood(&ctx.helpers)
                .ok_or_else(|| {
                    LowerError::UnsupportedConstruct(
                        "array `.map()` output element type lacks zero initializer".into(),
                    )
                })?;
            let out_arr_ty = match inferred_out {
                ValueType::Elem(e) => format!("[{}; {n}]", e.blood_name(&ctx.helpers)),
                ValueType::Array(e, m) => format!("[[{}; {m}]; {n}]", e.blood_name(&ctx.helpers)),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "unsupported array `.map()` output element type".into(),
                    ));
                }
            };
            return Ok(format!(
                "{{ let __msrc_{lid} = {arr_s}\n\
                 let __mdst_{lid}: {out_arr_ty} = [{zero}; {n}]\n\
                 let __mi_{lid}: u64 = 0u64\n\
                 while __mi_{lid} < {n}u64 {{\n\
                     let {xname}: {} = __msrc_{lid}[__mi_{lid}]\n\
                     __mdst_{lid}[__mi_{lid}] = {body_s}\n\
                     __mi_{lid} += 1u64\n\
                 }}\n\
                 __mdst_{lid} }}",
                in_elem.blood_name(&ctx.helpers),
            ));
        }
        if let Some(ValueType::Array2D(in_elem, inner_m, n)) = infer_expr_type(&mc.receiver, ctx)
            && let Pat::Slice(PatSlice { elems: se, .. }) = &inputs[0]
            && se.len() == inner_m
        {
            let bnames: Vec<Option<String>> = se
                .iter()
                .map(|p| match p {
                    Pat::Ident(pi) => Ok(Some(pi.ident.to_string())),
                    Pat::Wild(_) => Ok(None),
                    _ => Err(LowerError::UnsupportedConstruct(
                        "complex slice pattern in 2D array `.map()`".into(),
                    )),
                })
                .collect::<Result<_, _>>()?;
            for b in bnames.iter().flatten() {
                reject_reserved_ident(b, ctx, "array2d map param")?;
            }
            let arr_s = lower_expr(
                &mc.receiver,
                ctx,
                Some(ValueType::Array2D(in_elem, inner_m, n)),
            )?;
            let out_elem_ty = match expected {
                Some(ValueType::Array(e, _)) => Some(ValueType::Elem(e)),
                Some(ValueType::Array2D(e, m, _)) => Some(ValueType::Array(e, m)),
                _ => None,
            };
            let snap = ctx.snapshot_scope();
            for b in bnames.iter().flatten() {
                ctx.record_local_rebind(b);
                ctx.var_types.insert(b.clone(), ValueType::Elem(in_elem));
            }
            let inferred_out = out_elem_ty
                .or_else(|| infer_expr_type(body, ctx))
                .unwrap_or(ValueType::Array(in_elem, inner_m));
            let body_res = lower_expr(body, ctx, Some(inferred_out));
            ctx.restore_scope(snap);
            let body_s = body_res?;
            let lid = ctx.alloc_loop_id();
            let zero = inferred_out
                .default_zero_blood(&ctx.helpers)
                .ok_or_else(|| {
                    LowerError::UnsupportedConstruct(
                        "2D array `.map()` output element type lacks zero initializer".into(),
                    )
                })?;
            let out_arr_ty = match inferred_out {
                ValueType::Elem(e) => format!("[{}; {n}]", e.blood_name(&ctx.helpers)),
                ValueType::Array(e, m) => format!("[[{}; {m}]; {n}]", e.blood_name(&ctx.helpers)),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "unsupported 2D array `.map()` output element type".into(),
                    ));
                }
            };
            let mut unpack = String::new();
            for (k, bopt) in bnames.iter().enumerate() {
                if let Some(b) = bopt {
                    writeln!(
                        unpack,
                        "    let {b}: {} = __mrow_{lid}[{k}u64]",
                        in_elem.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
            }
            return Ok(format!(
                "{{ let __msrc_{lid} = {arr_s}\n\
                 let __mdst_{lid}: {out_arr_ty} = [{zero}; {n}]\n\
                 let __mi_{lid}: u64 = 0u64\n\
                 while __mi_{lid} < {n}u64 {{\n\
                     let __mrow_{lid} = __msrc_{lid}[__mi_{lid}]\n\
                 {unpack}\
                     __mdst_{lid}[__mi_{lid}] = {body_s}\n\
                     __mi_{lid} += 1u64\n\
                 }}\n\
                 __mdst_{lid} }}"
            ));
        }
    }

    // `(lo..hi).map(|j| body).sum()` on integer ranges
    if method == "sum"
        && mc.args.is_empty()
        && let Expr::MethodCall(mc_map) = &*mc.receiver
        && mc_map.method == "map"
        && mc_map.args.len() == 1
        && let Expr::Paren(ExprParen { expr: inner, .. }) = &*mc_map.receiver
        && let Expr::Range(ExprRange {
            start: Some(lo),
            limits,
            end: Some(hi),
            ..
        }) = &**inner
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc_map.args[0]
        && inputs.len() == 1
        && let Pat::Ident(PatIdent { ident: k_ident, .. }) = &inputs[0]
    {
        let kname = k_ident.to_string();
        reject_reserved_ident(&kname, ctx, "range sum param")?;
        let idx_elem = infer_expr_type(lo, ctx)
            .or_else(|| infer_expr_type(hi, ctx))
            .and_then(ValueType::scalar)
            .unwrap_or(ElemType::I32);
        let idx_ty = ValueType::Elem(idx_elem);
        let acc_elem = expected
            .and_then(ValueType::scalar)
            .unwrap_or(ElemType::F64);
        let acc_ty = ValueType::Elem(acc_elem);
        let lo_s = lower_expr(lo, ctx, Some(idx_ty))?;
        let hi_s = lower_expr(hi, ctx, Some(idx_ty))?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&kname);
        ctx.var_types.insert(kname.clone(), idx_ty);
        let body_res = lower_expr(body, ctx, Some(acc_ty));
        ctx.restore_scope(snap);
        let body_s = body_res?;
        let cmp = match limits {
            RangeLimits::HalfOpen(_) => "<",
            RangeLimits::Closed(_) => "<=",
        };
        let one = match idx_elem {
            ElemType::I32 => "1i32",
            ElemType::U32 => "1u32",
            _ => "1u64",
        };
        let zero = match acc_elem {
            ElemType::F32 => "0.0f32",
            _ => "0.0",
        };
        let idx_bt = idx_elem.blood_name(&ctx.helpers);
        let acc_bt = acc_elem.blood_name(&ctx.helpers);
        return Ok(format!(
            "{{ let __slo_{lid}: {idx_bt} = {lo_s}\n\
             let __shi_{lid}: {idx_bt} = {hi_s}\n\
             let __sacc_{lid}: {acc_bt} = {zero}\n\
             let __si_{lid}: {idx_bt} = __slo_{lid}\n\
             while __si_{lid} {cmp} __shi_{lid} {{\n\
                 let {kname}: {idx_bt} = __si_{lid}\n\
                 __sacc_{lid} = __sacc_{lid} + ({body_s})\n\
                 __si_{lid} += {one}\n\
             }}\n\
             __sacc_{lid} }}"
        ));
    }

    // `buf.is_empty()` on planar input/output buffer or stereo port slice
    if ctx.current_fn_is_process_planar && method == "is_empty" && mc.args.is_empty() {
        if map_input_buf(&mc.receiver, ctx).is_some() || map_output_buf(&mc.receiver, ctx).is_some()
        {
            return Ok("(frames == 0u64)".to_string());
        }
        if let Some(pname) = expr_ident_name(&mc.receiver)
            && !ctx.shadowed_planar_args.contains(&pname)
            && (ctx.port_plan.find_input_by_param(&pname).is_some()
                || ctx.port_plan.find_output_by_param(&pname).is_some()
                || ctx.active_opt_output_ports.contains_key(&pname))
        {
            return Ok("false".to_string());
        }
    }

    // `(lo..hi).all(|k| body)` on integer range
    if method == "all"
        && mc.args.len() == 1
        && let Expr::Paren(ExprParen { expr: inner, .. }) = &*mc.receiver
        && let Expr::Range(ExprRange {
            start: Some(lo),
            limits,
            end: Some(hi),
            ..
        }) = &**inner
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
        && let Pat::Ident(PatIdent { ident: k_ident, .. }) = &inputs[0]
    {
        let kname = k_ident.to_string();
        reject_reserved_ident(&kname, ctx, "range all closure param")?;
        let lo_s = lower_expr(lo, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let hi_s = lower_expr(hi, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&kname);
        ctx.var_types
            .insert(kname.clone(), ValueType::Elem(ElemType::U64));
        let body_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
        ctx.restore_scope(snap);
        let body_s = body_res?;
        let cmp = match limits {
            RangeLimits::HalfOpen(_) => "<",
            RangeLimits::Closed(_) => "<=",
        };
        return Ok(format!(
            "{{ let __rlo_{lid}: u64 = {lo_s}\n\
             let __rhi_{lid}: u64 = {hi_s}\n\
             let __rok_{lid}: bool = true\n\
             let __ri_{lid}: u64 = __rlo_{lid}\n\
             while __ri_{lid} {cmp} __rhi_{lid} {{\n\
                 let {kname}: u64 = __ri_{lid}\n\
                 if !({body_s}) {{ __rok_{lid} = false; break }}\n\
                 __ri_{lid} += 1u64\n\
             }}\n\
             __rok_{lid} }}"
        ));
    }

    // `a.iter().zip(b).zip(c).all(|((x, y), z)| body)` on three fixed-size arrays
    if method == "all"
        && mc.args.len() == 1
        && let Expr::MethodCall(mc_zip2) = &*mc.receiver
        && mc_zip2.method == "zip"
        && mc_zip2.args.len() == 1
        && let Expr::MethodCall(mc_zip1) = &*mc_zip2.receiver
        && mc_zip1.method == "zip"
        && mc_zip1.args.len() == 1
        && let Expr::MethodCall(mc_iter) = &*mc_zip1.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(ValueType::Array(elem_a, len_a)) = infer_expr_type(&mc_iter.receiver, ctx)
        && let Some(ValueType::Array(elem_b, len_b)) = infer_expr_type(&mc_zip1.args[0], ctx)
        && let Some(ValueType::Array(elem_c, len_c)) = infer_expr_type(&mc_zip2.args[0], ctx)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
        && let Pat::Tuple(PatTuple { elems: outer_p, .. }) = &inputs[0]
        && outer_p.len() == 2
        && let Pat::Tuple(PatTuple { elems: inner_p, .. }) = &outer_p[0]
        && inner_p.len() == 2
    {
        let extract_id = |p: &Pat| -> Option<String> {
            match p {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => Some(pi.ident.to_string()),
                    _ => None,
                },
                _ => None,
            }
        };
        if let (Some(aname), Some(bname), Some(cname)) = (
            extract_id(&inner_p[0]),
            extract_id(&inner_p[1]),
            extract_id(&outer_p[1]),
        ) {
            reject_reserved_ident(&aname, ctx, "zip3 all param")?;
            reject_reserved_ident(&bname, ctx, "zip3 all param")?;
            reject_reserved_ident(&cname, ctx, "zip3 all param")?;
            let n = len_a.min(len_b).min(len_c);
            let arr_a = lower_expr(&mc_iter.receiver, ctx, None)?;
            let arr_b = lower_expr(&mc_zip1.args[0], ctx, None)?;
            let arr_c = lower_expr(&mc_zip2.args[0], ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&aname);
            ctx.record_local_rebind(&bname);
            ctx.record_local_rebind(&cname);
            ctx.var_types.insert(aname.clone(), ValueType::Elem(elem_a));
            ctx.var_types.insert(bname.clone(), ValueType::Elem(elem_b));
            ctx.var_types.insert(cname.clone(), ValueType::Elem(elem_c));
            let body_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
            ctx.restore_scope(snap);
            let body_s = body_res?;
            return Ok(format!(
                "{{ let __za_{lid} = {arr_a}\n\
                 let __zb_{lid} = {arr_b}\n\
                 let __zc_{lid} = {arr_c}\n\
                 let __zok_{lid}: bool = true\n\
                 let __zi_{lid}: u64 = 0u64\n\
                 while __zi_{lid} < {n}u64 {{\n\
                     let {aname}: {} = __za_{lid}[__zi_{lid}]\n\
                     let {bname}: {} = __zb_{lid}[__zi_{lid}]\n\
                     let {cname}: {} = __zc_{lid}[__zi_{lid}]\n\
                     if !({body_s}) {{ __zok_{lid} = false; break }}\n\
                     __zi_{lid} += 1u64\n\
                 }}\n\
                 __zok_{lid} }}",
                elem_a.blood_name(&ctx.helpers),
                elem_b.blood_name(&ctx.helpers),
                elem_c.blood_name(&ctx.helpers),
            ));
        }
    }

    // `a.iter().zip(&b).all(|(x, y)| body)` on two fixed-size arrays
    if method == "all"
        && mc.args.len() == 1
        && let Expr::MethodCall(mc_zip) = &*mc.receiver
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_iter) = &*mc_zip.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(ValueType::Array(elem_a, len_a)) = infer_expr_type(&mc_iter.receiver, ctx)
        && let Some(ValueType::Array(elem_b, len_b)) = infer_expr_type(&mc_zip.args[0], ctx)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
        && let Pat::Tuple(PatTuple { elems: pelems, .. }) = &inputs[0]
        && pelems.len() == 2
    {
        let extract_id = |p: &Pat| -> Option<String> {
            match p {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => Some(pi.ident.to_string()),
                    _ => None,
                },
                _ => None,
            }
        };
        if let (Some(aname), Some(bname)) = (extract_id(&pelems[0]), extract_id(&pelems[1])) {
            reject_reserved_ident(&aname, ctx, "zip all param")?;
            reject_reserved_ident(&bname, ctx, "zip all param")?;
            let n = len_a.min(len_b);
            let arr_a = lower_expr(&mc_iter.receiver, ctx, None)?;
            let arr_b = lower_expr(&mc_zip.args[0], ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&aname);
            ctx.record_local_rebind(&bname);
            ctx.var_types.insert(aname.clone(), ValueType::Elem(elem_a));
            ctx.var_types.insert(bname.clone(), ValueType::Elem(elem_b));
            let body_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
            ctx.restore_scope(snap);
            let body_s = body_res?;
            return Ok(format!(
                "{{ let __za_{lid} = {arr_a}\n\
                 let __zb_{lid} = {arr_b}\n\
                 let __zok_{lid}: bool = true\n\
                 let __zi_{lid}: u64 = 0u64\n\
                 while __zi_{lid} < {n}u64 {{\n\
                     let {aname}: {} = __za_{lid}[__zi_{lid}]\n\
                     let {bname}: {} = __zb_{lid}[__zi_{lid}]\n\
                     if !({body_s}) {{ __zok_{lid} = false; break }}\n\
                     __zi_{lid} += 1u64\n\
                 }}\n\
                 __zok_{lid} }}",
                elem_a.blood_name(&ctx.helpers),
                elem_b.blood_name(&ctx.helpers),
            ));
        }
    }

    // `a[..n].iter().chain(b[..n].iter()).all(|v| body)` on dynamic prefix slices of fixed arrays
    if method == "all"
        && mc.args.len() == 1
        && let Expr::MethodCall(mc_chain) = &*mc.receiver
        && mc_chain.method == "chain"
        && mc_chain.args.len() == 1
        && let Expr::MethodCall(mc_ia) = &*mc_chain.receiver
        && mc_ia.method == "iter"
        && let Expr::MethodCall(mc_ib) = &mc_chain.args[0]
        && mc_ib.method == "iter"
        && let Some((base_a, elem_a, end_a)) = extract_dynamic_array_prefix(&mc_ia.receiver, ctx)
        && let Some((base_b, elem_b, end_b)) = extract_dynamic_array_prefix(&mc_ib.receiver, ctx)
        && elem_a == elem_b
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        let pname_opt = match &inputs[0] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                _ => None,
            },
            _ => None,
        };
        if let Some(pname) = pname_opt {
            reject_reserved_ident(&pname, ctx, "chain all param")?;
            let arr_a = lower_expr(base_a, ctx, None)?;
            let arr_b = lower_expr(base_b, ctx, None)?;
            let len_a_s = lower_expr(end_a, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let len_b_s = lower_expr(end_b, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&pname);
            ctx.var_types.insert(pname.clone(), ValueType::Elem(elem_a));
            let body_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
            ctx.restore_scope(snap);
            let body_s = body_res?;
            let ty_s = elem_a.blood_name(&ctx.helpers);
            return Ok(format!(
                "{{ let __ca_{lid} = {arr_a}\n\
                 let __cb_{lid} = {arr_b}\n\
                 let __na_{lid}: u64 = {len_a_s}\n\
                 let __nb_{lid}: u64 = {len_b_s}\n\
                 let __cok_{lid}: bool = true\n\
                 let __ci_{lid}: u64 = 0u64\n\
                 while __ci_{lid} < __na_{lid} {{\n\
                     let {pname}: {ty_s} = __ca_{lid}[__ci_{lid}]\n\
                     if !({body_s}) {{ __cok_{lid} = false; break }}\n\
                     __ci_{lid} += 1u64\n\
                 }}\n\
                 if __cok_{lid} {{\n\
                     let __cj_{lid}: u64 = 0u64\n\
                     while __cj_{lid} < __nb_{lid} {{\n\
                         let {pname}: {ty_s} = __cb_{lid}[__cj_{lid}]\n\
                         if !({body_s}) {{ __cok_{lid} = false; break }}\n\
                         __cj_{lid} += 1u64\n\
                     }}\n\
                 }}\n\
                 __cok_{lid} }}"
            ));
        }
    }

    // `arr.iter().any(|x| body)` on fixed-size `[T; N]`
    if method == "any"
        && mc.args.len() == 1
        && let Expr::MethodCall(mc_iter) = &*mc.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(ValueType::Array(elem, n)) = infer_expr_type(&mc_iter.receiver, ctx)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        let pname = match &inputs[0] {
            Pat::Ident(pi) => pi.ident.to_string(),
            Pat::Type(pt) => match &*pt.pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `.any()`".into(),
                    ));
                }
            },
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `.any()`".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param in `.any()`".into(),
                ));
            }
        };
        reject_reserved_ident(&pname, ctx, "any closure param")?;
        let arr_s = lower_expr(&mc_iter.receiver, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&pname);
        ctx.var_types.insert(pname.clone(), ValueType::Elem(elem));
        let body_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
        ctx.restore_scope(snap);
        let body_s = body_res?;
        return Ok(format!(
            "{{ let __ya_{lid} = {arr_s}\n\
             let __yok_{lid}: bool = false\n\
             let __yi_{lid}: u64 = 0u64\n\
             while __yi_{lid} < {n}u64 {{\n\
                 let {pname}: {} = __ya_{lid}[__yi_{lid}]\n\
                 if ({body_s}) {{ __yok_{lid} = true; break }}\n\
                 __yi_{lid} += 1u64\n\
             }}\n\
             __yok_{lid} }}",
            elem.blood_name(&ctx.helpers)
        ));
    }

    // `arr.iter().all(|x| body)` on fixed-size `[T; N]`
    if method == "all"
        && mc.args.len() == 1
        && let Expr::MethodCall(mc_iter) = &*mc.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(ValueType::Array(elem, n)) = infer_expr_type(&mc_iter.receiver, ctx)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        let pname = match &inputs[0] {
            Pat::Ident(pi) => pi.ident.to_string(),
            Pat::Type(pt) => match &*pt.pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `.all()`".into(),
                    ));
                }
            },
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `.all()`".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param in `.all()`".into(),
                ));
            }
        };
        reject_reserved_ident(&pname, ctx, "all closure param")?;
        let arr_s = lower_expr(&mc_iter.receiver, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&pname);
        ctx.var_types.insert(pname.clone(), ValueType::Elem(elem));
        let body_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
        ctx.restore_scope(snap);
        let body_s = body_res?;
        return Ok(format!(
            "{{ let __aa_{lid} = {arr_s}\n\
             let __aok_{lid}: bool = true\n\
             let __ai_{lid}: u64 = 0u64\n\
             while __ai_{lid} < {n}u64 {{\n\
                 let {pname}: {} = __aa_{lid}[__ai_{lid}]\n\
                 if !({body_s}) {{ __aok_{lid} = false; break }}\n\
                 __ai_{lid} += 1u64\n\
             }}\n\
             __aok_{lid} }}",
            elem.blood_name(&ctx.helpers)
        ));
    }

    // `self.target.get(id as usize).copied()` -> `if (id).to_u64() < N { __self.target[(id).to_u64()] } else { 0.0f32 / 0.0f32 }`
    if method == "copied"
        && let Expr::MethodCall(inner_get) = &*mc.receiver
        && inner_get.method == "get"
        && inner_get.args.len() == 1
        && let Some(ValueType::Array(ElemType::F32, n)) = infer_expr_type(&inner_get.receiver, ctx)
    {
        let arr = lower_expr(&inner_get.receiver, ctx, None)?;
        let idx = lower_expr(
            &inner_get.args[0],
            ctx,
            Some(ValueType::Elem(ElemType::U64)),
        )?;
        return Ok(format!(
            "if ({idx}) < {n}u64 {{ {arr}[{idx}] }} else {{ 0.0f32 / 0.0f32 }}"
        ));
    }

    // `arr[..N].try_into().unwrap()` on fixed-size `[T; M]` where `N <= M`
    if method == "unwrap"
        && mc.args.is_empty()
        && let Expr::MethodCall(inner_ti) = &*mc.receiver
        && inner_ti.method == "try_into"
        && inner_ti.args.is_empty()
        && let Some((base, _elem, slice_len)) =
            extract_fixed_array_slice_any(&inner_ti.receiver, ctx)
    {
        let base_s = lower_expr(base, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let tmp = format!("__sl_{lid}");
        let items: Vec<String> = (0..slice_len).map(|i| format!("{tmp}[{i}u64]")).collect();
        return Ok(format!(
            "{{ let {tmp} = {base_s}\n [{}] }}",
            items.join(", ")
        ));
    }

    // `arr.map(|x| body)` on fixed-size `[f32; N]` (`N <= 4`)
    if method == "map"
        && mc.args.len() == 1
        && let Some(ValueType::Array(elem, n)) = infer_expr_type(&mc.receiver, ctx)
        && n <= 4
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        let pname = match &inputs[0] {
            Pat::Ident(pi) => pi.ident.to_string(),
            Pat::Type(pt) => match &*pt.pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `.map()`".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param in `.map()`".into(),
                ));
            }
        };
        reject_reserved_ident(&pname, ctx, "map closure param")?;
        let recv_s = lower_expr(&mc.receiver, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let tmp = format!("__map_{lid}");
        let saved_vars = ctx.var_types.clone();
        let saved_closures = ctx.local_closures.clone();
        let saved_in_bufs = ctx.input_buf_bindings.clone();
        let saved_out_bufs = ctx.output_buf_bindings.clone();
        let saved_deref_outs = ctx.deref_out_bindings.clone();
        let saved_shadowed = ctx.shadowed_planar_args.clone();
        let saved_key_active = ctx.key_planar_active;
        let saved_epochs = ctx.binding_epochs.clone();
        ctx.record_local_rebind(&pname);
        ctx.var_types.insert(pname.clone(), ValueType::Elem(elem));
        let body_res = lower_expr(body, ctx, Some(ValueType::Elem(elem)));
        ctx.var_types = saved_vars;
        ctx.local_closures = saved_closures;
        ctx.input_buf_bindings = saved_in_bufs;
        ctx.output_buf_bindings = saved_out_bufs;
        ctx.deref_out_bindings = saved_deref_outs;
        ctx.shadowed_planar_args = saved_shadowed;
        ctx.key_planar_active = saved_key_active;
        ctx.binding_epochs = saved_epochs;
        let body_s = body_res?;
        let items: Vec<String> = (0..n)
            .map(|i| {
                format!(
                    "{{ let {pname}: {} = {tmp}[{i}u64]\n {body_s} }}",
                    elem.blood_name(&ctx.helpers)
                )
            })
            .collect();
        return Ok(format!(
            "{{ let {tmp} = {recv_s}\n [{}] }}",
            items.join(", ")
        ));
    }

    // `buf_a.iter().chain(buf_b[.iter()]).fold(init, |acc, s| body)` on two planar audio buffers
    if ctx.current_fn_is_process_planar
        && method == "fold"
        && mc.args.len() == 2
        && let Expr::MethodCall(mc_chain) = &*mc.receiver
        && mc_chain.method == "chain"
        && mc_chain.args.len() == 1
        && let Expr::MethodCall(mc_ia) = &*mc_chain.receiver
        && mc_ia.method == "iter"
        && mc_ia.args.is_empty()
        && let Some(buf_a) =
            map_input_buf(&mc_ia.receiver, ctx).or_else(|| map_output_buf(&mc_ia.receiver, ctx))
        && let Some(buf_b) = {
            let b_expr = match &mc_chain.args[0] {
                Expr::MethodCall(mc_ib) if mc_ib.method == "iter" && mc_ib.args.is_empty() => {
                    &*mc_ib.receiver
                }
                other => other,
            };
            map_input_buf(b_expr, ctx).or_else(|| map_output_buf(b_expr, ctx))
        }
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
        && inputs.len() == 2
    {
        let extract_pat = |p: &Pat| -> Result<String, LowerError> {
            match p {
                Pat::Ident(pi) => Ok(pi.ident.to_string()),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => Ok(pi.ident.to_string()),
                    _ => Err(LowerError::UnsupportedConstruct(
                        "complex closure param in planar `.chain().fold()`".into(),
                    )),
                },
                _ => Err(LowerError::UnsupportedConstruct(
                    "complex closure param in planar `.chain().fold()`".into(),
                )),
            }
        };
        let acc_name = extract_pat(&inputs[0])?;
        let item_name = extract_pat(&inputs[1])?;
        reject_reserved_ident(&acc_name, ctx, "chain fold accumulator")?;
        reject_reserved_ident(&item_name, ctx, "chain fold sample")?;
        let acc_ty = infer_expr_type(&mc.args[0], ctx)
            .or(expected)
            .unwrap_or(ValueType::Elem(ElemType::F32));
        let init_s = lower_expr(&mc.args[0], ctx, Some(acc_ty))?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&acc_name);
        ctx.record_local_rebind(&item_name);
        ctx.var_types.insert(acc_name.clone(), acc_ty);
        ctx.var_types
            .insert(item_name.clone(), ValueType::Elem(ElemType::F32));
        let body_res = lower_expr(body, ctx, Some(acc_ty));
        ctx.restore_scope(snap);
        let body_s = body_res?;
        let acc_bt = acc_ty.blood_name(&ctx.helpers);
        return Ok(format!(
            "{{ let __facc_{lid}: {acc_bt} = {init_s}\n\
             let __fi_{lid}: u64 = 0u64\n\
             while __fi_{lid} < frames {{\n\
                 let {acc_name}: {acc_bt} = __facc_{lid}\n\
                 let {item_name}: f32 = {buf_a}.read_at(__fi_{lid})\n\
                 __facc_{lid} = {body_s}\n\
                 __fi_{lid} += 1u64\n\
             }}\n\
             __fi_{lid} = 0u64\n\
             while __fi_{lid} < frames {{\n\
                 let {acc_name}: {acc_bt} = __facc_{lid}\n\
                 let {item_name}: f32 = {buf_b}.read_at(__fi_{lid})\n\
                 __facc_{lid} = {body_s}\n\
                 __fi_{lid} += 1u64\n\
             }}\n\
             __facc_{lid} }}"
        ));
    }

    // `arr.iter().fold(init, |acc, item| body)` on fixed-size `[T; N]`
    if method == "fold"
        && mc.args.len() == 2
        && let Expr::MethodCall(mc_iter) = &*mc.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(ValueType::Array(elem, n)) = infer_expr_type(&mc_iter.receiver, ctx)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
        && inputs.len() == 2
    {
        let extract_pat = |p: &Pat| -> Result<String, LowerError> {
            match p {
                Pat::Ident(pi) => Ok(pi.ident.to_string()),
                Pat::Type(pt) => match &*pt.pat {
                    Pat::Ident(pi) => Ok(pi.ident.to_string()),
                    _ => Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `.fold()`".into(),
                    )),
                },
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => Ok(pi.ident.to_string()),
                    _ => Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `.fold()`".into(),
                    )),
                },
                _ => Err(LowerError::UnsupportedConstruct(
                    "complex closure param in `.fold()`".into(),
                )),
            }
        };
        let acc_name = extract_pat(&inputs[0])?;
        let item_name = extract_pat(&inputs[1])?;
        reject_reserved_ident(&acc_name, ctx, "fold accumulator")?;
        reject_reserved_ident(&item_name, ctx, "fold item")?;
        let arr_s = lower_expr(&mc_iter.receiver, ctx, None)?;
        let acc_ty = infer_expr_type(&mc.args[0], ctx)
            .or(expected)
            .unwrap_or(ValueType::Elem(ElemType::F32));
        let init_s = lower_expr(&mc.args[0], ctx, Some(acc_ty))?;
        let lid = ctx.alloc_loop_id();
        let saved_vars = ctx.var_types.clone();
        let saved_closures = ctx.local_closures.clone();
        let saved_in_bufs = ctx.input_buf_bindings.clone();
        let saved_out_bufs = ctx.output_buf_bindings.clone();
        let saved_deref_outs = ctx.deref_out_bindings.clone();
        let saved_shadowed = ctx.shadowed_planar_args.clone();
        let saved_key_active = ctx.key_planar_active;
        let saved_epochs = ctx.binding_epochs.clone();
        ctx.record_local_rebind(&acc_name);
        ctx.record_local_rebind(&item_name);
        ctx.var_types.insert(acc_name.clone(), acc_ty);
        ctx.var_types
            .insert(item_name.clone(), ValueType::Elem(elem));
        let body_res = lower_expr(body, ctx, Some(acc_ty));
        ctx.var_types = saved_vars;
        ctx.local_closures = saved_closures;
        ctx.input_buf_bindings = saved_in_bufs;
        ctx.output_buf_bindings = saved_out_bufs;
        ctx.deref_out_bindings = saved_deref_outs;
        ctx.shadowed_planar_args = saved_shadowed;
        ctx.key_planar_active = saved_key_active;
        ctx.binding_epochs = saved_epochs;
        let body_s = body_res?;
        return Ok(format!(
            "{{ let __fa_{lid} = {arr_s}\n\
             let __facc_{lid}: {} = {init_s}\n\
             let __fi_{lid}: u64 = 0u64\n\
             while __fi_{lid} < {n}u64 {{\n\
                 let {acc_name}: {} = __facc_{lid}\n\
                 let {item_name}: {} = __fa_{lid}[__fi_{lid}]\n\
                 __facc_{lid} = {body_s}\n\
                 __fi_{lid} += 1u64\n\
             }}\n\
             __facc_{lid} }}",
            acc_ty.blood_name(&ctx.helpers),
            acc_ty.blood_name(&ctx.helpers),
            elem.blood_name(&ctx.helpers),
        ));
    }

    // Optional input port helpers (`sidechain.is_some()`, `sync.is_none()`, `pm.is_some()`)
    if ctx.current_fn_is_process_planar
        && (method == "is_some" || method == "is_none")
        && mc.args.is_empty()
        && let Some(rname) = expr_ident_name(&mc.receiver)
        && !ctx.shadowed_planar_args.contains(&rname)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&rname)
        && !slot.blood_ptrs.is_empty()
    {
        if method == "is_none" {
            return Ok(format!("({}.is_null())", slot.blood_ptrs[0]));
        }
        return Ok(format!("(!{}.is_null())", slot.blood_ptrs[0]));
    }

    // `bus_b.is_none_or(|b| block_peak([&b[0][..frames], &b[1][..frames]]) <= thresh)`
    if ctx.current_fn_is_process_planar
        && method == "is_none_or"
        && mc.args.len() == 1
        && let Some(rname) = expr_ident_name(&mc.receiver)
        && !ctx.shadowed_planar_args.contains(&rname)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&rname)
        && slot.chan_count == 2
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
        && let Pat::Ident(PatIdent { ident: b_ident, .. }) = &inputs[0]
        && let Expr::Binary(ExprBinary {
            left, op, right, ..
        }) = &**body
        && matches!(
            op,
            BinOp::Le(_) | BinOp::Lt(_) | BinOp::Ge(_) | BinOp::Gt(_)
        )
        && is_sidechain_block_peak_call(left, &b_ident.to_string())
    {
        let p0 = slot.blood_ptrs[0].clone();
        let p1 = slot.blood_ptrs[1].clone();
        let rhs = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
        let op_s = match op {
            BinOp::Le(_) => "<=",
            BinOp::Lt(_) => "<",
            BinOp::Ge(_) => ">=",
            BinOp::Gt(_) => ">",
            _ => unreachable!(),
        };
        return Ok(format!(
            "({p0}.is_null() || (block_peak_buf({p0}, {p1}, frames) {op_s} {rhs}))"
        ));
    }

    // `bus_b.map_or(default, |bus| bus[channel][frame])`
    if ctx.current_fn_is_process_planar
        && method == "map_or"
        && mc.args.len() == 2
        && let Some(rname) = expr_ident_name(&mc.receiver)
        && !ctx.shadowed_planar_args.contains(&rname)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&rname)
        && slot.chan_count == 2
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
        && inputs.len() == 1
        && let Pat::Ident(PatIdent { ident: b_ident, .. }) = &inputs[0]
        && let Expr::Index(outer_idx) = &**body
        && let Expr::Index(inner_idx) = &*outer_idx.expr
        && expr_ident_name(&inner_idx.expr).as_deref() == Some(b_ident.to_string().as_str())
    {
        let p0 = slot.blood_ptrs[0].clone();
        let p1 = slot.blood_ptrs[1].clone();
        let def_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
        let ch_s = lower_expr(&inner_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let fr_s = lower_expr(&outer_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        return Ok(format!(
            "(if {p0}.is_null() {{ {def_s} }} else if ({ch_s}) == 0u64 {{ {p0}.read_at({fr_s}) }} else {{ {p1}.read_at({fr_s}) }})"
        ));
    }

    // `in_l.len()` / `out_l.len()` inside `process_planar` -> `frames`,
    // and stereo slice port `input.len()` / `output.len()` -> `2u64`
    if ctx.current_fn_is_process_planar && method == "len" && mc.args.is_empty() {
        if map_input_buf(&mc.receiver, ctx).is_some() || map_output_buf(&mc.receiver, ctx).is_some()
        {
            return Ok("frames".to_string());
        }
        if let Some(pname) = expr_ident_name(&mc.receiver)
            && !ctx.shadowed_planar_args.contains(&pname)
            && let Some(slot) = ctx
                .active_opt_output_ports
                .get(&pname)
                .or_else(|| ctx.port_plan.find_input_by_param(&pname))
                .or_else(|| ctx.port_plan.find_output_by_param(&pname))
        {
            return Ok(format!("{}u64", slot.chan_count));
        }
    }

    // `(lo..=hi).contains(&value)` and `(lo..hi).contains(&value)`
    if method == "contains"
        && mc.args.len() == 1
        && let Expr::Paren(ExprParen { expr: inner, .. }) = &*mc.receiver
        && let Expr::Range(ExprRange {
            start: Some(lo),
            limits,
            end: Some(hi),
            ..
        }) = &**inner
    {
        let val_expr = match &mc.args[0] {
            Expr::Reference(r) => &*r.expr,
            other => other,
        };
        let ty = infer_expr_type(val_expr, ctx).or(Some(ValueType::Elem(ElemType::F32)));
        let v = lower_expr(val_expr, ctx, ty)?;
        let lo_s = lower_expr(lo, ctx, ty)?;
        let hi_s = lower_expr(hi, ctx, ty)?;
        let upper_cmp = match limits {
            RangeLimits::Closed(_) => "<=",
            RangeLimits::HalfOpen(_) => "<",
        };
        return Ok(format!("(({v}) >= ({lo_s}) && ({v}) {upper_cmp} ({hi_s}))"));
    }

    // Builtin DSP struct methods: `SleepGate`, `Clock`, `Ring`, `DcBlocker`
    if let Some(ValueType::Elem(elem)) = infer_expr_type(&mc.receiver, ctx) {
        let recv = lower_expr(&mc.receiver, ctx, None)?;
        match (elem, method.as_str()) {
            (ElemType::SleepGate, "skip") => {
                let a = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!(
                    "{{ let __a0 = {a}\n sleep_gate_skip(mut {recv}, __a0) }}"
                ));
            }
            (ElemType::SleepGate, "settle") => {
                let a0 = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let a1 = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let a2 = lower_expr(&mc.args[2], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!(
                    "{{ let __a0 = {a0}\n let __a1 = {a1}\n let __a2 = {a2}\n sleep_gate_settle(mut {recv}, __a0, __a1, __a2) }}"
                ));
            }
            (ElemType::SleepGate, "reset") => return Ok(format!("sleep_gate_reset(mut {recv})")),
            (ElemType::Clock, "clear") => return Ok(format!("clock_clear(mut {recv})")),
            (ElemType::Clock, "advance") => {
                let a = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!(
                    "{{ let __a0 = {a}\n clock_advance(mut {recv}, __a0) }}"
                ));
            }
            (ElemType::Ring, "read") => {
                let clk = lower_expr(&mc.args[0], ctx, None)?;
                let d = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!("ring_read({recv}, {clk}, {d})"));
            }
            (ElemType::Ring, "read_int") => {
                let clk = lower_expr(&mc.args[0], ctx, None)?;
                let w = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!("ring_read_int({recv}, {clk}, {w})"));
            }
            (ElemType::Ring, "put") => {
                let clk = lower_expr(&mc.args[0], ctx, None)?;
                let v = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!("ring_put({recv}, {clk}, {v})"));
            }
            (ElemType::Ring, "seal") => {
                let clk = lower_expr(&mc.args[0], ctx, None)?;
                return Ok(format!("ring_seal({recv}, {clk})"));
            }
            (ElemType::Ring, "max_delay") => return Ok(format!("ring_max_delay({recv})")),
            (ElemType::DcBlocker, "process") => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!(
                    "{{ let __a0 = {x}\n dc_blocker_process(mut {recv}, __a0) }}"
                ));
            }
            (ElemType::DcBlocker, "reset") => return Ok(format!("dc_blocker_reset(mut {recv})")),
            (ElemType::DcBlocker, "level") => return Ok(format!("dc_blocker_level({recv})")),
            (ElemType::QuadraturePhasor, "step") => {
                return Ok(format!("quad_phasor_step(mut {recv})"));
            }
            (ElemType::Decimator2x, "reset") => {
                return Ok(format!("decimator2x_reset(mut {recv})"));
            }
            (ElemType::Decimator2x, "process") if mc.args.len() == 1 => {
                let s = lower_expr(
                    &mc.args[0],
                    ctx,
                    Some(ValueType::Array2D(ElemType::F32, 2, 2)),
                )?;
                return Ok(format!("decimator2x_process(mut {recv}, {s})"));
            }
            (ElemType::Decimator4x, "reset") => {
                return Ok(format!("decimator4x_reset(mut {recv})"));
            }
            (ElemType::Decimator4x, "process") if mc.args.len() == 1 => {
                let s = lower_expr(
                    &mc.args[0],
                    ctx,
                    Some(ValueType::Array2D(ElemType::F32, 2, 4)),
                )?;
                return Ok(format!("decimator4x_process(mut {recv}, {s})"));
            }
            (ElemType::Oversampler2x, "reset") => {
                return Ok(format!("oversampler2x_reset(mut {recv})"));
            }
            (ElemType::Oversampler2x, "latency_samples") => {
                return Ok(format!("oversampler2x_latency({recv})"));
            }
            (ElemType::Oversampler4x, "reset") => {
                return Ok(format!("oversampler4x_reset(mut {recv})"));
            }
            (ElemType::Oversampler4x, "latency_samples") => {
                return Ok(format!("oversampler4x_latency({recv})"));
            }
            (ElemType::Simd4, "to_array") => return Ok(format!("simd4_to_array({recv})")),
            (ElemType::Simd4, "mul_add") if mc.args.len() == 2 => {
                let b = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::Simd4)))?;
                let c = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::Simd4)))?;
                return Ok(format!("simd4_mul_add({recv}, {b}, {c})"));
            }
            (ElemType::Simd4, "max") if mc.args.len() == 1 => {
                let b = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::Simd4)))?;
                return Ok(format!("simd4_max({recv}, {b})"));
            }
            (ElemType::Simd4, "sqrt") => return Ok(format!("simd4_sqrt({recv})")),
            (ElemType::Simd4, "hsum") => return Ok(format!("simd4_hsum({recv})")),
            (ElemType::Simd4, "store") if mc.args.len() == 1 => {
                let inner = match &mc.args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                if let Some(cname) = expr_ident_name(inner)
                    && let Some((true, ptr, off)) = ctx.chunk4_cursor.get(&cname).cloned()
                {
                    let lid = ctx.alloc_loop_id();
                    return Ok(format!(
                        "{{ let __st_{lid}: Simd4 = {recv}\n\
                         {ptr}.write_at({off}, __st_{lid}.v[0u64])\n\
                         {ptr}.write_at({off} + 1u64, __st_{lid}.v[1u64])\n\
                         {ptr}.write_at({off} + 2u64, __st_{lid}.v[2u64])\n\
                         {ptr}.write_at({off} + 3u64, __st_{lid}.v[3u64]) }}"
                    ));
                }
                let dst = lower_expr(inner, ctx, Some(ValueType::Array(ElemType::F32, 4)))?;
                return Ok(format!("{dst} = simd4_to_array({recv})"));
            }
            (ElemType::Helper(hidx), mname)
                if ctx.helpers[hidx].method_mut_self.contains_key(mname) =>
            {
                let hname = ctx.helpers[hidx].name.clone();
                let is_mut = ctx.helpers[hidx].method_mut_self[mname];
                let has_slice_io = ctx.helpers[hidx].method_has_slice_io.contains(mname);
                let target_mname =
                    if let Some(cval) = extract_method_turbofish_usize(mc, &ctx.int_consts) {
                        format!("{mname}_{cval}")
                    } else {
                        mname.to_string()
                    };
                let ptypes = ctx.helpers[hidx]
                    .method_param_types
                    .get(mname)
                    .cloned()
                    .unwrap_or_default();
                let pmut = ctx.helpers[hidx]
                    .method_param_mut
                    .get(mname)
                    .cloned()
                    .unwrap_or_default();
                let mut lets = String::new();
                let mut arg_list = Vec::with_capacity(mc.args.len() + 2);
                if is_mut {
                    arg_list.push(format!("mut {recv}"));
                } else {
                    arg_list.push(recv);
                }
                let lid = ctx.alloc_loop_id();
                let mut scalar_idx = 0usize;
                let mut slice_len_arg: Option<String> = None;
                for (idx, a) in mc.args.iter().enumerate() {
                    if has_slice_io && let Some(aname) = expr_ident_name(a) {
                        if let Some((ptr, _, len)) = ctx.subslice_input_bindings.get(&aname) {
                            arg_list.push(ptr.clone());
                            slice_len_arg.get_or_insert_with(|| len.clone());
                            continue;
                        }
                        if let Some((ptr, _, len)) = ctx.subslice_output_bindings.get(&aname) {
                            arg_list.push(ptr.clone());
                            slice_len_arg.get_or_insert_with(|| len.clone());
                            continue;
                        }
                        if let Some(ptr) = ctx.input_buf_bindings.get(&aname) {
                            arg_list.push(ptr.clone());
                            slice_len_arg.get_or_insert_with(|| "frames".to_string());
                            continue;
                        }
                        if let Some(ptr) = ctx.output_buf_bindings.get(&aname) {
                            arg_list.push(ptr.clone());
                            slice_len_arg.get_or_insert_with(|| "frames".to_string());
                            continue;
                        }
                    }
                    let ty_hint = ptypes
                        .get(scalar_idx)
                        .copied()
                        .or_else(|| infer_expr_type(a, ctx));
                    let lowered = lower_expr(a, ctx, ty_hint)?;
                    if pmut.get(scalar_idx).copied().unwrap_or(false) {
                        arg_list.push(format!("mut {lowered}"));
                    } else if is_mut {
                        let tmp = format!("__ha_{lid}_{idx}");
                        writeln!(lets, "let {tmp} = {lowered}").unwrap();
                        arg_list.push(tmp);
                    } else {
                        arg_list.push(lowered);
                    }
                    scalar_idx += 1;
                }
                if has_slice_io {
                    arg_list.push(slice_len_arg.unwrap_or_else(|| "frames".to_string()));
                }
                if lets.is_empty() {
                    return Ok(format!("h_{hname}_{target_mname}({})", arg_list.join(", ")));
                }
                return Ok(format!(
                    "{{ {lets} h_{hname}_{target_mname}({}) }}",
                    arg_list.join(", ")
                ));
            }
            _ => {}
        }
    }

    // `self.planar_helper([in_l, in_r], [&mut *out_l, &mut *out_r])` calls
    if ctx.current_fn_is_process_planar
        && expr_ident_name(&mc.receiver).as_deref() == Some("self")
        && ctx.planar_helper_methods.contains(&method)
        && mc.args.len() == 2
    {
        let extract_pair = |e: &Expr, is_out: bool, ctx: &EmitCtx| -> Option<(String, String)> {
            let resolve = |el: &Expr| -> Option<String> {
                let inner = match el {
                    Expr::Reference(r) => match &*r.expr {
                        Expr::Unary(ExprUnary {
                            op: UnOp::Deref(_),
                            expr: d,
                            ..
                        }) => &**d,
                        other => other,
                    },
                    other => other,
                };
                if is_out {
                    map_output_buf(inner, ctx)
                } else {
                    map_input_buf(inner, ctx)
                }
            };
            if let Expr::Array(arr) = e
                && arr.elems.len() == 2
            {
                return Some((resolve(&arr.elems[0])?, resolve(&arr.elems[1])?));
            }
            if let Some(pname) = expr_ident_name(e)
                && !ctx.shadowed_planar_args.contains(&pname)
            {
                let slot = if is_out {
                    ctx.port_plan.find_output_by_param(&pname)
                } else {
                    ctx.port_plan.find_input_by_param(&pname)
                };
                if let Some(slot) = slot
                    && slot.chan_count == 2
                {
                    return Some((slot.blood_ptrs[0].clone(), slot.blood_ptrs[1].clone()));
                }
            }
            None
        };
        if let (Some((il, ir)), Some((ol, or))) = (
            extract_pair(&mc.args[0], false, ctx),
            extract_pair(&mc.args[1], true, ctx),
        ) {
            return Ok(format!(
                "dsp_{method}(mut __self, {il}, {ir}, {ol}, {or}, frames)"
            ));
        }
    }

    // `self.helper(...)` calls (hoist read args to avoid aliasing `mut __self`)
    if expr_ident_name(&mc.receiver).as_deref() == Some("self")
        && ctx.known_methods.contains(&method)
    {
        let is_mut = ctx.method_mut_self.get(&method).copied().unwrap_or(false);
        let lid = ctx.alloc_loop_id();
        let mut lets = String::new();
        let mut arg_list = Vec::new();
        if is_mut {
            arg_list.push("mut __self".to_string());
        } else {
            arg_list.push("__self".to_string());
        }
        for (idx, a) in mc.args.iter().enumerate() {
            let lowered = lower_expr(a, ctx, None)?;
            if is_mut {
                let tmp = format!("__sa_{lid}_{idx}");
                writeln!(lets, "let {tmp} = {lowered}").unwrap();
                arg_list.push(tmp);
            } else {
                arg_list.push(lowered);
            }
        }
        if lets.is_empty() {
            return Ok(format!("dsp_{method}({})", arg_list.join(", ")));
        }
        return Ok(format!(
            "{{ {lets} dsp_{method}({}) }}",
            arg_list.join(", ")
        ));
    }

    // `node.helper(...)` on local struct instance in `new()`
    if let Some(var) = expr_ident_name(&mc.receiver)
        && ctx.known_methods.contains(&method)
    {
        let mut arg_list = Vec::new();
        if ctx.method_mut_self.get(&method).copied().unwrap_or(false) {
            arg_list.push(format!("mut {var}"));
        } else {
            arg_list.push(var);
        }
        for a in &mc.args {
            arg_list.push(lower_expr(a, ctx, None)?);
        }
        return Ok(format!("dsp_{method}({})", arg_list.join(", ")));
    }

    let recv_ty = infer_expr_type(&mc.receiver, ctx).or(expected);
    let recv_scalar = recv_ty.and_then(ValueType::scalar);
    let recv = lower_expr(&mc.receiver, ctx, recv_ty)?;

    match method.as_str() {
        "is_finite" => Ok(format!("is_finite_f32({recv})")),
        "is_nan" => Ok(format!("(({recv}) != ({recv}))")),
        "saturating_add" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            Ok(format!("sat_add_u64({recv}, {a})"))
        }
        "abs" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("abs_f64({recv})")),
            _ => Ok(format!("abs_f32({recv})")),
        },
        "min" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, recv_ty)?;
            match recv_scalar {
                Some(ElemType::U32) => Ok(format!("min_u32({recv}, {a})")),
                Some(ElemType::I32) => Ok(format!("min_i32({recv}, {a})")),
                Some(ElemType::U64) => Ok(format!("min_u64({recv}, {a})")),
                Some(ElemType::F64) => Ok(format!("min_f64({recv}, {a})")),
                _ => Ok(format!("min_f32({recv}, {a})")),
            }
        }
        "max" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, recv_ty)?;
            match recv_scalar {
                Some(ElemType::U32) => Ok(format!("max_u32({recv}, {a})")),
                Some(ElemType::I32) => Ok(format!("max_i32({recv}, {a})")),
                Some(ElemType::U64) => Ok(format!("max_u64({recv}, {a})")),
                Some(ElemType::F64) => Ok(format!("max_f64({recv}, {a})")),
                _ => Ok(format!("max_f32({recv}, {a})")),
            }
        }
        "clamp" if mc.args.len() == 2 => {
            let lo = lower_expr(&mc.args[0], ctx, recv_ty)?;
            let hi = lower_expr(&mc.args[1], ctx, recv_ty)?;
            match recv_scalar {
                Some(ElemType::I32) => Ok(format!("clamp_i32({recv}, {lo}, {hi})")),
                Some(ElemType::U32) => Ok(format!("clamp_u32({recv}, {lo}, {hi})")),
                Some(ElemType::U64) => Ok(format!("clamp_u64({recv}, {lo}, {hi})")),
                Some(ElemType::F64) => Ok(format!("clamp_f64({recv}, {lo}, {hi})")),
                _ => Ok(format!("clamp_f32({recv}, {lo}, {hi})")),
            }
        }
        "exp" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.exp({recv})")),
            // Evaluate `f32::exp` via `f64` then round to `f32` so `1.0 - (-1.0 / tau).exp()`
            // matches correctly-rounded libm `expf` without catastrophic cancellation drift.
            _ => Ok(format!("std.f64.exp(({recv}).to_f64()).to_f32()")),
        },
        "powf" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, recv_ty)?;
            match recv_scalar {
                Some(ElemType::F64) => Ok(format!("std.f64.pow({recv}, {a})")),
                // Evaluate `f32::powf` via `f64` then round to `f32` to match libm `powf`
                // without ULP drift in dB-to-linear / EQ coefficient calculations.
                _ => Ok(format!(
                    "std.f64.pow(({recv}).to_f64(), ({a}).to_f64()).to_f32()"
                )),
            }
        }
        "powi" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::I32)))?;
            match recv_scalar {
                Some(ElemType::F64) => Ok(format!("powi_f64({recv}, {a})")),
                _ => Ok(format!("powi_f32({recv}, {a})")),
            }
        }
        "log10" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.log10({recv})")),
            _ => Ok(format!("std.f32.log10({recv})")),
        },
        "tanh" => Ok(format!("std.f32.tanh({recv})")),
        "cosh" => Ok(format!("cosh_f64({recv})")),
        "ln_1p" => Ok(format!("ln_1p_f32({recv})")),
        "atan" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.atan({recv})")),
            _ => Ok(format!("std.f32.atan({recv})")),
        },
        "tan" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.tan({recv})")),
            _ => Ok(format!("std.f32.tan({recv})")),
        },
        "sin" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.sin({recv})")),
            _ => Ok(format!("std.f32.sin({recv})")),
        },
        "cos" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.cos({recv})")),
            _ => Ok(format!("std.f32.cos({recv})")),
        },
        "sin_cos" => {
            let lid = ctx.alloc_loop_id();
            match recv_scalar {
                Some(ElemType::F64) => Ok(format!(
                    "{{ let __sc_{lid}: f64 = {recv}\n (std.f64.sin(__sc_{lid}), std.f64.cos(__sc_{lid})) }}"
                )),
                _ => Ok(format!(
                    "{{ let __sc_{lid}: f32 = {recv}\n (std.f32.sin(__sc_{lid}), std.f32.cos(__sc_{lid})) }}"
                )),
            }
        }
        "fract" => {
            let lid = ctx.alloc_loop_id();
            match recv_scalar {
                Some(ElemType::F64) => Ok(format!(
                    "{{ let __fr_{lid}: f64 = {recv}\n __fr_{lid} - std.f64.trunc(__fr_{lid}) }}"
                )),
                _ => Ok(format!(
                    "{{ let __fr_{lid}: f32 = {recv}\n __fr_{lid} - std.f32.trunc(__fr_{lid}) }}"
                )),
            }
        }
        "sqrt" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.sqrt({recv})")),
            _ => Ok(format!("std.f32.sqrt({recv})")),
        },
        "round" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.round({recv})")),
            _ => Ok(format!("std.f32.round({recv})")),
        },
        "floor" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.floor({recv})")),
            _ => Ok(format!("std.f32.floor({recv})")),
        },
        "ceil" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.ceil({recv})")),
            _ => Ok(format!("std.f32.ceil({recv})")),
        },
        "to_radians" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("(({recv}) * (PI_F64 / 180.0))")),
            _ => Ok(format!("to_radians_f32({recv})")),
        },
        "rem_euclid" if mc.args.len() == 1 => {
            let b = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F64)))?;
            Ok(format!("rem_euclid_f64({recv}, {b})"))
        }
        _ => Err(LowerError::UnsupportedConstruct(format!(
            "method `.{method}()`"
        ))),
    }
}

fn lower_lit(lit: &Lit, expected: Option<ElemType>) -> Result<String, LowerError> {
    match lit {
        Lit::Float(lf) => {
            let digits = lf.base10_digits();
            let suf = lf.suffix();
            if suf == "f64" || (suf.is_empty() && expected == Some(ElemType::F64)) {
                Ok(digits.to_string())
            } else {
                Ok(format!("{digits}f32"))
            }
        }
        Lit::Int(li) => {
            let digits = li.base10_digits();
            let suf = li.suffix();
            let ty = match suf {
                "u8" => ElemType::U8,
                "u32" => ElemType::U32,
                "i32" => ElemType::I32,
                "usize" | "u64" => ElemType::U64,
                "f32" => ElemType::F32,
                "f64" => ElemType::F64,
                "" => expected.unwrap_or(ElemType::U32),
                other => {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "integer suffix `{other}`"
                    )));
                }
            };
            match ty {
                ElemType::F32 => Ok(format!("{digits}.0f32")),
                ElemType::F64 => Ok(format!("{digits}.0")),
                ElemType::U8 => Ok(format!("{digits}u8")),
                ElemType::U32 => Ok(format!("{digits}u32")),
                ElemType::I32 => Ok(format!("{digits}i32")),
                ElemType::U64 => Ok(format!("{digits}u64")),
                _ => Err(LowerError::UnsupportedConstruct(
                    "int literal as non-numeric".into(),
                )),
            }
        }
        Lit::Bool(lb) => Ok(if lb.value { "true" } else { "false" }.to_string()),
        _ => Err(LowerError::UnsupportedConstruct(
            "unsupported literal".into(),
        )),
    }
}

fn infer_expr_type(expr: &Expr, ctx: &EmitCtx) -> Option<ValueType> {
    match expr {
        Expr::Lit(ExprLit { lit, .. }) => match lit {
            Lit::Float(lf) => match lf.suffix() {
                "f64" => Some(ValueType::Elem(ElemType::F64)),
                "f32" => Some(ValueType::Elem(ElemType::F32)),
                _ => None,
            },
            Lit::Int(li) => match li.suffix() {
                "u8" => Some(ValueType::Elem(ElemType::U8)),
                "u32" => Some(ValueType::Elem(ElemType::U32)),
                "i32" => Some(ValueType::Elem(ElemType::I32)),
                "usize" | "u64" => Some(ValueType::Elem(ElemType::U64)),
                _ => None,
            },
            Lit::Bool(_) => Some(ValueType::Elem(ElemType::Bool)),
            _ => None,
        },
        Expr::Path(ExprPath { path, .. }) => {
            let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
            let joined = segs.join("::");
            match joined.as_str() {
                "std::f64::consts::PI"
                | "std::f64::consts::TAU"
                | "std::f64::consts::SQRT_2"
                | "f64::NAN" => {
                    return Some(ValueType::Elem(ElemType::F64));
                }
                "std::f32::consts::PI"
                | "std::f32::consts::TAU"
                | "std::f32::consts::FRAC_1_SQRT_2"
                | "std::f32::consts::FRAC_1_PI"
                | "std::f32::consts::FRAC_2_PI"
                | "std::f32::consts::FRAC_PI_2"
                | "std::f32::consts::FRAC_PI_4"
                | "std::f32::consts::SQRT_2"
                | "FRAC_1_SQRT_2"
                | "FRAC_1_PI"
                | "FRAC_2_PI"
                | "FRAC_PI_2"
                | "FRAC_PI_4"
                | "f32::NAN"
                | "SILENCE" => return Some(ValueType::Elem(ElemType::F32)),
                "TAU" => {
                    return Some(ValueType::Elem(if ctx.tau_is_f64 {
                        ElemType::F64
                    } else {
                        ElemType::F32
                    }));
                }
                "self" => {
                    return ctx
                        .active_helper_struct
                        .map(|hidx| ValueType::Elem(ElemType::Helper(hidx)));
                }
                "SQRT_2" => {
                    return Some(ValueType::Elem(if ctx.sqrt_2_is_f32 {
                        ElemType::F32
                    } else {
                        ElemType::F64
                    }));
                }
                "PI" => {
                    return Some(ValueType::Elem(if ctx.pi_is_f64 {
                        ElemType::F64
                    } else {
                        ElemType::F32
                    }));
                }
                _ => {}
            }
            let id = segs.last()?;
            ctx.mut_ref_aliases
                .get(id)
                .map(|(vt, _)| *vt)
                .or_else(|| ctx.var_types.get(id).copied())
                .or_else(|| ctx.const_types.get(id).copied())
        }
        Expr::Field(ExprField { base, member, .. }) => {
            if let Some(bname) = expr_ident_name(base)
                && (bname == "self" || ctx.local_self_vars.contains(&bname))
                && let Member::Named(id) = member
            {
                return ctx.current_self_field_types().get(&id.to_string()).copied();
            }
            if let Member::Named(id) = member
                && let Some(ValueType::Elem(ElemType::Helper(hidx))) = infer_expr_type(base, ctx)
            {
                return ctx.helpers[hidx].field_types.get(&id.to_string()).copied();
            }
            if let Member::Unnamed(idx) = member {
                match infer_expr_type(base, ctx) {
                    Some(ValueType::Tuple2(a, b)) => {
                        return match idx.index {
                            0 => Some(ValueType::Elem(a)),
                            1 => Some(ValueType::Elem(b)),
                            _ => None,
                        };
                    }
                    Some(ValueType::Tuple3(a, b, c)) => {
                        return match idx.index {
                            0 => Some(ValueType::Elem(a)),
                            1 => Some(ValueType::Elem(b)),
                            2 => Some(ValueType::Elem(c)),
                            _ => None,
                        };
                    }
                    Some(ValueType::Tuple4(a, b, c, d)) => {
                        return match idx.index {
                            0 => Some(ValueType::Elem(a)),
                            1 => Some(ValueType::Elem(b)),
                            2 => Some(ValueType::Elem(c)),
                            3 => Some(ValueType::Elem(d)),
                            _ => None,
                        };
                    }
                    Some(ValueType::Tuple2Pairs(a, b, c, d)) => {
                        return match idx.index {
                            0 => Some(ValueType::Tuple2(a, b)),
                            1 => Some(ValueType::Tuple2(c, d)),
                            _ => None,
                        };
                    }
                    Some(ValueType::Tuple2Arr(a, na, b, nb)) => {
                        return match idx.index {
                            0 => Some(ValueType::Array(a, na)),
                            1 => Some(ValueType::Array(b, nb)),
                            _ => None,
                        };
                    }
                    _ => {}
                }
            }
            None
        }
        Expr::Tuple(ExprTuple { elems, .. }) if elems.len() == 2 => {
            if let (Some(ValueType::Tuple2(a, b)), Some(ValueType::Tuple2(c, d))) = (
                infer_expr_type(&elems[0], ctx),
                infer_expr_type(&elems[1], ctx),
            ) {
                return Some(ValueType::Tuple2Pairs(a, b, c, d));
            }
            if let (Some(ValueType::Array(a, na)), Some(ValueType::Array(b, nb))) = (
                infer_expr_type(&elems[0], ctx),
                infer_expr_type(&elems[1], ctx),
            ) {
                return Some(ValueType::Tuple2Arr(a, na, b, nb));
            }
            let a = infer_expr_type(&elems[0], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            let b = infer_expr_type(&elems[1], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            Some(ValueType::Tuple2(a, b))
        }
        Expr::Tuple(ExprTuple { elems, .. }) if elems.len() == 3 => {
            let a = infer_expr_type(&elems[0], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            let b = infer_expr_type(&elems[1], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            let c = infer_expr_type(&elems[2], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            Some(ValueType::Tuple3(a, b, c))
        }
        Expr::Tuple(ExprTuple { elems, .. }) if elems.len() == 4 => {
            let a = infer_expr_type(&elems[0], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            let b = infer_expr_type(&elems[1], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            let c = infer_expr_type(&elems[2], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            let d = infer_expr_type(&elems[3], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            Some(ValueType::Tuple4(a, b, c, d))
        }
        Expr::Struct(ExprStruct { path, .. }) => {
            let target_seg = path.segments.last()?.ident.to_string();
            if target_seg == "Self" {
                ctx.active_helper_struct
                    .map(|hidx| ValueType::Elem(ElemType::Helper(hidx)))
            } else {
                ctx.helper_map
                    .get(&target_seg)
                    .copied()
                    .map(|hidx| ValueType::Elem(ElemType::Helper(hidx)))
            }
        }
        Expr::Array(arr) if !arr.elems.is_empty() => {
            if let Some(ValueType::Tuple2(a, b)) = infer_expr_type(&arr.elems[0], ctx) {
                return Some(ValueType::ArrayTuple2(a, b, arr.elems.len()));
            }
            if let Some(ValueType::Array(inner_e, inner_n)) = infer_expr_type(&arr.elems[0], ctx) {
                return Some(ValueType::Array2D(inner_e, inner_n, arr.elems.len()));
            }
            let elem = infer_expr_type(&arr.elems[0], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or_else(|| {
                    if matches!(
                        &arr.elems[0],
                        Expr::Lit(ExprLit {
                            lit: Lit::Int(_),
                            ..
                        })
                    ) {
                        ElemType::U64
                    } else {
                        ElemType::F32
                    }
                });
            Some(ValueType::Array(elem, arr.elems.len()))
        }
        Expr::Repeat(ExprRepeat { expr: val, len, .. }) => {
            let n = eval_const_usize(len, &ctx.int_consts)?;
            if let Some(ValueType::Array2D(inner_elem, k, m)) = infer_expr_type(val, ctx) {
                return Some(ValueType::Array3D(inner_elem, k, m, n));
            }
            if let Some(ValueType::Array(inner_elem, inner_n)) = infer_expr_type(val, ctx) {
                return Some(ValueType::Array2D(inner_elem, inner_n, n));
            }
            let elem = infer_expr_type(val, ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            Some(ValueType::Array(elem, n))
        }
        Expr::Match(m) => m.arms.first().and_then(|arm| match &*arm.body {
            Expr::Block(ExprBlock { block, .. }) => block.stmts.last().and_then(|st| match st {
                Stmt::Expr(e, None) => infer_expr_type(e, ctx),
                _ => None,
            }),
            other => infer_expr_type(other, ctx),
        }),
        Expr::Macro(ExprMacro { mac, .. }) => {
            let mname = mac
                .path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default();
            if mname == "matches" {
                Some(ValueType::Elem(ElemType::Bool))
            } else {
                None
            }
        }
        Expr::Cast(ExprCast { ty, .. }) => {
            ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map)
        }
        Expr::Paren(ExprParen { expr: inner, .. })
        | Expr::Unary(ExprUnary { expr: inner, .. })
        | Expr::Reference(ExprReference { expr: inner, .. }) => infer_expr_type(inner, ctx),
        Expr::Binary(ExprBinary {
            left, op, right, ..
        }) => match op {
            BinOp::Eq(_)
            | BinOp::Ne(_)
            | BinOp::Lt(_)
            | BinOp::Le(_)
            | BinOp::Gt(_)
            | BinOp::Ge(_)
            | BinOp::And(_)
            | BinOp::Or(_) => Some(ValueType::Elem(ElemType::Bool)),
            _ => infer_expr_type(left, ctx).or_else(|| infer_expr_type(right, ctx)),
        },
        Expr::MethodCall(mc) => {
            let m = mc.method.to_string();
            if expr_ident_name(&mc.receiver).as_deref() == Some("self") {
                if let Some(hidx) = ctx.active_helper_struct {
                    if let Some(&vt) = ctx.helpers[hidx].method_return_types.get(&m) {
                        return Some(vt);
                    }
                } else if let Some(&vt) = ctx.method_return_types.get(&m) {
                    return Some(vt);
                }
            }
            if let Some(ValueType::Elem(ElemType::Helper(hidx))) =
                infer_expr_type(&mc.receiver, ctx)
                && let Some(&vt) = ctx.helpers[hidx].method_return_types.get(&m)
            {
                return Some(vt);
            }
            match m.as_str() {
                "is_finite" | "is_nan" | "contains" | "skip" | "settle" | "is_some"
                | "is_none_or" | "all" | "any" | "is_empty" => {
                    Some(ValueType::Elem(ElemType::Bool))
                }
                "len" | "saturating_add" => Some(ValueType::Elem(ElemType::U64)),
                "map" => {
                    if let Some(ValueType::Array(in_e, n)) = infer_expr_type(&mc.receiver, ctx) {
                        Some(ValueType::Array(in_e, n))
                    } else if let Some(ValueType::Array2D(in_e, _, n)) =
                        infer_expr_type(&mc.receiver, ctx)
                    {
                        if let Some(Expr::Closure(ExprClosure { body, .. })) = mc.args.first()
                            && let Expr::Array(arr) = &**body
                        {
                            return Some(ValueType::Array2D(in_e, arr.elems.len(), n));
                        }
                        Some(ValueType::Array(in_e, n))
                    } else {
                        None
                    }
                }
                "read" | "read_int" | "copied" | "max_delay" | "level" | "hsum" => {
                    Some(ValueType::Elem(ElemType::F32))
                }
                "process" => match infer_expr_type(&mc.receiver, ctx) {
                    Some(ValueType::Elem(ElemType::Decimator2x | ElemType::Decimator4x)) => {
                        Some(ValueType::Array(ElemType::F32, 2))
                    }
                    _ => Some(ValueType::Elem(ElemType::F32)),
                },
                "to_array" => {
                    if infer_expr_type(&mc.receiver, ctx) == Some(ValueType::Elem(ElemType::Simd4))
                    {
                        return Some(ValueType::Array(ElemType::F32, 4));
                    }
                    None
                }
                "latency_samples" => Some(ValueType::Elem(ElemType::U64)),
                "is_none" => Some(ValueType::Elem(ElemType::Bool)),
                "step" => {
                    if infer_expr_type(&mc.receiver, ctx)
                        == Some(ValueType::Elem(ElemType::QuadraturePhasor))
                    {
                        return Some(ValueType::Tuple2(ElemType::F64, ElemType::F64));
                    }
                    None
                }
                "rem_euclid" => Some(ValueType::Elem(ElemType::F64)),
                "map_or" => mc
                    .args
                    .first()
                    .and_then(|a| infer_expr_type(a, ctx))
                    .or(Some(ValueType::Elem(ElemType::F32))),
                "unwrap_or" => mc
                    .args
                    .first()
                    .and_then(|a| infer_expr_type(a, ctx))
                    .or(Some(ValueType::Elem(ElemType::F32))),
                "unwrap_or_else" => {
                    if let Some(ValueType::OptHelper(hidx)) = infer_expr_type(&mc.receiver, ctx) {
                        return Some(ValueType::Elem(ElemType::Helper(hidx)));
                    }
                    None
                }
                "sin_cos" => {
                    let s = infer_expr_type(&mc.receiver, ctx)
                        .and_then(ValueType::scalar)
                        .unwrap_or(ElemType::F32);
                    Some(ValueType::Tuple2(s, s))
                }
                "fold" => mc.args.first().and_then(|init| infer_expr_type(init, ctx)),
                "unwrap" => {
                    if let Expr::MethodCall(ti) = &*mc.receiver
                        && ti.method == "try_into"
                        && let Some((_, elem, len)) =
                            extract_fixed_array_slice_any(&ti.receiver, ctx)
                    {
                        return Some(ValueType::Array(elem, len));
                    }
                    None
                }
                _ => infer_expr_type(&mc.receiver, ctx),
            }
        }
        Expr::Index(ExprIndex { expr: base, .. }) => match infer_expr_type(base, ctx) {
            Some(ValueType::Array(elem, _)) => Some(ValueType::Elem(elem)),
            Some(ValueType::Array2D(elem, inner_n, _)) => Some(ValueType::Array(elem, inner_n)),
            Some(ValueType::Array3D(elem, k, m, _)) => Some(ValueType::Array2D(elem, k, m)),
            Some(ValueType::ArrayTuple2(a, b, _)) => Some(ValueType::Tuple2(a, b)),
            _ => Some(ValueType::Elem(ElemType::F32)),
        },
        Expr::Call(ExprCall { func, args, .. }) => {
            if let Expr::Path(ExprPath { path, .. }) = &**func {
                let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
                if segs.as_slice() == ["Some"]
                    && args.len() == 1
                    && let Some(ValueType::Elem(ElemType::Helper(hidx))) =
                        infer_expr_type(&args[0], ctx)
                {
                    return Some(ValueType::OptHelper(hidx));
                }
                if segs.ends_with(&["array".to_string(), "from_fn".to_string()])
                    && let Some(n) = extract_from_fn_len(path, &ctx.int_consts)
                {
                    return Some(ValueType::Array(ElemType::F32, n));
                }
                if segs.as_slice() == ["f64", "from"] {
                    return Some(ValueType::Elem(ElemType::F64));
                }
                if segs.as_slice() == ["f32", "from"] {
                    return Some(ValueType::Elem(ElemType::F32));
                }
                if segs.as_slice() == ["u8", "from"] {
                    return Some(ValueType::Elem(ElemType::U8));
                }
                if segs.as_slice() == ["QuadraturePhasor", "new"] {
                    return Some(ValueType::Elem(ElemType::QuadraturePhasor));
                }
                if segs.as_slice() == ["Decimator2x", "new"] {
                    return Some(ValueType::Elem(ElemType::Decimator2x));
                }
                if segs.as_slice() == ["Decimator4x", "new"] {
                    return Some(ValueType::Elem(ElemType::Decimator4x));
                }
                if segs.as_slice() == ["Oversampler2x", "new"] {
                    return Some(ValueType::Elem(ElemType::Oversampler2x));
                }
                if segs.as_slice() == ["Oversampler4x", "new"] {
                    return Some(ValueType::Elem(ElemType::Oversampler4x));
                }
                if segs.first().map(String::as_str) == Some("Simd4") {
                    return Some(ValueType::Elem(ElemType::Simd4));
                }
                if segs.ends_with(&["mem".to_string(), "replace".to_string()])
                    && let Some(a1) = args.get(1)
                {
                    return infer_expr_type(a1, ctx);
                }
                if let Some(last) = segs.last()
                    && matches!(last.as_str(), "wrap_unit_f64" | "wrap_tau_f64")
                {
                    return Some(ValueType::Elem(ElemType::F64));
                }
                if segs.len() == 2 && (segs[0] == "Self" || segs[0] == ctx.struct_name) {
                    if let Some(hidx) = ctx.active_helper_struct {
                        if let Some(&vt) = ctx.helpers[hidx].method_return_types.get(&segs[1]) {
                            return Some(vt);
                        }
                    } else if let Some(&vt) = ctx.method_return_types.get(&segs[1]) {
                        return Some(vt);
                    }
                }
                if segs.len() == 2
                    && let Some(&hidx) = ctx.helper_map.get(&segs[0])
                {
                    if segs[1] == "default" {
                        return Some(ValueType::Elem(ElemType::Helper(hidx)));
                    }
                    if let Some(&vt) = ctx.helpers[hidx].method_return_types.get(&segs[1]) {
                        return Some(vt);
                    }
                }
                if let Some(last) = segs.last()
                    && matches!(
                        last.as_str(),
                        "fast_exp2"
                            | "fast_log2"
                            | "fast_db_to_lin"
                            | "fast_lin_to_db"
                            | "fast_tanh"
                            | "fast_tan"
                            | "fast_sin_unit"
                            | "flush_denormal"
                            | "wrap_unit_f32"
                    )
                {
                    return Some(ValueType::Elem(ElemType::F32));
                }
            }
            if let Some(name) = expr_ident_name(func) {
                if let Some(&vt) = ctx.free_fn_return_types.get(&name) {
                    return Some(vt);
                }
                if name == "defaults" {
                    return ctx.const_types.get("DEFAULTS").copied().or_else(|| {
                        ctx.int_consts
                            .get("PARAM_COUNT")
                            .map(|&n| ValueType::Array(ElemType::F32, n))
                    });
                }
                if matches!(
                    name.as_str(),
                    "fast_exp2"
                        | "fast_log2"
                        | "fast_db_to_lin"
                        | "fast_lin_to_db"
                        | "fast_tanh"
                        | "fast_tan"
                        | "fast_sin_unit"
                        | "flush_denormal"
                        | "glide_coefficient"
                        | "soft_ceiling"
                        | "block_peak"
                ) {
                    return Some(ValueType::Elem(ElemType::F32));
                }
            }
            None
        }
        Expr::If(if_expr) => if_expr
            .then_branch
            .stmts
            .last()
            .and_then(|st| match st {
                Stmt::Expr(e, None) => infer_expr_type(e, ctx),
                _ => None,
            })
            .or_else(|| {
                if_expr
                    .else_branch
                    .as_ref()
                    .and_then(|(_, eb)| match &**eb {
                        Expr::Block(ExprBlock { block, .. }) => {
                            block.stmts.last().and_then(|st| match st {
                                Stmt::Expr(e, None) => infer_expr_type(e, ctx),
                                _ => None,
                            })
                        }
                        other => infer_expr_type(other, ctx),
                    })
            }),
        _ => None,
    }
}

fn emit_abi_exports(
    config: &LowerConfig<'_>,
    struct_name: &str,
    port_plan: &PortPlan,
    meter_takes_band: bool,
    has_latency_method: bool,
    uses_ring: bool,
    out: &mut String,
) {
    let total_chans = port_plan.total_chans.max(1);

    writeln!(
        out,
        r#"fn header_bytes() -> u64 {{
    let sz: u64 = std.mem.size_of<Instance>()
    ((sz + 15u64) / 16u64) * 16u64
}}

@export("manifold_node_abi_version")
pub fn manifold_node_abi_version() -> u32 {{ 1u32 }}

@export("manifold_node_buffer")
pub fn manifold_node_buffer(len: std.ffi.CSize) -> std.ffi.MutPtr<u8> {{
    provide {{ RtMem }} {{ RtMem.scratch(len) }}
}}

@export("manifold_node_manifest_len")
pub fn manifold_node_manifest_len() -> std.ffi.CSize {{
    std.ffi.CSize.from_u64(MANIFEST.len())
}}

@export("manifold_node_manifest_copy")
pub fn manifold_node_manifest_copy(ptr: std.ffi.MutPtr<u8>, cap: std.ffi.CSize) -> std.ffi.CSize {{
    if ptr.is_null() {{ return std.ffi.CSize.from_u64(0u64) }}
    let mlen: u64 = MANIFEST.len()
    let c: u64 = cap.to_u64()
    let n: u64 = if c < mlen {{ c }} else {{ mlen }}
    provide {{ std.Unsafe }} {{
        let i: u64 = 0u64
        while i < n {{
            ptr.write_at(i, MANIFEST.byte(i))
            i += 1u64
        }}
    }}
    std.ffi.CSize.from_u64(n)
}}"#
    )
    .unwrap();

    let mut ctor_setup = String::new();
    let mut ctor_call_args = vec!["sample_rate".to_string()];
    for (idx, binding) in config.ctor_args.iter().enumerate() {
        let vname = format!("arg_{idx}");
        if let Some(key) = &binding.config_key {
            let def_f32 = binding.default_blood.clone();
            if let Some((lo, hi)) = binding.clamp_range {
                if binding.blood_type == "u32" {
                    writeln!(
                        ctor_setup,
                        "        let {vname}: u32 = clamp_f32(std.f32.round(parse_json_f32(cfg_ptr, clen, {key:?}, ({def_f32}).to_f32())), {lo}f32, {hi}f32).to_u32()"
                    )
                    .unwrap();
                } else {
                    writeln!(
                        ctor_setup,
                        "        let {vname}: f32 = clamp_f32(parse_json_f32(cfg_ptr, clen, {key:?}, {def_f32}), {lo}f32, {hi}f32)"
                    )
                    .unwrap();
                }
            } else {
                writeln!(
                    ctor_setup,
                    "        let {vname}: f32 = parse_json_f32(cfg_ptr, clen, {key:?}, {def_f32})"
                )
                .unwrap();
            }
        } else {
            writeln!(
                ctor_setup,
                "        let {vname}: {} = {}",
                binding.blood_type, binding.default_blood
            )
            .unwrap();
        }
        ctor_call_args.push(vname);
    }

    let _ = uses_ring;
    let create_provide = "provide { RtMem, std.Unsafe }";

    let process_call = {
        let mut lines = String::new();
        let mut args = vec!["mut dsp".to_string()];
        for inp in &port_plan.inputs {
            for (c, ptr_name) in inp.blood_ptrs.iter().enumerate() {
                if inp.signal == SignalKind::Ambisonics {
                    // Canonical `manifold-node-v1` FOA layout: 4 contiguous planes `[W, Y, Z, X]`
                    // of stride `n` (current block `frames`) starting at `slot_offset * mf`.
                    let base_slot = inp.slot_offset;
                    writeln!(
                        lines,
                        "        let {ptr_name}: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + {base_slot}u64 * mf * 4u64 + {c}u64 * n * 4u64)"
                    )
                    .unwrap();
                } else {
                    let slot = inp.slot_offset + c;
                    writeln!(
                        lines,
                        "        let {ptr_name}: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + {slot}u64 * mf * 4u64)"
                    )
                    .unwrap();
                }
                args.push(ptr_name.clone());
            }
        }
        for outp in &port_plan.outputs {
            for (c, ptr_name) in outp.blood_ptrs.iter().enumerate() {
                if outp.signal == SignalKind::Ambisonics {
                    let base_slot = outp.slot_offset;
                    writeln!(
                        lines,
                        "        let {ptr_name}: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + {base_slot}u64 * mf * 4u64 + {c}u64 * n * 4u64)"
                    )
                    .unwrap();
                } else {
                    let slot = outp.slot_offset + c;
                    writeln!(
                        lines,
                        "        let {ptr_name}: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + {slot}u64 * mf * 4u64)"
                    )
                    .unwrap();
                }
                args.push(ptr_name.clone());
            }
        }
        args.push("n".to_string());
        write!(lines, "        dsp_process_planar({})", args.join(", ")).unwrap();
        lines
    };

    let meter_body = if let Some(mm) = config.meter_method {
        if meter_takes_band {
            if mm == "response_db_at" {
                "    let b: u64 = band.to_u64()\n\
                 if handle.is_null() || b >= 64u64 { return 0.0f32 / 0.0f32 }\n\
                 let freq: f32 = 20.0f32 * std.f64.pow(1000.0, b.to_f64() / 63.0).to_f32()\n\
                 provide { std.Unsafe } {\n\
                     let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                     dsp_response_db_at(inst_ptr.read().dsp, freq)\n\
                 }"
                .to_string()
            } else {
                format!(
                    "    if handle.is_null() {{ return 0.0f32 / 0.0f32 }}\n\
                     provide {{ std.Unsafe }} {{\n\
                         let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                         dsp_{mm}(inst_ptr.read().dsp, band.to_u64())\n\
                     }}"
                )
            }
        } else {
            format!(
                "    if handle.is_null() || band.to_u64() != 0u64 {{ return 0.0f32 / 0.0f32 }}\n\
                     provide {{ std.Unsafe }} {{\n\
                         let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                         dsp_{mm}(inst_ptr.read().dsp)\n\
                     }}"
            )
        }
    } else {
        "    let _ = handle\n    let _ = band\n    0.0f32 / 0.0f32".to_string()
    };

    let latency_body = if has_latency_method {
        "    if handle.is_null() { return 0u32 }\n\
             provide { std.Unsafe } {\n\
                 let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                 dsp_latency_samples(inst_ptr.read().dsp).to_u32()\n\
             }"
        .to_string()
    } else {
        "    let _ = handle\n    0u32".to_string()
    };

    // Canonical `manifold-node-v1` input pointer mapping:
    // - Audio: channel 0 -> slot, channel 1 -> slot + 1
    // - Ambisonics (FOA): channel 0 -> contiguous 4-plane base `slot` (channel >= 1 -> null)
    // - Control: channel 0 -> slot
    let input_ptr_body = if port_plan.inputs.is_empty() {
        "    let _ = handle\n    let _ = port\n    let _ = channel\n    std.ffi.MutPtr.null<f32>()"
            .to_string()
    } else {
        let mut conds = String::new();
        for (pidx, inp) in port_plan.inputs.iter().enumerate() {
            let kw = if pidx == 0 { "if" } else { "} else if" };
            let off = inp.slot_offset;
            match inp.signal {
                SignalKind::Audio => {
                    writeln!(
                        conds,
                        "    {kw} p == {pidx}u64 && ch < 2u64 {{\n        {off}u64 + ch"
                    )
                    .unwrap();
                }
                SignalKind::Ambisonics | SignalKind::Control => {
                    writeln!(
                        conds,
                        "    {kw} p == {pidx}u64 && ch == 0u64 {{\n        {off}u64"
                    )
                    .unwrap();
                }
                _ => {}
            }
        }
        format!(
            "    let p: u64 = port.to_u64()\n\
             let ch: u64 = channel.to_u64()\n\
             if handle.is_null() {{\n\
                 return std.ffi.MutPtr.null<f32>()\n\
             }}\n\
             let slot: u64 = {conds}    }} else {{\n\
                 return std.ffi.MutPtr.null<f32>()\n\
             }}\n\
             provide {{ std.Unsafe }} {{\n\
                 let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                 let mf: u64 = inst_ptr.read().max_frames\n\
                 std.ffi.MutPtr.from_raw<f32>(handle.raw() + header_bytes() + slot * mf * 4u64)\n\
             }}"
        )
    };

    let output_ptr_body = {
        let mut conds = String::new();
        for (pidx, outp) in port_plan.outputs.iter().enumerate() {
            let kw = if pidx == 0 { "if" } else { "} else if" };
            let off = outp.slot_offset;
            match outp.signal {
                SignalKind::Audio => {
                    writeln!(
                        conds,
                        "    {kw} p == {pidx}u64 && ch < 2u64 {{\n        {off}u64 + ch"
                    )
                    .unwrap();
                }
                SignalKind::Ambisonics | SignalKind::Control => {
                    writeln!(
                        conds,
                        "    {kw} p == {pidx}u64 && ch == 0u64 {{\n        {off}u64"
                    )
                    .unwrap();
                }
                _ => {}
            }
        }
        format!(
            "    let p: u64 = port.to_u64()\n\
             let ch: u64 = channel.to_u64()\n\
             if handle.is_null() {{\n\
                 return std.ffi.Ptr.null<f32>()\n\
             }}\n\
             let slot: u64 = {conds}    }} else {{\n\
                 return std.ffi.Ptr.null<f32>()\n\
             }}\n\
             provide {{ std.Unsafe }} {{\n\
                 let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                 let mf: u64 = inst_ptr.read().max_frames\n\
                 std.ffi.Ptr.from_raw<f32>(handle.raw() + header_bytes() + slot * mf * 4u64)\n\
             }}"
        )
    };

    // Generalized zero-allocation `@budget` test over all declared input/output planes.
    let mut budget_fn_params = vec![format!("    mut dsp: {struct_name}")];
    let mut budget_call_args = vec!["mut dsp".to_string()];
    let mut budget_test_args = vec!["mut dsp".to_string()];
    let mut budget_ptr_decls = String::new();
    let mut budget_init_loop = String::new();
    let mut budget_const_casts = String::new();
    let mut budget_asserts = String::new();

    for inp in &port_plan.inputs {
        for (c, ptr_name) in inp.blood_ptrs.iter().enumerate() {
            let slot = inp.slot_offset + c;
            budget_fn_params.push(format!("    {ptr_name}: std.ffi.Ptr<f32>"));
            budget_call_args.push(ptr_name.clone());
            budget_test_args.push(ptr_name.clone());
            writeln!(
                budget_ptr_decls,
                "        let {ptr_name}_m: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + {slot}u64 * 128u64 * 4u64)"
            )
            .unwrap();
            let freq = 0.1f32 + 0.03f32 * (slot as f32);
            writeln!(
                budget_init_loop,
                "            {ptr_name}_m.write_at(i, std.f32.sin(i.to_f32() * {freq:?}f32) * 0.6f32)"
            )
            .unwrap();
            writeln!(
                budget_const_casts,
                "        let {ptr_name}: std.ffi.Ptr<f32> = std.ffi.Ptr.as_const<f32>({ptr_name}_m)"
            )
            .unwrap();
        }
    }
    for outp in &port_plan.outputs {
        for (c, ptr_name) in outp.blood_ptrs.iter().enumerate() {
            let slot = outp.slot_offset + c;
            budget_fn_params.push(format!("    {ptr_name}: std.ffi.MutPtr<f32>"));
            budget_call_args.push(ptr_name.clone());
            budget_test_args.push(ptr_name.clone());
            writeln!(
                budget_ptr_decls,
                "        let {ptr_name}: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + {slot}u64 * 128u64 * 4u64)"
            )
            .unwrap();
            writeln!(
                budget_init_loop,
                "            {ptr_name}.write_at(i, 0.0f32)"
            )
            .unwrap();
            writeln!(
                budget_asserts,
                "        assert is_finite_f32({ptr_name}.read_at(64u64))"
            )
            .unwrap();
        }
    }
    budget_call_args.push("128u64".to_string());
    let budget_fn_params_s = budget_fn_params.join(",\n");
    let test_call = format!("dsp_process_planar({})", budget_call_args.join(", "));
    let budget_test_call_s = budget_test_args.join(", ");

    let test_ctor_args = std::iter::once("48000.0f32".to_string())
        .chain(config.ctor_args.iter().map(|b| b.default_blood.clone()))
        .collect::<Vec<_>>()
        .join(", ");

    let tail_init_expr = match config.tail {
        LowerTailSpec::Zero => {
            if has_latency_method {
                "min_u64(dsp_latency_samples(dsp), 0xffff_fffeu64).to_u32()".to_string()
            } else {
                "0u32".to_string()
            }
        }
        LowerTailSpec::Seconds(sec) => {
            format!("std.f64.ceil(max_f32(sample_rate, 1.0f32).to_f64() * {sec:?}).to_u32()")
        }
        LowerTailSpec::Infinite => "0xffff_ffffu32".to_string(),
    };

    writeln!(
        out,
        r#"
@export("manifold_node_create")
pub fn manifold_node_create(
    type_ptr: std.ffi.Ptr<u8>,
    type_len: std.ffi.CSize,
    cfg_ptr: std.ffi.Ptr<u8>,
    cfg_len: std.ffi.CSize,
    sample_rate: f32,
    max_frames: std.ffi.CSize
) -> std.ffi.MutPtr<u8> {{
    let mf: u64 = max_frames.to_u64()
    if type_ptr.is_null() || !is_finite_f32(sample_rate) || sample_rate <= 0.0f32 || mf == 0u64 {{
        return std.ffi.MutPtr.null<u8>()
    }}
    let ok_type: bool = provide {{ std.Unsafe }} {{
        bytes_match_str(type_ptr, type_len.to_u64(), TYPE_ID)
    }}
    if !ok_type {{
        return std.ffi.MutPtr.null<u8>()
    }}
    let total_bytes: u64 = header_bytes() + mf * {total_chans}u64 * 4u64
    let raw_ptr: std.ffi.MutPtr<u8> = provide {{ RtMem }} {{
        RtMem.alloc(std.ffi.CSize.from_u64(total_bytes), std.ffi.CSize.from_u64(16u64))
    }}
    if raw_ptr.is_null() {{ return std.ffi.MutPtr.null<u8>() }}
    {create_provide} {{
        let clen: u64 = cfg_len.to_u64()
        let _ = clen
        let _ = cfg_ptr
{ctor_setup}        let dsp: {struct_name} = dsp_new({ctor_args})
        if !dsp_is_valid(dsp) {{
            dsp_drop(mut dsp)
            RtMem.free(raw_ptr, std.ffi.CSize.from_u64(total_bytes))
            return std.ffi.MutPtr.null<u8>()
        }}
        let tail_samples: u32 = {tail_init_expr}
        let inst: Instance = Instance {{ dsp: dsp, max_frames: mf, tail_samples: tail_samples }}
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(raw_ptr.raw())
        inst_ptr.write(inst)
        let buf_ptr: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(raw_ptr.raw() + header_bytes())
        fill_buf(buf_ptr, mf * {total_chans}u64, 0.0f32)
    }}
    raw_ptr
}}

@export("manifold_node_destroy")
pub fn manifold_node_destroy(handle: std.ffi.MutPtr<u8>) {{
    if handle.is_null() {{ return }}
    let total_bytes: u64 = provide {{ RtMem, std.Unsafe }} {{
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())
        let inst: Instance = inst_ptr.read()
        let dsp: {struct_name} = inst.dsp
        dsp_drop(mut dsp)
        header_bytes() + inst.max_frames * {total_chans}u64 * 4u64
    }}
    provide {{ RtMem }} {{
        RtMem.free(handle, std.ffi.CSize.from_u64(total_bytes))
    }}
}}

@export("manifold_node_input_ptr")
pub fn manifold_node_input_ptr(
    handle: std.ffi.MutPtr<u8>,
    port: std.ffi.CSize,
    channel: std.ffi.CSize
) -> std.ffi.MutPtr<f32> {{
{input_ptr_body}
}}

@export("manifold_node_output_ptr")
pub fn manifold_node_output_ptr(
    handle: std.ffi.MutPtr<u8>,
    port: std.ffi.CSize,
    channel: std.ffi.CSize
) -> std.ffi.Ptr<f32> {{
{output_ptr_body}
}}

@export("manifold_node_process")
pub fn manifold_node_process(handle: std.ffi.MutPtr<u8>, frames: std.ffi.CSize) -> u32 {{
    if handle.is_null() {{ return 0u32 }}
    provide {{ std.Unsafe }} {{
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())
        let inst: Instance = inst_ptr.read()
        let mf: u64 = inst.max_frames
        let req: u64 = frames.to_u64()
        let n: u64 = if req < mf {{ req }} else {{ mf }}
        let buf_base: u64 = handle.raw() + header_bytes()
        let dsp: {struct_name} = inst.dsp
{process_call}
        inst.dsp = dsp
        inst_ptr.write(inst)
    }}
    1u32
}}

@export("manifold_node_set_parameter")
pub fn manifold_node_set_parameter(handle: std.ffi.MutPtr<u8>, id: u32, value: f32) -> u32 {{
    if handle.is_null() {{ return 0u32 }}
    let ok: bool = provide {{ std.Unsafe }} {{
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())
        let inst: Instance = inst_ptr.read()
        let dsp: {struct_name} = inst.dsp
        let res: bool = dsp_set_parameter(mut dsp, id, value)
        inst.dsp = dsp
        inst_ptr.write(inst)
        res
    }}
    if ok {{ 1u32 }} else {{ 0u32 }}
}}

@export("manifold_node_parameter_target")
pub fn manifold_node_parameter_target(handle: std.ffi.MutPtr<u8>, id: u32) -> f32 {{
    if handle.is_null() {{ return 0.0f32 / 0.0f32 }}
    provide {{ std.Unsafe }} {{
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())
        dsp_target_parameter(inst_ptr.read().dsp, id)
    }}
}}

@export("manifold_node_send_event")
pub fn manifold_node_send_event(
    _h: std.ffi.MutPtr<u8>,
    _k: u32,
    _a: u32,
    _b: u32,
    _c: u32,
    _v: f32
) -> u32 {{ 0u32 }}

@export("manifold_node_reset")
pub fn manifold_node_reset(handle: std.ffi.MutPtr<u8>) {{
    if handle.is_null() {{ return }}
    provide {{ std.Unsafe }} {{
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())
        let inst: Instance = inst_ptr.read()
        let dsp: {struct_name} = inst.dsp
        dsp_reset(mut dsp)
        inst.dsp = dsp
        inst_ptr.write(inst)
    }}
}}

@export("manifold_node_meter")
pub fn manifold_node_meter(handle: std.ffi.MutPtr<u8>, band: std.ffi.CSize) -> f32 {{
{meter_body}
}}

@export("manifold_node_latency")
pub fn manifold_node_latency(handle: std.ffi.MutPtr<u8>) -> u32 {{
{latency_body}
}}

@export("manifold_node_tail")
pub fn manifold_node_tail(handle: std.ffi.MutPtr<u8>) -> u32 {{
    if handle.is_null() {{ return 0u32 }}
    provide {{ std.Unsafe }} {{
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())
        inst_ptr.read().tail_samples
    }}
}}

@export("manifold_node_root")
pub fn root(flag: u32) -> u32 {{
    if flag == 0x4d4e_5631 {{
        let _ = manifold_node_abi_version()
        let n = manifold_node_manifest_len()
        let p = manifold_node_buffer(n)
        let _ = manifold_node_manifest_copy(p, n)
        let h = manifold_node_create(
            std.ffi.Ptr.as_const<u8>(p),
            std.ffi.CSize.from_u64(1u64),
            std.ffi.Ptr.null<u8>(),
            std.ffi.CSize.from_u64(0u64),
            48000.0f32,
            std.ffi.CSize.from_u64(128u64)
        )
        let _ = manifold_node_input_ptr(h, std.ffi.CSize.from_u64(0u64), std.ffi.CSize.from_u64(0u64))
        let _ = manifold_node_output_ptr(h, std.ffi.CSize.from_u64(0u64), std.ffi.CSize.from_u64(0u64))
        let _ = manifold_node_process(h, std.ffi.CSize.from_u64(128u64))
        let _ = manifold_node_set_parameter(h, 0u32, 0.0f32)
        let _ = manifold_node_parameter_target(h, 0u32)
        let _ = manifold_node_send_event(h, 0u32, 0u32, 0u32, 0u32, 0.0f32)
        manifold_node_reset(h)
        let _ = manifold_node_meter(h, std.ffi.CSize.from_u64(0u64))
        let _ = manifold_node_latency(h)
        let _ = manifold_node_tail(h)
        manifold_node_destroy(h)
    }}
    1u32
}}

@budget(max_heap_allocs: 0, max_buffer_copies: 0)
fn zero_alloc_budget_check(
{budget_fn_params_s}
) needs {{ std.Unsafe }} {{
    {test_call}
}}

test "auto-lowered {struct_name} enforces @budget(max_heap_allocs: 0, max_buffer_copies: 0)" {{
    let arena = std.arena.SlabArena.new()
    let base: u64 = arena.alloc_bytes(128u64 * {total_chans}u64 * 4u64, 16u64)
    assert base != 0u64
    provide {{ RtMem, std.Unsafe }} {{
{budget_ptr_decls}        let i: u64 = 0u64
        while i < 128u64 {{
{budget_init_loop}            i += 1u64
        }}
        let dsp: {struct_name} = dsp_new({test_ctor_args})
{budget_const_casts}        zero_alloc_budget_check({budget_test_call_s})
{budget_asserts}        dsp_drop(mut dsp)
    }}
    std.arena.SlabArena.free(move arena)
}}
"#,
        ctor_args = ctor_call_args.join(", "),
    )
    .unwrap();
}

fn eval_const_usize(expr: &Expr, int_consts: &HashMap<String, usize>) -> Option<usize> {
    match expr {
        Expr::Lit(ExprLit {
            lit: Lit::Int(li), ..
        }) => li.base10_parse::<usize>().ok(),
        Expr::Path(ExprPath { path, .. }) => {
            let id = path.segments.last()?.ident.to_string();
            int_consts.get(&id).copied()
        }
        Expr::Paren(ExprParen { expr: inner, .. }) => eval_const_usize(inner, int_consts),
        Expr::Binary(ExprBinary {
            left, op, right, ..
        }) => {
            let l = eval_const_usize(left, int_consts)?;
            let r = eval_const_usize(right, int_consts)?;
            match op {
                BinOp::Add(_) => l.checked_add(r),
                BinOp::Sub(_) => l.checked_sub(r),
                BinOp::Mul(_) => l.checked_mul(r),
                BinOp::Div(_) => l.checked_div(r),
                _ => None,
            }
        }
        _ => None,
    }
}

fn is_reserved_planar_param(name: &str) -> bool {
    matches!(
        name,
        "in_l"
            | "in_r"
            | "sc_l"
            | "sc_r"
            | "out_l"
            | "out_r"
            | "cv_out"
            | "key_l"
            | "key_r"
            | "frames"
    )
}

fn map_output_buf(expr: &Expr, ctx: &EmitCtx) -> Option<String> {
    if let Some(name) = expr_ident_name(expr) {
        return ctx.output_buf_bindings.get(&name).cloned();
    }
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = expr
        && let Some(id) = expr_ident_name(base)
        && !ctx.shadowed_planar_args.contains(&id)
        && let Some(slot) = ctx
            .active_opt_output_ports
            .get(&id)
            .or_else(|| ctx.port_plan.find_output_by_param(&id))
        && let Expr::Lit(ExprLit {
            lit: Lit::Int(li), ..
        }) = &**index
        && let Ok(ch) = li.base10_parse::<usize>()
    {
        return slot.blood_ptrs.get(ch).cloned();
    }
    None
}

fn is_deref_of_ident(expr: &Expr, ident: &str) -> bool {
    matches!(
        expr,
        Expr::Unary(ExprUnary {
            op: UnOp::Deref(_),
            expr: inner,
            ..
        }) if expr_ident_name(inner).as_deref() == Some(ident)
    )
}

fn is_full_frames_slice(index: &Expr) -> bool {
    let Expr::Range(ExprRange {
        start,
        limits: RangeLimits::HalfOpen(_),
        end: Some(end),
        ..
    }) = index
    else {
        return false;
    };
    let start_is_zero = match start {
        None => true,
        Some(s) => matches!(
            &**s,
            Expr::Lit(ExprLit {
                lit: Lit::Int(li),
                ..
            }) if li.base10_digits() == "0"
        ),
    };
    start_is_zero && expr_ident_name(end).as_deref() == Some("frames")
}

fn map_full_output_buf_or_slice(expr: &Expr, ctx: &EmitCtx) -> Option<String> {
    if let Some(b) = map_output_buf(expr, ctx) {
        return Some(b);
    }
    if let Expr::Index(ExprIndex {
        expr: inner, index, ..
    }) = expr
        && is_full_frames_slice(index)
    {
        return map_output_buf(inner, ctx);
    }
    None
}

fn map_input_buf(expr: &Expr, ctx: &EmitCtx) -> Option<String> {
    if let Some(id) = expr_ident_name(expr) {
        return ctx.input_buf_bindings.get(&id).cloned();
    }
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = expr
        && let Some(id) = expr_ident_name(base)
        && !ctx.shadowed_planar_args.contains(&id)
        && let Expr::Lit(ExprLit {
            lit: Lit::Int(li), ..
        }) = &**index
        && let Ok(ch) = li.base10_parse::<usize>()
    {
        if id == "key" && ctx.key_planar_active {
            return match ch {
                0 => Some("key_l".to_string()),
                1 => Some("key_r".to_string()),
                _ => None,
            };
        }
        if let Some(slot) = ctx.port_plan.find_input_by_param(&id) {
            return slot.blood_ptrs.get(ch).cloned();
        }
    }
    None
}

fn map_full_input_buf_or_slice(expr: &Expr, ctx: &EmitCtx) -> Option<String> {
    if let Expr::Reference(r) = expr {
        return map_full_input_buf_or_slice(&r.expr, ctx);
    }
    if let Some(b) = map_input_buf(expr, ctx) {
        return Some(b);
    }
    if let Expr::Index(ExprIndex {
        expr: inner, index, ..
    }) = expr
        && is_full_frames_slice(index)
    {
        return map_input_buf(inner, ctx);
    }
    None
}

/// Match `if <cond> { sidechain.unwrap_or(input) } else { input }` and return `<cond>`.
fn match_sidechain_select_if(expr: &Expr) -> Option<&Expr> {
    let Expr::If(ExprIf {
        cond,
        then_branch,
        else_branch: Some((_, else_expr)),
        ..
    }) = expr
    else {
        return None;
    };
    if then_branch.stmts.len() != 1 {
        return None;
    }
    let Stmt::Expr(Expr::MethodCall(then_mc), None) = &then_branch.stmts[0] else {
        return None;
    };
    if then_mc.method != "unwrap_or"
        || then_mc.args.len() != 1
        || expr_ident_name(&then_mc.receiver).as_deref() != Some("sidechain")
        || expr_ident_name(&then_mc.args[0]).as_deref() != Some("input")
    {
        return None;
    }
    let else_ok = match &**else_expr {
        Expr::Block(ExprBlock { block, .. }) if block.stmts.len() == 1 => matches!(
            &block.stmts[0],
            Stmt::Expr(e, None) if expr_ident_name(e).as_deref() == Some("input")
        ),
        other => expr_ident_name(other).as_deref() == Some("input"),
    };
    else_ok.then_some(&**cond)
}

/// Match a single-statement Ring loop body `<loop_var>.seal(<clock_expr>);` and return `<clock_expr>`.
fn match_ring_seal_body<'a>(body: &'a Block, loop_var: &str) -> Option<&'a Expr> {
    if body.stmts.len() != 1 {
        return None;
    }
    let Stmt::Expr(Expr::MethodCall(mc), _) = &body.stmts[0] else {
        return None;
    };
    if mc.method == "seal"
        && mc.args.len() == 1
        && expr_ident_name(&mc.receiver).as_deref() == Some(loop_var)
    {
        Some(&mc.args[0])
    } else {
        None
    }
}

/// True ONLY when `expr` computes the block frame count from `.len()` / `.min()`
/// over planar audio slices (or `cv_out.as_ref().map_or(usize::MAX, |cv| cv.len())`, or `frames`).
fn is_frames_len_init(expr: &Expr, ctx: &EmitCtx) -> bool {
    match expr {
        Expr::Path(p) => p.path.is_ident("frames"),
        Expr::MethodCall(mc) if mc.method == "len" && mc.args.is_empty() => {
            map_input_buf(&mc.receiver, ctx).is_some()
                || map_output_buf(&mc.receiver, ctx).is_some()
        }
        Expr::MethodCall(mc) if mc.method == "min" && mc.args.len() == 1 => {
            is_frames_len_init(&mc.receiver, ctx) && is_frames_len_init(&mc.args[0], ctx)
        }
        Expr::MethodCall(mc)
            if mc.method == "map_or"
                && mc.args.len() == 2
                && let Expr::MethodCall(mc_as_ref) = &*mc.receiver
                && matches!(mc_as_ref.method.to_string().as_str(), "as_ref" | "first")
                && mc_as_ref.args.is_empty()
                && let Some(pname) = expr_ident_name(&mc_as_ref.receiver)
                && !ctx.shadowed_planar_args.contains(&pname)
                && (ctx.port_plan.find_output_by_param(&pname).is_some()
                    || ctx.port_plan.find_input_by_param(&pname).is_some())
                && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
                && inputs.len() == 1
                && let Pat::Ident(cv_pat) = &inputs[0]
                && let Expr::MethodCall(mc_len) = &**body
                && mc_len.method == "len"
                && mc_len.args.is_empty()
                && (expr_ident_name(&mc_len.receiver).as_deref()
                    == Some(cv_pat.ident.to_string().as_str())
                    || matches!(
                        &*mc_len.receiver,
                        Expr::Index(ExprIndex { expr: b, .. })
                            if expr_ident_name(b).as_deref()
                                == Some(cv_pat.ident.to_string().as_str())
                    )) =>
        {
            true
        }
        _ => false,
    }
}

fn expr_mentions_output(expr: &Expr, ctx: &EmitCtx) -> bool {
    match expr {
        Expr::Path(_) => map_output_buf(expr, ctx).is_some(),
        Expr::Array(a) => a.elems.iter().any(|e| expr_mentions_output(e, ctx)),
        Expr::Index(i) => expr_mentions_output(&i.expr, ctx),
        Expr::Reference(r) => expr_mentions_output(&r.expr, ctx),
        _ => false,
    }
}

fn expr_ident_name(expr: &Expr) -> Option<String> {
    if let Expr::Path(ExprPath { path, .. }) = expr
        && path.segments.len() == 1
    {
        return Some(path.segments[0].ident.to_string());
    }
    None
}

fn is_self_type(ty: &Type, struct_name: &str) -> bool {
    matches!(ty, Type::Path(tp) if tp.path.is_ident("Self") || tp.path.is_ident(struct_name))
}

fn is_option_f32(ty: &Type) -> bool {
    let Type::Path(tp) = ty else {
        return false;
    };
    tp.path
        .segments
        .last()
        .is_some_and(|seg| seg.ident == "Option")
}

fn type_summary(ty: &Type) -> String {
    match ty {
        Type::Path(tp) => tp
            .path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>()
            .join("::"),
        Type::Array(arr) => format!("[{}; N]", type_summary(&arr.elem)),
        _ => "complex".to_string(),
    }
}

struct MatchesMacroArgs {
    expr: Expr,
    pat: Pat,
}

impl syn::parse::Parse for MatchesMacroArgs {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let expr: Expr = input.parse()?;
        let _comma: syn::Token![,] = input.parse()?;
        let pat: Pat = Pat::parse_multi(input)?;
        Ok(Self { expr, pat })
    }
}

struct AssertEqArgs {
    left: Expr,
    right: Expr,
}

impl syn::parse::Parse for AssertEqArgs {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let left: Expr = input.parse()?;
        let _comma: syn::Token![,] = input.parse()?;
        let right: Expr = input.parse()?;
        let _ = input.parse::<Option<syn::Token![,]>>();
        Ok(Self { left, right })
    }
}

fn extract_from_fn_len(path: &syn::Path, int_consts: &HashMap<String, usize>) -> Option<usize> {
    let last = path.segments.last()?;
    let syn::PathArguments::AngleBracketed(ab) = &last.arguments else {
        return None;
    };
    for arg in &ab.args {
        match arg {
            syn::GenericArgument::Const(e) => {
                if let Some(n) = eval_const_usize(e, int_consts) {
                    return Some(n);
                }
            }
            syn::GenericArgument::Type(Type::Path(tp)) => {
                if let Some(id) = tp.path.get_ident()
                    && let Some(&n) = int_consts.get(&id.to_string())
                {
                    return Some(n);
                }
            }
            _ => {}
        }
    }
    None
}

fn extract_dynamic_array_prefix<'a>(
    expr: &'a Expr,
    ctx: &EmitCtx,
) -> Option<(&'a Expr, ElemType, &'a Expr)> {
    let inner = match expr {
        Expr::Reference(r) => &*r.expr,
        other => other,
    };
    let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = inner
    else {
        return None;
    };
    let ValueType::Array(elem, _) = infer_expr_type(base, ctx)? else {
        return None;
    };
    let Expr::Range(ExprRange {
        start,
        limits: RangeLimits::HalfOpen(_),
        end: Some(end),
        ..
    }) = &**index
    else {
        return None;
    };
    let start_zero = match start {
        None => true,
        Some(s) => eval_const_usize(s, &ctx.int_consts) == Some(0),
    };
    start_zero.then_some((base, elem, &**end))
}

fn extract_fixed_array_slice_any<'a>(
    expr: &'a Expr,
    ctx: &EmitCtx,
) -> Option<(&'a Expr, ElemType, usize)> {
    let inner = match expr {
        Expr::Reference(r) => &*r.expr,
        other => other,
    };
    if let Some(ValueType::Array(elem, n)) = infer_expr_type(inner, ctx) {
        return Some((inner, elem, n));
    }
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = inner
        && let Some(ValueType::Array(elem, total)) = infer_expr_type(base, ctx)
        && let Expr::Range(ExprRange {
            start,
            limits: RangeLimits::HalfOpen(_),
            end,
            ..
        }) = &**index
    {
        let start_zero = match start {
            None => true,
            Some(s) => eval_const_usize(s, &ctx.int_consts) == Some(0),
        };
        if !start_zero {
            return None;
        }
        let len = match end {
            None => total,
            Some(e) => eval_const_usize(e, &ctx.int_consts)?,
        };
        if len <= total {
            return Some((base, elem, len));
        }
    }
    None
}

fn extract_fixed_array_prefix<'a>(
    expr: &'a Expr,
    expected_elem: ElemType,
    ctx: &EmitCtx,
) -> Option<(&'a Expr, usize)> {
    let (base, elem, len) = extract_fixed_array_slice_any(expr, ctx)?;
    (elem == expected_elem).then_some((base, len))
}

fn is_sidechain_block_peak_call(expr: &Expr, bus_ident: &str) -> bool {
    let Expr::Call(ExprCall { func, args, .. }) = expr else {
        return false;
    };
    if expr_ident_name(func).as_deref() != Some("block_peak") || args.len() != 1 {
        return false;
    }
    let Expr::Array(arr) = &args[0] else {
        return false;
    };
    if arr.elems.len() != 2 {
        return false;
    }
    for (ch, el) in arr.elems.iter().enumerate() {
        let inner = match el {
            Expr::Reference(r) => &*r.expr,
            other => other,
        };
        let Expr::Index(slice_idx) = inner else {
            return false;
        };
        if !is_full_frames_slice(&slice_idx.index) {
            return false;
        }
        let Expr::Index(chan_idx) = &*slice_idx.expr else {
            return false;
        };
        if expr_ident_name(&chan_idx.expr).as_deref() != Some(bus_ident) {
            return false;
        }
        if !matches!(
            &*chan_idx.index,
            Expr::Lit(ExprLit {
                lit: Lit::Int(li),
                ..
            }) if li.base10_parse::<usize>().ok() == Some(ch)
        ) {
            return false;
        }
    }
    true
}
