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

use runtime_prelude::{BLOOD_RUNTIME_HELPERS, RT_MEM_C};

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
    method_mut_self: HashMap<String, bool>,
    method_param_types: HashMap<String, Vec<ValueType>>,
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
            Self::DcBlocker | Self::Ring | Self::Helper(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ValueType {
    Elem(ElemType),
    Array(ElemType, usize),
    ArrayTuple2(ElemType, ElemType, usize),
    Tuple2(ElemType, ElemType),
    Tuple3(ElemType, ElemType, ElemType),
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
            if tup.elems.len() == 3
                && let (Some(a), Some(b), Some(c)) = (
                    ElemType::from_syn(&tup.elems[0], helper_map),
                    ElemType::from_syn(&tup.elems[1], helper_map),
                    ElemType::from_syn(&tup.elems[2], helper_map),
                )
            {
                return Some(Self::Tuple3(a, b, c));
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
        }
    }

    fn default_zero_blood(self, helpers: &[HelperStructInfo]) -> Option<String> {
        match self {
            Self::Elem(e) => e.default_zero_blood(helpers),
            Self::Array(e, n) => Some(format!("[{}; {n}]", e.default_zero_blood(helpers)?)),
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
        }
    }

    fn scalar(self) -> Option<ElemType> {
        match self {
            Self::Elem(e) => Some(e),
            Self::Array(_, _)
            | Self::ArrayTuple2(_, _, _)
            | Self::Tuple2(_, _)
            | Self::Tuple3(_, _, _) => None,
        }
    }

    fn contains_ring(self) -> bool {
        matches!(
            self,
            Self::Elem(ElemType::Ring) | Self::Array(ElemType::Ring, _)
        )
    }
}

fn use_tree_imports_f64_pi(tree: &UseTree, prefix: &mut Vec<String>) -> bool {
    match tree {
        UseTree::Path(up) => {
            prefix.push(up.ident.to_string());
            let found = use_tree_imports_f64_pi(&up.tree, prefix);
            prefix.pop();
            found
        }
        UseTree::Name(un) => {
            un.ident == "PI"
                && prefix.len() >= 2
                && prefix[prefix.len() - 2] == "f64"
                && prefix[prefix.len() - 1] == "consts"
        }
        UseTree::Group(ug) => ug.items.iter().any(|t| use_tree_imports_f64_pi(t, prefix)),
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

    for item in &file.items {
        match item {
            Item::Use(ItemUse { tree, .. }) => {
                let mut prefix = Vec::new();
                if use_tree_imports_f64_pi(tree, &mut prefix) {
                    pi_is_f64 = true;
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
                method_mut_self: HashMap::new(),
                method_param_types: HashMap::new(),
                method_return_types: HashMap::new(),
            });
        }
    }

    // Collect `impl <Helper>` methods for each accepted same-file helper struct.
    let mut helper_impl_fns: Vec<Vec<(String, &ImplItemFn)>> = vec![Vec::new(); helpers.len()];
    for item in &file.items {
        if let Item::Impl(imp) = item
            && imp.trait_.is_none()
            && let Type::Path(tp) = &*imp.self_ty
            && let Some(seg) = tp.path.segments.last()
            && let Some(&hidx) = helper_map.get(&seg.ident.to_string())
        {
            for impl_item in &imp.items {
                if let ImplItem::Fn(func) = impl_item {
                    let mname = func.sig.ident.to_string();
                    let is_mut = func.sig.inputs.first().is_some_and(
                        |arg| matches!(arg, FnArg::Receiver(r) if r.mutability.is_some()),
                    );
                    let mut ptypes = Vec::new();
                    for arg in &func.sig.inputs {
                        if let FnArg::Typed(pt) = arg
                            && let Some(vt) = ValueType::from_syn(&pt.ty, &int_consts, &helper_map)
                        {
                            ptypes.push(vt);
                        }
                    }
                    helpers[hidx].method_mut_self.insert(mname.clone(), is_mut);
                    helpers[hidx]
                        .method_param_types
                        .insert(mname.clone(), ptypes);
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
    } else {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`impl {struct_name}` missing `process_planar`"
        )));
    };
    for req in ["new", "set_parameter", "target_parameter", "reset"] {
        if !methods.contains_key(req) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`impl {struct_name}` missing required method `{req}`"
            )));
        }
    }

    let process_planar_fn = methods[planar_method_name];

    // P0: Validate that `config.spec` matches one of the exact buffer layouts emitted by
    // this lowerer:
    // - Inputs: 0 (generator), 1 (`[Audio]`), or 2 (`[Audio, Audio]` sidechain)
    // - Outputs: `[Audio]` or `[Audio, Control]` (stereo audio + optional mono CV port)
    // Never emit a manifest declaring `Partials`, `Ambisonics`, `Midi`, or extra ports that
    // the generated slab does not allocate!
    if config.spec.inputs.len() > 2
        || !config
            .spec
            .inputs
            .iter()
            .all(|p| p.signal == SignalKind::Audio)
    {
        return Err(LowerError::UnsupportedConstruct(format!(
            "lowerer supports 0, 1, or 2 stereo audio input ports for `{struct_name}`, found {:?}",
            config
                .spec
                .inputs
                .iter()
                .map(|p| (&p.name, p.signal))
                .collect::<Vec<_>>()
        )));
    }
    let has_audio_input = !config.spec.inputs.is_empty();
    let has_sidechain_arg = config.spec.inputs.len() == 2;

    let has_cv_output = match config.spec.outputs.as_slice() {
        [o0] if o0.signal == SignalKind::Audio => false,
        [o0, o1] if o0.signal == SignalKind::Audio && o1.signal == SignalKind::Control => true,
        _ => {
            return Err(LowerError::UnsupportedConstruct(format!(
                "lowerer requires `[Audio]` or `[Audio, Control]` outputs for `{struct_name}`, found {:?}",
                config
                    .spec
                    .outputs
                    .iter()
                    .map(|p| (&p.name, p.signal))
                    .collect::<Vec<_>>()
            )));
        }
    };
    let expected_planar_params = 1
        + usize::from(has_audio_input)
        + usize::from(has_sidechain_arg)
        + 1
        + usize::from(has_cv_output);
    if process_planar_fn.sig.inputs.len() != expected_planar_params {
        return Err(LowerError::UnsupportedConstruct(format!(
            "`{struct_name}::{planar_method_name}` has {} parameters, expected {expected_planar_params} for spec ({} audio in, cv_out={has_cv_output})",
            process_planar_fn.sig.inputs.len(),
            config.spec.inputs.len(),
        )));
    }

    let mut free_fn_names: HashSet<String> = HashSet::new();
    let mut free_fn_mut_params: HashMap<String, Vec<bool>> = HashMap::new();
    for f in &free_fns {
        let fname = f.sig.ident.to_string();
        let mut_flags: Vec<bool> = f
            .sig
            .inputs
            .iter()
            .map(|a| matches!(a, FnArg::Typed(pt) if matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some())))
            .collect();
        free_fn_mut_params.insert(fname.clone(), mut_flags);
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
        method_return_types: HashMap::new(),
        known_methods: methods.keys().cloned().collect(),
        free_fn_names,
        free_fn_mut_params,
        free_fn_return_types: HashMap::new(),
        var_types: HashMap::new(),
        local_closures: HashMap::new(),
        input_buf_bindings: HashMap::new(),
        output_buf_bindings: HashMap::new(),
        deref_out_bindings: HashMap::new(),
        shadowed_planar_args: HashSet::new(),
        key_planar_active: false,
        binding_epochs: HashMap::new(),
        next_binding_epoch: 1,
        next_loop_id: 0,
        in_closure_expansion: false,
        current_fn_is_process_planar: false,
        has_audio_input,
        has_sidechain_arg,
        has_cv_output,
        uses_ring,
        pi_is_f64,
        loop_writeback: None,
    };
    for (name, f) in &methods {
        let is_mut = f
            .sig
            .inputs
            .first()
            .is_some_and(|arg| matches!(arg, FnArg::Receiver(r) if r.mutability.is_some()));
        ctx.method_mut_self.insert(name.clone(), is_mut);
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

    // Emit top-level constants (scalar, fixed arrays, and tuple arrays like `LIMITS`).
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

    // Emit same-file `Copy` helper structs and their inherent methods before free/DSP fns.
    for hidx in 0..ctx.helpers.len() {
        let hname = ctx.helpers[hidx].name.clone();
        let hfields = ctx.helpers[hidx].fields.clone();
        let has_default = ctx.helpers[hidx].has_default;
        writeln!(out, "@repr(C) @derive(Copy)").unwrap();
        writeln!(out, "pub struct {hname} {{").unwrap();
        for (fname, fty) in &hfields {
            writeln!(out, "    {fname}: {},", fty.blood_name(&ctx.helpers)).unwrap();
        }
        writeln!(out, "}}\n").unwrap();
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
            emit_helper_method(hidx, mname, func, &mut ctx, &mut out)?;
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
            "transfer_processing_state_from" | "processing_state" | "restore_processing_state"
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

    emit_abi_exports(
        config,
        &struct_name,
        has_audio_input,
        has_sidechain_arg,
        has_cv_output,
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
    param_name: String,
    body: Expr,
    captured_vars: HashMap<String, ValueType>,
    captured_in_bufs: HashMap<String, &'static str>,
    captured_out_bufs: HashMap<String, &'static str>,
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
    method_return_types: HashMap<String, ValueType>,
    known_methods: HashSet<String>,
    free_fn_names: HashSet<String>,
    free_fn_mut_params: HashMap<String, Vec<bool>>,
    free_fn_return_types: HashMap<String, ValueType>,
    var_types: HashMap<String, ValueType>,
    local_closures: HashMap<String, LocalClosure>,
    input_buf_bindings: HashMap<String, &'static str>,
    output_buf_bindings: HashMap<String, &'static str>,
    deref_out_bindings: HashMap<String, (&'static str, String)>,
    shadowed_planar_args: HashSet<String>,
    key_planar_active: bool,
    binding_epochs: HashMap<String, u64>,
    next_binding_epoch: u64,
    next_loop_id: usize,
    in_closure_expansion: bool,
    current_fn_is_process_planar: bool,
    has_audio_input: bool,
    has_sidechain_arg: bool,
    has_cv_output: bool,
    uses_ring: bool,
    pi_is_f64: bool,
    loop_writeback: Option<(String, String)>,
}

fn reject_reserved_ident(name: &str, ctx: &EmitCtx, kind: &str) -> Result<(), LowerError> {
    if name.starts_with("__") {
        return Err(LowerError::UnsupportedConstruct(format!(
            "{kind} `{name}` uses reserved `__` compiler temporary prefix"
        )));
    }
    if ctx.current_fn_is_process_planar && is_reserved_planar_param(name) {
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
        self.deref_out_bindings.remove(name);
        self.local_closures.remove(name);
        if matches!(
            name,
            "input" | "output" | "sidechain" | "bus_b" | "key" | "cv_out"
        ) {
            self.shadowed_planar_args.insert(name.to_string());
        }
        if name == "key" {
            self.key_planar_active = false;
        }
        self.bump_binding_epoch(name);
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
            let Some(vt) = ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map) else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "free fn `{name}` return type `{}`",
                    type_summary(ty)
                )));
            };
            (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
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
    ctx.shadowed_planar_args.clear();
    ctx.key_planar_active = false;
    ctx.binding_epochs.clear();
    ctx.in_closure_expansion = false;
    ctx.current_fn_is_process_planar = false;
    ctx.loop_writeback = None;

    let hname = ctx.helpers[hidx].name.clone();
    let mut params: Vec<String> = Vec::new();
    for arg in &func.sig.inputs {
        match arg {
            FnArg::Receiver(r) => {
                if r.mutability.is_some() {
                    params.push(format!("mut s: {hname}"));
                } else {
                    params.push(format!("s: {hname}"));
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
                let is_mut = matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some());
                let Some(vt) = ValueType::from_syn(&pt.ty, &ctx.int_consts, &ctx.helper_map) else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported param type `{}` in `{hname}::{name}`",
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
        }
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

    writeln!(out, "@inline @overflow(wrap)").unwrap();
    writeln!(
        out,
        "fn h_{hname}_{name}({}){ret_clause} {{",
        params.join(", ")
    )
    .unwrap();
    let body_res = lower_block(&func.block, ctx, 1, ret_ty);
    ctx.active_helper_struct = None;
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
    ctx.shadowed_planar_args.clear();
    ctx.key_planar_active = false;
    ctx.binding_epochs.clear();
    ctx.in_closure_expansion = false;
    ctx.current_fn_is_process_planar = false;
    ctx.loop_writeback = None;

    let mut params: Vec<String> = Vec::new();
    for arg in &func.sig.inputs {
        match arg {
            FnArg::Receiver(r) => {
                if r.mutability.is_some() {
                    params.push(format!("mut s: {}", ctx.struct_name));
                } else {
                    params.push(format!("s: {}", ctx.struct_name));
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
                if let Some(vt) = ValueType::from_syn(&pt.ty, &ctx.int_consts, &ctx.helper_map) {
                    ctx.var_types.insert(pname.clone(), vt);
                    params.push(format!("{pname}: {}", vt.blood_name(&ctx.helpers)));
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
    ctx.shadowed_planar_args.clear();
    ctx.key_planar_active = false;
    ctx.binding_epochs.clear();
    ctx.in_closure_expansion = false;
    ctx.loop_writeback = None;
    if ctx.has_audio_input {
        ctx.input_buf_bindings.insert("in_l".into(), "in_l");
        ctx.input_buf_bindings.insert("in_r".into(), "in_r");
    }
    ctx.output_buf_bindings.insert("out_l".into(), "out_l");
    ctx.output_buf_bindings.insert("out_r".into(), "out_r");
    ctx.current_fn_is_process_planar = true;
    ctx.var_types
        .insert("frames".into(), ValueType::Elem(ElemType::U64));

    let mut params = vec![format!("mut s: {}", ctx.struct_name)];
    if ctx.has_audio_input {
        params.push("in_l: std.ffi.Ptr<f32>".to_string());
        params.push("in_r: std.ffi.Ptr<f32>".to_string());
    }
    if ctx.has_sidechain_arg {
        params.push("sc_l: std.ffi.Ptr<f32>".to_string());
        params.push("sc_r: std.ffi.Ptr<f32>".to_string());
    }
    params.push("out_l: std.ffi.MutPtr<f32>".to_string());
    params.push("out_r: std.ffi.MutPtr<f32>".to_string());
    if ctx.has_cv_output {
        params.push("cv_out: std.ffi.MutPtr<f32>".to_string());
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
    let saved_vars = ctx.var_types.clone();
    let saved_closures = ctx.local_closures.clone();
    let saved_in_bufs = ctx.input_buf_bindings.clone();
    let saved_out_bufs = ctx.output_buf_bindings.clone();
    let saved_deref_outs = ctx.deref_out_bindings.clone();
    let saved_shadowed_args = ctx.shadowed_planar_args.clone();
    let saved_key_active = ctx.key_planar_active;
    let saved_epochs = ctx.binding_epochs.clone();

    let res = lower_block_inner(block, ctx, indent, expected_tail);

    ctx.var_types = saved_vars;
    ctx.local_closures = saved_closures;
    ctx.input_buf_bindings = saved_in_bufs;
    ctx.output_buf_bindings = saved_out_bufs;
    ctx.deref_out_bindings = saved_deref_outs;
    ctx.shadowed_planar_args = saved_shadowed_args;
    ctx.key_planar_active = saved_key_active;
    ctx.binding_epochs = saved_epochs;
    res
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
                if let Some(line) = lower_local(local, ctx, indent)? {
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
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<Option<String>, LowerError> {
    let pad = "    ".repeat(indent);
    let Some(init) = &local.init else {
        return Err(LowerError::UnsupportedConstruct(
            "uninitialized `let`".into(),
        ));
    };

    // Record simple 1-arg local closures like `let coefficient = |ms: f32| { ... };`
    // and inline-expand calls to them!
    if let Pat::Ident(PatIdent { ident, .. }) = &local.pat
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &*init.expr
        && inputs.len() == 1
    {
        let pname = match &inputs[0] {
            Pat::Ident(pi) => pi.ident.to_string(),
            Pat::Type(pt) => match &*pt.pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param".into(),
                ));
            }
        };
        let cname = ident.to_string();
        reject_reserved_ident(&cname, ctx, "closure")?;
        reject_reserved_ident(&pname, ctx, "closure parameter")?;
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
                param_name: pname,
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
            let rhs_text = expr_ident_name(&init.expr);
            if matches!(rhs_text.as_deref(), Some("input" | "output"))
                && !rhs_text
                    .as_deref()
                    .is_some_and(|name| ctx.shadowed_planar_args.contains(name))
            {
                if elems.len() != 2 {
                    return Err(LowerError::UnsupportedConstruct(
                        "stereo slice destructuring must bind exactly 2 channels".into(),
                    ));
                }
                let is_input = rhs_text.as_deref() == Some("input");
                let targets = if is_input {
                    ["in_l", "in_r"]
                } else {
                    ["out_l", "out_r"]
                };
                for (pat, target) in elems.iter().zip(targets) {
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
                                "complex pattern in stereo slice destructuring".into(),
                            ));
                        }
                    }
                }
                return Ok(None);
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
                            ctx.bump_binding_epoch(&name);
                            ctx.output_buf_bindings.remove(&name);
                            ctx.input_buf_bindings.insert(name, target);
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
        if let Pat::Ident(PatIdent { ident, .. }) = &local.pat {
            let vname = ident.to_string();
            // Only elide `let frames = <buffer_len_min_chain>;` when the RHS genuinely computes
            // the input/output slice frame count — never silently drop arbitrary `let frames = ...`.
            if vname == "frames" && is_frames_len_init(&init.expr, ctx) {
                return Ok(None);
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
            let inferred = infer_expr_type(&init.expr, ctx);
            let rhs = lower_expr(&init.expr, ctx, inferred)?;
            // Invalidate any prior buffer/closure alias with the same name AFTER lowering the RHS.
            ctx.record_local_rebind(&vname);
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
            // Invalidate any prior buffer/closure alias with the same name AFTER lowering the RHS.
            ctx.record_local_rebind(&vname);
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
        Pat::Tuple(PatTuple { elems, .. }) if elems.len() == 2 || elems.len() == 3 => {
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
                (3, Some(ValueType::Tuple3(a, b, c))) => {
                    vec![ValueType::Elem(a), ValueType::Elem(b), ValueType::Elem(c)]
                }
                (n, _) => vec![ValueType::Elem(ElemType::F32); n],
            };
            let lid = ctx.alloc_loop_id();
            let tmp = format!("__tup_{lid}");
            let mut lines = String::new();
            writeln!(lines, "{pad}let {tmp} = {rhs}").unwrap();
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
                && let Some(buf) = map_output_buf(arr, ctx)
            {
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let val = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(Some(format!("{pad}{buf}.write_at({idx}, {val})\n")));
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
                // Fixed-size array copy: `dst_arr.copy_from_slice(&src_arr[..N])` or `dst_arr.copy_from_slice(&src_arr)`
                if let Some(ValueType::Array(dst_elem, dst_len)) =
                    infer_expr_type(&mc.receiver, ctx)
                {
                    let src_inner = match &mc.args[0] {
                        Expr::Reference(r) => &*r.expr,
                        other => other,
                    };
                    if let Some((src_base, src_len)) =
                        extract_fixed_array_prefix(src_inner, dst_elem, ctx)
                        && src_len == dst_len
                    {
                        let dst_s = lower_expr(&mc.receiver, ctx, None)?;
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

    // Pattern 1: `for (id, value) in arr.into_iter().enumerate() { ... }`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(id_pat), Pat::Ident(val_pat)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_into) = &*mc_enum.receiver
        && mc_into.method == "into_iter"
        && let Some(ValueType::Array(elem_ty, arr_len)) = infer_expr_type(&mc_into.receiver, ctx)
    {
        let arr_expr = lower_expr(&mc_into.receiver, ctx, None)?;
        let id_name = id_pat.ident.to_string();
        let val_name = val_pat.ident.to_string();
        reject_reserved_ident(&id_name, ctx, "enumerate index")?;
        reject_reserved_ident(&val_name, ctx, "enumerate value")?;
        let lid = ctx.alloc_loop_id();
        let saved_vars = ctx.var_types.clone();
        let saved_closures = ctx.local_closures.clone();
        let saved_in_bufs = ctx.input_buf_bindings.clone();
        let saved_out_bufs = ctx.output_buf_bindings.clone();
        let saved_shadowed_args = ctx.shadowed_planar_args.clone();
        let saved_key_active = ctx.key_planar_active;
        let saved_epochs = ctx.binding_epochs.clone();
        ctx.record_local_rebind(&id_name);
        ctx.record_local_rebind(&val_name);
        ctx.var_types
            .insert(id_name.clone(), ValueType::Elem(ElemType::U64));
        ctx.var_types
            .insert(val_name.clone(), ValueType::Elem(elem_ty));
        let saved_writeback = ctx.loop_writeback.take();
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
            && let Some(ValueType::Array(ElemType::Helper(hidx), n)) = infer_expr_type(inner, ctx)
        {
            reject_reserved_ident(&loop_var, ctx, "helper loop variable")?;
            let arr = lower_expr(inner, ctx, None)?;
            let hname = ctx.helpers[hidx].name.clone();
            let lid = ctx.alloc_loop_id();
            let saved_vars = ctx.var_types.clone();
            let saved_closures = ctx.local_closures.clone();
            let saved_in_bufs = ctx.input_buf_bindings.clone();
            let saved_out_bufs = ctx.output_buf_bindings.clone();
            let saved_deref_outs = ctx.deref_out_bindings.clone();
            let saved_shadowed = ctx.shadowed_planar_args.clone();
            let saved_key_active = ctx.key_planar_active;
            let saved_epochs = ctx.binding_epochs.clone();
            let saved_writeback = ctx
                .loop_writeback
                .replace((format!("{arr}[__cur_{lid}]"), loop_var.clone()));

            ctx.record_local_rebind(&loop_var);
            ctx.var_types
                .insert(loop_var.clone(), ValueType::Elem(ElemType::Helper(hidx)));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);

            ctx.loop_writeback = saved_writeback;
            ctx.var_types = saved_vars;
            ctx.local_closures = saved_closures;
            ctx.input_buf_bindings = saved_in_bufs;
            ctx.output_buf_bindings = saved_out_bufs;
            ctx.deref_out_bindings = saved_deref_outs;
            ctx.shadowed_planar_args = saved_shadowed;
            ctx.key_planar_active = saved_key_active;
            ctx.binding_epochs = saved_epochs;
            let inner_body = inner_res?;
            return Ok(format!(
                "{pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {n}u64 {{\n\
                 {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {pad}    let {loop_var}: {hname} = {arr}[__cur_{lid}]\n\
                 {inner_body}\
                 {pad}    {arr}[__cur_{lid}] = {loop_var}\n\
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

    // Pattern 5: `for var in [c0, c1, ...] { ... }` over a constant integer array literal
    if let Pat::Ident(PatIdent { ident, .. }) = &*fl.pat
        && let Expr::Array(arr) = &*fl.expr
        && !arr.elems.is_empty()
    {
        let mut consts = Vec::with_capacity(arr.elems.len());
        let mut all_const = true;
        for el in &arr.elems {
            if let Some(v) = eval_const_usize(el, &ctx.int_consts) {
                consts.push(v);
            } else {
                all_const = false;
                break;
            }
        }
        if all_const {
            let var = ident.to_string();
            reject_reserved_ident(&var, ctx, "loop variable")?;
            let lid = ctx.alloc_loop_id();
            let saved_vars = ctx.var_types.clone();
            let saved_closures = ctx.local_closures.clone();
            let saved_in_bufs = ctx.input_buf_bindings.clone();
            let saved_out_bufs = ctx.output_buf_bindings.clone();
            let saved_deref_outs = ctx.deref_out_bindings.clone();
            let saved_shadowed = ctx.shadowed_planar_args.clone();
            let saved_key_active = ctx.key_planar_active;
            let saved_epochs = ctx.binding_epochs.clone();
            ctx.record_local_rebind(&var);
            ctx.var_types
                .insert(var.clone(), ValueType::Elem(ElemType::U64));
            let saved_writeback = ctx.loop_writeback.take();
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.var_types = saved_vars;
            ctx.local_closures = saved_closures;
            ctx.input_buf_bindings = saved_in_bufs;
            ctx.output_buf_bindings = saved_out_bufs;
            ctx.deref_out_bindings = saved_deref_outs;
            ctx.shadowed_planar_args = saved_shadowed;
            ctx.key_planar_active = saved_key_active;
            ctx.binding_epochs = saved_epochs;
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

    // Handle `if let Some(ref mut cv) = cv_out { ... }` inside `process_planar` for CV output port.
    if let Expr::Let(ExprLet { pat, expr, .. }) = &*if_expr.cond {
        if ctx.current_fn_is_process_planar
            && ctx.has_cv_output
            && expr_ident_name(expr).as_deref() == Some("cv_out")
            && !ctx.shadowed_planar_args.contains("cv_out")
            && let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &**pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Pat::Ident(cv_pat) = &elems[0]
        {
            let cv_name = cv_pat.ident.to_string();
            reject_reserved_ident(&cv_name, ctx, "cv output binding")?;
            let saved_vars = ctx.var_types.clone();
            let saved_closures = ctx.local_closures.clone();
            let saved_in_bufs = ctx.input_buf_bindings.clone();
            let saved_out_bufs = ctx.output_buf_bindings.clone();
            let saved_deref_outs = ctx.deref_out_bindings.clone();
            let saved_shadowed = ctx.shadowed_planar_args.clone();
            let saved_key_active = ctx.key_planar_active;
            let saved_epochs = ctx.binding_epochs.clone();

            ctx.record_local_rebind(&cv_name);
            ctx.var_types.remove(&cv_name);
            ctx.output_buf_bindings.insert(cv_name, "cv_out");
            let then_res = lower_block(&if_expr.then_branch, ctx, indent + 1, expected);

            ctx.var_types = saved_vars;
            ctx.local_closures = saved_closures;
            ctx.input_buf_bindings = saved_in_bufs;
            ctx.output_buf_bindings = saved_out_bufs;
            ctx.deref_out_bindings = saved_deref_outs;
            ctx.shadowed_planar_args = saved_shadowed;
            ctx.key_planar_active = saved_key_active;
            ctx.binding_epochs = saved_epochs;
            let then_body = then_res?;
            let mut s = format!("if !cv_out.is_null() {{\n{then_body}{pad}}}");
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
        let pat_cond = match_pat_condition(&arm.pat, &scr, scr_ty, ctx)?;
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

        match &*arm.body {
            Expr::Block(ExprBlock { block, .. }) => {
                s.push_str(&lower_block(block, ctx, indent + 1, expected)?);
            }
            other => {
                if let Some(stmt_code) = lower_stmt_expr(other, ctx, indent + 1, expected)? {
                    s.push_str(&stmt_code);
                } else {
                    let e = lower_expr(other, ctx, expected)?;
                    writeln!(s, "{pad}    {e}").unwrap();
                }
            }
        }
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
                "self" => Ok("s".to_string()),
                "None" => Ok("(0.0f32 / 0.0f32)".to_string()),
                "std::f32::consts::FRAC_1_SQRT_2" | "FRAC_1_SQRT_2" => Ok("FRAC_1_SQRT_2".into()),
                "std::f32::consts::TAU" | "TAU" => Ok("TAU_F32".into()),
                "std::f32::consts::PI" => Ok("PI_F32".into()),
                "std::f64::consts::PI" => Ok("PI_F64".into()),
                "std::f64::consts::TAU" => Ok("TAU_F64".into()),
                "std::f64::consts::SQRT_2" | "SQRT_2" => Ok("SQRT_2_F64".into()),
                "PI" => {
                    if ctx.pi_is_f64 || exp_scalar == Some(ElemType::F64) {
                        Ok("PI_F64".into())
                    } else {
                        Ok("PI_F32".into())
                    }
                }
                _ => Ok(segs.last().cloned().unwrap_or(joined)),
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
                Some(ValueType::ArrayTuple2(a, b, _)) => Some(ValueType::Tuple2(a, b)),
                _ => Some(ValueType::Elem(ElemType::F32)),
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
                    _ => None,
                };
                items.push(lower_expr(el, ctx, exp_i)?);
            }
            Ok(format!("({})", items.join(", ")))
        }
        Expr::Index(ExprIndex {
            expr: base, index, ..
        }) => {
            if ctx.current_fn_is_process_planar
                && let Some(buf) = map_input_buf(base, ctx)
            {
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!("{buf}.read_at({idx})"));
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

    // Check local inline closure expansion (e.g. `coefficient(1.0)`)
    if segs.len() == 1
        && let Some(cl) = ctx.local_closures.get(&segs[0]).cloned()
    {
        if ctx.in_closure_expansion {
            return Err(LowerError::UnsupportedConstruct(format!(
                "nested local closure expansion `{}` is not supported",
                segs[0]
            )));
        }
        if args.len() != 1 {
            return Err(LowerError::UnsupportedConstruct(
                "local closure call with wrong arity".into(),
            ));
        }
        let mut bound = HashSet::new();
        bound.insert(cl.param_name.clone());
        let mut free_idents = HashSet::new();
        collect_free_idents_expr(&cl.body, &bound, &mut free_idents);
        for ident in &free_idents {
            // If any captured identifier was rebound/shadowed between closure definition
            // and this call site (either by a buffer destructuring or a local `let`),
            // inline expansion in Blood could resolve to the wrong binding — decline cleanly!
            if ctx.binding_epochs.get(ident) != cl.captured_epochs.get(ident) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "closure `{}` captures `{ident}` which was shadowed before the call site",
                    segs[0]
                )));
            }
        }

        let arg_val = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
        let saved_vars = std::mem::replace(&mut ctx.var_types, cl.captured_vars);
        let saved_in_bufs = std::mem::replace(&mut ctx.input_buf_bindings, cl.captured_in_bufs);
        let saved_out_bufs = std::mem::replace(&mut ctx.output_buf_bindings, cl.captured_out_bufs);
        let saved_shadowed = std::mem::replace(
            &mut ctx.shadowed_planar_args,
            cl.captured_shadowed_planar_args,
        );
        let saved_key_active =
            std::mem::replace(&mut ctx.key_planar_active, cl.captured_key_planar_active);
        // Keep the LIVE emitted-scope `binding_epochs` active during body expansion and
        // restore it after the emitted `{ ... }` block closes.
        let saved_epochs = ctx.binding_epochs.clone();
        let saved_in_closure = std::mem::replace(&mut ctx.in_closure_expansion, true);
        ctx.input_buf_bindings.remove(&cl.param_name);
        ctx.output_buf_bindings.remove(&cl.param_name);
        ctx.var_types
            .insert(cl.param_name.clone(), ValueType::Elem(ElemType::F32));
        let body_res = lower_expr(&cl.body, ctx, expected);
        ctx.var_types = saved_vars;
        ctx.input_buf_bindings = saved_in_bufs;
        ctx.output_buf_bindings = saved_out_bufs;
        ctx.shadowed_planar_args = saved_shadowed;
        ctx.key_planar_active = saved_key_active;
        ctx.binding_epochs = saved_epochs;
        ctx.in_closure_expansion = saved_in_closure;
        let body_s = body_res?;
        return Ok(format!(
            "{{ let {}: f32 = {arg_val}\n {body_s} }}",
            cl.param_name
        ));
    }

    // Check top-level free functions in the same file (`defaults()`, `set_value(...)`, `quantize_code(...)`)
    if segs.len() == 1 && ctx.free_fn_names.contains(&segs[0]) {
        let fname = &segs[0];
        let mut_flags = ctx
            .free_fn_mut_params
            .get(fname)
            .cloned()
            .unwrap_or_default();
        let mut lowered = Vec::new();
        for (idx, a) in args.iter().enumerate() {
            let ty = infer_expr_type(a, ctx);
            let e = lower_expr(a, ctx, ty)?;
            if mut_flags.get(idx).copied().unwrap_or(false) {
                lowered.push(format!("mut {e}"));
            } else {
                lowered.push(e);
            }
        }
        return Ok(format!("fn_{fname}({})", lowered.join(", ")));
    }

    match segs.as_slice() {
        [single] if single == "Some" && args.len() == 1 => lower_expr(
            &args[0],
            ctx,
            expected.or(Some(ValueType::Elem(ElemType::F32))),
        ),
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
                    | "fast_sin_unit"
                    | "flush_denormal"
            ) =>
        {
            let a = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            Ok(format!("{last}({a})"))
        }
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
            let mut lowered = Vec::new();
            for a in args {
                let ty = infer_expr_type(a, ctx).or(Some(ValueType::Elem(ElemType::F32)));
                lowered.push(lower_expr(a, ctx, ty)?);
            }
            Ok(format!("dsp_{method}({})", lowered.join(", ")))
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

    // `self.target.get(id as usize).copied()` -> `if (id).to_u64() < N { s.target[(id).to_u64()] } else { 0.0f32 / 0.0f32 }`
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

    // `sidechain.is_some()` / `bus_b.is_some()` inside `process_planar` -> `(!sc_l.is_null())`
    if ctx.current_fn_is_process_planar
        && ctx.has_sidechain_arg
        && method == "is_some"
        && mc.args.is_empty()
        && let Some(rname) = expr_ident_name(&mc.receiver)
        && matches!(rname.as_str(), "sidechain" | "bus_b")
        && !ctx.shadowed_planar_args.contains(&rname)
    {
        return Ok("(!sc_l.is_null())".to_string());
    }

    // `bus_b.is_none_or(|b| block_peak([&b[0][..frames], &b[1][..frames]]) <= thresh)`
    if ctx.current_fn_is_process_planar
        && ctx.has_sidechain_arg
        && method == "is_none_or"
        && mc.args.len() == 1
        && let Some(rname) = expr_ident_name(&mc.receiver)
        && matches!(rname.as_str(), "sidechain" | "bus_b")
        && !ctx.shadowed_planar_args.contains(&rname)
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
        let rhs = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
        let op_s = match op {
            BinOp::Le(_) => "<=",
            BinOp::Lt(_) => "<",
            BinOp::Ge(_) => ">=",
            BinOp::Gt(_) => ">",
            _ => unreachable!(),
        };
        return Ok(format!(
            "(sc_l.is_null() || (block_peak_buf(sc_l, sc_r, frames) {op_s} {rhs}))"
        ));
    }

    // `bus_b.map_or(default, |bus| bus[channel][frame])`
    if ctx.current_fn_is_process_planar
        && ctx.has_sidechain_arg
        && method == "map_or"
        && mc.args.len() == 2
        && let Some(rname) = expr_ident_name(&mc.receiver)
        && matches!(rname.as_str(), "sidechain" | "bus_b")
        && !ctx.shadowed_planar_args.contains(&rname)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
        && inputs.len() == 1
        && let Pat::Ident(PatIdent { ident: b_ident, .. }) = &inputs[0]
        && let Expr::Index(outer_idx) = &**body
        && let Expr::Index(inner_idx) = &*outer_idx.expr
        && expr_ident_name(&inner_idx.expr).as_deref() == Some(b_ident.to_string().as_str())
    {
        let def_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
        let ch_s = lower_expr(&inner_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let fr_s = lower_expr(&outer_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        return Ok(format!(
            "(if sc_l.is_null() {{ {def_s} }} else if ({ch_s}) == 0u64 {{ sc_l.read_at({fr_s}) }} else {{ sc_r.read_at({fr_s}) }})"
        ));
    }

    // `in_l.len().max(1)` inside `process_planar` -> `max_u64(frames, 1u64)`
    if ctx.current_fn_is_process_planar
        && method == "len"
        && map_input_buf(&mc.receiver, ctx).is_some()
    {
        return Ok("frames".to_string());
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
            (ElemType::Helper(hidx), mname)
                if ctx.helpers[hidx].method_mut_self.contains_key(mname) =>
            {
                let hname = ctx.helpers[hidx].name.clone();
                let is_mut = ctx.helpers[hidx].method_mut_self[mname];
                let ptypes = ctx.helpers[hidx]
                    .method_param_types
                    .get(mname)
                    .cloned()
                    .unwrap_or_default();
                let mut lets = String::new();
                let mut arg_list = Vec::with_capacity(mc.args.len() + 1);
                if is_mut {
                    arg_list.push(format!("mut {recv}"));
                } else {
                    arg_list.push(recv);
                }
                let lid = ctx.alloc_loop_id();
                for (idx, a) in mc.args.iter().enumerate() {
                    let ty_hint = ptypes.get(idx).copied().or_else(|| infer_expr_type(a, ctx));
                    let lowered = lower_expr(a, ctx, ty_hint)?;
                    if is_mut {
                        let tmp = format!("__ha_{lid}_{idx}");
                        writeln!(lets, "let {tmp} = {lowered}").unwrap();
                        arg_list.push(tmp);
                    } else {
                        arg_list.push(lowered);
                    }
                }
                if lets.is_empty() {
                    return Ok(format!("h_{hname}_{mname}({})", arg_list.join(", ")));
                }
                return Ok(format!(
                    "{{ {lets} h_{hname}_{mname}({}) }}",
                    arg_list.join(", ")
                ));
            }
            _ => {}
        }
    }

    // `self.helper(...)` calls (hoist read args to avoid aliasing `mut s`)
    if expr_ident_name(&mc.receiver).as_deref() == Some("self")
        && ctx.known_methods.contains(&method)
    {
        let is_mut = ctx.method_mut_self.get(&method).copied().unwrap_or(false);
        let mut lets = String::new();
        let mut arg_list = Vec::new();
        if is_mut {
            arg_list.push("mut s".to_string());
        } else {
            arg_list.push("s".to_string());
        }
        for (idx, a) in mc.args.iter().enumerate() {
            let lowered = lower_expr(a, ctx, None)?;
            if is_mut {
                let tmp = format!("__sa{idx}");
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
            _ => Ok(format!("std.f32.exp({recv})")),
        },
        "powf" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, recv_ty)?;
            match recv_scalar {
                Some(ElemType::F64) => Ok(format!("std.f64.pow({recv}, {a})")),
                _ => Ok(format!("std.f32.pow({recv}, {a})")),
            }
        }
        "log10" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.log10({recv})")),
            _ => Ok(format!("std.f32.log10({recv})")),
        },
        "tanh" => Ok(format!("std.f32.tanh({recv})")),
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
                | "SQRT_2" => return Some(ValueType::Elem(ElemType::F64)),
                "std::f32::consts::PI"
                | "std::f32::consts::TAU"
                | "std::f32::consts::FRAC_1_SQRT_2"
                | "FRAC_1_SQRT_2"
                | "TAU"
                | "SILENCE" => return Some(ValueType::Elem(ElemType::F32)),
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
            ctx.var_types
                .get(id)
                .copied()
                .or_else(|| ctx.const_types.get(id).copied())
        }
        Expr::Field(ExprField { base, member, .. }) => {
            if expr_ident_name(base).as_deref() == Some("self")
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
                    _ => {}
                }
            }
            None
        }
        Expr::Tuple(ExprTuple { elems, .. }) if elems.len() == 2 => {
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
            let elem = infer_expr_type(&arr.elems[0], ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            Some(ValueType::Array(elem, arr.elems.len()))
        }
        Expr::Repeat(ExprRepeat { expr: val, len, .. }) => {
            let n = eval_const_usize(len, &ctx.int_consts)?;
            let elem = infer_expr_type(val, ctx)
                .and_then(ValueType::scalar)
                .unwrap_or(ElemType::F32);
            Some(ValueType::Array(elem, n))
        }
        Expr::Match(m) => m
            .arms
            .first()
            .and_then(|arm| infer_expr_type(&arm.body, ctx)),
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
                "is_finite" | "contains" | "skip" | "settle" | "is_some" | "is_none_or" => {
                    Some(ValueType::Elem(ElemType::Bool))
                }
                "len" => Some(ValueType::Elem(ElemType::U64)),
                "read" | "read_int" | "copied" | "max_delay" | "level" | "map_or" | "process" => {
                    Some(ValueType::Elem(ElemType::F32))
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
            Some(ValueType::ArrayTuple2(a, b, _)) => Some(ValueType::Tuple2(a, b)),
            _ => Some(ValueType::Elem(ElemType::F32)),
        },
        Expr::Call(ExprCall { func, .. }) => {
            if let Expr::Path(ExprPath { path, .. }) = &**func {
                let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
                if segs.as_slice() == ["f64", "from"] {
                    return Some(ValueType::Elem(ElemType::F64));
                }
                if segs.as_slice() == ["f32", "from"] {
                    return Some(ValueType::Elem(ElemType::F32));
                }
                if segs.as_slice() == ["u8", "from"] {
                    return Some(ValueType::Elem(ElemType::U8));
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
                            | "fast_sin_unit"
                            | "flush_denormal"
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
        Expr::If(if_expr) => if_expr.then_branch.stmts.last().and_then(|st| match st {
            Stmt::Expr(e, None) => infer_expr_type(e, ctx),
            _ => None,
        }),
        _ => None,
    }
}

fn emit_abi_exports(
    config: &LowerConfig<'_>,
    struct_name: &str,
    has_audio_input: bool,
    has_sidechain_arg: bool,
    has_cv_output: bool,
    uses_ring: bool,
    out: &mut String,
) {
    let in_ports = config.spec.inputs.len();
    let in_chans = in_ports * 2;
    let out_chans = if has_cv_output { 3 } else { 2 };
    let total_chans = in_chans + out_chans;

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
        if has_audio_input {
            lines.push_str("let in_l: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base)\n");
            lines.push_str(
                "        let in_r: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + mf * 4u64)\n",
            );
            args.push("in_l".to_string());
            args.push("in_r".to_string());
        }
        if has_sidechain_arg {
            lines.push_str("        let sc_l: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + 2u64 * mf * 4u64)\n");
            lines.push_str("        let sc_r: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + 3u64 * mf * 4u64)\n");
            args.push("sc_l".to_string());
            args.push("sc_r".to_string());
        }
        args.push("out_l".to_string());
        args.push("out_r".to_string());
        if has_cv_output {
            lines.push_str(&format!(
                "        let cv_out: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + ({in_chans}u64 + 2u64) * mf * 4u64)\n"
            ));
            args.push("cv_out".to_string());
        }
        args.push("n".to_string());
        lines.push_str(&format!("        dsp_process_planar({})", args.join(", ")));
        lines
    };

    let meter_body = if let Some(mm) = config.meter_method {
        format!(
            "    if handle.is_null() || band.to_u64() != 0u64 {{ return 0.0f32 / 0.0f32 }}\n\
                 provide {{ std.Unsafe }} {{\n\
                     let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                     dsp_{mm}(inst_ptr.read().dsp)\n\
                 }}"
        )
    } else {
        "    let _ = handle\n    let _ = band\n    0.0f32 / 0.0f32".to_string()
    };

    let test_call = {
        let mut args = vec!["mut dsp".to_string()];
        if has_audio_input {
            args.push("in_l".to_string());
            args.push("in_r".to_string());
        }
        if has_sidechain_arg {
            args.push("in_l".to_string());
            args.push("in_r".to_string());
        }
        args.push("out_l".to_string());
        args.push("out_r".to_string());
        if has_cv_output {
            args.push("cv_out".to_string());
        }
        args.push("128u64".to_string());
        format!("dsp_process_planar({})", args.join(", "))
    };
    let input_ptr_body = if in_ports == 0 {
        "    let _ = handle\n    let _ = port\n    let _ = channel\n    std.ffi.MutPtr.null<f32>()"
            .to_string()
    } else {
        format!(
            "    let p: u64 = port.to_u64()\n\
             let ch: u64 = channel.to_u64()\n\
             if handle.is_null() || p >= {in_ports}u64 || ch >= 2u64 {{\n\
                 return std.ffi.MutPtr.null<f32>()\n\
             }}\n\
             provide {{ std.Unsafe }} {{\n\
                 let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                 let mf: u64 = inst_ptr.read().max_frames\n\
                 let slot: u64 = p * 2u64 + ch\n\
                 std.ffi.MutPtr.from_raw<f32>(handle.raw() + header_bytes() + slot * mf * 4u64)\n\
             }}"
        )
    };
    let output_ptr_body = if has_cv_output {
        format!(
            "    let p: u64 = port.to_u64()\n\
             let ch: u64 = channel.to_u64()\n\
             if handle.is_null() {{\n\
                 return std.ffi.Ptr.null<f32>()\n\
             }}\n\
             let slot: u64 = if p == 0u64 && ch < 2u64 {{\n\
                 {in_chans}u64 + ch\n\
             }} else if p == 1u64 && ch == 0u64 {{\n\
                 {in_chans}u64 + 2u64\n\
             }} else {{\n\
                 return std.ffi.Ptr.null<f32>()\n\
             }}\n\
             provide {{ std.Unsafe }} {{\n\
                 let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                 let mf: u64 = inst_ptr.read().max_frames\n\
                 std.ffi.Ptr.from_raw<f32>(handle.raw() + header_bytes() + slot * mf * 4u64)\n\
             }}"
        )
    } else {
        format!(
            "    let ch: u64 = channel.to_u64()\n\
             if handle.is_null() || port.to_u64() != 0u64 || ch >= 2u64 {{\n\
                 return std.ffi.Ptr.null<f32>()\n\
             }}\n\
             provide {{ std.Unsafe }} {{\n\
                 let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())\n\
                 let mf: u64 = inst_ptr.read().max_frames\n\
                 let slot: u64 = {in_chans}u64 + ch\n\
                 std.ffi.Ptr.from_raw<f32>(handle.raw() + header_bytes() + slot * mf * 4u64)\n\
             }}"
        )
    };
    let budget_extra_params = if has_cv_output {
        ",\n    cv_out: std.ffi.MutPtr<f32>"
    } else {
        ""
    };
    let budget_unused = if !has_audio_input {
        "    let _ = in_l\n    let _ = in_r\n"
    } else {
        ""
    };
    let budget_cv_setup = if has_cv_output {
        "        let cv_out: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 512u64 * 4u64)\n"
    } else {
        ""
    };
    let budget_cv_zero = if has_cv_output {
        "            cv_out.write_at(i, 0.0f32)\n"
    } else {
        ""
    };
    let budget_cv_call_arg = if has_cv_output { ", cv_out" } else { "" };
    let budget_cv_assert = if has_cv_output {
        "        assert is_finite_f32(cv_out.read_at(64u64))\n"
    } else {
        ""
    };
    let budget_arena_planes: u64 = if has_cv_output { 5 } else { 4 };
    let test_ctor_args = std::iter::once("48000.0f32".to_string())
        .chain(config.ctor_args.iter().map(|b| b.default_blood.clone()))
        .collect::<Vec<_>>()
        .join(", ");

    let tail_init_expr = match config.tail {
        LowerTailSpec::Zero => "0u32".to_string(),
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
        let out_l: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + {in_chans}u64 * mf * 4u64)
        let out_r: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + ({in_chans}u64 + 1u64) * mf * 4u64)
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
pub fn manifold_node_latency(_handle: std.ffi.MutPtr<u8>) -> u32 {{ 0u32 }}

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
    mut dsp: {struct_name},
    in_l: std.ffi.Ptr<f32>,
    in_r: std.ffi.Ptr<f32>,
    out_l: std.ffi.MutPtr<f32>,
    out_r: std.ffi.MutPtr<f32>{budget_extra_params}
) needs {{ std.Unsafe }} {{
{budget_unused}    {test_call}
}}

test "auto-lowered {struct_name} enforces @budget(max_heap_allocs: 0, max_buffer_copies: 0)" {{
    let arena = std.arena.SlabArena.new()
    let base: u64 = arena.alloc_bytes(128u64 * {budget_arena_planes}u64 * 4u64, 16u64)
    assert base != 0u64
    provide {{ RtMem, std.Unsafe }} {{
        let in_l_m: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base)
        let in_r_m: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 128u64 * 4u64)
        let out_l: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 256u64 * 4u64)
        let out_r: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 384u64 * 4u64)
{budget_cv_setup}        let i: u64 = 0u64
        while i < 128u64 {{
            in_l_m.write_at(i, std.f32.sin(i.to_f32() * 0.1f32) * 0.6f32)
            in_r_m.write_at(i, std.f32.cos(i.to_f32() * 0.1f32) * 0.6f32)
            out_l.write_at(i, 0.0f32)
            out_r.write_at(i, 0.0f32)
{budget_cv_zero}            i += 1u64
        }}
        let dsp: {struct_name} = dsp_new({test_ctor_args})
        let in_l: std.ffi.Ptr<f32> = std.ffi.Ptr.as_const<f32>(in_l_m)
        let in_r: std.ffi.Ptr<f32> = std.ffi.Ptr.as_const<f32>(in_r_m)
        zero_alloc_budget_check(mut dsp, in_l, in_r, out_l, out_r{budget_cv_call_arg})
        assert is_finite_f32(out_l.read_at(64u64))
        assert is_finite_f32(out_r.read_at(64u64))
{budget_cv_assert}        dsp_drop(mut dsp)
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

fn map_output_buf(expr: &Expr, ctx: &EmitCtx) -> Option<&'static str> {
    if let Some(name) = expr_ident_name(expr) {
        return ctx.output_buf_bindings.get(&name).copied();
    }
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = expr
        && let Some(id) = expr_ident_name(base)
        && id == "output"
        && !ctx.shadowed_planar_args.contains(&id)
        && let Expr::Lit(ExprLit {
            lit: Lit::Int(li), ..
        }) = &**index
    {
        return match li.base10_digits() {
            "0" => Some("out_l"),
            "1" => Some("out_r"),
            _ => None,
        };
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

fn map_full_output_buf_or_slice(expr: &Expr, ctx: &EmitCtx) -> Option<&'static str> {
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

fn map_input_buf(expr: &Expr, ctx: &EmitCtx) -> Option<&'static str> {
    if let Some(id) = expr_ident_name(expr) {
        return ctx.input_buf_bindings.get(&id).copied();
    }
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = expr
        && let Some(id) = expr_ident_name(base)
        && !ctx.shadowed_planar_args.contains(&id)
        && let Expr::Lit(ExprLit {
            lit: Lit::Int(li), ..
        }) = &**index
    {
        return match (id.as_str(), li.base10_digits()) {
            ("input", "0") => Some("in_l"),
            ("input", "1") => Some("in_r"),
            ("key", "0") if ctx.key_planar_active => Some("key_l"),
            ("key", "1") if ctx.key_planar_active => Some("key_r"),
            _ => None,
        };
    }
    None
}

fn map_full_input_buf_or_slice(expr: &Expr, ctx: &EmitCtx) -> Option<&'static str> {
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
            if ctx.has_cv_output
                && mc.method == "map_or"
                && mc.args.len() == 2
                && let Expr::MethodCall(mc_as_ref) = &*mc.receiver
                && mc_as_ref.method == "as_ref"
                && mc_as_ref.args.is_empty()
                && expr_ident_name(&mc_as_ref.receiver).as_deref() == Some("cv_out")
                && !ctx.shadowed_planar_args.contains("cv_out")
                && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
                && inputs.len() == 1
                && let Pat::Ident(cv_pat) = &inputs[0]
                && let Expr::MethodCall(mc_len) = &**body
                && mc_len.method == "len"
                && mc_len.args.is_empty()
                && expr_ident_name(&mc_len.receiver).as_deref()
                    == Some(cv_pat.ident.to_string().as_str()) =>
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
