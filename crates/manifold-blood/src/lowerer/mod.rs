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

use manifold_node::custom_node::{CustomNodeFactory, CustomNodeSpec, NodeCapabilities};
use serde_json::json;
use syn::{
    Expr, Field, Fields, FnArg, ImplItem, ImplItemFn, Item, ItemConst, ItemFn, ItemImpl,
    ItemStruct, ItemUse, Member, Pat, ReturnType, Type, UseTree,
};

use runtime_prelude::{
    BLOOD_ADAA_HELPERS, BLOOD_OVERSAMPLE_HELPERS, BLOOD_PARTIALS_HELPERS, BLOOD_RUNTIME_HELPERS,
    BLOOD_SIMD4_HELPERS, BLOOD_TANK_HELPERS, RT_MEM_C,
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
    /// Dynamic tail method `fn(&self) -> u32` (or `usize`) queried live on `manifold_node_tail`.
    Method(&'static str),
    /// Infinite tail (canonical `manifold-node-v1` `u32::MAX` sentinel -> `None`).
    Infinite,
}

/// Meter export strategy for lowered `manifold_node_meter`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum LowerMeterSpec<'a> {
    /// Node exposes no meter bands (`NaN` for all bands).
    #[default]
    None,
    /// Single-band meter method `fn(&self) -> f32` (band 0 only; other bands return `NaN`).
    Single(&'a str),
    /// Multi-band meter method `fn(&self, band: usize) -> f32` (returns `NaN` out of range).
    Indexed(&'a str),
    /// Log-spaced frequency response meter `fn(&self, freq_hz: f32) -> f32` sampled across
    /// `bins` log-spaced bands from `min_hz` to `max_hz`.
    LogFreqResponse {
        method: &'a str,
        bins: usize,
        min_hz: f32,
        max_hz: f32,
    },
}

/// Resource receiver binding mapping a `(slot, kind)` pair in `manifold_node_receive_resource`
/// to an `impl Struct` method with signature `fn(&mut self, data: &[f32]) -> bool`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowerResourceSpec {
    pub slot: u32,
    pub kind: u32,
    pub method: String,
}

/// Input `SignalKind::Partials` hook executed before `process_planar` whenever a new revision
/// arrives on `port_idx` (e.g. `SineBank::load_partials`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowerPartialsInputHook {
    pub port_idx: usize,
    pub method: String,
}

/// `resource::PARTIAL_SET` receiver parsed via `parse_partial_resource(meta, data)` and
/// forwarded to an `impl Struct` method (`fn(&mut self, set: PartialSet) -> bool` when
/// `slot` is `Some(s)`, or `fn(&mut self, index: usize, set: PartialSet) -> bool` when `None`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowerPartialResourceSpec {
    pub slot: Option<u32>,
    pub method: String,
}

/// Post-constructor initialization hook emitted inside `manifold_node_create` (and `@budget` test).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LowerPostCtor<'a> {
    #[default]
    None,
    /// Preload the canonical 440 Hz single-sine `PartialSet` via `dsp_{method}(mut dsp, set)`
    /// (matching `SineBankFactory::prepare`).
    PreloadSingleSine(&'a str),
}

/// Zero-argument `apply_command` dispatch binding (`opcode == op && args.is_empty()` -> `dsp_{method}(mut dsp)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowerCommandSpec {
    pub opcode: u32,
    pub method: String,
}

/// Maps internal striped `F32Buf` outputs written by `process_block` directly to
/// `SignalKind::Control` output ports (e.g. `ModMatrix`: `out_bufs` with stride `buf_cap`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowerBufferedOutputsSpec {
    pub buf_field: String,
    pub stride_field: String,
}

/// Off-thread `resource::STEREO_PCM` loader method (`fn(&mut self, data: &[f32], source_rate: f32) -> bool`)
/// allowed to reallocate `F32Buf` fields atomically via `RtMem` outside the audio thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LowerStereoPcmResourceSpec {
    pub slots: Vec<u32>,
    pub method: String,
}

/// Configuration for lowering one Rust DSP source file into a Blood `manifold-node-v1` package.
#[derive(Clone, Debug)]
pub struct LowerConfig<'a> {
    pub package_name: &'a str,
    pub struct_name: Option<&'a str>,
    /// Optional associated constructor method name on the struct (defaults to `"new"`).
    pub ctor_method: Option<&'a str>,
    pub spec: &'a CustomNodeSpec,
    /// Extra arguments after `sample_rate` passed to `Struct::new(sample_rate, ...)`.
    pub ctor_args: Vec<CtorArgBinding>,
    /// Optional method name on the struct returning `f32` (auto-selects `Single` vs `Indexed`
    /// from the method signature when `meter` is `LowerMeterSpec::None`).
    pub meter_method: Option<&'a str>,
    /// Explicit meter strategy (takes precedence over `meter_method` when not `LowerMeterSpec::None`).
    pub meter: LowerMeterSpec<'a>,
    /// Tail length metadata emitted into `manifold_node_tail`.
    pub tail: LowerTailSpec,
    /// Host capabilities advertised by the lowered manifest (validated against emitted exports).
    pub capabilities: NodeCapabilities,
    /// Whether the lowered node must remain active even with no downstream audio consumer.
    pub always_active: bool,
    /// Optional `manifold_node_receive_resource` bindings (e.g. `TAP_TABLE`, `MODAL_TABLE`).
    pub resource_receivers: Vec<LowerResourceSpec>,
    /// Optional `resource::PARTIAL_SET` receiver parsed into a `PartialSet`.
    pub partial_resource: Option<LowerPartialResourceSpec>,
    /// Optional input `SignalKind::Partials` hook executed before `process_planar`.
    pub partials_input_hook: Option<LowerPartialsInputHook>,
    /// Optional post-constructor hook (e.g. preloading a single 440 Hz sine partial).
    pub post_ctor: LowerPostCtor<'a>,
    /// Optional zero-arg `apply_command` bindings (e.g. `TemporalResynth::clear`).
    pub commands: Vec<LowerCommandSpec>,
    /// Optional internal striped `F32Buf` -> `SignalKind::Control` output copy spec (e.g. `ModMatrix`).
    pub buffered_control_outputs: Option<LowerBufferedOutputsSpec>,
    /// Optional off-thread `resource::STEREO_PCM` loader (`fn(&mut self, data: &[f32], source_rate: f32) -> bool`).
    pub stereo_pcm_resource: Option<LowerStereoPcmResourceSpec>,
    /// Optional companion Rust helper modules in the same crate (e.g. `splicer.rs` for `pitch-shifter`/`shimmer`).
    /// Duplicate struct, const, or free-function names across files fail closed.
    pub extra_sources: Vec<&'a str>,
}

impl<'a> LowerConfig<'a> {
    /// Construct a `LowerConfig` inheriting `spec`, `capabilities`, and `always_active`
    /// directly from a reference [`CustomNodeFactory`] so metadata can never drift.
    pub fn for_factory(package_name: &'a str, factory: &'a dyn CustomNodeFactory) -> Self {
        Self {
            package_name,
            struct_name: None,
            ctor_method: None,
            spec: factory.spec(),
            ctor_args: Vec::new(),
            meter_method: None,
            meter: LowerMeterSpec::None,
            tail: LowerTailSpec::Zero,
            capabilities: factory.capabilities(),
            always_active: factory.always_active(),
            resource_receivers: Vec::new(),
            partial_resource: None,
            partials_input_hook: None,
            post_ctor: LowerPostCtor::None,
            commands: Vec::new(),
            buffered_control_outputs: None,
            stereo_pcm_resource: None,
            extra_sources: Vec::new(),
        }
    }

    /// Construct a `LowerConfig` from a standalone [`CustomNodeSpec`] with default capabilities.
    pub fn for_spec(package_name: &'a str, spec: &'a CustomNodeSpec) -> Self {
        Self {
            package_name,
            struct_name: None,
            ctor_method: None,
            spec,
            ctor_args: Vec::new(),
            meter_method: None,
            meter: LowerMeterSpec::None,
            tail: LowerTailSpec::Zero,
            capabilities: NodeCapabilities::NONE,
            always_active: false,
            resource_receivers: Vec::new(),
            partial_resource: None,
            partials_input_hook: None,
            post_ctor: LowerPostCtor::None,
            commands: Vec::new(),
            buffered_control_outputs: None,
            stereo_pcm_resource: None,
            extra_sources: Vec::new(),
        }
    }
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

mod abi;
mod expr;
mod loops;
mod methods;
mod scope;
mod stmt;
mod types;

use abi::*;
use expr::*;
use loops::*;
use methods::*;
use scope::*;
use stmt::*;
use types::*;

#[derive(Clone, Copy, Debug)]
pub(super) struct LiveStateTransferSpec<'a> {
    pub(super) method_name: &'a str,
    pub(super) returns_bool: bool,
    pub(super) prev_is_mut: bool,
}

#[derive(Clone, Copy, Debug)]
enum HeapFieldKind {
    Ring,
    F32Buf,
    U64Buf,
    TemporalFrameBuf,
    BlockAllpass,
    DelayBank,
    Helper(usize),
}

#[derive(Clone, Copy, Debug)]
enum HeapFieldShape {
    Scalar,
    Arr1D(usize),
    Arr2D(usize, usize),
}

fn classify_heap_field(
    owner: &str,
    field: &str,
    vt: ValueType,
    helpers: &[HelperStructInfo],
) -> Result<Option<(HeapFieldKind, HeapFieldShape)>, LowerError> {
    if !vt.contains_heap(helpers) {
        return Ok(None);
    }
    let elem_kind = |e: ElemType| -> Option<HeapFieldKind> {
        match e {
            ElemType::Ring => Some(HeapFieldKind::Ring),
            ElemType::F32Buf => Some(HeapFieldKind::F32Buf),
            ElemType::U64Buf => Some(HeapFieldKind::U64Buf),
            ElemType::TemporalFrameBuf => Some(HeapFieldKind::TemporalFrameBuf),
            ElemType::BlockAllpass => Some(HeapFieldKind::BlockAllpass),
            ElemType::DelayBank => Some(HeapFieldKind::DelayBank),
            ElemType::Helper(hidx) if helpers[hidx].owns_heap => Some(HeapFieldKind::Helper(hidx)),
            _ => None,
        }
    };
    let (kind_opt, shape) = match vt {
        ValueType::Elem(e) => (elem_kind(e), HeapFieldShape::Scalar),
        ValueType::Array(e, n) => (elem_kind(e), HeapFieldShape::Arr1D(n)),
        ValueType::Array2D(e, m, n) => (elem_kind(e), HeapFieldShape::Arr2D(m, n)),
        _ => {
            return Err(LowerError::UnsupportedConstruct(format!(
                "unsupported heap-owning field shape `{owner}.{field}` of type `{}`",
                vt.blood_name(helpers)
            )));
        }
    };
    let Some(kind) = kind_opt else {
        return Err(LowerError::UnsupportedConstruct(format!(
            "unsupported heap-owning field `{owner}.{field}` of type `{}`",
            vt.blood_name(helpers)
        )));
    };
    Ok(Some((kind, shape)))
}

fn emit_heap_valid_and_drop(
    fn_prefix: &str,
    struct_blood_name: &str,
    heap_fields: &[(String, HeapFieldKind, HeapFieldShape)],
    helpers: &[HelperStructInfo],
    out: &mut String,
) {
    writeln!(
        out,
        "fn {fn_prefix}_is_valid(s: {struct_blood_name}) -> bool {{"
    )
    .unwrap();
    if heap_fields.is_empty() {
        writeln!(out, "    let _ = s").unwrap();
    } else {
        for (fname, kind, shape) in heap_fields {
            let check_fn: String = match kind {
                HeapFieldKind::Ring => "ring_is_valid".to_string(),
                HeapFieldKind::F32Buf => "f32_buf_is_valid".to_string(),
                HeapFieldKind::U64Buf => "u64_buf_is_valid".to_string(),
                HeapFieldKind::TemporalFrameBuf => "temporal_frame_buf_is_valid".to_string(),
                HeapFieldKind::BlockAllpass => "block_allpass_is_valid".to_string(),
                HeapFieldKind::DelayBank => "delay_bank_is_valid".to_string(),
                HeapFieldKind::Helper(hidx) => format!("h_{}_is_valid", helpers[*hidx].name),
            };
            match shape {
                HeapFieldShape::Scalar => {
                    writeln!(out, "    if !{check_fn}(s.{fname}) {{ return false }}").unwrap();
                }
                HeapFieldShape::Arr1D(n) => {
                    for i in 0..*n {
                        writeln!(
                            out,
                            "    if !{check_fn}(s.{fname}[{i}u64]) {{ return false }}"
                        )
                        .unwrap();
                    }
                }
                HeapFieldShape::Arr2D(m, n) => {
                    for i in 0..*n {
                        for j in 0..*m {
                            writeln!(
                                out,
                                "    if !{check_fn}(s.{fname}[{i}u64][{j}u64]) {{ return false }}"
                            )
                            .unwrap();
                        }
                    }
                }
            }
        }
    }
    writeln!(out, "    true\n}}\n").unwrap();

    writeln!(
        out,
        "fn {fn_prefix}_drop(mut s: {struct_blood_name}) needs {{ RtMem, std.Unsafe }} {{"
    )
    .unwrap();
    if heap_fields.is_empty() {
        writeln!(out, "    let _ = s").unwrap();
    } else {
        for (fname, kind, shape) in heap_fields {
            let free_fn: String = match kind {
                HeapFieldKind::Ring => "ring_free".to_string(),
                HeapFieldKind::F32Buf => "f32_buf_free".to_string(),
                HeapFieldKind::U64Buf => "u64_buf_free".to_string(),
                HeapFieldKind::TemporalFrameBuf => "temporal_frame_buf_drop".to_string(),
                HeapFieldKind::BlockAllpass => "block_allpass_free".to_string(),
                HeapFieldKind::DelayBank => "delay_bank_free".to_string(),
                HeapFieldKind::Helper(hidx) => format!("h_{}_drop", helpers[*hidx].name),
            };
            match shape {
                HeapFieldShape::Scalar => {
                    writeln!(out, "    {free_fn}(mut s.{fname})").unwrap();
                }
                HeapFieldShape::Arr1D(n) => {
                    for i in 0..*n {
                        writeln!(out, "    {free_fn}(mut s.{fname}[{i}u64])").unwrap();
                    }
                }
                HeapFieldShape::Arr2D(m, n) => {
                    for i in 0..*n {
                        for j in 0..*m {
                            writeln!(out, "    {free_fn}(mut s.{fname}[{i}u64][{j}u64])").unwrap();
                        }
                    }
                }
            }
        }
    }
    writeln!(out, "}}\n").unwrap();
}

/// Extract the element struct name from `Vec<HelperName>` (single-segment inner path).
fn extract_vec_helper_elem_name(ty: &Type) -> Option<String> {
    let Type::Path(tp) = ty else {
        return None;
    };
    let seg = tp.path.segments.last()?;
    if seg.ident != "Vec" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(ab) = &seg.arguments else {
        return None;
    };
    if ab.args.len() != 1 {
        return None;
    }
    let syn::GenericArgument::Type(Type::Path(inner)) = &ab.args[0] else {
        return None;
    };
    inner.path.segments.last().map(|s| s.ident.to_string())
}

fn is_dynamic_vec_mutator(method: &str) -> bool {
    matches!(
        method,
        "push"
            | "pop"
            | "resize"
            | "resize_with"
            | "clear"
            | "truncate"
            | "extend"
            | "extend_from_slice"
            | "retain"
            | "drain"
            | "insert"
            | "remove"
            | "append"
            | "splice"
            | "swap_remove"
            | "split_off"
            | "dedup"
            | "shrink_to_fit"
            | "reserve"
            | "reserve_exact"
    )
}

fn expr_mutates_self_field_vec(expr: &Expr, field: &str) -> bool {
    match expr {
        Expr::MethodCall(mc) => {
            if is_dynamic_vec_mutator(&mc.method.to_string())
                && let Expr::Field(ef) = &*mc.receiver
                && expr_ident_name(&ef.base).as_deref() == Some("self")
                && matches!(&ef.member, Member::Named(id) if id == field)
            {
                return true;
            }
            expr_mutates_self_field_vec(&mc.receiver, field)
                || mc
                    .args
                    .iter()
                    .any(|a| expr_mutates_self_field_vec(a, field))
        }
        Expr::Block(b) => b
            .block
            .stmts
            .iter()
            .any(|s| stmt_mutates_self_field_vec(s, field)),
        Expr::If(ei) => {
            expr_mutates_self_field_vec(&ei.cond, field)
                || ei
                    .then_branch
                    .stmts
                    .iter()
                    .any(|s| stmt_mutates_self_field_vec(s, field))
                || ei
                    .else_branch
                    .as_ref()
                    .is_some_and(|(_, e)| expr_mutates_self_field_vec(e, field))
        }
        Expr::Match(m) => {
            expr_mutates_self_field_vec(&m.expr, field)
                || m.arms.iter().any(|a| {
                    a.guard
                        .as_ref()
                        .is_some_and(|(_, g)| expr_mutates_self_field_vec(g, field))
                        || expr_mutates_self_field_vec(&a.body, field)
                })
        }
        Expr::ForLoop(fl) => {
            expr_mutates_self_field_vec(&fl.expr, field)
                || fl
                    .body
                    .stmts
                    .iter()
                    .any(|s| stmt_mutates_self_field_vec(s, field))
        }
        Expr::While(ew) => {
            expr_mutates_self_field_vec(&ew.cond, field)
                || ew
                    .body
                    .stmts
                    .iter()
                    .any(|s| stmt_mutates_self_field_vec(s, field))
        }
        Expr::Loop(el) => el
            .body
            .stmts
            .iter()
            .any(|s| stmt_mutates_self_field_vec(s, field)),
        Expr::Binary(b) => {
            expr_mutates_self_field_vec(&b.left, field)
                || expr_mutates_self_field_vec(&b.right, field)
        }
        Expr::Unary(u) => expr_mutates_self_field_vec(&u.expr, field),
        Expr::Assign(a) => {
            expr_mutates_self_field_vec(&a.left, field)
                || expr_mutates_self_field_vec(&a.right, field)
        }
        Expr::Call(c) => {
            expr_mutates_self_field_vec(&c.func, field)
                || c.args.iter().any(|a| expr_mutates_self_field_vec(a, field))
        }
        Expr::Paren(p) => expr_mutates_self_field_vec(&p.expr, field),
        Expr::Reference(r) => expr_mutates_self_field_vec(&r.expr, field),
        Expr::Index(i) => {
            expr_mutates_self_field_vec(&i.expr, field)
                || expr_mutates_self_field_vec(&i.index, field)
        }
        Expr::Field(f) => expr_mutates_self_field_vec(&f.base, field),
        Expr::Cast(c) => expr_mutates_self_field_vec(&c.expr, field),
        Expr::Array(a) => a
            .elems
            .iter()
            .any(|e| expr_mutates_self_field_vec(e, field)),
        Expr::Tuple(t) => t
            .elems
            .iter()
            .any(|e| expr_mutates_self_field_vec(e, field)),
        Expr::Struct(s) => s
            .fields
            .iter()
            .any(|f| expr_mutates_self_field_vec(&f.expr, field)),
        Expr::Closure(cl) => expr_mutates_self_field_vec(&cl.body, field),
        Expr::Return(r) => r
            .expr
            .as_ref()
            .is_some_and(|e| expr_mutates_self_field_vec(e, field)),
        _ => false,
    }
}

fn stmt_mutates_self_field_vec(stmt: &syn::Stmt, field: &str) -> bool {
    match stmt {
        syn::Stmt::Local(l) => l.init.as_ref().is_some_and(|i| {
            expr_mutates_self_field_vec(&i.expr, field)
                || i.diverge
                    .as_ref()
                    .is_some_and(|(_, d)| expr_mutates_self_field_vec(d, field))
        }),
        syn::Stmt::Expr(e, _) => expr_mutates_self_field_vec(e, field),
        _ => false,
    }
}

fn match_range_map_collect_len(expr: &Expr, int_consts: &HashMap<String, usize>) -> Option<usize> {
    let Expr::MethodCall(mc_collect) = expr else {
        return None;
    };
    if mc_collect.method != "collect" || !mc_collect.args.is_empty() {
        return None;
    }
    let Expr::MethodCall(mc_map) = &*mc_collect.receiver else {
        return None;
    };
    if mc_map.method != "map" || mc_map.args.len() != 1 {
        return None;
    }
    let Expr::Closure(cl) = &mc_map.args[0] else {
        return None;
    };
    if cl.inputs.len() != 1 {
        return None;
    }
    let range_expr = match &*mc_map.receiver {
        Expr::Paren(p) => &*p.expr,
        other => other,
    };
    let Expr::Range(er) = range_expr else {
        return None;
    };
    if !matches!(er.limits, syn::RangeLimits::HalfOpen(_)) {
        return None;
    }
    let st = er.start.as_deref()?;
    let en = er.end.as_deref()?;
    if eval_const_usize(st, int_consts) != Some(0) {
        return None;
    }
    let n = eval_const_usize(en, int_consts)?;
    (1..=32).contains(&n).then_some(n)
}

fn extract_vec_f32_pair(ty: &Type) -> bool {
    if let Type::Path(tp) = ty
        && tp.qself.is_none()
        && tp.path.segments.len() == 1
        && tp.path.segments[0].ident == "Vec"
        && let syn::PathArguments::AngleBracketed(ab) = &tp.path.segments[0].arguments
        && ab.args.len() == 1
        && let syn::GenericArgument::Type(inner_ty) = &ab.args[0]
    {
        is_f32_pair_type(inner_ty)
    } else {
        false
    }
}

#[derive(Clone, Copy)]
enum FixedVecShape {
    /// `Vec<Helper>` initialized from a const array (max 32 elements).
    Helpers,
    /// `Vec<(f32, f32)>` initialized from a const array or `0..N` range (max 512 elements).
    F32Pairs,
}

struct FixedVecEnv<'a> {
    int_consts: &'a HashMap<String, usize>,
    consts: &'a [&'a ItemConst],
    helper_map: &'a HashMap<String, usize>,
    type_aliases: &'a HashMap<String, ValueType>,
}

/// Prove that a struct field `field: Vec<T>` is initialized in the constructor
/// to a fixed compile-time length and never dynamically resized anywhere in any `impl`.
fn infer_fixed_vec_helper_len(
    field_name: &str,
    impls: &[&ItemImpl],
    ctor_method_name: &str,
    shape: FixedVecShape,
    env: &FixedVecEnv<'_>,
) -> Option<usize> {
    let &FixedVecEnv {
        int_consts,
        consts,
        helper_map,
        type_aliases,
    } = env;
    let (max_len, allow_range) = match shape {
        FixedVecShape::Helpers => (32, false),
        FixedVecShape::F32Pairs => (512, true),
    };
    // 1. Fail closed if ANY method across ALL inherent `impl Struct` blocks dynamically
    //    resizes/mutates `self.<field>`, and locate the sole constructor across all impl blocks.
    let mut ctor_fn: Option<(&ItemImpl, &ImplItemFn)> = None;
    for imp in impls {
        for item in &imp.items {
            if let ImplItem::Fn(func) = item {
                if func.sig.ident == ctor_method_name {
                    if ctor_fn.is_some() {
                        return None;
                    }
                    ctor_fn = Some((imp, func));
                }
                if func
                    .block
                    .stmts
                    .iter()
                    .any(|s| stmt_mutates_self_field_vec(s, field_name))
                {
                    return None;
                }
            }
        }
    }
    let (imp, ctor) = ctor_fn?;
    let stmts = &ctor.block.stmts;
    if stmts.iter().any(stmt_contains_return) {
        return None;
    }
    let self_struct_name = match &*imp.self_ty {
        Type::Path(tp) => tp.path.segments.last().map(|s| s.ident.to_string()),
        _ => None,
    };
    let is_self_path = |path: &syn::Path| -> bool {
        path.segments.last().is_some_and(|s| {
            let seg = s.ident.to_string();
            seg == "Self" || self_struct_name.as_deref() == Some(seg.as_str())
        })
    };

    // Locate the sole `Self { ... }` / `StructName { ... }` struct literal returned by the constructor.
    let mut self_struct: Option<&syn::ExprStruct> = None;
    for st in stmts {
        match st {
            syn::Stmt::Local(loc) => {
                if let Some(init) = &loc.init
                    && let Expr::Struct(es) = &*init.expr
                    && is_self_path(&es.path)
                {
                    if self_struct.is_some() {
                        return None;
                    }
                    self_struct = Some(es);
                }
            }
            syn::Stmt::Expr(Expr::Struct(es), _) if is_self_path(&es.path) => {
                if self_struct.is_some() {
                    return None;
                }
                self_struct = Some(es);
            }
            _ => {}
        }
    }
    let self_struct = self_struct?;
    let field_val = self_struct
        .fields
        .iter()
        .find(|fv| matches!(&fv.member, Member::Named(id) if id == field_name))?;

    // Pattern A1: direct field initializer `field: (0..N).map(|i| ...).collect()`
    if let Some(n) = match_range_map_collect_len(&field_val.expr, int_consts) {
        return Some(n);
    }

    // Pattern A2 or Pattern B: field initialized from a local variable `local_var`
    let local_var = expr_ident_name(&field_val.expr)?;
    let mut const_arr_lens: HashMap<String, usize> = HashMap::new();
    for c in consts {
        if let Some(ValueType::Array(_, n) | ValueType::ArrayTuple2(_, _, n)) =
            ValueType::from_syn(&c.ty, int_consts, helper_map, type_aliases)
        {
            const_arr_lens.insert(c.ident.to_string(), n);
        }
    }

    for (idx, st) in stmts.iter().enumerate() {
        let syn::Stmt::Local(loc) = st else {
            continue;
        };
        let loc_name = match &loc.pat {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Type(pt) => match &*pt.pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                _ => None,
            },
            _ => None,
        };
        if loc_name.as_deref() != Some(local_var.as_str()) {
            continue;
        }
        let init = loc.init.as_ref()?;
        // Pattern A2: `let lines: Vec<DelayLine> = (0..NUM_LINES).map(...).collect();`
        if let Some(n) = match_range_map_collect_len(&init.expr, int_consts) {
            return Some(n);
        }
        // Pattern B: `let mut speakers = Vec::with_capacity(N); for ... in &ARR { ... speakers.push(...); }`
        if let Expr::Call(ec) = &*init.expr
            && ec.args.len() == 1
            && let Expr::Path(ep) = &*ec.func
            && ep
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>()
                .as_slice()
                == ["Vec", "with_capacity"]
            && let Some(cap_n) = eval_const_usize(&ec.args[0], int_consts)
            && (1..=max_len).contains(&cap_n)
            && let Some(syn::Stmt::Expr(Expr::ForLoop(fl), _)) = stmts.get(idx + 1)
            && !block_contains_loop_ctrl(&fl.body, true, true)
        {
            let arr_expr = match &*fl.expr {
                Expr::Reference(r) => &*r.expr,
                other => other,
            };
            let arr_matches = expr_ident_name(arr_expr)
                .and_then(|n| const_arr_lens.get(&n).copied())
                == Some(cap_n);
            let range_matches = allow_range
                && match arr_expr {
                    Expr::Range(syn::ExprRange {
                        start: Some(st_e),
                        limits: syn::RangeLimits::HalfOpen(_),
                        end: Some(en_e),
                        ..
                    }) => {
                        eval_const_usize(st_e, int_consts) == Some(0)
                            && eval_const_usize(en_e, int_consts) == Some(cap_n)
                    }
                    _ => false,
                };
            let last_is_push = fl.body.stmts.last().is_some_and(|last| {
                matches!(
                    last,
                    syn::Stmt::Expr(Expr::MethodCall(mc), _)
                        if mc.method == "push"
                            && mc.args.len() == 1
                            && expr_ident_name(&mc.receiver).as_deref() == Some(local_var.as_str())
                )
            });
            // Ensure no other statement in `ctor` calls a mutating Vec method on `local_var`.
            let extra_mut = stmts
                .iter()
                .enumerate()
                .any(|(j, s)| j != idx + 1 && stmt_mentions_ident_call(s, &local_var))
                || fl.body.stmts[..fl.body.stmts.len().saturating_sub(1)]
                    .iter()
                    .any(|s| stmt_mentions_ident_call(s, &local_var));
            if (arr_matches || range_matches) && last_is_push && !extra_mut {
                return Some(cap_n);
            }
        }
    }
    None
}

fn stmt_mentions_ident_call(stmt: &syn::Stmt, var: &str) -> bool {
    fn walk(e: &Expr, var: &str) -> bool {
        match e {
            Expr::MethodCall(mc) => {
                if expr_ident_name(&mc.receiver).as_deref() == Some(var)
                    && is_dynamic_vec_mutator(&mc.method.to_string())
                {
                    return true;
                }
                walk(&mc.receiver, var) || mc.args.iter().any(|a| walk(a, var))
            }
            Expr::Block(b) => b
                .block
                .stmts
                .iter()
                .any(|s| stmt_mentions_ident_call(s, var)),
            Expr::If(ei) => {
                walk(&ei.cond, var)
                    || ei
                        .then_branch
                        .stmts
                        .iter()
                        .any(|s| stmt_mentions_ident_call(s, var))
                    || ei.else_branch.as_ref().is_some_and(|(_, e)| walk(e, var))
            }
            Expr::ForLoop(fl) => {
                walk(&fl.expr, var)
                    || fl
                        .body
                        .stmts
                        .iter()
                        .any(|s| stmt_mentions_ident_call(s, var))
            }
            Expr::While(ew) => {
                walk(&ew.cond, var)
                    || ew
                        .body
                        .stmts
                        .iter()
                        .any(|s| stmt_mentions_ident_call(s, var))
            }
            Expr::Loop(el) => el
                .body
                .stmts
                .iter()
                .any(|s| stmt_mentions_ident_call(s, var)),
            Expr::Binary(b) => walk(&b.left, var) || walk(&b.right, var),
            Expr::Unary(u) => walk(&u.expr, var),
            Expr::Assign(a) => walk(&a.left, var) || walk(&a.right, var),
            Expr::Call(c) => walk(&c.func, var) || c.args.iter().any(|a| walk(a, var)),
            Expr::Paren(p) => walk(&p.expr, var),
            Expr::Reference(r) => walk(&r.expr, var),
            _ => false,
        }
    }
    match stmt {
        syn::Stmt::Local(l) => l.init.as_ref().is_some_and(|i| walk(&i.expr, var)),
        syn::Stmt::Expr(e, _) => walk(e, var),
        _ => false,
    }
}

fn detect_live_state_transfer<'a>(
    methods: &HashMap<String, &'a ImplItemFn>,
    struct_name: &str,
) -> Option<LiveStateTransferSpec<'a>> {
    for candidate in ["transfer_state_from", "transfer_processing_state_from"] {
        let Some(func) = methods.get(candidate) else {
            continue;
        };
        if func.sig.inputs.len() != 2 {
            continue;
        }
        let Some(FnArg::Receiver(rec)) = func.sig.inputs.first() else {
            continue;
        };
        if rec.mutability.is_none() {
            continue;
        }
        let Some(FnArg::Typed(pt)) = func.sig.inputs.iter().nth(1) else {
            continue;
        };
        let (inner, prev_is_mut) = match &*pt.ty {
            Type::Reference(r) => (&*r.elem, r.mutability.is_some()),
            other => (other, false),
        };
        if !is_self_type(inner, struct_name) {
            continue;
        }
        let returns_bool = match &func.sig.output {
            ReturnType::Default => false,
            ReturnType::Type(_, ty) => {
                matches!(ty.as_ref(), Type::Path(tp) if tp.path.is_ident("bool"))
            }
        };
        if matches!(&func.sig.output, ReturnType::Default) || returns_bool {
            return Some(LiveStateTransferSpec {
                method_name: candidate,
                returns_bool,
                prev_is_mut,
            });
        }
    }
    None
}

fn collect_imported_ring_consts(
    tree: &UseTree,
    in_tank_mod: bool,
    int_consts: &mut HashMap<String, usize>,
    aliased_chunks: &mut Vec<String>,
    imported_tank_consts: &mut HashSet<String>,
    type_aliases: &mut HashMap<String, ValueType>,
) {
    match tree {
        UseTree::Path(up) => collect_imported_ring_consts(
            &up.tree,
            in_tank_mod || up.ident == "tank",
            int_consts,
            aliased_chunks,
            imported_tank_consts,
            type_aliases,
        ),
        UseTree::Name(un) => match un.ident.to_string().as_str() {
            "MAX_CHUNK" => {
                int_consts.insert("MAX_CHUNK".into(), 32);
                aliased_chunks.push("MAX_CHUNK".into());
            }
            "CHUNK" => {
                int_consts.insert("CHUNK".into(), 32);
                aliased_chunks.push("CHUNK".into());
            }
            "MAX_PARTIALS" => {
                int_consts.insert("MAX_PARTIALS".into(), 32);
            }
            "MAX_TEMPORAL_FRAMES" => {
                int_consts.insert("MAX_TEMPORAL_FRAMES".into(), 128);
            }
            "LINES" if in_tank_mod => {
                int_consts.insert("LINES".into(), 8);
                imported_tank_consts.insert("LINES".into());
            }
            "MIN_DELAY" | "LEFT_SIGNS" | "RIGHT_SIGNS" | "SILENT_ROWS" if in_tank_mod => {
                imported_tank_consts.insert(un.ident.to_string());
            }
            "Row" if in_tank_mod => {
                type_aliases.insert("Row".into(), ValueType::Array(ElemType::F32, 32));
            }
            "Rows" if in_tank_mod => {
                type_aliases.insert("Rows".into(), ValueType::Array2D(ElemType::F32, 32, 8));
            }
            _ => {}
        },
        UseTree::Rename(ur) if ur.ident == "MAX_CHUNK" || ur.ident == "CHUNK" => {
            let alias = ur.rename.to_string();
            int_consts.insert(alias.clone(), 32);
            aliased_chunks.push(alias);
        }
        UseTree::Group(ug) => {
            for t in &ug.items {
                collect_imported_ring_consts(
                    t,
                    in_tank_mod,
                    int_consts,
                    aliased_chunks,
                    imported_tank_consts,
                    type_aliases,
                );
            }
        }
        _ => {}
    }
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
    lower_rust_dsp_to_blood_inner(rust_source, config, None)
}

/// Deterministically lower a Rust DSP source file wrapped in Manifold's linear-phase
/// `OversampleStage` (1x/2x/4x/8x, configurable via JSON `"oversample"` with `default_factor`).
pub fn lower_rust_dsp_to_blood_oversampled(
    rust_source: &str,
    config: &LowerConfig<'_>,
    default_factor: u32,
) -> Result<LoweredBloodPackage, LowerError> {
    if !matches!(default_factor, 1 | 2 | 4 | 8) {
        return Err(LowerError::UnsupportedConstruct(format!(
            "unsupported default oversample factor `{default_factor}` (expected 1, 2, 4, or 8)"
        )));
    }
    lower_rust_dsp_to_blood_inner(rust_source, config, Some(default_factor))
}

fn lower_rust_dsp_to_blood_inner(
    rust_source: &str,
    config: &LowerConfig<'_>,
    oversample_default: Option<u32>,
) -> Result<LoweredBloodPackage, LowerError> {
    let file = syn::parse_file(rust_source).map_err(|e| LowerError::ParseFailed(e.to_string()))?;
    let mut extra_files: Vec<syn::File> = Vec::with_capacity(config.extra_sources.len());
    for extra_src in &config.extra_sources {
        extra_files
            .push(syn::parse_file(extra_src).map_err(|e| LowerError::ParseFailed(e.to_string()))?);
    }

    // 1. Collect top-level constants (resolving integer constants like `PARAM_COUNT` first),
    //    `use` imports (for `std::f64::consts::PI`), free helper functions, the primary DSP
    //    struct, and any same-file / companion-file helper structs.
    let mut consts: Vec<&ItemConst> = Vec::new();
    let mut extra_const_names: HashSet<String> = HashSet::new();
    let mut free_fns: Vec<&ItemFn> = Vec::new();
    let mut extra_free_fn_names: HashSet<String> = HashSet::new();
    let mut slice_free_fns: HashMap<String, syn::ItemFn> = HashMap::new();
    let mut int_consts: HashMap<String, usize> = HashMap::new();
    let mut aliased_chunks: Vec<String> = Vec::new();
    let mut imported_tank_consts: HashSet<String> = HashSet::new();
    let mut type_aliases: HashMap<String, ValueType> = HashMap::new();
    let mut item_type_aliases: Vec<&syn::ItemType> = Vec::new();
    let mut item_enums: Vec<&syn::ItemEnum> = Vec::new();
    let mut all_structs: Vec<&ItemStruct> = Vec::new();
    let mut target_struct: Option<&ItemStruct> = None;
    let mut seen_const_names: HashSet<String> = HashSet::new();
    let mut seen_fn_names: HashSet<String> = HashSet::new();
    let mut seen_struct_names: HashSet<String> = HashSet::new();
    let mut seen_type_alias_names: HashSet<String> = HashSet::new();
    let mut seen_enum_names: HashSet<String> = HashSet::new();
    let mut pi_is_f32 = false;
    let mut pi_is_f64 = false;
    let mut tau_is_f32 = false;
    let mut tau_is_f64 = false;
    let mut sqrt_2_is_f32 = false;
    let mut sqrt_2_is_f64 = false;

    for (file_idx, src_file) in std::iter::once(&file).chain(extra_files.iter()).enumerate() {
        let is_primary_file = file_idx == 0;
        for item in &src_file.items {
            match item {
                Item::Use(ItemUse { tree, .. }) => {
                    let mut prefix = Vec::new();
                    if use_tree_imports_const(tree, &mut prefix, "f32", "PI") {
                        pi_is_f32 = true;
                    }
                    prefix.clear();
                    if use_tree_imports_const(tree, &mut prefix, "f64", "PI") {
                        pi_is_f64 = true;
                    }
                    prefix.clear();
                    if use_tree_imports_const(tree, &mut prefix, "f32", "TAU") {
                        tau_is_f32 = true;
                    }
                    prefix.clear();
                    if use_tree_imports_const(tree, &mut prefix, "f64", "TAU") {
                        tau_is_f64 = true;
                    }
                    prefix.clear();
                    if use_tree_imports_const(tree, &mut prefix, "f32", "SQRT_2") {
                        sqrt_2_is_f32 = true;
                    }
                    prefix.clear();
                    if use_tree_imports_const(tree, &mut prefix, "f64", "SQRT_2") {
                        sqrt_2_is_f64 = true;
                    }
                    collect_imported_ring_consts(
                        tree,
                        false,
                        &mut int_consts,
                        &mut aliased_chunks,
                        &mut imported_tank_consts,
                        &mut type_aliases,
                    );
                }
                Item::Type(it) => {
                    if it.generics.params.is_empty() {
                        let tname = it.ident.to_string();
                        if !seen_type_alias_names.insert(tname.clone()) {
                            return Err(LowerError::UnsupportedConstruct(format!(
                                "duplicate type alias `{tname}` across primary and extra_sources"
                            )));
                        }
                        item_type_aliases.push(it);
                    }
                }
                Item::Const(c) => {
                    let cname = c.ident.to_string();
                    if !seen_const_names.insert(cname.clone()) {
                        // Allow exact identical scalar literal constants shared across companion files
                        // (e.g. `const SPEED_OF_SOUND_MPS: f32 = 343.0;` in `foa_encoder.rs` & `foa_binaural.rs`).
                        let identical_lit = consts.iter().find(|p| p.ident == c.ident).is_some_and(
                            |prev| {
                                type_summary(&prev.ty) == type_summary(&c.ty)
                                    && match (&*prev.expr, &*c.expr) {
                                        (
                                            syn::Expr::Lit(syn::ExprLit { lit: a, .. }),
                                            syn::Expr::Lit(syn::ExprLit { lit: b, .. }),
                                        ) => match (a, b) {
                                            (syn::Lit::Float(fa), syn::Lit::Float(fb)) => {
                                                matches!(
                                                    (fa.base10_parse::<f64>(), fb.base10_parse::<f64>()),
                                                    (Ok(x), Ok(y)) if x.to_bits() == y.to_bits()
                                                ) && fa.suffix() == fb.suffix()
                                            }
                                            (syn::Lit::Int(ia), syn::Lit::Int(ib)) => {
                                                matches!(
                                                    (ia.base10_parse::<i128>(), ib.base10_parse::<i128>()),
                                                    (Ok(x), Ok(y)) if x == y
                                                ) && ia.suffix() == ib.suffix()
                                            }
                                            (syn::Lit::Bool(ba), syn::Lit::Bool(bb)) => {
                                                ba.value == bb.value
                                            }
                                            _ => false,
                                        },
                                        _ => false,
                                    }
                            },
                        );
                        if !identical_lit {
                            return Err(LowerError::UnsupportedConstruct(format!(
                                "duplicate top-level const `{cname}` across primary and extra_sources"
                            )));
                        }
                        continue;
                    }
                    consts.push(c);
                    if !is_primary_file {
                        extra_const_names.insert(cname);
                    }
                }
                Item::Enum(en) => {
                    let ename = en.ident.to_string();
                    if !seen_enum_names.insert(ename.clone()) {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "duplicate enum `{ename}` across primary and extra_sources"
                        )));
                    }
                    item_enums.push(en);
                }
                Item::Fn(f) => {
                    let fname = f.sig.ident.to_string();
                    let has_any_slice_param = f.sig.inputs.iter().any(|arg| {
                        matches!(
                            arg,
                            FnArg::Typed(pt)
                                if typed_slice_ref_elem(&pt.ty, false).is_some()
                                    || typed_slice_ref_elem(&pt.ty, true).is_some()
                        )
                    });
                    if !seen_fn_names.insert(fname.clone()) {
                        // Allow exact identical canonical `flush_denormal(x: f32) -> f32`
                        // (`if x.abs() < <thresh> { 0.0 } else { x }`) across companion files
                        // only when both definitions have the exact same AST shape and threshold.
                        let identical_flush = fname == "flush_denormal"
                            && free_fns
                                .iter()
                                .find(|p| p.sig.ident == f.sig.ident)
                                .is_some_and(|prev| {
                                    matches!(
                                        (
                                            extract_canonical_flush_denormal_threshold(prev),
                                            extract_canonical_flush_denormal_threshold(f),
                                        ),
                                        (Some(a), Some(b)) if a.to_bits() == b.to_bits()
                                    )
                                });
                        if identical_flush {
                            continue;
                        }
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "duplicate top-level function `{fname}` across primary and extra_sources"
                        )));
                    }
                    if has_any_slice_param {
                        slice_free_fns.insert(fname, f.clone());
                    } else {
                        if !is_primary_file {
                            extra_free_fn_names.insert(fname);
                        }
                        free_fns.push(f);
                    }
                }
                Item::Struct(s) => {
                    let sname = s.ident.to_string();
                    if !seen_struct_names.insert(sname.clone()) {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "duplicate struct `{sname}` across primary and extra_sources"
                        )));
                    }
                    if is_primary_file
                        && matches!(s.vis, syn::Visibility::Public(_))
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
    }
    if (pi_is_f32 && pi_is_f64) || (tau_is_f32 && tau_is_f64) || (sqrt_2_is_f32 && sqrt_2_is_f64) {
        return Err(LowerError::UnsupportedConstruct(
            "conflicting unqualified f32 and f64 math constant imports (`PI`/`TAU`/`SQRT_2`) across primary and extra_sources"
                .into(),
        ));
    }

    // Populate integer constants to a fixed point so primary-file consts may reference
    // `extra_sources` consts regardless of file order.
    loop {
        let mut progressed = false;
        for c in &consts {
            let cname = c.ident.to_string();
            if int_consts.contains_key(&cname) {
                continue;
            }
            if let Some(v) = eval_const_usize(&c.expr, &int_consts) {
                int_consts.insert(cname, v);
                progressed = true;
            }
        }
        if !progressed {
            break;
        }
    }

    // Collect fieldless enums as `u8` discriminants (`enum Stage { Idle, Running, ... }`).
    let mut enum_variants: HashMap<(String, String), u8> = HashMap::new();
    for en in &item_enums {
        let ename = en.ident.to_string();
        if !en.generics.params.is_empty() {
            continue;
        }
        let mut all_unit = !en.variants.is_empty();
        let mut next_disc: usize = 0;
        let mut parsed: Vec<(String, u8)> = Vec::with_capacity(en.variants.len());
        for var in &en.variants {
            if !matches!(var.fields, syn::Fields::Unit) {
                all_unit = false;
                break;
            }
            let disc = if let Some((_, expr)) = &var.discriminant {
                let Some(v) = eval_const_usize(expr, &int_consts) else {
                    all_unit = false;
                    break;
                };
                v
            } else {
                next_disc
            };
            if disc > usize::from(u8::MAX) {
                all_unit = false;
                break;
            }
            parsed.push((var.ident.to_string(), disc as u8));
            next_disc = disc.saturating_add(1);
        }
        if all_unit {
            if seen_struct_names.contains(&ename) || seen_type_alias_names.contains(&ename) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "enum `{ename}` collides with a struct or type alias of the same name"
                )));
            }
            type_aliases.insert(ename.clone(), ValueType::Elem(ElemType::U8));
            for (vname, disc) in parsed {
                enum_variants.insert((ename.clone(), vname), disc);
            }
        }
    }

    let item_struct = target_struct.ok_or(LowerError::MissingPrimaryStruct)?;
    let struct_name = item_struct.ident.to_string();
    if !item_struct.generics.params.is_empty() {
        return Err(LowerError::UnsupportedConstruct(format!(
            "generic struct `{struct_name}`"
        )));
    }

    // Resolve same-file `type Alias = ...;` declarations before structs so structs & methods
    // can reference local aliases (while concrete structs still take priority in `ValueType::from_syn`).
    for it in &item_type_aliases {
        if let Some(vt) = ValueType::from_syn(&it.ty, &int_consts, &HashMap::new(), &type_aliases) {
            type_aliases.insert(it.ident.to_string(), vt);
        }
    }

    // Prune dead sibling structs and unreferenced `extra_sources` free functions/consts
    // (collision checks already ran above across all files). This lets multi-node files
    // like `partial_nodes.rs` and off-thread analysis companion files like `temporal_partials.rs`
    // lower cleanly without pulling in unrelated structs or off-thread `Vec` functions.
    let mut reachable_idents: HashSet<String> = HashSet::new();
    collect_idents_in_struct(item_struct, &mut reachable_idents);
    for item in &file.items {
        if let Item::Impl(imp) = item
            && imp.trait_.is_none()
            && matches!(
                &*imp.self_ty,
                Type::Path(tp) if tp.path.segments.last().is_some_and(|s| s.ident == struct_name)
            )
        {
            collect_idents_in_impl(imp, &mut reachable_idents);
        }
    }
    for b in &config.ctor_args {
        for tok in b
            .default_blood
            .split(|c: char| !c.is_alphanumeric() && c != '_')
        {
            if !tok.is_empty() {
                reachable_idents.insert(tok.to_string());
            }
        }
    }
    for f in &free_fns {
        if !extra_free_fn_names.contains(&f.sig.ident.to_string()) {
            collect_idents_in_fn(f, &mut reachable_idents);
        }
    }
    for c in &consts {
        if !extra_const_names.contains(&c.ident.to_string()) {
            collect_idents_in_const(c, &mut reachable_idents);
        }
    }
    loop {
        let before = reachable_idents.len();
        for c in &consts {
            if reachable_idents.contains(&c.ident.to_string()) {
                collect_idents_in_const(c, &mut reachable_idents);
            }
        }
        for f in &free_fns {
            if reachable_idents.contains(&f.sig.ident.to_string()) {
                collect_idents_in_fn(f, &mut reachable_idents);
            }
        }
        for (fname, f) in &slice_free_fns {
            if reachable_idents.contains(fname) {
                collect_idents_in_fn(f, &mut reachable_idents);
            }
        }
        for it in &item_type_aliases {
            if reachable_idents.contains(&it.ident.to_string()) {
                collect_idents_in_type(&it.ty, &mut reachable_idents);
            }
        }
        for hs in &all_structs {
            let hname = hs.ident.to_string();
            if reachable_idents.contains(&hname) {
                collect_idents_in_struct(hs, &mut reachable_idents);
                for sf in std::iter::once(&file).chain(extra_files.iter()) {
                    for it in &sf.items {
                        if let Item::Impl(imp) = it
                            && (imp.trait_.is_none()
                                || imp.trait_.as_ref().is_some_and(|(_, tp, _)| {
                                    tp.segments.last().is_some_and(|s| s.ident == "Default")
                                }))
                            && matches!(
                                &*imp.self_ty,
                                Type::Path(tp) if tp.path.segments.last().is_some_and(|s| s.ident == hname)
                            )
                        {
                            collect_idents_in_impl(imp, &mut reachable_idents);
                        }
                    }
                }
            }
        }
        if reachable_idents.len() == before {
            break;
        }
    }
    all_structs.retain(|hs| reachable_idents.contains(&hs.ident.to_string()));
    free_fns.retain(|f| {
        let n = f.sig.ident.to_string();
        !extra_free_fn_names.contains(&n) || reachable_idents.contains(&n)
    });
    consts.retain(|c| {
        let n = c.ident.to_string();
        !extra_const_names.contains(&n) || reachable_idents.contains(&n)
    });

    // Collect same-file helper structs in topological fixed-point order (so a helper struct
    // referencing another helper declared later still resolves cleanly).
    let mut helpers: Vec<HelperStructInfo> = Vec::new();
    let mut helper_map: HashMap<String, usize> = HashMap::new();
    let mut accepted_mask = vec![false; all_structs.len()];
    loop {
        let mut progress = false;
        for (si, hs) in all_structs.iter().enumerate() {
            if accepted_mask[si] || !hs.generics.params.is_empty() {
                continue;
            }
            let Fields::Named(h_named) = &hs.fields else {
                continue;
            };
            let mut h_fields = Vec::new();
            let mut h_field_types = HashMap::new();
            let mut h_fixed_vec_fields: HashMap<String, (usize, usize)> = HashMap::new();
            let hname_str = hs.ident.to_string();
            let h_impls: Vec<&ItemImpl> = std::iter::once(&file)
                .chain(extra_files.iter())
                .flat_map(|sf| sf.items.iter())
                .filter_map(|it| match it {
                    Item::Impl(imp)
                        if imp.trait_.is_none()
                            && matches!(
                                &*imp.self_ty,
                                Type::Path(tp) if tp.path.segments.last().is_some_and(|s| s.ident == hname_str)
                            ) =>
                    {
                        Some(imp)
                    }
                    _ => None,
                })
                .collect();
            let mut ok = true;
            for Field { ident, ty, .. } in &h_named.named {
                let Some(id) = ident else {
                    ok = false;
                    break;
                };
                let fname = id.to_string();
                let vt = if let Some(vt) =
                    ValueType::from_syn(ty, &int_consts, &helper_map, &type_aliases)
                {
                    vt
                } else if let Some(inner_hidx) =
                    extract_vec_helper_elem_name(ty).and_then(|en| helper_map.get(&en).copied())
                    && !h_impls.is_empty()
                    && let Some(fixed_len) = infer_fixed_vec_helper_len(
                        &fname,
                        &h_impls,
                        "new",
                        FixedVecShape::Helpers,
                        &FixedVecEnv {
                            int_consts: &int_consts,
                            consts: &consts,
                            helper_map: &helper_map,
                            type_aliases: &type_aliases,
                        },
                    )
                {
                    h_fixed_vec_fields.insert(fname.clone(), (inner_hidx, fixed_len));
                    ValueType::Array(ElemType::Helper(inner_hidx), fixed_len)
                } else {
                    ok = false;
                    break;
                };
                if classify_heap_field(&hname_str, &fname, vt, &helpers).is_err() {
                    ok = false;
                    break;
                }
                h_field_types.insert(fname.clone(), vt);
                h_fields.push((fname, vt));
            }
            if ok {
                accepted_mask[si] = true;
                progress = true;
                let idx = helpers.len();
                let hname = hname_str;
                let owns_heap = h_fields.iter().any(|(_, vt)| vt.contains_heap(&helpers));
                let has_default = !owns_heap
                    && struct_derives_default(hs)
                    && h_fields
                        .iter()
                        .all(|(_, vt)| vt.default_zero_blood(&helpers).is_some());
                helper_map.insert(hname.clone(), idx);
                helpers.push(HelperStructInfo {
                    name: hname,
                    fields: h_fields,
                    field_types: h_field_types,
                    has_default,
                    owns_heap,
                    consts: HashMap::new(),
                    method_mut_self: HashMap::new(),
                    method_param_types: HashMap::new(),
                    method_param_mut: HashMap::new(),
                    method_has_slice_io: HashSet::new(),
                    method_slice_f32_params: HashMap::new(),
                    method_planar_arrays: HashMap::new(),
                    fixed_vec_fields: h_fixed_vec_fields,
                    method_return_types: HashMap::new(),
                });
            }
        }
        if !progress {
            break;
        }
    }

    // Re-resolve any same-file / extra_sources `type Alias = ...;` referencing a helper struct
    // (fixed-point for alias chains) BEFORE resolving helper methods and primary struct fields.
    loop {
        let mut progress = false;
        for it in &item_type_aliases {
            let k = it.ident.to_string();
            if !type_aliases.contains_key(&k)
                && let Some(vt) =
                    ValueType::from_syn(&it.ty, &int_consts, &helper_map, &type_aliases)
            {
                type_aliases.insert(k, vt);
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }

    // Collect `impl <Helper>` methods, associated constants, and explicit `impl Default for <Helper>`
    // across primary + extra_sources.
    let mut helper_impl_fns: Vec<Vec<(String, &ImplItemFn)>> = vec![Vec::new(); helpers.len()];
    let mut helper_impl_consts: Vec<Vec<&syn::ImplItemConst>> = vec![Vec::new(); helpers.len()];
    let mut helper_default_fns: Vec<Option<&ImplItemFn>> = vec![None; helpers.len()];
    for src_file in std::iter::once(&file).chain(extra_files.iter()) {
        for item in &src_file.items {
            if let Item::Impl(imp) = item
                && let Some((_, trait_path, _)) = &imp.trait_
                && trait_path
                    .segments
                    .last()
                    .is_some_and(|s| s.ident == "Default")
                && let Type::Path(tp) = &*imp.self_ty
                && let Some(seg) = tp.path.segments.last()
                && let Some(&hidx) = helper_map.get(&seg.ident.to_string())
                && !helpers[hidx].owns_heap
            {
                for impl_item in &imp.items {
                    if let ImplItem::Fn(func) = impl_item
                        && func.sig.ident == "default"
                        && func.sig.inputs.is_empty()
                    {
                        helpers[hidx].has_default = true;
                        helper_default_fns[hidx] = Some(func);
                    }
                }
            }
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
                            ValueType::from_syn(&ic.ty, &int_consts, &helper_map, &type_aliases)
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
                        let mut slice_f32_flags = Vec::new();
                        let mut has_out_slice = false;
                        let mut planar_arrays: Vec<Option<(bool, usize)>> = Vec::new();
                        let mut has_any_planar_array = false;
                        for arg in &func.sig.inputs {
                            if let FnArg::Typed(pt) = arg {
                                if is_f32_slice_ref(&pt.ty, true) {
                                    has_out_slice = true;
                                    planar_arrays.push(None);
                                } else if let Some(k) =
                                    is_planar_slice_array_ref(&pt.ty, false, &int_consts)
                                {
                                    has_any_planar_array = true;
                                    planar_arrays.push(Some((false, k)));
                                } else if let Some(k) =
                                    is_planar_slice_array_ref(&pt.ty, true, &int_consts)
                                {
                                    has_out_slice = true;
                                    has_any_planar_array = true;
                                    planar_arrays.push(Some((true, k)));
                                } else {
                                    planar_arrays.push(None);
                                }
                            }
                        }
                        let is_block_slice_io = has_out_slice || has_any_planar_array;
                        for arg in &func.sig.inputs {
                            if let FnArg::Typed(pt) = arg {
                                if is_f32_slice_ref(&pt.ty, false) {
                                    if !is_block_slice_io {
                                        slice_f32_flags.push(true);
                                    }
                                    continue;
                                }
                                if is_f32_slice_ref(&pt.ty, true)
                                    || is_planar_slice_array_ref(&pt.ty, false, &int_consts)
                                        .is_some()
                                    || is_planar_slice_array_ref(&pt.ty, true, &int_consts)
                                        .is_some()
                                {
                                    continue;
                                }
                                slice_f32_flags.push(false);
                                pmut.push(
                                    matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some()),
                                );
                                let inner_ty = match &*pt.ty {
                                    Type::Reference(r) => &*r.elem,
                                    other => other,
                                };
                                if is_self_type(inner_ty, &helpers[hidx].name) {
                                    ptypes.push(ValueType::Elem(ElemType::Helper(hidx)));
                                } else if let Some(vt) = ValueType::from_syn(
                                    &pt.ty,
                                    &int_consts,
                                    &helper_map,
                                    &type_aliases,
                                ) {
                                    ptypes.push(vt);
                                }
                            }
                        }
                        if is_block_slice_io {
                            helpers[hidx].method_has_slice_io.insert(mname.clone());
                        } else if slice_f32_flags.iter().any(|&b| b) {
                            helpers[hidx]
                                .method_slice_f32_params
                                .insert(mname.clone(), slice_f32_flags);
                        }
                        if has_any_planar_array {
                            helpers[hidx]
                                .method_planar_arrays
                                .insert(mname.clone(), planar_arrays);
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
                            } else if let Some(vt) =
                                ValueType::from_syn(ty, &int_consts, &helper_map, &type_aliases)
                            {
                                helpers[hidx].method_return_types.insert(mname.clone(), vt);
                            }
                        }
                        helper_impl_fns[hidx].push((mname, func));
                    }
                }
            }
        }
    }

    let Fields::Named(named_fields) = &item_struct.fields else {
        return Err(LowerError::UnsupportedConstruct(format!(
            "tuple/unit struct `{struct_name}`"
        )));
    };

    // 2. Locate `impl <Struct>` block early so primary `Vec<Helper>` fields can prove fixed
    //    compile-time length and zero dynamic resizing across every method.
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
    let ctor_name_pre = config.ctor_method.unwrap_or("new");

    let mut fields: Vec<(String, ValueType)> = Vec::new();
    let mut field_types: HashMap<String, ValueType> = HashMap::new();
    let mut heap_fields: Vec<(String, HeapFieldKind, HeapFieldShape)> = Vec::new();
    let mut fixed_vec_fields: HashMap<String, (usize, usize)> = HashMap::new();
    let mut fixed_vec_pair_fields: HashMap<String, usize> = HashMap::new();
    let mut fixed_box_tf_fields: HashMap<String, usize> = HashMap::new();
    for Field { ident, ty, .. } in &named_fields.named {
        let name = ident
            .as_ref()
            .ok_or_else(|| LowerError::UnsupportedConstruct("unnamed field".into()))?
            .to_string();
        let vt = if let Some(vt) = ValueType::from_syn(ty, &int_consts, &helper_map, &type_aliases)
        {
            if vt == ValueType::Elem(ElemType::TemporalFrameBuf)
                && let Type::Path(tp) = ty
                && let Some(seg) = tp.path.segments.last()
                && seg.ident == "Box"
                && let syn::PathArguments::AngleBracketed(ab) = &seg.arguments
                && let Some(syn::GenericArgument::Type(Type::Array(arr))) = ab.args.first()
                && let Some(n) = eval_const_usize(&arr.len, &int_consts)
            {
                fixed_box_tf_fields.insert(name.clone(), n);
            }
            vt
        } else if let Some(elem_hname) = extract_vec_helper_elem_name(ty)
            && let Some(&hidx) = helper_map.get(&elem_hname)
            && let Some(fixed_len) = infer_fixed_vec_helper_len(
                &name,
                &[imp],
                ctor_name_pre,
                FixedVecShape::Helpers,
                &FixedVecEnv {
                    int_consts: &int_consts,
                    consts: &consts,
                    helper_map: &helper_map,
                    type_aliases: &type_aliases,
                },
            )
        {
            fixed_vec_fields.insert(name.clone(), (hidx, fixed_len));
            ValueType::Array(ElemType::Helper(hidx), fixed_len)
        } else if extract_vec_f32_pair(ty)
            && let Some(fixed_len) = infer_fixed_vec_helper_len(
                &name,
                &[imp],
                ctor_name_pre,
                FixedVecShape::F32Pairs,
                &FixedVecEnv {
                    int_consts: &int_consts,
                    consts: &consts,
                    helper_map: &helper_map,
                    type_aliases: &type_aliases,
                },
            )
        {
            fixed_vec_pair_fields.insert(name.clone(), fixed_len);
            ValueType::ArrayTuple2(ElemType::F32, ElemType::F32, fixed_len)
        } else {
            return Err(LowerError::UnsupportedFieldType {
                struct_name,
                field: name,
                ty: type_summary(ty),
            });
        };
        if let Some((kind, shape)) = classify_heap_field(&struct_name, &name, vt, &helpers)? {
            heap_fields.push((name.clone(), kind, shape));
        }
        field_types.insert(name.clone(), vt);
        fields.push((name, vt));
    }
    let uses_ring = !heap_fields.is_empty();

    let mut methods: HashMap<String, &ImplItemFn> = HashMap::new();
    let mut method_order: Vec<String> = Vec::new();
    for item in &imp.items {
        if let ImplItem::Fn(func) = item {
            let name = func.sig.ident.to_string();
            method_order.push(name.clone());
            methods.insert(name, func);
        }
    }

    let is_partials_output_spec = config.spec.outputs.len() == 1
        && config.spec.outputs[0].signal == manifold_node::SignalKind::Partials
        && config.spec.inputs.iter().all(|p| {
            matches!(
                p.signal,
                manifold_node::SignalKind::Partials | manifold_node::SignalKind::Control
            )
        });
    let planar_method_name_opt: Option<&str> = if is_partials_output_spec {
        if methods.contains_key("process") {
            Some("process")
        } else if methods.contains_key("output") {
            Some("output")
        } else {
            None
        }
    } else if methods.contains_key("process_planar_with_sidechain") {
        Some("process_planar_with_sidechain")
    } else if methods.get("process_planar_ext").is_some_and(|f| {
        !f.sig.inputs.iter().any(|arg| {
            matches!(
                arg,
                FnArg::Typed(pt)
                    if matches!(
                        &*pt.ty,
                        Type::Path(tp)
                            if tp.path.segments.last().is_some_and(|s| s.ident == "TransportSpan")
                    )
            )
        })
    }) {
        Some("process_planar_ext")
    } else if methods.contains_key("process_planar") {
        Some("process_planar")
    } else if methods.contains_key("process_block_with_phase") {
        Some("process_block_with_phase")
    } else if methods.contains_key("process_control") {
        Some("process_control")
    } else if methods.contains_key("process_split") {
        Some("process_split")
    } else if methods.contains_key("process_block") {
        Some("process_block")
    } else if methods.contains_key("process_cv") {
        Some("process_cv")
    } else {
        None
    };

    let oversample_wrap: Option<OversampleWrapSpec> = if let Some(def_factor) = oversample_default {
        let kernel = if methods.contains_key("process_sample") {
            OversampleKernelKind::SampleArray2
        } else if methods.contains_key("process_frame") {
            OversampleKernelKind::FrameTuple2
        } else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`impl {struct_name}` missing per-frame kernel (`process_sample` or `process_frame`) for oversampled lowering"
            )));
        };
        let has_skip = methods
            .get("skip")
            .is_some_and(|f| is_planar_stereo_input_only_sig(f, &int_consts).is_some());
        let has_settle = methods
            .get("settle")
            .is_some_and(|f| is_planar_stereo_input_only_sig(f, &int_consts).is_some());
        Some(OversampleWrapSpec {
            default_factor: def_factor,
            kernel,
            has_planar: planar_method_name_opt.is_some(),
            has_skip,
            has_settle,
        })
    } else {
        None
    };

    let is_pure_midi_spec = config
        .spec
        .inputs
        .iter()
        .all(|p| p.signal == manifold_node::SignalKind::Midi)
        && config
            .spec
            .outputs
            .iter()
            .all(|p| p.signal == manifold_node::SignalKind::Midi);
    let planar_method_name = match (planar_method_name_opt, oversample_wrap) {
        (Some(name), _) => name,
        (None, Some(_)) => "",
        (None, None) if is_pure_midi_spec => "",
        (None, None) => {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`impl {struct_name}` missing `process_planar`"
            )));
        }
    };
    let ctor_method_name = config.ctor_method.unwrap_or("new");
    if !methods.contains_key(ctor_method_name) {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`impl {struct_name}` missing required method `{ctor_method_name}`"
        )));
    }
    let has_set_parameter_method = methods.contains_key("set_parameter");
    if !has_set_parameter_method && !config.spec.parameters.is_empty() {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`impl {struct_name}` missing required method `set_parameter`"
        )));
    }
    let has_reset_method = methods.contains_key("reset");
    let has_send_event_method = if let Some(se_fn) = methods.get("send_event") {
        let valid_sig = se_fn.sig.inputs.len() == 2
            && matches!(se_fn.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(
                se_fn.sig.inputs[1],
                FnArg::Typed(ref pt)
                    if matches!(
                        ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases),
                        Some(ValueType::Elem(ElemType::EventKind))
                    )
            )
            && matches!(se_fn.sig.output, ReturnType::Default);
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::send_event` must have signature `(&mut self, event: EventKind)`"
            )));
        }
        true
    } else {
        false
    };
    if config
        .spec
        .inputs
        .iter()
        .any(|p| p.signal == manifold_node::SignalKind::Midi)
        && !has_send_event_method
    {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`{struct_name}` declares a MIDI input port without a lowerable `send_event` method"
        )));
    }
    let mut has_drain_midi = false;
    if let Some(dm_fn) = methods.get("drain_midi_output") {
        let valid_sig = dm_fn.sig.inputs.len() == 2
            && matches!(dm_fn.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(
                dm_fn.sig.inputs[1],
                FnArg::Typed(ref pt)
                    if matches!(
                        &*pt.ty,
                        Type::Reference(r)
                            if r.mutability.is_some()
                                && matches!(
                                    &*r.elem,
                                    Type::Slice(sl)
                                        if ValueType::from_syn(
                                            &sl.elem,
                                            &int_consts,
                                            &helper_map,
                                            &type_aliases,
                                        ) == Some(ValueType::Tuple2(
                                            ElemType::U64,
                                            ElemType::EventKind,
                                        ))
                                )
                    )
            )
            && matches!(
                &dm_fn.sig.output,
                ReturnType::Type(_, ty)
                    if matches!(
                        ValueType::from_syn(ty, &int_consts, &helper_map, &type_aliases),
                        Some(ValueType::Elem(ElemType::U64))
                    )
            );
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::drain_midi_output` must have signature `(&mut self, out: &mut [(usize, EventKind)]) -> usize`"
            )));
        }
        has_drain_midi = true;
    }
    if config
        .spec
        .outputs
        .iter()
        .any(|p| p.signal == manifold_node::SignalKind::Midi)
        && !has_drain_midi
    {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`{struct_name}` declares a MIDI output port without a lowerable `drain_midi_output` method"
        )));
    }
    let has_apply_host_transport = if let Some(ht_fn) = methods.get("apply_host_transport") {
        let valid_sig = ht_fn.sig.inputs.len() == 2
            && matches!(ht_fn.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(
                ht_fn.sig.inputs[1],
                FnArg::Typed(ref pt)
                    if matches!(
                        ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases),
                        Some(ValueType::Elem(ElemType::TransportState))
                    ) || matches!(
                        &*pt.ty,
                        Type::Path(tp) if tp.qself.is_none()
                            && tp.path.segments.last().is_some_and(|s| s.ident == "TransportState")
                    )
            )
            && matches!(ht_fn.sig.output, ReturnType::Default);
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::apply_host_transport` must have signature `(&mut self, transport: TransportState)`"
            )));
        }
        true
    } else {
        false
    };
    let has_apply_command = if let Some(cmd_fn) = methods.get("apply_command") {
        let valid_sig = cmd_fn.sig.inputs.len() == 3
            && matches!(cmd_fn.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(
                cmd_fn.sig.inputs[1],
                FnArg::Typed(ref pt)
                    if matches!(
                        ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases),
                        Some(ValueType::Elem(ElemType::U32))
                    )
            )
            && matches!(cmd_fn.sig.inputs[2], FnArg::Typed(ref pt) if is_f32_slice_ref(&pt.ty, false))
            && matches!(
                &cmd_fn.sig.output,
                ReturnType::Type(_, ty)
                    if matches!(
                        ValueType::from_syn(ty, &int_consts, &helper_map, &type_aliases),
                        Some(ValueType::Elem(ElemType::Bool))
                    )
            );
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::apply_command` must have signature `(&mut self, opcode: u32, args: &[f32]) -> bool`"
            )));
        }
        true
    } else {
        false
    };
    let synth_target_from_snapshot =
        !methods.contains_key("target_parameter") && methods.contains_key("control_snapshot");
    let has_target_parameter_method = methods.contains_key("target_parameter");
    if !has_target_parameter_method
        && !synth_target_from_snapshot
        && !config.spec.parameters.is_empty()
    {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`impl {struct_name}` missing required method `target_parameter`"
        )));
    }

    if let Some(hook) = &config.partials_input_hook {
        if config.spec.inputs.get(hook.port_idx).map(|p| p.signal)
            != Some(manifold_node::SignalKind::Partials)
        {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`partials_input_hook` port {} on `{struct_name}` is not `SignalKind::Partials`",
                hook.port_idx
            )));
        }
        let Some(hm) = methods.get(&hook.method) else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`partials_input_hook` method `{}` not found on `{struct_name}`",
                hook.method
            )));
        };
        let valid_sig = hm.sig.inputs.len() == 2
            && matches!(hm.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(
                hm.sig.inputs[1],
                FnArg::Typed(ref pt)
                    if ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases)
                        == Some(ValueType::Elem(ElemType::PartialSet))
            )
            && matches!(
                &hm.sig.output,
                ReturnType::Type(_, ty)
                    if ValueType::from_syn(ty, &int_consts, &helper_map, &type_aliases)
                        == Some(ValueType::Elem(ElemType::Bool))
            );
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::{}` must have signature `(&mut self, set: PartialSet) -> bool`",
                hook.method
            )));
        }
    }
    if let Some(pr) = &config.partial_resource {
        let Some(pm) = methods.get(&pr.method) else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`partial_resource` method `{}` not found on `{struct_name}`",
                pr.method
            )));
        };
        let valid_sig = if pr.slot.is_some() {
            pm.sig.inputs.len() == 2
                && matches!(pm.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
                && matches!(
                    pm.sig.inputs[1],
                    FnArg::Typed(ref pt)
                        if ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases)
                            == Some(ValueType::Elem(ElemType::PartialSet))
                )
        } else {
            pm.sig.inputs.len() == 3
                && matches!(pm.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
                && matches!(
                    pm.sig.inputs[1],
                    FnArg::Typed(ref pt)
                        if ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases)
                            == Some(ValueType::Elem(ElemType::U64))
                )
                && matches!(
                    pm.sig.inputs[2],
                    FnArg::Typed(ref pt)
                        if ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases)
                            == Some(ValueType::Elem(ElemType::PartialSet))
                )
        } && matches!(
            &pm.sig.output,
            ReturnType::Type(_, ty)
                if ValueType::from_syn(ty, &int_consts, &helper_map, &type_aliases)
                    == Some(ValueType::Elem(ElemType::Bool))
        );
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::{}` has invalid `partial_resource` signature",
                pr.method
            )));
        }
    }
    if let LowerPostCtor::PreloadSingleSine(mname) = config.post_ctor {
        let Some(pm) = methods.get(mname) else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`post_ctor` method `{mname}` not found on `{struct_name}`"
            )));
        };
        let valid_sig = pm.sig.inputs.len() == 2
            && matches!(pm.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(
                pm.sig.inputs[1],
                FnArg::Typed(ref pt)
                    if ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases)
                        == Some(ValueType::Elem(ElemType::PartialSet))
            );
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`post_ctor` method `{struct_name}::{mname}` must take `(&mut self, PartialSet)`"
            )));
        }
    }
    for cmd in &config.commands {
        let Some(cm) = methods.get(&cmd.method) else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`commands` method `{}` not found on `{struct_name}`",
                cmd.method
            )));
        };
        let valid_sig = cm.sig.inputs.len() == 1
            && matches!(cm.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(cm.sig.output, ReturnType::Default);
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`commands` method `{struct_name}::{}` must have signature `(&mut self)`",
                cmd.method
            )));
        }
    }

    if let Some(bco) = &config.buffered_control_outputs {
        if oversample_wrap.is_some() || is_partials_output_spec {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`buffered_control_outputs` on `{struct_name}` cannot combine with oversampling or partials output"
            )));
        }
        if field_types.get(&bco.buf_field) != Some(&ValueType::Elem(ElemType::F32Buf)) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`buffered_control_outputs.buf_field` `{}` on `{struct_name}` must be `Vec<f32>` (`F32Buf`)",
                bco.buf_field
            )));
        }
        if field_types.get(&bco.stride_field) != Some(&ValueType::Elem(ElemType::U64)) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`buffered_control_outputs.stride_field` `{}` on `{struct_name}` must be `usize`/`u64`",
                bco.stride_field
            )));
        }
        if config.spec.outputs.is_empty()
            || !config
                .spec
                .outputs
                .iter()
                .all(|p| p.signal == manifold_node::SignalKind::Control)
        {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`buffered_control_outputs` on `{struct_name}` requires non-empty `SignalKind::Control` outputs"
            )));
        }
    }
    if let Some(spr) = &config.stereo_pcm_resource {
        if spr.slots.is_empty() {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`stereo_pcm_resource` on `{struct_name}` requires at least one slot"
            )));
        }
        let Some(sm) = methods.get(&spr.method) else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`stereo_pcm_resource` method `{}` not found on `{struct_name}`",
                spr.method
            )));
        };
        let valid_sig = sm.sig.inputs.len() == 3
            && matches!(sm.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(sm.sig.inputs[1], FnArg::Typed(ref pt) if is_f32_slice_ref(&pt.ty, false))
            && matches!(
                sm.sig.inputs[2],
                FnArg::Typed(ref pt)
                    if ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases)
                        == Some(ValueType::Elem(ElemType::F32))
            )
            && matches!(
                &sm.sig.output,
                ReturnType::Type(_, ty)
                    if ValueType::from_syn(ty, &int_consts, &helper_map, &type_aliases)
                        == Some(ValueType::Elem(ElemType::Bool))
            );
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`stereo_pcm_resource` method `{struct_name}::{}` must have signature `(&mut self, data: &[f32], source_rate: f32) -> bool`",
                spr.method
            )));
        }
    }

    let partials_hook_port = config.partials_input_hook.as_ref().map(|h| h.port_idx);
    let buffered_control_outputs = config.buffered_control_outputs.is_some();
    let port_plan = if let Some(os_spec) = oversample_wrap {
        if os_spec.has_planar {
            let pp = PortPlan::build(
                config.spec,
                methods[planar_method_name],
                &int_consts,
                &struct_name,
                planar_method_name,
                partials_hook_port,
                false,
            )?;
            let _ = PortPlan::stereo_audio_default(config.spec, &struct_name)?;
            pp
        } else {
            PortPlan::stereo_audio_default(config.spec, &struct_name)?
        }
    } else if is_partials_output_spec {
        PortPlan::build_partials_output(
            config.spec,
            methods[planar_method_name],
            &int_consts,
            &helper_map,
            &type_aliases,
            &struct_name,
            planar_method_name,
        )?
    } else if planar_method_name.is_empty() && is_pure_midi_spec {
        PortPlan {
            inputs: Vec::new(),
            outputs: Vec::new(),
            total_chans: 0,
            input_array_param: None,
            transport_param: None,
            frames_param: None,
            is_partials_output_node: false,
            partials_process_mut_self: false,
        }
    } else {
        let process_planar_fn = methods[planar_method_name];
        PortPlan::build(
            config.spec,
            process_planar_fn,
            &int_consts,
            &struct_name,
            planar_method_name,
            partials_hook_port,
            buffered_control_outputs,
        )?
    };
    let new_fn = methods[ctor_method_name];
    let first_param_sr_elem = match new_fn.sig.inputs.first() {
        Some(FnArg::Typed(pt)) => {
            let pname = match &*pt.pat {
                syn::Pat::Ident(pi) => pi.ident.to_string(),
                _ => String::new(),
            };
            let name_is_sr = matches!(
                pname.trim_start_matches('_'),
                "sample_rate" | "sr" | "output_rate"
            );
            if name_is_sr || oversample_wrap.is_some() {
                match ValueType::from_syn(&pt.ty, &int_consts, &helper_map, &type_aliases) {
                    Some(ValueType::Elem(ElemType::F32)) => Some(ElemType::F32),
                    Some(ValueType::Elem(ElemType::F64)) => Some(ElemType::F64),
                    _ => None,
                }
            } else {
                None
            }
        }
        _ => None,
    };
    let ctor_sr_type: Option<ElemType> = if oversample_wrap.is_some() {
        Some(first_param_sr_elem.unwrap_or(ElemType::F32))
    } else {
        first_param_sr_elem
    };
    let ctor_takes_sample_rate = ctor_sr_type.is_some();
    let expected_extra_ctor_args = if ctor_takes_sample_rate {
        new_fn.sig.inputs.len().saturating_sub(1)
    } else {
        new_fn.sig.inputs.len()
    };
    if config.ctor_args.len() != expected_extra_ctor_args {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`{struct_name}::new` takes {} argument(s) ({}{} extra), but `LowerConfig::ctor_args` supplied {}",
            new_fn.sig.inputs.len(),
            if ctor_takes_sample_rate {
                "sample_rate + "
            } else {
                ""
            },
            expected_extra_ctor_args,
            config.ctor_args.len()
        )));
    }

    // Validate requested capabilities against what the lowered Blood module actually implements.
    let caps = config.capabilities;
    let partial_slots_valid = match (caps.partial_target_slots, &config.partial_resource) {
        (0, _) => true,
        (1, Some(pr)) if pr.slot == Some(0) => true,
        (128, Some(pr)) if pr.slot.is_none() => true,
        _ => false,
    };
    let accepts_pcm_valid = !caps.accepts_pcm_asset || config.stereo_pcm_resource.is_some();
    let transfers_state_valid = !caps.transfers_state || caps.partial_target_slots != 0;
    let supports_panic_valid = !caps.supports_panic || has_send_event_method;
    if !accepts_pcm_valid
        || !partial_slots_valid
        || caps.capture_ring
        || caps.loop_layer
        || !transfers_state_valid
        || caps.supports_sample_sharing
        || caps.supports_note_occurrence_id
        || !supports_panic_valid
        || caps.supports_note_expression
        || caps.supports_poly_pressure
    {
        return Err(LowerError::UnsupportedConstruct(format!(
            "unsupported host capability flags in `{struct_name}` manifest: {caps:?}"
        )));
    }
    if caps.transfers_live_state && uses_ring && oversample_wrap.is_some() {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`{struct_name}` combines `OversampleStage` with heap-owning buffers and `transfers_live_state`"
        )));
    }

    let resolved_meter: LowerMeterSpec<'_> = match config.meter {
        LowerMeterSpec::None => match config.meter_method {
            None => LowerMeterSpec::None,
            Some(mm) => {
                let Some(mf) = methods.get(mm) else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "configured meter method `{mm}` not found on `{struct_name}`"
                    )));
                };
                if mf.sig.inputs.len() >= 2 {
                    LowerMeterSpec::Indexed(mm)
                } else {
                    LowerMeterSpec::Single(mm)
                }
            }
        },
        explicit => {
            let mname = match explicit {
                LowerMeterSpec::None => unreachable!(),
                LowerMeterSpec::Single(m)
                | LowerMeterSpec::Indexed(m)
                | LowerMeterSpec::LogFreqResponse { method: m, .. } => m,
            };
            if !methods.contains_key(mname) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "configured meter method `{mname}` not found on `{struct_name}`"
                )));
            }
            explicit
        }
    };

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
                    ValueType::from_syn(inner_ty, &int_consts, &helper_map, &type_aliases)
                }
                _ => None,
            })
            .collect();
        free_fn_mut_params.insert(fname.clone(), mut_flags);
        free_fn_param_types.insert(fname.clone(), param_tys);
        free_fn_names.insert(fname);
    }

    let mut const_types: HashMap<String, ValueType> = HashMap::new();
    let mut static_slice_caps: HashMap<ElemType, usize> = HashMap::new();
    for c in &consts {
        if let Type::Reference(r) = &*c.ty
            && r.mutability.is_none()
            && let Type::Slice(sl) = &*r.elem
            && let Some(elem) = ElemType::from_syn(&sl.elem, &helper_map)
            && let Expr::Reference(er) = &*c.expr
            && er.mutability.is_none()
            && let Expr::Array(arr) = &*er.expr
            && !arr.elems.is_empty()
        {
            let entry = static_slice_caps.entry(elem).or_insert(0);
            *entry = (*entry).max(arr.elems.len());
        }
    }
    for alias in &aliased_chunks {
        const_types.insert(alias.clone(), ValueType::Elem(ElemType::U64));
    }
    if int_consts.contains_key("MAX_PARTIALS") {
        const_types.insert("MAX_PARTIALS".into(), ValueType::Elem(ElemType::U64));
    }
    if int_consts.contains_key("MAX_TEMPORAL_FRAMES") {
        const_types.insert("MAX_TEMPORAL_FRAMES".into(), ValueType::Elem(ElemType::U64));
    }
    for tc in &imported_tank_consts {
        match tc.as_str() {
            "LINES" => {
                const_types.insert("LINES".into(), ValueType::Elem(ElemType::U64));
            }
            "MIN_DELAY" => {
                const_types.insert("MIN_DELAY".into(), ValueType::Elem(ElemType::F32));
            }
            "LEFT_SIGNS" | "RIGHT_SIGNS" => {
                const_types.insert(tc.clone(), ValueType::Array(ElemType::F32, 4));
            }
            "SILENT_ROWS" => {
                const_types.insert(tc.clone(), ValueType::Array2D(ElemType::F32, 32, 8));
            }
            _ => {}
        }
    }
    for c in &consts {
        if let Some(vt) = ValueType::from_syn(&c.ty, &int_consts, &helper_map, &type_aliases) {
            const_types.insert(c.ident.to_string(), vt);
        } else if let Type::Reference(r) = &*c.ty
            && r.mutability.is_none()
            && let Type::Slice(sl) = &*r.elem
            && let Some(elem) = ElemType::from_syn(&sl.elem, &helper_map)
            && let Some(&cap) = static_slice_caps.get(&elem)
        {
            const_types.insert(c.ident.to_string(), ValueType::StaticSlice(elem, cap));
        }
    }

    let ctor_methods: HashSet<String> = methods
        .iter()
        .filter_map(|(mname, func)| {
            let returns_self = matches!(&func.sig.output, ReturnType::Type(_, ty) if is_self_type(ty, &struct_name));
            let no_receiver = func
                .sig
                .inputs
                .first()
                .is_none_or(|a| !matches!(a, FnArg::Receiver(_)));
            (returns_self && no_receiver).then(|| (*mname).clone())
        })
        .collect();
    let field_names: Vec<String> = fields.iter().map(|(n, _)| n.clone()).collect();
    let mut ctx = EmitCtx {
        struct_name: struct_name.clone(),
        field_names,
        field_types,
        fixed_vec_fields,
        fixed_vec_pair_fields,
        fixed_box_tf_fields,
        active_box_tf_len: None,
        in_fn_tail_expr: false,
        helpers,
        helper_map,
        type_aliases,
        enum_variants,
        active_helper_struct: None,
        const_types,
        int_consts,
        method_mut_self: HashMap::new(),
        method_mut_params: HashMap::new(),
        method_param_types: HashMap::new(),
        method_slice_f32_params: HashMap::new(),
        method_return_types: HashMap::new(),
        known_methods: methods.keys().cloned().collect(),
        ctor_methods,
        planar_helpers: HashMap::new(),
        free_fn_names,
        free_fn_mut_params,
        free_fn_param_types,
        free_fn_return_types: HashMap::new(),
        slice_free_fns,
        emitted_slice_fn_specs: Vec::new(),
        emitted_slice_fn_names: HashSet::new(),
        active_slice_fn_specs: HashSet::new(),
        scope: FnScope::default(),
        next_binding_epoch: 1,
        next_loop_id: 0,
        in_closure_expansion: false,
        current_fn_is_process_planar: false,
        current_fn_ret_ty: None,
        in_ctor: false,
        in_ctor_return_expr: false,
        in_primary_struct_field_init: false,
        in_rtmem_method: false,
        port_plan: port_plan.clone(),
        uses_ring,
        pi_is_f64,
        tau_is_f64,
        sqrt_2_is_f32,
        loop_writeback: None,
    };
    for (name, f) in &methods {
        if *name != planar_method_name
            && let Some(sig) =
                detect_planar_helper_sig(f, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
        {
            ctx.planar_helpers.insert((*name).clone(), sig);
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
        let slice_f32_flags: Vec<bool> = f
            .sig
            .inputs
            .iter()
            .filter_map(|arg| match arg {
                FnArg::Typed(pt) => Some(is_f32_slice_ref(&pt.ty, false)),
                FnArg::Receiver(_) => None,
            })
            .collect();
        let param_tys: Vec<Option<ValueType>> = f
            .sig
            .inputs
            .iter()
            .filter_map(|arg| match arg {
                FnArg::Typed(pt) => {
                    let inner_ty = match &*pt.ty {
                        Type::Reference(r) => &*r.elem,
                        other => other,
                    };
                    Some(ValueType::from_syn(
                        inner_ty,
                        &ctx.int_consts,
                        &ctx.helper_map,
                        &ctx.type_aliases,
                    ))
                }
                FnArg::Receiver(_) => None,
            })
            .collect();
        ctx.method_mut_self.insert(name.clone(), is_mut);
        ctx.method_mut_params.insert(name.clone(), mut_params);
        ctx.method_param_types.insert(name.clone(), param_tys);
        ctx.method_slice_f32_params
            .insert(name.clone(), slice_f32_flags);
        if let ReturnType::Type(_, ty) = &f.sig.output
            && let Some(vt) =
                ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
        {
            ctx.method_return_types.insert(name.clone(), vt);
        }
    }
    for f in &free_fns {
        if let ReturnType::Type(_, ty) = &f.sig.output {
            if let Some(vt) =
                ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
            {
                ctx.free_fn_return_types.insert(f.sig.ident.to_string(), vt);
            } else if let Type::Reference(r) = &**ty
                && r.mutability.is_none()
                && let Type::Slice(sl) = &*r.elem
                && let Some(elem) = ElemType::from_syn(&sl.elem, &ctx.helper_map)
                && let Some(&cap) = static_slice_caps.get(&elem)
            {
                ctx.free_fn_return_types
                    .insert(f.sig.ident.to_string(), ValueType::StaticSlice(elem, cap));
            }
        }
    }
    let slice_fn_ret_entries: Vec<(String, ValueType)> = ctx
        .slice_free_fns
        .iter()
        .filter_map(|(name, f)| {
            if let ReturnType::Type(_, ty) = &f.sig.output {
                ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
                    .map(|vt| (name.clone(), vt))
            } else {
                None
            }
        })
        .collect();
    for (name, vt) in slice_fn_ret_entries {
        ctx.free_fn_return_types.insert(name, vt);
    }

    // 3. Emit Blood source file: lower body first so optional runtime prelude sections
    //    (`Simd4`, `Oversample`, `Adaa`) are spliced strictly from actual emitted usage
    //    (handles `Oversampler8x`, glob imports, and qualified paths with zero drift).
    let live_state_transfer = detect_live_state_transfer(&methods, &struct_name);
    if config.capabilities.transfers_live_state {
        match live_state_transfer {
            None => {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "struct `{struct_name}` advertises `transfers_live_state` without a lowerable `transfer_state_from` / `transfer_processing_state_from` method"
                )));
            }
            Some(ls) if ls.prev_is_mut && !uses_ring => {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "struct `{struct_name}` declares `{}(&mut self, &mut Self)` on a POD byte-copy node; `&mut Self` transfer requires handle-to-handle ownership swap",
                    ls.method_name
                )));
            }
            // Note: `!ls.prev_is_mut && uses_ring` is safe because heap-owning field
            // reassignment is unconditionally banned by `contains_heap` in `stmt.rs`;
            // a `&Self` transfer on a heap-owning node can only deep-copy contents
            // (e.g. `self.delay.copy_from_slice(&previous.delay[..])`) via
            // `manifold_node_transfer_state`, never alias owning pointers.
            _ => {}
        }
    }

    if let LowerTailSpec::Method(tail_m) = config.tail {
        let Some(func) = methods.get(tail_m) else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "configured dynamic tail method `{tail_m}` not found on `{struct_name}`"
            )));
        };
        let valid_sig = func.sig.inputs.len() == 1
            && matches!(func.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_none())
            && matches!(
                &func.sig.output,
                ReturnType::Type(_, ty)
                    if matches!(
                        ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases),
                        Some(ValueType::Elem(ElemType::U32 | ElemType::U64))
                    )
            );
        if !valid_sig {
            return Err(LowerError::UnsupportedConstruct(format!(
                "dynamic tail method `{tail_m}` on `{struct_name}` must have signature `(&self) -> u32 | usize`"
            )));
        }
    }

    let mut resource_takes_meta: Vec<bool> = Vec::with_capacity(config.resource_receivers.len());
    for rr in &config.resource_receivers {
        let Some(func) = methods.get(&rr.method) else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "configured resource receiver method `{}` not found on `{struct_name}`",
                rr.method
            )));
        };
        let returns_bool = matches!(
            &func.sig.output,
            ReturnType::Type(_, ty)
                if matches!(
                    ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases),
                    Some(ValueType::Elem(ElemType::Bool))
                )
        );
        let one_slice = func.sig.inputs.len() == 2
            && matches!(func.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(func.sig.inputs[1], FnArg::Typed(ref pt) if is_f32_slice_ref(&pt.ty, false));
        let two_slices = func.sig.inputs.len() == 3
            && matches!(func.sig.inputs[0], FnArg::Receiver(ref r) if r.mutability.is_some())
            && matches!(func.sig.inputs[1], FnArg::Typed(ref pt) if is_f32_slice_ref(&pt.ty, false))
            && matches!(func.sig.inputs[2], FnArg::Typed(ref pt) if is_f32_slice_ref(&pt.ty, false));
        if !(returns_bool && (one_slice || two_slices)) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "resource receiver method `{}` on `{struct_name}` must have signature `(&mut self, data: &[f32]) -> bool` or `(&mut self, meta: &[f32], data: &[f32]) -> bool`",
                rr.method
            )));
        }
        resource_takes_meta.push(two_slices);
    }

    let mut header = String::new();
    let pkg = config.package_name;
    writeln!(
        header,
        "/// Auto-lowered from Rust DSP (`{struct_name}`) into Blood `manifold-node-v1`."
    )
    .unwrap();
    writeln!(header, "namespace {pkg};\n").unwrap();

    let mut node_entry = config.spec.to_json();
    if let Some(obj) = node_entry.as_object_mut() {
        if config.always_active {
            obj.insert("alwaysActive".into(), serde_json::Value::Bool(true));
        }
        if !config.capabilities.is_none() {
            obj.insert("capabilities".into(), config.capabilities.to_json());
        }
    }
    let manifest_json = json!({
        "schemaVersion": 1,
        "nodes": [node_entry],
    })
    .to_string();
    writeln!(header, "const TYPE_ID: str = {:?}", config.spec.type_id).unwrap();
    writeln!(header, "const MANIFEST: str = {manifest_json:?}").unwrap();
    if config.capabilities.transfers_live_state {
        let schema_hash = compute_pod_state_schema(
            &config.spec.type_id,
            &struct_name,
            &fields,
            &ctx.helpers,
            oversample_wrap,
        );
        writeln!(header, "const STATE_SCHEMA: u64 = 0x{schema_hash:016x}u64").unwrap();
    }
    writeln!(header, "const FRAC_1_SQRT_2: f32 = 0.7071067811865476f32").unwrap();
    writeln!(header, "const PI_F32: f32 = 3.141592653589793f32").unwrap();
    writeln!(header, "const TAU_F32: f32 = 6.283185307179586f32\n").unwrap();

    // Declare RtMem early so `ring_new` / `ring_free` in the runtime prelude resolve cleanly.
    header.push_str(
        r#"extern service RtMem {
    fn alloc(len: std.ffi.CSize, align: std.ffi.CSize) -> std.ffi.MutPtr<u8> = "manifold_blood_alloc"
    fn free(ptr: std.ffi.MutPtr<u8>, len: std.ffi.CSize) = "manifold_blood_free"
    fn scratch(len: std.ffi.CSize) -> std.ffi.MutPtr<u8> = "manifold_blood_scratch"
}
"#,
    );
    header.push_str(BLOOD_RUNTIME_HELPERS);

    let mut out = String::new();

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

    // Emit imported `MAX_CHUNK` / `CHUNK` aliases if used (`use crate::ring::MAX_CHUNK as CHUNK;`).
    for alias in &aliased_chunks {
        writeln!(out, "const {alias}: u64 = 32u64").unwrap();
    }

    // Emit top-level constants (scalar, fixed arrays, tuple arrays, static slices, and helper struct arrays).
    for c in &consts {
        let name = c.ident.to_string();
        if let Some(&vt) = ctx.const_types.get(&name) {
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
        if let Some(def_fn) = helper_default_fns[hidx] {
            ctx.active_helper_struct = Some(hidx);
            emit_helper_method(hidx, "default", def_fn, &mut ctx, &mut out)?;
            ctx.active_helper_struct = None;
        } else if has_default {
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
        if ctx.helpers[hidx].owns_heap {
            let mut h_heap_fields: Vec<(String, HeapFieldKind, HeapFieldShape)> = Vec::new();
            for (fname, fty) in &hfields {
                if let Some((kind, shape)) = classify_heap_field(&hname, fname, *fty, &ctx.helpers)?
                {
                    h_heap_fields.push((fname.clone(), kind, shape));
                }
            }
            emit_heap_valid_and_drop(
                &format!("h_{hname}"),
                &hname,
                &h_heap_fields,
                &ctx.helpers,
                &mut out,
            );
        }
        for (mname, func) in &helper_impl_fns[hidx] {
            if let Some(const_param) = single_const_usize_generic(func) {
                let mut vals: Vec<usize> = Vec::new();
                for sf in std::iter::once(&file).chain(extra_files.iter()) {
                    collect_method_turbofish_usizes(sf, mname, &ctx.int_consts, &mut vals);
                }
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
        emit_free_fn(f, &static_slice_caps, &mut ctx, &mut out)?;
    }

    // Emit `@repr(C) @derive(Copy) struct <StructName>`.
    writeln!(out, "@repr(C) @derive(Copy)").unwrap();
    writeln!(out, "pub struct {struct_name} {{").unwrap();
    for (fname, fty) in &fields {
        writeln!(out, "    {fname}: {},", fty.blood_name(&ctx.helpers)).unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    let uses_transport = has_apply_host_transport || port_plan.transport_param.is_some();
    if oversample_wrap.is_some() && port_plan.transport_param.is_some() {
        return Err(LowerError::UnsupportedConstruct(
            "oversample wrapper cannot wrap a `process_*` method that takes `TransportState` directly; use `apply_host_transport` instead"
                .into(),
        ));
    }

    writeln!(out, "@repr(C) @derive(Copy)").unwrap();
    writeln!(out, "pub struct InstanceMeta {{").unwrap();
    writeln!(out, "    max_frames: u64,").unwrap();
    writeln!(out, "    tail_samples: u32,").unwrap();
    writeln!(out, "    connected_in_mask: u32,").unwrap();
    writeln!(out, "    connected_out_mask: u32,").unwrap();
    writeln!(out, "    os_factor: u32,").unwrap();
    writeln!(out, "    os_latency: u32,").unwrap();
    if config.partials_input_hook.is_some() {
        writeln!(out, "    seen_partials_rev: u32,").unwrap();
    }
    if port_plan.is_partials_output_node {
        writeln!(out, "    partials_rev: u32,").unwrap();
    }
    if uses_transport {
        writeln!(out, "    transport: TransportState,").unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    // Emit `dsp_is_valid` and `dsp_drop` to catch any failed heap buffer allocation and unwind cleanly.
    emit_heap_valid_and_drop("dsp", &struct_name, &heap_fields, &ctx.helpers, &mut out);

    // Emit lowered methods in declaration order (skipping wrapper `process_planar` if
    // `process_planar_with_sidechain` is the canonical implementation, and skipping
    // Rust-only cross-runtime snapshot methods not exposed by `manifold-node-v1`).
    for name in &method_order {
        if name == "process_planar"
            && matches!(
                planar_method_name,
                "process_planar_with_sidechain" | "process_planar_ext"
            )
        {
            continue;
        }
        if name == "process_block" && planar_method_name == "process_block_with_phase" {
            continue;
        }
        if matches!(
            name.as_str(),
            "processing_state"
                | "restore_processing_state"
                | "drain_midi_output_with_offsets"
                | "process_mono_channel_planar"
                | "process_block_ext"
                | "process_control_ext"
                | "process_planar_with_mod"
                | "process_planar_with_cv"
                | "tick_active_notes_at"
        ) || (name == "process_planar_ext" && planar_method_name != "process_planar_ext")
        {
            continue;
        }
        if methods[name].sig.inputs.iter().any(|arg| {
            matches!(
                arg,
                FnArg::Typed(pt)
                    if matches!(
                        &*pt.ty,
                        Type::Path(tp)
                            if tp.path.segments.last().is_some_and(|s| s.ident == "TransportSpan")
                    )
            )
        }) {
            continue;
        }
        if matches!(
            name.as_str(),
            "transfer_processing_state_from" | "transfer_state_from"
        ) && (live_state_transfer.is_none_or(|ls| ls.method_name != name.as_str())
            || !config.capabilities.transfers_live_state)
        {
            continue;
        }
        if config.buffered_control_outputs.is_some() && name == "out_slice" {
            continue;
        }
        let func = methods[name];
        if name == planar_method_name && !port_plan.is_partials_output_node {
            emit_process_planar(func, &mut ctx, &mut out)?;
        } else if name == "drain_midi_output" && has_drain_midi {
            emit_drain_midi_method(func, &mut ctx, &mut out)?;
        } else {
            let allow_rtmem = config
                .stereo_pcm_resource
                .as_ref()
                .is_some_and(|spr| spr.method == *name);
            emit_method(name, func, &mut ctx, &mut out, allow_rtmem)?;
        }
    }
    if !has_set_parameter_method {
        writeln!(
            out,
            "fn dsp_set_parameter(mut __self: {struct_name}, _id: u32, _v: f32) -> bool {{\n    let _ = __self\n    false\n}}\n"
        )
        .unwrap();
    }
    if !has_target_parameter_method && !synth_target_from_snapshot {
        writeln!(
            out,
            "fn dsp_target_parameter(__self: {struct_name}, _id: u32) -> (bool, f32) {{\n    let _ = __self\n    (false, 0.0f32)\n}}\n"
        )
        .unwrap();
    }
    if planar_method_name.is_empty() && oversample_wrap.is_none() && is_pure_midi_spec {
        writeln!(
            out,
            "@overflow(wrap)\nfn dsp_process_planar(mut __self: {struct_name}, frames: u64) needs {{ std.Unsafe }} {{\n    let _ = __self\n    let _ = frames\n}}\n"
        )
        .unwrap();
    }
    if !has_reset_method {
        writeln!(
            out,
            "fn dsp_reset(mut __self: {struct_name}) {{\n    let _ = __self\n}}\n"
        )
        .unwrap();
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
            "fn dsp_target_parameter(__self: {struct_name}, id: u32) -> (bool, f32) {{\n\
             \x20   let snap: [f32; {snap_len}] = dsp_control_snapshot(__self)\n\
             \x20   if id.to_u64() < {snap_len}u64 {{ (true, snap[id.to_u64()]) }} else {{ (false, 0.0f32) }}\n\
             }}\n"
        )
        .unwrap();
    }

    // Emit any on-demand monomorphized `&[f32]` slice free-function specializations.
    for (_, spec_code) in &ctx.emitted_slice_fn_specs {
        out.push_str(spec_code);
    }

    let meter_returns_opt = match resolved_meter {
        LowerMeterSpec::Single(m)
        | LowerMeterSpec::Indexed(m)
        | LowerMeterSpec::LogFreqResponse { method: m, .. } => {
            ctx.method_return_types.get(m) == Some(&ValueType::OptF32)
        }
        LowerMeterSpec::None => false,
    };
    let has_latency_method = methods.contains_key("latency_samples");
    let tail_method_is_u64 = match config.tail {
        LowerTailSpec::Method(m) => {
            ctx.method_return_types.get(m) == Some(&ValueType::Elem(ElemType::U64))
        }
        _ => false,
    };
    emit_abi_exports(
        config,
        &struct_name,
        planar_method_name,
        &port_plan,
        resolved_meter,
        meter_returns_opt,
        has_latency_method,
        tail_method_is_u64,
        has_send_event_method,
        has_drain_midi,
        uses_transport,
        has_apply_host_transport,
        has_apply_command,
        &resource_takes_meta,
        uses_ring,
        ctor_sr_type,
        oversample_wrap,
        live_state_transfer,
        &mut out,
    );

    // Splice optional runtime prelude sections strictly from emitted Blood usage.
    let (uses_simd4, uses_oversample, uses_adaa, uses_tank, uses_partials) =
        detect_emitted_prelude_usage(&out, oversample_wrap.is_some());
    if uses_simd4 {
        header.push_str(BLOOD_SIMD4_HELPERS);
    }
    if uses_oversample {
        header.push_str(BLOOD_OVERSAMPLE_HELPERS);
    }
    if uses_adaa {
        header.push_str(BLOOD_ADAA_HELPERS);
    }
    if uses_tank {
        header.push_str(BLOOD_TANK_HELPERS);
    }
    if uses_partials {
        header.push_str(BLOOD_PARTIALS_HELPERS);
    }
    header.push_str(&out);
    let out = header;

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

/// Deterministic FNV-1a schema hash covering type id, struct layout, and oversampling mode
/// for pointer-free POD live state handoff (`transfers_live_state`).
fn compute_pod_state_schema(
    type_id: &str,
    struct_name: &str,
    fields: &[(String, ValueType)],
    helpers: &[HelperStructInfo],
    oversample_wrap: Option<OversampleWrapSpec>,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |acc: &mut u64, bytes: &[u8]| {
        for &b in bytes {
            *acc ^= u64::from(b);
            *acc = acc.wrapping_mul(0x0000_0100_0000_01b3);
        }
    };
    mix(&mut h, b"manifold-blood-pod-v1:");
    mix(&mut h, type_id.as_bytes());
    mix(&mut h, b":");
    mix(&mut h, struct_name.as_bytes());
    for (fname, vt) in fields {
        mix(&mut h, b";");
        mix(&mut h, fname.as_bytes());
        mix(&mut h, b":");
        mix(&mut h, vt.blood_name(helpers).as_bytes());
    }
    for helper in helpers {
        mix(&mut h, b"|helper:");
        mix(&mut h, helper.name.as_bytes());
        for (fname, fvt) in &helper.fields {
            mix(&mut h, b";");
            mix(&mut h, fname.as_bytes());
            mix(&mut h, b":");
            mix(&mut h, fvt.blood_name(helpers).as_bytes());
        }
    }
    if let Some(os) = oversample_wrap {
        mix(&mut h, b":os:");
        mix(&mut h, &[os.default_factor as u8]);
    }
    if h == 0 { 1 } else { h }
}

/// Detect optional runtime prelude groups strictly from the emitted Blood code
/// (zero false negatives on glob imports / qualified paths / `Oversampler8x`, and
/// zero false positives from Rust comments or `#[cfg(test)]` code).
fn detect_emitted_prelude_usage(
    emitted: &str,
    has_oversample_wrap: bool,
) -> (bool, bool, bool, bool, bool) {
    let uses_simd4 = emitted.contains("Simd4") || emitted.contains("simd4_");
    let uses_oversample = has_oversample_wrap
        || emitted.contains("Decimator2x")
        || emitted.contains("Decimator4x")
        || emitted.contains("Oversampler2x")
        || emitted.contains("Oversampler4x")
        || emitted.contains("Oversampler8x")
        || emitted.contains("decimator2x_")
        || emitted.contains("decimator4x_")
        || emitted.contains("oversampler2x_")
        || emitted.contains("oversampler4x_")
        || emitted.contains("oversampler8x_");
    let uses_adaa = emitted.contains("Emphasis")
        || emitted.contains("Shaper")
        || emitted.contains("FoldAdaa2")
        || emitted.contains("adaa_")
        || emitted.contains("emphasis_")
        || emitted.contains("shaper_")
        || emitted.contains("fold_adaa2_")
        || emitted.contains("CURVE_");
    let uses_tank = emitted.contains("BlockAllpass")
        || emitted.contains("DelayBank")
        || emitted.contains("Wander")
        || emitted.contains("block_allpass_")
        || emitted.contains("delay_bank_")
        || emitted.contains("wander_")
        || emitted.contains("tank_scatter_")
        || emitted.contains("tank_collect(")
        || emitted.contains("LEFT_SIGNS")
        || emitted.contains("RIGHT_SIGNS")
        || emitted.contains("SILENT_ROWS")
        || emitted.contains("MIN_DELAY");
    let uses_partials = emitted.contains("PartialSet")
        || emitted.contains("TemporalFrame")
        || emitted.contains("SpectralShape")
        || emitted.contains("MorphRecipe")
        || emitted.contains("MAX_PARTIALS")
        || emitted.contains("MAX_TEMPORAL_FRAMES")
        || emitted.contains("pack_partial_set")
        || emitted.contains("unpack_partial_set")
        || emitted.contains("parse_partial_resource")
        || emitted.contains("bump_partials_rev");
    (
        uses_simd4,
        uses_oversample,
        uses_adaa,
        uses_tank,
        uses_partials,
    )
}

fn collect_idents_in_type(ty: &Type, out: &mut HashSet<String>) {
    match ty {
        Type::Path(tp) => {
            for seg in &tp.path.segments {
                out.insert(seg.ident.to_string());
                if let syn::PathArguments::AngleBracketed(ab) = &seg.arguments {
                    for arg in &ab.args {
                        match arg {
                            syn::GenericArgument::Type(t) => collect_idents_in_type(t, out),
                            syn::GenericArgument::Const(e) => collect_idents_in_expr(e, out),
                            _ => {}
                        }
                    }
                }
            }
        }
        Type::Array(a) => {
            collect_idents_in_type(&a.elem, out);
            collect_idents_in_expr(&a.len, out);
        }
        Type::Reference(r) => collect_idents_in_type(&r.elem, out),
        Type::Slice(s) => collect_idents_in_type(&s.elem, out),
        Type::Tuple(t) => {
            for e in &t.elems {
                collect_idents_in_type(e, out);
            }
        }
        Type::Paren(p) => collect_idents_in_type(&p.elem, out),
        _ => {}
    }
}

fn collect_idents_in_pat(pat: &Pat, out: &mut HashSet<String>) {
    match pat {
        Pat::Path(p) => {
            for seg in &p.path.segments {
                out.insert(seg.ident.to_string());
            }
        }
        Pat::Struct(ps) => {
            for seg in &ps.path.segments {
                out.insert(seg.ident.to_string());
            }
            for f in &ps.fields {
                collect_idents_in_pat(&f.pat, out);
            }
        }
        Pat::TupleStruct(pt) => {
            for seg in &pt.path.segments {
                out.insert(seg.ident.to_string());
            }
            for p in &pt.elems {
                collect_idents_in_pat(p, out);
            }
        }
        Pat::Tuple(t) => {
            for p in &t.elems {
                collect_idents_in_pat(p, out);
            }
        }
        Pat::Slice(s) => {
            for p in &s.elems {
                collect_idents_in_pat(p, out);
            }
        }
        Pat::Or(o) => {
            for p in &o.cases {
                collect_idents_in_pat(p, out);
            }
        }
        Pat::Reference(r) => collect_idents_in_pat(&r.pat, out),
        Pat::Type(pt) => {
            collect_idents_in_pat(&pt.pat, out);
            collect_idents_in_type(&pt.ty, out);
        }
        _ => {}
    }
}

fn collect_idents_in_expr(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Path(ep) => {
            for seg in &ep.path.segments {
                out.insert(seg.ident.to_string());
            }
        }
        Expr::Call(ec) => {
            collect_idents_in_expr(&ec.func, out);
            for a in &ec.args {
                collect_idents_in_expr(a, out);
            }
        }
        Expr::MethodCall(mc) => {
            collect_idents_in_expr(&mc.receiver, out);
            out.insert(mc.method.to_string());
            for a in &mc.args {
                collect_idents_in_expr(a, out);
            }
        }
        Expr::Field(ef) => collect_idents_in_expr(&ef.base, out),
        Expr::Index(ei) => {
            collect_idents_in_expr(&ei.expr, out);
            collect_idents_in_expr(&ei.index, out);
        }
        Expr::Binary(eb) => {
            collect_idents_in_expr(&eb.left, out);
            collect_idents_in_expr(&eb.right, out);
        }
        Expr::Unary(eu) => collect_idents_in_expr(&eu.expr, out),
        Expr::Cast(ec) => {
            collect_idents_in_expr(&ec.expr, out);
            collect_idents_in_type(&ec.ty, out);
        }
        Expr::Paren(ep) => collect_idents_in_expr(&ep.expr, out),
        Expr::Reference(er) => collect_idents_in_expr(&er.expr, out),
        Expr::Assign(ea) => {
            collect_idents_in_expr(&ea.left, out);
            collect_idents_in_expr(&ea.right, out);
        }
        Expr::Array(ea) => {
            for e in &ea.elems {
                collect_idents_in_expr(e, out);
            }
        }
        Expr::Repeat(er) => {
            collect_idents_in_expr(&er.expr, out);
            collect_idents_in_expr(&er.len, out);
        }
        Expr::Tuple(et) => {
            for e in &et.elems {
                collect_idents_in_expr(e, out);
            }
        }
        Expr::Struct(es) => {
            for seg in &es.path.segments {
                out.insert(seg.ident.to_string());
            }
            for f in &es.fields {
                collect_idents_in_expr(&f.expr, out);
            }
            if let Some(rest) = &es.rest {
                collect_idents_in_expr(rest, out);
            }
        }
        Expr::Block(eb) => collect_idents_in_block(&eb.block, out),
        Expr::If(ei) => {
            collect_idents_in_expr(&ei.cond, out);
            collect_idents_in_block(&ei.then_branch, out);
            if let Some((_, eb)) = &ei.else_branch {
                collect_idents_in_expr(eb, out);
            }
        }
        Expr::Let(el) => {
            collect_idents_in_pat(&el.pat, out);
            collect_idents_in_expr(&el.expr, out);
        }
        Expr::Match(em) => {
            collect_idents_in_expr(&em.expr, out);
            for arm in &em.arms {
                collect_idents_in_pat(&arm.pat, out);
                if let Some((_, g)) = &arm.guard {
                    collect_idents_in_expr(g, out);
                }
                collect_idents_in_expr(&arm.body, out);
            }
        }
        Expr::While(ew) => {
            collect_idents_in_expr(&ew.cond, out);
            collect_idents_in_block(&ew.body, out);
        }
        Expr::ForLoop(fl) => {
            collect_idents_in_pat(&fl.pat, out);
            collect_idents_in_expr(&fl.expr, out);
            collect_idents_in_block(&fl.body, out);
        }
        Expr::Loop(el) => collect_idents_in_block(&el.body, out),
        Expr::Closure(ec) => {
            for p in &ec.inputs {
                collect_idents_in_pat(p, out);
            }
            collect_idents_in_expr(&ec.body, out);
        }
        Expr::Range(er) => {
            if let Some(s) = &er.start {
                collect_idents_in_expr(s, out);
            }
            if let Some(e) = &er.end {
                collect_idents_in_expr(e, out);
            }
        }
        Expr::Return(er) => {
            if let Some(e) = &er.expr {
                collect_idents_in_expr(e, out);
            }
        }
        Expr::Break(eb) => {
            if let Some(e) = &eb.expr {
                collect_idents_in_expr(e, out);
            }
        }
        Expr::Macro(em) => {
            for tok in em
                .mac
                .tokens
                .to_string()
                .split(|c: char| !c.is_alphanumeric() && c != '_')
            {
                if !tok.is_empty() {
                    out.insert(tok.to_string());
                }
            }
        }
        _ => {}
    }
}

fn collect_idents_in_block(block: &syn::Block, out: &mut HashSet<String>) {
    for stmt in &block.stmts {
        match stmt {
            syn::Stmt::Local(loc) => {
                collect_idents_in_pat(&loc.pat, out);
                if let Some(init) = &loc.init {
                    collect_idents_in_expr(&init.expr, out);
                    if let Some((_, div)) = &init.diverge {
                        collect_idents_in_expr(div, out);
                    }
                }
            }
            syn::Stmt::Expr(e, _) => collect_idents_in_expr(e, out),
            syn::Stmt::Item(Item::Const(ic)) => collect_idents_in_const(ic, out),
            syn::Stmt::Macro(sm) => {
                for tok in sm
                    .mac
                    .tokens
                    .to_string()
                    .split(|c: char| !c.is_alphanumeric() && c != '_')
                {
                    if !tok.is_empty() {
                        out.insert(tok.to_string());
                    }
                }
            }
            _ => {}
        }
    }
}

fn collect_idents_in_const(c: &ItemConst, out: &mut HashSet<String>) {
    collect_idents_in_type(&c.ty, out);
    collect_idents_in_expr(&c.expr, out);
}

fn collect_idents_in_fn(f: &ItemFn, out: &mut HashSet<String>) {
    for arg in &f.sig.inputs {
        if let FnArg::Typed(pt) = arg {
            collect_idents_in_type(&pt.ty, out);
        }
    }
    if let ReturnType::Type(_, ty) = &f.sig.output {
        collect_idents_in_type(ty, out);
    }
    collect_idents_in_block(&f.block, out);
}

fn collect_idents_in_struct(s: &ItemStruct, out: &mut HashSet<String>) {
    if let Fields::Named(nf) = &s.fields {
        for f in &nf.named {
            collect_idents_in_type(&f.ty, out);
        }
    }
}

fn collect_idents_in_impl(imp: &ItemImpl, out: &mut HashSet<String>) {
    for item in &imp.items {
        match item {
            ImplItem::Fn(func) => {
                for arg in &func.sig.inputs {
                    if let FnArg::Typed(pt) = arg {
                        collect_idents_in_type(&pt.ty, out);
                    }
                }
                if let ReturnType::Type(_, ty) = &func.sig.output {
                    collect_idents_in_type(ty, out);
                }
                collect_idents_in_block(&func.block, out);
            }
            ImplItem::Const(ic) => {
                collect_idents_in_type(&ic.ty, out);
                collect_idents_in_expr(&ic.expr, out);
            }
            _ => {}
        }
    }
}

/// Extract the exact float threshold from a canonical `fn flush_denormal(x: f32) -> f32`
/// body of the form `{ if x.abs() < <lit> { 0.0 } else { x } }`.
/// Returns `None` for any differing signature or body shape so duplicate helper functions
/// with different semantics always fail closed.
fn extract_canonical_flush_denormal_threshold(f: &syn::ItemFn) -> Option<f64> {
    if !f.sig.generics.params.is_empty()
        || f.sig.asyncness.is_some()
        || f.sig.unsafety.is_some()
        || f.sig.inputs.len() != 1
    {
        return None;
    }
    let FnArg::Typed(pt) = f.sig.inputs.first()? else {
        return None;
    };
    if type_summary(&pt.ty) != "f32" {
        return None;
    }
    let Pat::Ident(pi) = &*pt.pat else {
        return None;
    };
    let pname = pi.ident.to_string();
    let ReturnType::Type(_, ret_ty) = &f.sig.output else {
        return None;
    };
    if type_summary(ret_ty) != "f32" {
        return None;
    }
    if f.block.stmts.len() != 1 {
        return None;
    }
    let syn::Stmt::Expr(Expr::If(ei), None) = &f.block.stmts[0] else {
        return None;
    };
    let Expr::Binary(syn::ExprBinary {
        left,
        op: syn::BinOp::Lt(_),
        right,
        ..
    }) = &*ei.cond
    else {
        return None;
    };
    let Expr::MethodCall(abs_call) = &**left else {
        return None;
    };
    if abs_call.method != "abs"
        || !abs_call.args.is_empty()
        || expr_ident_name(&abs_call.receiver).as_deref() != Some(pname.as_str())
    {
        return None;
    }
    let Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Float(thresh_lit),
        ..
    }) = &**right
    else {
        return None;
    };
    let thresh = thresh_lit.base10_parse::<f64>().ok()?;
    if ei.then_branch.stmts.len() != 1 {
        return None;
    }
    let syn::Stmt::Expr(
        Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Float(zero_lit),
            ..
        }),
        None,
    ) = &ei.then_branch.stmts[0]
    else {
        return None;
    };
    if zero_lit.base10_parse::<f64>().ok()?.to_bits() != 0.0f64.to_bits() {
        return None;
    }
    let (_, else_expr) = ei.else_branch.as_ref()?;
    let Expr::Block(eb) = &**else_expr else {
        return None;
    };
    if eb.block.stmts.len() != 1 {
        return None;
    }
    let syn::Stmt::Expr(else_val, None) = &eb.block.stmts[0] else {
        return None;
    };
    if expr_ident_name(else_val).as_deref() != Some(pname.as_str()) {
        return None;
    }
    Some(thresh)
}
