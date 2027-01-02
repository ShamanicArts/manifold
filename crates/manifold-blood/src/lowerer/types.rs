use std::collections::{HashMap, HashSet};

use manifold_node::SignalKind;
use manifold_node::custom_node::CustomNodeSpec;
use syn::{
    BinOp, Block, Expr, ExprBinary, ExprLit, ExprMethodCall, ExprParen, ExprPath, FnArg, ImplItem,
    ImplItemFn, Item, Lit, Pat, Stmt, Type,
};

use super::*;

#[derive(Clone, Debug)]
pub(super) struct HelperStructInfo {
    pub(super) name: String,
    pub(super) fields: Vec<(String, ValueType)>,
    pub(super) field_types: HashMap<String, ValueType>,
    pub(super) has_default: bool,
    pub(super) owns_heap: bool,
    pub(super) consts: HashMap<String, ValueType>,
    pub(super) method_mut_self: HashMap<String, bool>,
    pub(super) method_param_types: HashMap<String, Vec<ValueType>>,
    pub(super) method_param_mut: HashMap<String, Vec<bool>>,
    pub(super) method_has_slice_io: HashSet<String>,
    pub(super) method_slice_f32_params: HashMap<String, Vec<bool>>,
    /// For helper methods taking planar slice arrays `[&[f32]; K]` / `[&mut [f32]; M]`
    /// (e.g. `FoaEncoder::process_planar`, `FoaBinaural::process_planar`):
    /// maps method name -> positional `(is_mut_output, chan_count)` descriptors aligned 1:1
    /// with the method's non-receiver argument indices (`None` for non-planar parameters).
    pub(super) method_planar_arrays: HashMap<String, Vec<Option<(bool, usize)>>>,
    pub(super) fixed_vec_fields: HashMap<String, (usize, usize)>,
    pub(super) method_return_types: HashMap<String, ValueType>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum ElemType {
    F32,
    F64,
    U8,
    U16,
    U32,
    I32,
    I64,
    U64,
    Bool,
    Clock,
    SleepGate,
    TailFlusher,
    DcBlocker,
    Ring,
    F32Buf,
    U64Buf,
    EventKind,
    FixedTap,
    BlockAllpass,
    DelayBank,
    Wander,
    QuadraturePhasor,
    Simd4,
    Decimator2x,
    Decimator4x,
    Oversampler2x,
    Oversampler4x,
    Curve,
    Emphasis,
    Shaper,
    TransportState,
    Partial,
    PartialSet,
    TemporalFrame,
    SpectralShape,
    MorphRecipe,
    TemporalFrameBuf,
    Helper(usize),
}

impl ElemType {
    pub(super) fn from_syn(ty: &Type, helper_map: &HashMap<String, usize>) -> Option<Self> {
        let Type::Path(tp) = ty else {
            return None;
        };
        if tp.qself.is_some() || tp.path.segments.len() != 1 {
            return None;
        }
        let seg = &tp.path.segments[0];
        if seg.ident == "Vec"
            && let syn::PathArguments::AngleBracketed(ab) = &seg.arguments
            && ab.args.len() == 1
            && let syn::GenericArgument::Type(Type::Path(inner_tp)) = &ab.args[0]
            && inner_tp.qself.is_none()
        {
            if inner_tp.path.is_ident("f32") {
                return Some(Self::F32Buf);
            }
            if inner_tp.path.is_ident("u64") || inner_tp.path.is_ident("usize") {
                return Some(Self::U64Buf);
            }
        }
        if !matches!(seg.arguments, syn::PathArguments::None) {
            return None;
        }
        match seg.ident.to_string().as_str() {
            "f32" => Some(Self::F32),
            "f64" => Some(Self::F64),
            "u8" => Some(Self::U8),
            "u16" => Some(Self::U16),
            "u32" => Some(Self::U32),
            "i32" => Some(Self::I32),
            "isize" | "i64" => Some(Self::I64),
            "usize" | "u64" => Some(Self::U64),
            "bool" => Some(Self::Bool),
            "Clock" => Some(Self::Clock),
            "SleepGate" => Some(Self::SleepGate),
            "TailFlusher" => Some(Self::TailFlusher),
            "DcBlocker" => Some(Self::DcBlocker),
            "Ring" => Some(Self::Ring),
            "EventKind" => Some(Self::EventKind),
            "FixedTap" => Some(Self::FixedTap),
            "BlockAllpass" => Some(Self::BlockAllpass),
            "DelayBank" => Some(Self::DelayBank),
            "Wander" => Some(Self::Wander),
            "QuadraturePhasor" => Some(Self::QuadraturePhasor),
            "Simd4" => Some(Self::Simd4),
            "Decimator2x" => Some(Self::Decimator2x),
            "Decimator4x" => Some(Self::Decimator4x),
            "Oversampler2x" => Some(Self::Oversampler2x),
            "Oversampler4x" => Some(Self::Oversampler4x),
            "Curve" => Some(Self::Curve),
            "Emphasis" => Some(Self::Emphasis),
            "Shaper" => Some(Self::Shaper),
            "TransportState" => Some(Self::TransportState),
            "Partial" => Some(Self::Partial),
            "PartialSet" => Some(Self::PartialSet),
            "TemporalFrame" => Some(Self::TemporalFrame),
            "SpectralShape" => Some(Self::SpectralShape),
            "MorphRecipe" => Some(Self::MorphRecipe),
            other => helper_map.get(other).copied().map(Self::Helper),
        }
    }

    pub(super) fn blood_name(self, helpers: &[HelperStructInfo]) -> String {
        match self {
            Self::F32 => "f32".to_string(),
            Self::F64 => "f64".to_string(),
            Self::U8 => "u8".to_string(),
            Self::U16 => "u16".to_string(),
            Self::U32 => "u32".to_string(),
            Self::I32 => "i32".to_string(),
            Self::I64 => "i64".to_string(),
            Self::U64 => "u64".to_string(),
            Self::Bool => "bool".to_string(),
            Self::Clock => "Clock".to_string(),
            Self::SleepGate => "SleepGate".to_string(),
            Self::TailFlusher => "TailFlusher".to_string(),
            Self::DcBlocker => "DcBlocker".to_string(),
            Self::Ring => "Ring".to_string(),
            Self::F32Buf => "F32Buf".to_string(),
            Self::U64Buf => "U64Buf".to_string(),
            Self::EventKind => "EventKind".to_string(),
            Self::FixedTap => "FixedTap".to_string(),
            Self::BlockAllpass => "BlockAllpass".to_string(),
            Self::DelayBank => "DelayBank".to_string(),
            Self::Wander => "Wander".to_string(),
            Self::QuadraturePhasor => "QuadraturePhasor".to_string(),
            Self::Simd4 => "Simd4".to_string(),
            Self::Decimator2x => "Decimator2x".to_string(),
            Self::Decimator4x => "Decimator4x".to_string(),
            Self::Oversampler2x => "Oversampler2x".to_string(),
            Self::Oversampler4x => "Oversampler4x".to_string(),
            Self::Curve => "u8".to_string(),
            Self::Emphasis => "Emphasis".to_string(),
            Self::Shaper => "Shaper".to_string(),
            Self::TransportState => "TransportState".to_string(),
            Self::Partial => "Partial".to_string(),
            Self::PartialSet => "PartialSet".to_string(),
            Self::TemporalFrame => "TemporalFrame".to_string(),
            Self::SpectralShape => "SpectralShape".to_string(),
            Self::MorphRecipe => "MorphRecipe".to_string(),
            Self::TemporalFrameBuf => "TemporalFrameBuf".to_string(),
            Self::Helper(idx) => helpers[idx].name.clone(),
        }
    }

    pub(super) fn default_zero_blood(self, helpers: &[HelperStructInfo]) -> Option<String> {
        match self {
            Self::F32 => Some("0.0f32".to_string()),
            Self::F64 => Some("0.0".to_string()),
            Self::U8 => Some("0u8".to_string()),
            Self::U16 => Some("0u16".to_string()),
            Self::U32 => Some("0u32".to_string()),
            Self::I32 => Some("0i32".to_string()),
            Self::I64 => Some("0i64".to_string()),
            Self::U64 => Some("0u64".to_string()),
            Self::Bool => Some("false".to_string()),
            Self::Clock => Some("clock_default()".to_string()),
            Self::SleepGate => Some("sleep_gate_new()".to_string()),
            Self::TailFlusher => Some("tail_flusher_new()".to_string()),
            Self::Helper(idx) if helpers[idx].has_default => {
                Some(format!("h_{}_default()", helpers[idx].name))
            }
            Self::Simd4 => Some("simd4_zero()".to_string()),
            Self::Curve => Some("CURVE_TANH".to_string()),
            Self::Emphasis => Some("emphasis_default()".to_string()),
            Self::Shaper => Some("shaper_new()".to_string()),
            Self::TransportState => Some("transport_default()".to_string()),
            Self::Partial => Some("partial_default()".to_string()),
            Self::PartialSet => Some("partial_set_default()".to_string()),
            Self::TemporalFrame => Some("temporal_frame_default()".to_string()),
            Self::SpectralShape => Some("spectral_shape_default()".to_string()),
            Self::MorphRecipe => Some("morph_recipe_default()".to_string()),
            Self::FixedTap => Some("FixedTap { whole: 0u64, weights: [0.0f32; 4] }".to_string()),
            Self::DcBlocker
            | Self::Ring
            | Self::F32Buf
            | Self::U64Buf
            | Self::TemporalFrameBuf
            | Self::EventKind
            | Self::BlockAllpass
            | Self::DelayBank
            | Self::Wander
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
pub(super) struct PortSlot {
    pub(super) signal: SignalKind,
    pub(super) slot_offset: usize,
    pub(super) chan_count: usize,
    pub(super) rust_param: String,
    pub(super) blood_ptrs: Vec<String>,
    pub(super) is_optional: bool,
}

#[derive(Clone, Debug)]
pub(super) struct PortPlan {
    pub(super) inputs: Vec<PortSlot>,
    pub(super) outputs: Vec<PortSlot>,
    pub(super) total_chans: usize,
    /// When `process_planar` bundles all `K` homogeneous input ports into a single
    /// array parameter `inputs: [Option<[&[f32]; N]>; K]`, records `(param_name, K, N)`.
    pub(super) input_array_param: Option<(String, usize, usize)>,
    /// When the planar/control process method takes a `TransportState` value parameter
    /// (e.g. `process_control(&mut self, transport: TransportState, out: &mut [f32])`),
    /// records its parameter name so it is passed from `InstanceMeta.transport`.
    pub(super) transport_param: Option<String>,
    /// When the planar/control process method takes an explicit `frames: usize` parameter
    /// (e.g. `process_block(&mut self, frames: usize, transport: TransportState, ...)`),
    /// records its parameter name so it maps directly to the ABI `frames: u64`.
    pub(super) frames_param: Option<String>,
    /// True for pure block-rate `-> PartialSet` nodes (`PartialSource`, `PartialShape`,
    /// `PartialDrive`, `PartialMorph`, `TemporalResynth`) whose process method returns
    /// `PartialSet` directly instead of writing audio slices.
    pub(super) is_partials_output_node: bool,
    /// Whether the `is_partials_output_node` process method takes `&mut self` (vs `&self`).
    pub(super) partials_process_mut_self: bool,
}

pub(super) fn is_option_type(ty: &Type) -> bool {
    let Type::Path(tp) = ty else {
        return false;
    };
    tp.path
        .segments
        .last()
        .is_some_and(|seg| seg.ident == "Option")
}

pub(super) fn is_bundled_option_array(ty: &Type) -> bool {
    matches!(ty, Type::Array(arr) if is_option_type(&arr.elem))
}

pub(super) fn rust_port_param_chan_count(
    ty: &Type,
    int_consts: &HashMap<String, usize>,
) -> Option<usize> {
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

pub(super) fn is_f32_slice_ref(ty: &Type, want_mut: bool) -> bool {
    matches!(
        ty,
        Type::Reference(r) if r.mutability.is_some() == want_mut && matches!(&*r.elem, Type::Slice(_))
    )
}

pub(super) fn typed_slice_ref_elem(ty: &Type, want_mut: bool) -> Option<&Type> {
    if let Type::Reference(r) = ty
        && r.mutability.is_some() == want_mut
        && let Type::Slice(s) = &*r.elem
    {
        Some(&s.elem)
    } else {
        None
    }
}

pub(super) fn is_f32_pair_type(ty: &Type) -> bool {
    if let Type::Tuple(t) = ty
        && t.elems.len() == 2
        && let (Type::Path(a), Type::Path(b)) = (&t.elems[0], &t.elems[1])
    {
        a.qself.is_none() && b.qself.is_none() && a.path.is_ident("f32") && b.path.is_ident("f32")
    } else {
        false
    }
}

pub(super) fn is_planar_slice_array_ref(
    ty: &Type,
    want_mut: bool,
    int_consts: &HashMap<String, usize>,
) -> Option<usize> {
    let Type::Array(arr) = ty else {
        return None;
    };
    if !is_f32_slice_ref(&arr.elem, want_mut) {
        return None;
    }
    let n = eval_const_usize(&arr.len, int_consts)?;
    (1..=4).contains(&n).then_some(n)
}

pub(super) fn single_const_usize_generic(func: &ImplItemFn) -> Option<String> {
    if func.sig.generics.params.len() != 1 {
        return None;
    }
    if let syn::GenericParam::Const(cp) = &func.sig.generics.params[0] {
        Some(cp.ident.to_string())
    } else {
        None
    }
}

pub(super) fn extract_method_turbofish_usize(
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

pub(super) fn collect_method_turbofish_usizes(
    file: &syn::File,
    method_name: &str,
    int_consts: &HashMap<String, usize>,
    out: &mut Vec<usize>,
) {
    pub(super) fn walk_expr(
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
    pub(super) fn walk_block(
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

#[derive(Clone, Debug)]
pub(super) enum PlanarHelperParamKind {
    InputStereo,
    OptInputStereo,
    OutputStereo,
    Value { vt: ValueType, is_mut: bool },
}

#[derive(Clone, Debug)]
pub(super) struct PlanarHelperParam {
    pub(super) name: String,
    pub(super) kind: PlanarHelperParamKind,
}

#[derive(Clone, Debug)]
pub(super) struct PlanarHelperSig {
    pub(super) self_is_mut: bool,
    pub(super) params: Vec<PlanarHelperParam>,
    pub(super) in_param: Option<String>,
    pub(super) opt_in_param: Option<String>,
    pub(super) out_param: Option<String>,
}

/// Detect any private helper method on `Self` that accepts stereo planar slices
/// `[&[f32]; 2]`, `Option<[&[f32]; 2]>`, and/or `[&mut [f32]; 2]` alongside any
/// number of `ValueType` params.
pub(super) fn detect_planar_helper_sig(
    func: &ImplItemFn,
    int_consts: &HashMap<String, usize>,
    helper_map: &HashMap<String, usize>,
    type_aliases: &HashMap<String, ValueType>,
) -> Option<PlanarHelperSig> {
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
    let is_opt_slice_pair = |ty: &Type| -> bool {
        let Type::Path(tp) = ty else {
            return false;
        };
        if tp.qself.is_some() || tp.path.segments.len() != 1 {
            return false;
        }
        let seg = &tp.path.segments[0];
        seg.ident == "Option"
            && matches!(
                &seg.arguments,
                syn::PathArguments::AngleBracketed(ab)
                    if ab.args.len() == 1
                        && matches!(&ab.args[0], syn::GenericArgument::Type(inner) if is_slice_pair(inner, false))
            )
    };
    let mut self_is_mut = false;
    let mut has_receiver = false;
    let mut params = Vec::new();
    let mut in_param: Option<String> = None;
    let mut opt_in_param: Option<String> = None;
    let mut out_param: Option<String> = None;
    for arg in &func.sig.inputs {
        match arg {
            FnArg::Receiver(r) => {
                has_receiver = true;
                self_is_mut = r.mutability.is_some();
            }
            FnArg::Typed(pt) => {
                let Pat::Ident(pi) = &*pt.pat else {
                    return None;
                };
                let pname = pi.ident.to_string();
                if is_slice_pair(&pt.ty, false) {
                    if in_param.is_some() {
                        return None;
                    }
                    in_param = Some(pname.clone());
                    params.push(PlanarHelperParam {
                        name: pname,
                        kind: PlanarHelperParamKind::InputStereo,
                    });
                } else if is_opt_slice_pair(&pt.ty) {
                    if opt_in_param.is_some() {
                        return None;
                    }
                    opt_in_param = Some(pname.clone());
                    params.push(PlanarHelperParam {
                        name: pname,
                        kind: PlanarHelperParamKind::OptInputStereo,
                    });
                } else if is_slice_pair(&pt.ty, true) {
                    if out_param.is_some() {
                        return None;
                    }
                    out_param = Some(pname.clone());
                    params.push(PlanarHelperParam {
                        name: pname,
                        kind: PlanarHelperParamKind::OutputStereo,
                    });
                } else {
                    let vt = ValueType::from_syn(&pt.ty, int_consts, helper_map, type_aliases)?;
                    let is_mut = matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some());
                    params.push(PlanarHelperParam {
                        name: pname,
                        kind: PlanarHelperParamKind::Value { vt, is_mut },
                    });
                }
            }
        }
    }
    if !has_receiver || (in_param.is_none() && out_param.is_none()) {
        return None;
    }
    Some(PlanarHelperSig {
        self_is_mut,
        params,
        in_param,
        opt_in_param,
        out_param,
    })
}

/// Detect a stereo input-only planar helper such as
/// `fn skip(&mut self, input: [&[f32]; 2]) -> bool` or
/// `fn settle(&mut self, input: [&[f32]; 2])`.
pub(super) fn is_planar_stereo_input_only_sig(
    func: &ImplItemFn,
    int_consts: &HashMap<String, usize>,
) -> Option<String> {
    let mut typed = Vec::new();
    for arg in &func.sig.inputs {
        if let FnArg::Typed(pt) = arg {
            let Pat::Ident(pi) = &*pt.pat else {
                return None;
            };
            typed.push((pi.ident.to_string(), &*pt.ty));
        }
    }
    if typed.len() != 1 {
        return None;
    }
    let Type::Array(arr) = typed[0].1 else {
        return None;
    };
    if eval_const_usize(&arr.len, int_consts) != Some(2) {
        return None;
    }
    if matches!(
        &*arr.elem,
        Type::Reference(r) if r.mutability.is_none() && matches!(&*r.elem, Type::Slice(_))
    ) {
        Some(typed[0].0.clone())
    } else {
        None
    }
}

/// Oversampling kernel kind detected on a primary DSP struct when lowering with `OversampleStage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OversampleKernelKind {
    /// `fn process_sample(&mut self, input: [f32; 2]) -> [f32; 2]`
    SampleArray2,
    /// `fn process_frame(&mut self, in_l: f32, in_r: f32) -> (f32, f32)`
    FrameTuple2,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct OversampleWrapSpec {
    pub(super) default_factor: u32,
    pub(super) kernel: OversampleKernelKind,
    pub(super) has_planar: bool,
    pub(super) has_skip: bool,
    pub(super) has_settle: bool,
}

/// Detect `[Option<[&[f32]; N]>; K]` or `[[&[f32]; N]; K]` -> `Some((K, N))`.
pub(super) fn rust_input_port_array_shape(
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
    pub(super) fn stereo_audio_default(
        spec: &CustomNodeSpec,
        struct_name: &str,
    ) -> Result<Self, LowerError> {
        if spec.inputs.len() != 1
            || spec.outputs.len() != 1
            || spec.inputs[0].signal != SignalKind::Audio
            || spec.outputs[0].signal != SignalKind::Audio
        {
            return Err(LowerError::UnsupportedConstruct(format!(
                "oversampled lowering on `{struct_name}` requires exactly 1 stereo Audio input and 1 stereo Audio output"
            )));
        }
        Ok(Self {
            inputs: vec![PortSlot {
                signal: SignalKind::Audio,
                slot_offset: 0,
                chan_count: 2,
                rust_param: "input".to_string(),
                blood_ptrs: vec!["in_l".to_string(), "in_r".to_string()],
                is_optional: false,
            }],
            outputs: vec![PortSlot {
                signal: SignalKind::Audio,
                slot_offset: 2,
                chan_count: 2,
                rust_param: "output".to_string(),
                blood_ptrs: vec!["out_l".to_string(), "out_r".to_string()],
                is_optional: false,
            }],
            total_chans: 4,
            input_array_param: None,
            transport_param: None,
            frames_param: None,
            is_partials_output_node: false,
            partials_process_mut_self: false,
        })
    }

    pub(super) fn build_partials_output(
        spec: &CustomNodeSpec,
        process_fn: &ImplItemFn,
        int_consts: &HashMap<String, usize>,
        helper_map: &HashMap<String, usize>,
        type_aliases: &HashMap<String, ValueType>,
        struct_name: &str,
        method_name: &str,
    ) -> Result<Self, LowerError> {
        if spec.outputs.len() != 1 || spec.outputs[0].signal != SignalKind::Partials {
            return Err(LowerError::UnsupportedConstruct(format!(
                "partials-output lowering on `{struct_name}` requires exactly 1 Partials output"
            )));
        }
        let mut_self = match process_fn.sig.inputs.first() {
            Some(FnArg::Receiver(r)) => r.mutability.is_some(),
            _ => {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "`{struct_name}::{method_name}` missing `self` receiver"
                )));
            }
        };
        let returns_partial_set = matches!(
            &process_fn.sig.output,
            syn::ReturnType::Type(_, ty)
                if ValueType::from_syn(ty, int_consts, helper_map, type_aliases)
                    == Some(ValueType::Elem(ElemType::PartialSet))
        );
        if !returns_partial_set {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::{method_name}` must return `PartialSet`"
            )));
        }
        let typed_params: Vec<(String, ValueType)> = process_fn
            .sig
            .inputs
            .iter()
            .filter_map(|a| match a {
                FnArg::Typed(pt) => {
                    let pname = match &*pt.pat {
                        Pat::Ident(pi) => pi.ident.to_string(),
                        _ => "_".to_string(),
                    };
                    ValueType::from_syn(&pt.ty, int_consts, helper_map, type_aliases)
                        .map(|vt| (pname, vt))
                }
                _ => None,
            })
            .collect();
        if typed_params.len() != spec.inputs.len()
            || typed_params.len() != process_fn.sig.inputs.len().saturating_sub(1)
        {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::{method_name}` parameter count/types do not match partials spec ({} inputs)",
                spec.inputs.len()
            )));
        }
        let mut inputs = Vec::with_capacity(spec.inputs.len());
        let mut next_slot = 0usize;
        for (pidx, (port, (pname, vt))) in spec.inputs.iter().zip(typed_params).enumerate() {
            match (port.signal, vt) {
                (SignalKind::Partials, ValueType::OptPartialSet) => {
                    inputs.push(PortSlot {
                        signal: SignalKind::Partials,
                        slot_offset: next_slot,
                        chan_count: 1,
                        rust_param: pname,
                        blood_ptrs: vec![format!("partials_in_{pidx}")],
                        is_optional: true,
                    });
                    next_slot += 1;
                }
                (SignalKind::Control, ValueType::Elem(ElemType::F32)) => {
                    inputs.push(PortSlot {
                        signal: SignalKind::Control,
                        slot_offset: next_slot,
                        chan_count: 1,
                        rust_param: pname,
                        blood_ptrs: vec![format!("cv_in_{pidx}")],
                        is_optional: true,
                    });
                    next_slot += 1;
                }
                (sig, other_vt) => {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "`{struct_name}::{method_name}` input `{pname}` type `{other_vt:?}` does not match spec signal `{sig:?}`"
                    )));
                }
            }
        }
        let outputs = vec![PortSlot {
            signal: SignalKind::Partials,
            slot_offset: next_slot,
            chan_count: 1,
            rust_param: String::new(),
            blood_ptrs: vec!["partials_out_0".to_string()],
            is_optional: false,
        }];
        next_slot += 1;
        Ok(Self {
            inputs,
            outputs,
            total_chans: next_slot,
            input_array_param: None,
            transport_param: None,
            frames_param: None,
            is_partials_output_node: true,
            partials_process_mut_self: mut_self,
        })
    }

    pub(super) fn build(
        spec: &CustomNodeSpec,
        process_planar_fn: &ImplItemFn,
        int_consts: &HashMap<String, usize>,
        struct_name: &str,
        planar_method_name: &str,
        partials_hook_port: Option<usize>,
        buffered_control_outputs: bool,
    ) -> Result<Self, LowerError> {
        struct RustPortParam {
            name: String,
            chan_count: Option<usize>,
            array_shape: Option<(usize, usize)>,
            is_optional: bool,
            is_bundled_optional: bool,
            is_mut_output: bool,
        }
        fn is_mut_output_type(ty: &Type) -> bool {
            match ty {
                Type::Reference(tr) => tr.mutability.is_some(),
                Type::Array(ta) => is_mut_output_type(&ta.elem),
                Type::Path(tp) => {
                    if let Some(seg) = tp.path.segments.last()
                        && seg.ident == "Option"
                        && let syn::PathArguments::AngleBracketed(ab) = &seg.arguments
                        && let Some(syn::GenericArgument::Type(inner)) = ab.args.first()
                    {
                        return is_mut_output_type(inner);
                    }
                    false
                }
                _ => false,
            }
        }
        let mut rust_params: Vec<RustPortParam> = Vec::new();
        let mut transport_param: Option<String> = None;
        let mut frames_param: Option<String> = None;
        for arg in &process_planar_fn.sig.inputs {
            if let FnArg::Typed(pt) = arg {
                let name = match &*pt.pat {
                    Pat::Ident(pi) => pi.ident.to_string(),
                    _ => "_".to_string(),
                };
                if matches!(
                    &*pt.ty,
                    Type::Path(tp) if tp.qself.is_none()
                        && tp.path.segments.last().is_some_and(|s| s.ident == "TransportState")
                ) {
                    if transport_param.is_some() {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "`{struct_name}::{planar_method_name}` takes multiple `TransportState` parameters"
                        )));
                    }
                    transport_param = Some(name);
                    continue;
                }
                if matches!(
                    &*pt.ty,
                    Type::Path(tp) if tp.qself.is_none() && tp.path.is_ident("usize")
                ) && matches!(name.trim_start_matches('_'), "frames" | "len" | "n")
                {
                    if frames_param.is_some() {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "`{struct_name}::{planar_method_name}` takes multiple `frames: usize` parameters"
                        )));
                    }
                    frames_param = Some(name);
                    continue;
                }
                rust_params.push(RustPortParam {
                    name,
                    chan_count: rust_port_param_chan_count(&pt.ty, int_consts),
                    array_shape: rust_input_port_array_shape(&pt.ty, int_consts),
                    is_optional: is_option_type(&pt.ty),
                    is_bundled_optional: is_bundled_option_array(&pt.ty),
                    is_mut_output: is_mut_output_type(&pt.ty),
                });
            }
        }
        let non_midi_inputs = spec
            .inputs
            .iter()
            .enumerate()
            .filter(|(idx, p)| p.signal != SignalKind::Midi && partials_hook_port != Some(*idx))
            .count();
        let non_midi_outputs = if buffered_control_outputs {
            0
        } else {
            spec.outputs
                .iter()
                .filter(|p| p.signal != SignalKind::Midi)
                .count()
        };
        let first_in_chans = spec
            .inputs
            .first()
            .map(|p| match p.signal {
                SignalKind::Audio => 2,
                SignalKind::Ambisonics => 4,
                _ => 1,
            })
            .unwrap_or(1);
        let bundled_inputs = non_midi_inputs > 0
            && non_midi_inputs == spec.inputs.len()
            && rust_params.len() == 1 + non_midi_outputs
            && rust_params[0]
                .array_shape
                .is_some_and(|(k, n)| k == non_midi_inputs && n == first_in_chans);
        let expected_params = if bundled_inputs {
            1 + non_midi_outputs
        } else {
            non_midi_inputs + non_midi_outputs
        };
        let actual_in = if bundled_inputs {
            non_midi_inputs
        } else {
            rust_params.iter().take_while(|p| !p.is_mut_output).count()
        };
        let actual_out = if bundled_inputs {
            non_midi_outputs
        } else {
            rust_params.len().saturating_sub(actual_in)
        };
        let valid_prefix = !bundled_inputs
            && rust_params.len() <= expected_params
            && actual_in <= non_midi_inputs
            && actual_out <= non_midi_outputs
            && rust_params[actual_in..].iter().all(|p| p.is_mut_output);
        if rust_params.len() != expected_params && !valid_prefix {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`{struct_name}::{planar_method_name}` has {} non-self parameters, expected {expected_params} for spec ({} in, {} out)",
                rust_params.len(),
                non_midi_inputs,
                non_midi_outputs,
            )));
        }

        let mut next_slot = 0usize;
        let mut inputs = Vec::with_capacity(spec.inputs.len());
        let mut input_array_param = None;
        let mut rust_in_idx = 0usize;
        for (pidx, port) in spec.inputs.iter().enumerate() {
            if port.signal == SignalKind::Midi {
                inputs.push(PortSlot {
                    signal: SignalKind::Midi,
                    slot_offset: next_slot,
                    chan_count: 0,
                    rust_param: String::new(),
                    blood_ptrs: Vec::new(),
                    is_optional: true,
                });
                continue;
            }
            if port.signal == SignalKind::Partials && partials_hook_port == Some(pidx) {
                inputs.push(PortSlot {
                    signal: SignalKind::Partials,
                    slot_offset: next_slot,
                    chan_count: 1,
                    rust_param: String::new(),
                    blood_ptrs: Vec::new(),
                    is_optional: true,
                });
                next_slot += 1;
                continue;
            }
            let (chan_count, mut blood_ptrs) = match port.signal {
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
            if !bundled_inputs && rust_in_idx >= actual_in {
                inputs.push(PortSlot {
                    signal: port.signal,
                    slot_offset: next_slot,
                    chan_count,
                    rust_param: String::new(),
                    blood_ptrs: Vec::new(),
                    is_optional: true,
                });
                next_slot += chan_count;
                continue;
            }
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
            } else if port.signal == SignalKind::Audio
                && rust_params[rust_in_idx].chan_count == Some(1)
                && rust_params[rust_in_idx].is_optional
            {
                // Stereo Audio port bound as mono optional sync/sidechain slice (`Option<&[f32]>`),
                // matching `ctx.input_audio(port).map(|[l, _]| l)`: still reserves 2 ABI slots,
                // passes channel 0 (`in_l` / `sc_l`) to `dsp_process_planar`.
                blood_ptrs.truncate(1);
            } else if rust_params[rust_in_idx].chan_count != Some(chan_count) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "`{struct_name}::{planar_method_name}` input param `{}` channel count {:?} does not match spec signal `{:?}` ({chan_count} ch)",
                    rust_params[rust_in_idx].name, rust_params[rust_in_idx].chan_count, port.signal
                )));
            }
            let rparam = if bundled_inputs {
                format!("{}[{pidx}]", rust_params[0].name)
            } else {
                rust_params[rust_in_idx].name.clone()
            };
            let is_optional = if bundled_inputs {
                rust_params[0].is_bundled_optional
            } else {
                rust_params[rust_in_idx].is_optional
            };
            rust_in_idx += 1;
            inputs.push(PortSlot {
                signal: port.signal,
                slot_offset: next_slot,
                chan_count,
                rust_param: rparam,
                blood_ptrs,
                is_optional,
            });
            next_slot += chan_count;
        }
        let _in_chans = next_slot;

        if spec.outputs.is_empty() {
            return Err(LowerError::UnsupportedConstruct(format!(
                "lowerer requires at least 1 output port for `{struct_name}`"
            )));
        }
        let out_param_base = if bundled_inputs { 1 } else { actual_in };
        let mut outputs = Vec::with_capacity(spec.outputs.len());
        let mut rust_out_idx = 0usize;
        for (pidx, port) in spec.outputs.iter().enumerate() {
            if buffered_control_outputs {
                if port.signal != SignalKind::Control {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "`buffered_control_outputs` on `{struct_name}` requires all output ports to be `SignalKind::Control` (found `{:?}`)",
                        port.signal
                    )));
                }
                outputs.push(PortSlot {
                    signal: SignalKind::Control,
                    slot_offset: next_slot,
                    chan_count: 1,
                    rust_param: String::new(),
                    blood_ptrs: Vec::new(),
                    is_optional: true,
                });
                next_slot += 1;
                continue;
            }
            if port.signal == SignalKind::Midi {
                outputs.push(PortSlot {
                    signal: SignalKind::Midi,
                    slot_offset: next_slot,
                    chan_count: 0,
                    rust_param: String::new(),
                    blood_ptrs: Vec::new(),
                    is_optional: true,
                });
                continue;
            }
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
            if !bundled_inputs && rust_out_idx >= actual_out {
                outputs.push(PortSlot {
                    signal: port.signal,
                    slot_offset: next_slot,
                    chan_count,
                    rust_param: String::new(),
                    blood_ptrs: Vec::new(),
                    is_optional: true,
                });
                next_slot += chan_count;
                continue;
            }
            let param_idx = out_param_base + rust_out_idx;
            rust_out_idx += 1;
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
                is_optional: rust_params[param_idx].is_optional,
            });
            next_slot += chan_count;
        }

        Ok(Self {
            inputs,
            outputs,
            total_chans: next_slot,
            input_array_param,
            transport_param,
            frames_param,
            is_partials_output_node: false,
            partials_process_mut_self: false,
        })
    }

    pub(super) fn find_input_by_param(&self, name: &str) -> Option<&PortSlot> {
        self.inputs.iter().find(|p| p.rust_param == name)
    }

    pub(super) fn find_output_by_param(&self, name: &str) -> Option<&PortSlot> {
        self.outputs.iter().find(|p| p.rust_param == name)
    }

    pub(super) fn is_reserved_blood_ptr(&self, name: &str) -> bool {
        self.inputs
            .iter()
            .chain(self.outputs.iter())
            .any(|p| p.blood_ptrs.iter().any(|b| b == name))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ValueType {
    Elem(ElemType),
    Array(ElemType, usize),
    Array2D(ElemType, usize, usize),
    Array3D(ElemType, usize, usize, usize),
    ArrayTuple2(ElemType, ElemType, usize),
    ArrayTuple3(ElemType, ElemType, ElemType, usize),
    Tuple2(ElemType, ElemType),
    Tuple3(ElemType, ElemType, ElemType),
    Tuple4(ElemType, ElemType, ElemType, ElemType),
    Tuple2Pairs(ElemType, ElemType, ElemType, ElemType),
    Tuple2Arr(ElemType, usize, ElemType, usize),
    TupleArrElem(ElemType, usize, ElemType),
    TupleArrElem2(ElemType, usize, ElemType, ElemType),
    /// `([T; A], [[T; B]; C])` (e.g. `BandLimiter` stage `(coeffs, states)`).
    TupleArrArr2D(ElemType, usize, usize, usize),
    /// `[([T; A], [[T; B]; C]); N]` (e.g. `BandLimiter::stages`).
    ArrayTupleArr2D(ElemType, usize, usize, usize, usize),
    OptHelper(usize),
    OptF32,
    OptF64,
    OptU8,
    OptU64,
    OptPartialSet,
    OptArray(ElemType, usize),
    /// Fixed-capacity static slice value `([T; N], u64)` (e.g. `&'static [u8]` scale tables).
    StaticSlice(ElemType, usize),
}

impl ValueType {
    pub(super) fn from_syn(
        ty: &Type,
        int_consts: &HashMap<String, usize>,
        helper_map: &HashMap<String, usize>,
        type_aliases: &HashMap<String, ValueType>,
    ) -> Option<Self> {
        // Resolve concrete primitives & same-file helper structs FIRST so type aliases
        // (including imported `crate::tank::{Row, Rows}`) can never hijack a local struct!
        if let Some(e) = ElemType::from_syn(ty, helper_map) {
            return Some(Self::Elem(e));
        }
        if let Type::Path(tp) = ty
            && tp.qself.is_none()
            && tp.path.segments.len() == 1
        {
            let seg = &tp.path.segments[0];
            if seg.ident == "Option"
                && let syn::PathArguments::AngleBracketed(ab) = &seg.arguments
                && ab.args.len() == 1
                && let syn::GenericArgument::Type(inner_ty) = &ab.args[0]
            {
                if let Some(ElemType::Helper(hidx)) = ElemType::from_syn(inner_ty, helper_map) {
                    return Some(Self::OptHelper(hidx));
                }
                if ElemType::from_syn(inner_ty, helper_map) == Some(ElemType::F32) {
                    return Some(Self::OptF32);
                }
                if ElemType::from_syn(inner_ty, helper_map) == Some(ElemType::F64) {
                    return Some(Self::OptF64);
                }
                if ElemType::from_syn(inner_ty, helper_map) == Some(ElemType::U8) {
                    return Some(Self::OptU8);
                }
                if ElemType::from_syn(inner_ty, helper_map) == Some(ElemType::U64) {
                    return Some(Self::OptU64);
                }
                let inner_unwrapped = match inner_ty {
                    Type::Reference(r) => &*r.elem,
                    other => other,
                };
                if ElemType::from_syn(inner_unwrapped, helper_map) == Some(ElemType::PartialSet) {
                    return Some(Self::OptPartialSet);
                }
                if let Type::Array(arr) = inner_ty
                    && let Some(n) = eval_const_usize(&arr.len, int_consts)
                    && let Some(e) = ElemType::from_syn(&arr.elem, helper_map)
                {
                    return Some(Self::OptArray(e, n));
                }
            }
            if seg.ident == "Box"
                && let syn::PathArguments::AngleBracketed(ab) = &seg.arguments
                && ab.args.len() == 1
                && let syn::GenericArgument::Type(Type::Array(arr)) = &ab.args[0]
                && eval_const_usize(&arr.len, int_consts).is_some()
            {
                match ElemType::from_syn(&arr.elem, helper_map) {
                    Some(ElemType::F32) => return Some(Self::Elem(ElemType::F32Buf)),
                    Some(ElemType::TemporalFrame) => {
                        return Some(Self::Elem(ElemType::TemporalFrameBuf));
                    }
                    _ => {}
                }
            }
            if matches!(seg.arguments, syn::PathArguments::None)
                && let Some(&aliased) = type_aliases.get(&seg.ident.to_string())
            {
                return Some(aliased);
            }
        }
        if let Type::Array(arr) = ty
            && let Some(n) = eval_const_usize(&arr.len, int_consts)
        {
            if let Some(e) = ElemType::from_syn(&arr.elem, helper_map) {
                return Some(Self::Array(e, n));
            }
            if let Some(inner_vt) = Self::from_syn(&arr.elem, int_consts, helper_map, type_aliases)
            {
                match inner_vt {
                    Self::Array(e, m) => return Some(Self::Array2D(e, m, n)),
                    Self::Array2D(e, k, m) => return Some(Self::Array3D(e, k, m, n)),
                    Self::Tuple2(a, b) => return Some(Self::ArrayTuple2(a, b, n)),
                    Self::Tuple3(a, b, c) => return Some(Self::ArrayTuple3(a, b, c, n)),
                    Self::TupleArrArr2D(e, a, b, c) => {
                        return Some(Self::ArrayTupleArr2D(e, a, b, c, n));
                    }
                    _ => {}
                }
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
                && let (Some(Self::Array(e0, a)), Some(Self::Array2D(e1, b, c))) = (
                    Self::from_syn(&tup.elems[0], int_consts, helper_map, type_aliases),
                    Self::from_syn(&tup.elems[1], int_consts, helper_map, type_aliases),
                )
                && e0 == e1
            {
                return Some(Self::TupleArrArr2D(e0, a, b, c));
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
                && let Type::Array(a0) = &tup.elems[0]
                && let Some(n0) = eval_const_usize(&a0.len, int_consts)
                && let (Some(e0), Some(e1)) = (
                    ElemType::from_syn(&a0.elem, helper_map),
                    ElemType::from_syn(&tup.elems[1], helper_map),
                )
            {
                return Some(Self::TupleArrElem(e0, n0, e1));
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
                && let Type::Array(a0) = &tup.elems[0]
                && let Some(n0) = eval_const_usize(&a0.len, int_consts)
                && let (Some(e0), Some(e1), Some(e2)) = (
                    ElemType::from_syn(&a0.elem, helper_map),
                    ElemType::from_syn(&tup.elems[1], helper_map),
                    ElemType::from_syn(&tup.elems[2], helper_map),
                )
            {
                return Some(Self::TupleArrElem2(e0, n0, e1, e2));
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
            return Self::from_syn(&r.elem, int_consts, helper_map, type_aliases);
        }
        None
    }

    pub(super) fn blood_name(self, helpers: &[HelperStructInfo]) -> String {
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
            Self::ArrayTuple3(a, b, c, n) => {
                format!(
                    "[({}, {}, {}); {n}]",
                    a.blood_name(helpers),
                    b.blood_name(helpers),
                    c.blood_name(helpers)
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
            Self::TupleArrElem(a, na, b) => format!(
                "([{}; {na}], {})",
                a.blood_name(helpers),
                b.blood_name(helpers)
            ),
            Self::TupleArrElem2(a, na, b, c) => format!(
                "([{}; {na}], {}, {})",
                a.blood_name(helpers),
                b.blood_name(helpers),
                c.blood_name(helpers)
            ),
            Self::TupleArrArr2D(e, a, b, c) => {
                let en = e.blood_name(helpers);
                format!("([{en}; {a}], [[{en}; {b}]; {c}])")
            }
            Self::ArrayTupleArr2D(e, a, b, c, n) => {
                let en = e.blood_name(helpers);
                format!("[([{en}; {a}], [[{en}; {b}]; {c}]); {n}]")
            }
            Self::OptHelper(hidx) => format!("(bool, {})", helpers[hidx].name),
            Self::OptF32 => "(bool, f32)".to_string(),
            Self::OptF64 => "(bool, f64)".to_string(),
            Self::OptU8 => "(bool, u8)".to_string(),
            Self::OptU64 => "(bool, u64)".to_string(),
            Self::OptPartialSet => "(bool, PartialSet)".to_string(),
            Self::OptArray(e, n) => format!("(bool, [{}; {n}])", e.blood_name(helpers)),
            Self::StaticSlice(e, n) => format!("([{}; {n}], u64)", e.blood_name(helpers)),
        }
    }

    pub(super) fn default_zero_blood(self, helpers: &[HelperStructInfo]) -> Option<String> {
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
            Self::ArrayTuple3(a, b, c, n) => Some(format!(
                "[({}, {}, {}); {n}]",
                a.default_zero_blood(helpers)?,
                b.default_zero_blood(helpers)?,
                c.default_zero_blood(helpers)?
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
            Self::TupleArrElem(a, na, b) => Some(format!(
                "([{}; {na}], {})",
                a.default_zero_blood(helpers)?,
                b.default_zero_blood(helpers)?
            )),
            Self::TupleArrElem2(a, na, b, c) => Some(format!(
                "([{}; {na}], {}, {})",
                a.default_zero_blood(helpers)?,
                b.default_zero_blood(helpers)?,
                c.default_zero_blood(helpers)?
            )),
            Self::TupleArrArr2D(e, a, b, c) => {
                let z = e.default_zero_blood(helpers)?;
                Some(format!("([{z}; {a}], [[{z}; {b}]; {c}])"))
            }
            Self::ArrayTupleArr2D(e, a, b, c, n) => {
                let z = e.default_zero_blood(helpers)?;
                Some(format!("[([{z}; {a}], [[{z}; {b}]; {c}]); {n}]"))
            }
            Self::OptHelper(hidx) => {
                Some(format!("(false, {})", helper_zero_literal(hidx, helpers)?))
            }
            Self::OptF32 => Some("(false, 0.0f32)".to_string()),
            Self::OptF64 => Some("(false, 0.0)".to_string()),
            Self::OptU8 => Some("(false, 0u8)".to_string()),
            Self::OptU64 => Some("(false, 0u64)".to_string()),
            Self::OptPartialSet => Some("(false, partial_set_default())".to_string()),
            Self::OptArray(e, n) => Some(format!(
                "(false, [{}; {n}])",
                e.default_zero_blood(helpers)?
            )),
            Self::StaticSlice(e, n) => {
                Some(format!("([{}; {n}], 0u64)", e.default_zero_blood(helpers)?))
            }
        }
    }

    pub(super) fn scalar(self) -> Option<ElemType> {
        match self {
            Self::Elem(e) => Some(e),
            Self::Array(_, _)
            | Self::Array2D(_, _, _)
            | Self::Array3D(_, _, _, _)
            | Self::ArrayTuple2(_, _, _)
            | Self::ArrayTuple3(_, _, _, _)
            | Self::Tuple2(_, _)
            | Self::Tuple3(_, _, _)
            | Self::Tuple4(_, _, _, _)
            | Self::Tuple2Pairs(_, _, _, _)
            | Self::Tuple2Arr(_, _, _, _)
            | Self::TupleArrElem(_, _, _)
            | Self::TupleArrElem2(_, _, _, _)
            | Self::TupleArrArr2D(_, _, _, _)
            | Self::ArrayTupleArr2D(_, _, _, _, _)
            | Self::OptHelper(_)
            | Self::OptF32
            | Self::OptF64
            | Self::OptU8
            | Self::OptU64
            | Self::OptPartialSet
            | Self::OptArray(_, _)
            | Self::StaticSlice(_, _) => None,
        }
    }

    pub(super) fn contains_heap(self, helpers: &[HelperStructInfo]) -> bool {
        let elem_is_heap = |e: ElemType| match e {
            ElemType::Ring
            | ElemType::F32Buf
            | ElemType::U64Buf
            | ElemType::TemporalFrameBuf
            | ElemType::BlockAllpass
            | ElemType::DelayBank => true,
            ElemType::Helper(hidx) => helpers[hidx].owns_heap,
            ElemType::F32
            | ElemType::F64
            | ElemType::U8
            | ElemType::U16
            | ElemType::U32
            | ElemType::I32
            | ElemType::I64
            | ElemType::U64
            | ElemType::Bool
            | ElemType::Clock
            | ElemType::SleepGate
            | ElemType::TailFlusher
            | ElemType::DcBlocker
            | ElemType::EventKind
            | ElemType::FixedTap
            | ElemType::Wander
            | ElemType::QuadraturePhasor
            | ElemType::Simd4
            | ElemType::Decimator2x
            | ElemType::Decimator4x
            | ElemType::Oversampler2x
            | ElemType::Oversampler4x
            | ElemType::Curve
            | ElemType::Emphasis
            | ElemType::Shaper
            | ElemType::TransportState
            | ElemType::Partial
            | ElemType::PartialSet
            | ElemType::TemporalFrame
            | ElemType::SpectralShape
            | ElemType::MorphRecipe => false,
        };
        match self {
            Self::Elem(e)
            | Self::Array(e, _)
            | Self::Array2D(e, _, _)
            | Self::Array3D(e, _, _, _)
            | Self::TupleArrArr2D(e, _, _, _)
            | Self::ArrayTupleArr2D(e, _, _, _, _) => elem_is_heap(e),
            Self::ArrayTuple2(a, b, _) | Self::Tuple2(a, b) | Self::Tuple2Arr(a, _, b, _) => {
                elem_is_heap(a) || elem_is_heap(b)
            }
            Self::TupleArrElem(a, _, b) => elem_is_heap(a) || elem_is_heap(b),
            Self::ArrayTuple3(a, b, c, _)
            | Self::Tuple3(a, b, c)
            | Self::TupleArrElem2(a, _, b, c) => {
                elem_is_heap(a) || elem_is_heap(b) || elem_is_heap(c)
            }
            Self::Tuple4(a, b, c, d) | Self::Tuple2Pairs(a, b, c, d) => {
                elem_is_heap(a) || elem_is_heap(b) || elem_is_heap(c) || elem_is_heap(d)
            }
            Self::OptHelper(hidx) => helpers[hidx].owns_heap,
            Self::OptArray(e, _) | Self::StaticSlice(e, _) => elem_is_heap(e),
            Self::OptF32 | Self::OptF64 | Self::OptU8 | Self::OptU64 | Self::OptPartialSet => false,
        }
    }
}

pub(super) fn helper_zero_literal(hidx: usize, helpers: &[HelperStructInfo]) -> Option<String> {
    let h = &helpers[hidx];
    let mut parts = Vec::with_capacity(h.fields.len());
    for (fname, fty) in &h.fields {
        let z = fty.default_zero_blood(helpers)?;
        parts.push(format!("{fname}: {z}"));
    }
    Some(format!("{} {{ {} }}", h.name, parts.join(", ")))
}

pub(super) fn eval_const_usize(expr: &Expr, int_consts: &HashMap<String, usize>) -> Option<usize> {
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

pub(super) fn is_self_type(ty: &Type, struct_name: &str) -> bool {
    matches!(ty, Type::Path(tp) if tp.path.is_ident("Self") || tp.path.is_ident(struct_name))
}

pub(super) fn type_summary(ty: &Type) -> String {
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

pub(super) fn extract_from_fn_len(
    path: &syn::Path,
    int_consts: &HashMap<String, usize>,
) -> Option<usize> {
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
