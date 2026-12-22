//! Deterministic Rust-DSP → Blood AST lowerer (`syn 2.0`).
//!
//! Translates flat-struct real-time Rust DSP modules (such as `mid_side.rs` or
//! `noise_gate.rs` from `manifold-pack-fx`) into complete, freestanding Blood
//! `manifold-node-v1` packages (`package.blood`, `c/rt_mem.c`, `src/lib.blood`)
//! that compile unchanged to Wasm (`wasm32-unknown-unknown`) and native
//! `cdylib`/`staticlib`, with `@overflow(wrap)` and `@budget(max_heap_allocs: 0)`
//! verification baked in.
//!
//! Nodes that rely on constructs outside the lowered subset (such as custom
//! structs like `Ring` / `SleepGate`, heap `Vec`s, or `unsafe`) are
//! deterministically rejected with an explicit [`LowerError`] so the promotion
//! pipeline keeps them on Rust cleanly.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::path::Path;

use manifold_node::custom_node::CustomNodeSpec;
use serde_json::json;
use syn::{
    BinOp, Block, Expr, ExprAssign, ExprBinary, ExprBlock, ExprCall, ExprCast, ExprField,
    ExprForLoop, ExprIf, ExprIndex, ExprLit, ExprMatch, ExprMethodCall, ExprParen, ExprPath,
    ExprRange, ExprReturn, ExprStruct, ExprUnary, Field, Fields, FnArg, ImplItem, ImplItemFn, Item,
    ItemConst, ItemImpl, ItemStruct, Lit, Local, Member, Pat, PatIdent, PatLit, PatOr, PatSlice,
    PatWild, ReturnType, Stmt, Type, UnOp,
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
    /// JSON config key to read (if present), or `None` to pass default directly.
    pub config_key: Option<String>,
    /// Default value expression in Blood (e.g. `0u32`, `1.0f32`).
    pub default_blood: String,
    /// Blood target type (`u32`, `f32`, `f64`, `u64`, `bool`).
    pub blood_type: String,
    /// Clamp range for numeric config reads `(min, max)`.
    pub clamp_range: Option<(f32, f32)>,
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScalarType {
    F32,
    F64,
    U32,
    I32,
    U64,
    Bool,
}

impl ScalarType {
    fn from_syn(ty: &Type) -> Option<Self> {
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
            "u32" => Some(Self::U32),
            "i32" => Some(Self::I32),
            "usize" | "u64" => Some(Self::U64),
            "bool" => Some(Self::Bool),
            _ => None,
        }
    }

    fn blood_name(self) -> &'static str {
        match self {
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::U32 => "u32",
            Self::I32 => "i32",
            Self::U64 => "u64",
            Self::Bool => "bool",
        }
    }
}

/// Deterministically lower a Rust DSP source file into a freestanding Blood `manifold-node-v1` package.
pub fn lower_rust_dsp_to_blood(
    rust_source: &str,
    config: &LowerConfig<'_>,
) -> Result<LoweredBloodPackage, LowerError> {
    let file = syn::parse_file(rust_source).map_err(|e| LowerError::ParseFailed(e.to_string()))?;

    // 1. Locate primary DSP struct and top-level constants.
    let mut consts: Vec<&ItemConst> = Vec::new();
    let mut target_struct: Option<&ItemStruct> = None;
    for item in &file.items {
        match item {
            Item::Const(c) => consts.push(c),
            Item::Struct(s)
                if matches!(s.vis, syn::Visibility::Public(_))
                    && config.struct_name.is_none_or(|wanted| s.ident == wanted)
                    && target_struct.is_none() =>
            {
                target_struct = Some(s);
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

    let Fields::Named(named_fields) = &item_struct.fields else {
        return Err(LowerError::UnsupportedConstruct(format!(
            "tuple/unit struct `{struct_name}`"
        )));
    };

    let mut fields: Vec<(String, ScalarType)> = Vec::new();
    let mut field_types: HashMap<String, ScalarType> = HashMap::new();
    for Field { ident, ty, .. } in &named_fields.named {
        let name = ident
            .as_ref()
            .ok_or_else(|| LowerError::UnsupportedConstruct("unnamed field".into()))?
            .to_string();
        let Some(st) = ScalarType::from_syn(ty) else {
            return Err(LowerError::UnsupportedFieldType {
                struct_name,
                field: name,
                ty: type_summary(ty),
            });
        };
        field_types.insert(name.clone(), st);
        fields.push((name, st));
    }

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

    for req in [
        "new",
        "set_parameter",
        "target_parameter",
        "reset",
        "process_planar",
    ] {
        if !methods.contains_key(req) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`impl {struct_name}` missing required method `{req}`"
            )));
        }
    }

    // Inspect process_planar signature to see whether it takes a sidechain parameter.
    let process_planar_fn = methods["process_planar"];
    let has_sidechain_arg = process_planar_fn.sig.inputs.len() == 4; // (&mut self, input, sidechain, output)

    // Determine helper methods vs core methods.
    let mut ctx = EmitCtx {
        struct_name: struct_name.clone(),
        field_types,
        method_mut_self: HashMap::new(),
        known_methods: methods.keys().cloned().collect(),
        var_types: HashMap::new(),
        current_fn_is_process_planar: false,
        has_sidechain_arg,
    };
    for (name, f) in &methods {
        let is_mut = f
            .sig
            .inputs
            .first()
            .is_some_and(|arg| matches!(arg, FnArg::Receiver(r) if r.mutability.is_some()));
        ctx.method_mut_self.insert(name.clone(), is_mut);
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

    // Manifest JSON string (minified and escaped).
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

    for c in &consts {
        let name = c.ident.to_string();
        if let Some(st) = ScalarType::from_syn(&c.ty) {
            let expr_s = lower_expr(&c.expr, &mut ctx, Some(st))?;
            writeln!(out, "const {name}: {} = {expr_s}", st.blood_name()).unwrap();
        }
    }

    // Math / utility helpers matching Rust DSP methods cleanly.
    out.push_str(BLOOD_RUNTIME_HELPERS);

    // Emit `@repr(C) @derive(Copy) struct <StructName>`.
    writeln!(out, "@repr(C) @derive(Copy)").unwrap();
    writeln!(out, "pub struct {struct_name} {{").unwrap();
    for (fname, fty) in &fields {
        writeln!(out, "    {fname}: {},", fty.blood_name()).unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    // Emit `Instance` header storing DSP state + max_frames right before planar audio buffers.
    writeln!(out, "@repr(C) @derive(Copy)").unwrap();
    writeln!(out, "pub struct Instance {{").unwrap();
    writeln!(out, "    dsp: {struct_name},").unwrap();
    writeln!(out, "    max_frames: u64,").unwrap();
    writeln!(out, "}}\n").unwrap();

    // Emit lowered methods in declaration order.
    for name in &method_order {
        let func = methods[name];
        if name == "process_planar" {
            emit_process_planar(func, &mut ctx, &mut out)?;
        } else {
            emit_method(name, func, &mut ctx, &mut out)?;
        }
    }

    // Emit manifold-node-v1 FFI wrapper + @budget test.
    emit_abi_exports(config, &struct_name, has_sidechain_arg, &mut out);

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

struct EmitCtx {
    struct_name: String,
    field_types: HashMap<String, ScalarType>,
    method_mut_self: HashMap<String, bool>,
    known_methods: HashSet<String>,
    var_types: HashMap<String, ScalarType>,
    current_fn_is_process_planar: bool,
    has_sidechain_arg: bool,
}

fn emit_method(
    name: &str,
    func: &ImplItemFn,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.var_types.clear();
    ctx.current_fn_is_process_planar = false;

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
                if let Some(st) = ScalarType::from_syn(&pt.ty) {
                    ctx.var_types.insert(pname.clone(), st);
                    params.push(format!("{pname}: {}", st.blood_name()));
                } else if is_f32_pair(&pt.ty) {
                    // `[f32; 2]` -> pass as `(in0: f32, in1: f32)` via two f32 args or tuple `(f32, f32)`!
                    params.push(format!("{pname}: (f32, f32)"));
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
            } else if let Some(st) = ScalarType::from_syn(ty) {
                (format!(" -> {}", st.blood_name()), Some(st))
            } else if is_option_f32(ty) {
                // `target_parameter -> Option<f32>` lowers to `f32` with NaN sentinel!
                (" -> f32".to_string(), Some(ScalarType::F32))
            } else if is_f32_pair(ty) {
                (" -> (f32, f32)".to_string(), None)
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "unsupported return type `{}` in `{name}`",
                    type_summary(ty)
                )));
            }
        }
    };

    if name == "process_sample" {
        writeln!(out, "@inline @overflow(wrap)").unwrap();
    }
    writeln!(out, "fn dsp_{name}({}){ret_clause} {{", params.join(", ")).unwrap();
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
    ctx.var_types.clear();
    ctx.current_fn_is_process_planar = true;
    ctx.var_types.insert("frames".into(), ScalarType::U64);

    let sig = if ctx.has_sidechain_arg {
        format!(
            "fn dsp_process_planar(mut s: {}, in_l: std.ffi.Ptr<f32>, in_r: std.ffi.Ptr<f32>, sc_l: std.ffi.Ptr<f32>, sc_r: std.ffi.Ptr<f32>, out_l: std.ffi.MutPtr<f32>, out_r: std.ffi.MutPtr<f32>, frames: u64) needs {{ std.Unsafe }} {{",
            ctx.struct_name
        )
    } else {
        format!(
            "fn dsp_process_planar(mut s: {}, in_l: std.ffi.Ptr<f32>, in_r: std.ffi.Ptr<f32>, out_l: std.ffi.MutPtr<f32>, out_r: std.ffi.MutPtr<f32>, frames: u64) needs {{ std.Unsafe }} {{",
            ctx.struct_name
        )
    };

    writeln!(out, "@overflow(wrap)").unwrap();
    writeln!(out, "{sig}").unwrap();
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
    expected_tail: Option<ScalarType>,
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
            Stmt::Item(_) | Stmt::Macro(_) => {
                return Err(LowerError::UnsupportedConstruct(
                    "nested item or macro inside function body".into(),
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

    // Skip planar slice destructuring boilerplate in `process_planar`:
    // `let [left, right] = output;`, `let [in_l, in_r] = input;`, `let frames = left.len().min(...)`,
    // `let key = if self.sidechain { sidechain.unwrap_or(input) } else { input };`
    if ctx.current_fn_is_process_planar {
        if let Pat::Slice(_) = &local.pat {
            let rhs_text = expr_ident_name(&init.expr);
            if matches!(rhs_text.as_deref(), Some("input" | "output")) {
                return Ok(None);
            }
        }
        if let Pat::Ident(PatIdent { ident, .. }) = &local.pat {
            let vname = ident.to_string();
            if vname == "frames" {
                return Ok(None);
            }
            if vname == "key" {
                // `let key = if self.sidechain { sidechain.unwrap_or(input) } else { input };`
                return Ok(Some(format!(
                    "{pad}let key_l: std.ffi.Ptr<f32> = if s.sidechain && !sc_l.is_null() {{ sc_l }} else {{ in_l }}\n\
                     {pad}let key_r: std.ffi.Ptr<f32> = if s.sidechain && !sc_r.is_null() {{ sc_r }} else {{ in_r }}\n"
                )));
            }
        }
    }

    match &local.pat {
        Pat::Ident(PatIdent { ident, .. }) => {
            let vname = ident.to_string();
            let inferred = infer_expr_type(&init.expr, ctx);
            let rhs = lower_expr(&init.expr, ctx, inferred)?;
            if let Some(st) = inferred {
                ctx.var_types.insert(vname.clone(), st);
                Ok(Some(format!(
                    "{pad}let {vname}: {} = {rhs}\n",
                    st.blood_name()
                )))
            } else {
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
            let Some(st) = ScalarType::from_syn(&pt.ty) else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "local `{vname}` has unsupported type `{}`",
                    type_summary(&pt.ty)
                )));
            };
            let rhs = lower_expr(&init.expr, ctx, Some(st))?;
            ctx.var_types.insert(vname.clone(), st);
            Ok(Some(format!(
                "{pad}let {vname}: {} = {rhs}\n",
                st.blood_name()
            )))
        }
        Pat::Slice(PatSlice { elems, .. }) if elems.len() == 2 => {
            // `let [a, b] = input;` -> tuple destructuring `let a: f32 = input.0; let b: f32 = input.1;`
            let names: Vec<String> = elems
                .iter()
                .map(|p| match p {
                    Pat::Ident(pi) => Ok(pi.ident.to_string()),
                    _ => Err(LowerError::UnsupportedConstruct(
                        "nested slice pattern".into(),
                    )),
                })
                .collect::<Result<_, _>>()?;
            let rhs = lower_expr(&init.expr, ctx, None)?;
            ctx.var_types.insert(names[0].clone(), ScalarType::F32);
            ctx.var_types.insert(names[1].clone(), ScalarType::F32);
            Ok(Some(format!(
                "{pad}let {}: f32 = ({rhs}).0\n{pad}let {}: f32 = ({rhs}).1\n",
                names[0], names[1]
            )))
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
    tail_ty: Option<ScalarType>,
) -> Result<Option<String>, LowerError> {
    let pad = "    ".repeat(indent);
    match expr {
        Expr::Assign(ExprAssign { left, right, .. }) => {
            // Handle `out_l[frame] = val;` / `left[frame] = val;` / `right[frame] = val;`
            if ctx.current_fn_is_process_planar
                && let Expr::Index(ExprIndex {
                    expr: arr, index, ..
                }) = &**left
                && let Some(buf) = map_output_buf(arr)
            {
                let idx = lower_expr(index, ctx, Some(ScalarType::U64))?;
                let val = lower_expr(right, ctx, Some(ScalarType::F32))?;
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
                | BinOp::DivAssign(_)),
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
                _ => unreachable!(),
            };
            Ok(Some(format!("{pad}{lhs} {op_s} {rhs}\n")))
        }
        Expr::ForLoop(ExprForLoop {
            pat,
            expr: iter,
            body,
            ..
        }) => {
            let Pat::Ident(PatIdent { ident, .. }) = &**pat else {
                return Err(LowerError::UnsupportedConstruct(
                    "complex `for` loop pattern".into(),
                ));
            };
            let var = ident.to_string();
            let Expr::Range(ExprRange {
                start: Some(start),
                end: Some(end),
                ..
            }) = &**iter
            else {
                return Err(LowerError::UnsupportedConstruct(
                    "non-range `for` loop".into(),
                ));
            };
            let start_s = lower_expr(start, ctx, Some(ScalarType::U64))?;
            let end_s = if ctx.current_fn_is_process_planar && expr_mentions_len(end) {
                "frames".to_string()
            } else {
                lower_expr(end, ctx, Some(ScalarType::U64))?
            };
            ctx.var_types.insert(var.clone(), ScalarType::U64);
            let inner = lower_block(body, ctx, indent + 1, None)?;
            Ok(Some(format!(
                "{pad}let {var}: u64 = {start_s}\n\
                 {pad}while {var} < {end_s} {{\n\
                 {inner}\
                 {pad}    {var} += 1u64\n\
                 {pad}}}\n"
            )))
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
        Expr::MethodCall(mc) => {
            // Handle `left[..frames].fill(0.0)` / `out_l[..frames].fill(0.0)`
            if ctx.current_fn_is_process_planar
                && mc.method == "fill"
                && let Some(buf) = map_output_buf_or_slice(&mc.receiver)
            {
                let v = lower_expr(&mc.args[0], ctx, Some(ScalarType::F32))?;
                return Ok(Some(format!("{pad}fill_buf({buf}, frames, {v})\n")));
            }
            Ok(None)
        }
        _ => Ok(None),
    }
}

fn lower_if(
    if_expr: &ExprIf,
    ctx: &mut EmitCtx,
    indent: usize,
    expected: Option<ScalarType>,
) -> Result<String, LowerError> {
    let pad = "    ".repeat(indent);
    let cond = lower_expr(&if_expr.cond, ctx, Some(ScalarType::Bool))?;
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
    expected: Option<ScalarType>,
) -> Result<String, LowerError> {
    // Lower `match id { 0 if cond => ..., 1 => ..., _ => ... }` into an `if / else if / else` chain!
    // That supports Rust match guards cleanly with zero Blood match-guard friction.
    let pad = "    ".repeat(indent);
    let scr_ty = infer_expr_type(&m.expr, ctx);
    let scr = lower_expr(&m.expr, ctx, scr_ty)?;
    let mut s = String::new();
    for (idx, arm) in m.arms.iter().enumerate() {
        let pat_cond = match_pat_condition(&arm.pat, &scr, scr_ty)?;
        let guard_cond = match &arm.guard {
            Some((_, g)) => Some(lower_expr(g, ctx, Some(ScalarType::Bool))?),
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
    scr_ty: Option<ScalarType>,
) -> Result<Option<String>, LowerError> {
    match pat {
        Pat::Wild(PatWild { .. }) => Ok(None),
        Pat::Lit(PatLit { lit, .. }) => {
            let l = lower_lit(lit, scr_ty)?;
            Ok(Some(format!("{scr} == {l}")))
        }
        Pat::Or(PatOr { cases, .. }) => {
            let mut parts = Vec::new();
            for c in cases {
                if let Some(cond) = match_pat_condition(c, scr, scr_ty)? {
                    parts.push(cond);
                }
            }
            Ok(Some(parts.join(" || ")))
        }
        _ => Err(LowerError::UnsupportedConstruct(
            "unsupported `match` pattern".into(),
        )),
    }
}

fn lower_expr(
    expr: &Expr,
    ctx: &mut EmitCtx,
    expected: Option<ScalarType>,
) -> Result<String, LowerError> {
    match expr {
        Expr::Lit(ExprLit { lit, .. }) => lower_lit(lit, expected),
        Expr::Path(ExprPath { path, .. }) => {
            let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
            let joined = segs.join("::");
            match joined.as_str() {
                "self" => Ok("s".to_string()),
                "None" => Ok("(0.0f32 / 0.0f32)".to_string()),
                "std::f32::consts::FRAC_1_SQRT_2" | "FRAC_1_SQRT_2" => Ok("FRAC_1_SQRT_2".into()),
                "std::f32::consts::TAU" | "TAU" => Ok("TAU_F32".into()),
                "std::f32::consts::PI" | "PI" => Ok("PI_F32".into()),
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
        Expr::Unary(ExprUnary {
            op, expr: inner, ..
        }) => match op {
            UnOp::Neg(_) => {
                // Handle negative numeric literals directly so `-40.0` becomes `-40.0f32`!
                if let Expr::Lit(ExprLit { lit, .. }) = &**inner {
                    let l = lower_lit(lit, expected)?;
                    return Ok(format!("-{l}"));
                }
                let e = lower_expr(inner, ctx, expected)?;
                match expected.or_else(|| infer_expr_type(inner, ctx)) {
                    Some(ScalarType::F32) => Ok(format!("(0.0f32 - ({e}))")),
                    Some(ScalarType::F64) => Ok(format!("(0.0 - ({e}))")),
                    _ => Ok(format!("(-({e}))")),
                }
            }
            UnOp::Not(_) => Ok(format!(
                "!({})",
                lower_expr(inner, ctx, Some(ScalarType::Bool))?
            )),
            _ => Err(LowerError::UnsupportedConstruct(
                "unsupported unary operator".into(),
            )),
        },
        Expr::Binary(ExprBinary {
            left, op, right, ..
        }) => {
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
                Some(ScalarType::Bool)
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
            let Some(dst) = ScalarType::from_syn(ty) else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "cast to unsupported type `{}`",
                    type_summary(ty)
                )));
            };
            let src_ty = infer_expr_type(inner, ctx);
            let e = lower_expr(inner, ctx, src_ty)?;
            if src_ty == Some(dst) {
                return Ok(e);
            }
            let conv = match dst {
                ScalarType::F32 => "to_f32",
                ScalarType::F64 => "to_f64",
                ScalarType::U32 => "to_u32",
                ScalarType::I32 => "to_i32",
                ScalarType::U64 => "to_u64",
                ScalarType::Bool => {
                    return Err(LowerError::UnsupportedConstruct("cast to bool".into()));
                }
            };
            Ok(format!("({e}).{conv}()"))
        }
        Expr::If(if_expr) => lower_if(if_expr, ctx, 1, expected),
        Expr::Match(m) => lower_match_stmt(m, ctx, 1, expected),
        Expr::Struct(ExprStruct { fields, .. }) => {
            let mut parts = Vec::new();
            for fv in fields {
                let Member::Named(id) = &fv.member else {
                    return Err(LowerError::UnsupportedConstruct(
                        "unnamed struct field init".into(),
                    ));
                };
                let fname = id.to_string();
                let fty = ctx.field_types.get(&fname).copied();
                let val = lower_expr(&fv.expr, ctx, fty)?;
                parts.push(format!("{fname}: {val}"));
            }
            Ok(format!("{} {{ {} }}", ctx.struct_name, parts.join(", ")))
        }
        Expr::Array(arr) if arr.elems.len() == 2 => {
            let a = lower_expr(&arr.elems[0], ctx, Some(ScalarType::F32))?;
            let b = lower_expr(&arr.elems[1], ctx, Some(ScalarType::F32))?;
            Ok(format!("({a}, {b})"))
        }
        Expr::Index(ExprIndex {
            expr: base, index, ..
        }) => {
            if ctx.current_fn_is_process_planar {
                // `input[0][frame]`, `input[1][frame]`, `key[0][frame]`, `key[1][frame]`, `in_l[frame]`, `in_r[frame]`
                if let Some(buf) = map_input_buf(base) {
                    let idx = lower_expr(index, ctx, Some(ScalarType::U64))?;
                    return Ok(format!("{buf}.read_at({idx})"));
                }
            }
            // Tuple indexing `out[0]` -> `out.0`
            if let Expr::Lit(ExprLit {
                lit: Lit::Int(li), ..
            }) = &**index
            {
                let b = lower_expr(base, ctx, None)?;
                return Ok(format!("{b}.{}", li.base10_digits()));
            }
            Err(LowerError::UnsupportedConstruct(
                "unsupported array indexing".into(),
            ))
        }
        Expr::Call(ExprCall { func, args, .. }) => lower_call(func, args, ctx, expected),
        Expr::MethodCall(mc) => lower_method_call(mc, ctx, expected),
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
    expected: Option<ScalarType>,
) -> Result<String, LowerError> {
    let Expr::Path(ExprPath { path, .. }) = func else {
        return Err(LowerError::UnsupportedConstruct(
            "indirect function call".into(),
        ));
    };
    let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
    match segs.as_slice() {
        [single] if single == "Some" && args.len() == 1 => {
            lower_expr(&args[0], ctx, expected.or(Some(ScalarType::F32)))
        }
        [single] if single == "block_peak" => Ok("block_peak_buf(in_l, in_r, frames)".to_string()),
        [prefix, method] if prefix == "Self" || prefix == &ctx.struct_name => {
            let mut lowered = Vec::new();
            for a in args {
                let ty = infer_expr_type(a, ctx).or(Some(ScalarType::F32));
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
    expected: Option<ScalarType>,
) -> Result<String, LowerError> {
    let method = mc.method.to_string();

    // Handle `(lo..=hi).contains(&value)` range check!
    if method == "contains"
        && mc.args.len() == 1
        && let Expr::Paren(ExprParen { expr: inner, .. }) = &*mc.receiver
        && let Expr::Range(ExprRange {
            start: Some(lo),
            end: Some(hi),
            ..
        }) = &**inner
    {
        let val_expr = match &mc.args[0] {
            Expr::Reference(r) => &*r.expr,
            other => other,
        };
        let ty = infer_expr_type(val_expr, ctx).or(Some(ScalarType::F32));
        let v = lower_expr(val_expr, ctx, ty)?;
        let lo_s = lower_expr(lo, ctx, ty)?;
        let hi_s = lower_expr(hi, ctx, ty)?;
        return Ok(format!("(({v}) >= ({lo_s}) && ({v}) <= ({hi_s}))"));
    }

    // Handle `self.helper(...)` calls (e.g. `self.refresh_timings()`, `self.process_sample(...)`)
    if expr_ident_name(&mc.receiver).as_deref() == Some("self")
        && ctx.known_methods.contains(&method)
    {
        let mut arg_list = Vec::new();
        if ctx.method_mut_self.get(&method).copied().unwrap_or(false) {
            arg_list.push("mut s".to_string());
        } else {
            arg_list.push("s".to_string());
        }
        for a in &mc.args {
            arg_list.push(lower_expr(a, ctx, None)?);
        }
        return Ok(format!("dsp_{method}({})", arg_list.join(", ")));
    }

    // Handle `node.refresh_timings()` on local struct instance in `new()`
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
    let recv = lower_expr(&mc.receiver, ctx, recv_ty)?;

    match method.as_str() {
        "is_finite" => Ok(format!("is_finite_f32({recv})")),
        "abs" => match recv_ty {
            Some(ScalarType::F64) => Ok(format!("abs_f64({recv})")),
            _ => Ok(format!("abs_f32({recv})")),
        },
        "min" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, recv_ty)?;
            match recv_ty {
                Some(ScalarType::U32) => Ok(format!("min_u32({recv}, {a})")),
                Some(ScalarType::U64) => Ok(format!("min_u64({recv}, {a})")),
                Some(ScalarType::F64) => Ok(format!("min_f64({recv}, {a})")),
                _ => Ok(format!("min_f32({recv}, {a})")),
            }
        }
        "max" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, recv_ty)?;
            match recv_ty {
                Some(ScalarType::U32) => Ok(format!("max_u32({recv}, {a})")),
                Some(ScalarType::U64) => Ok(format!("max_u64({recv}, {a})")),
                Some(ScalarType::F64) => Ok(format!("max_f64({recv}, {a})")),
                _ => Ok(format!("max_f32({recv}, {a})")),
            }
        }
        "clamp" if mc.args.len() == 2 => {
            let lo = lower_expr(&mc.args[0], ctx, recv_ty)?;
            let hi = lower_expr(&mc.args[1], ctx, recv_ty)?;
            match recv_ty {
                Some(ScalarType::F64) => Ok(format!("clamp_f64({recv}, {lo}, {hi})")),
                _ => Ok(format!("clamp_f32({recv}, {lo}, {hi})")),
            }
        }
        "exp" => match recv_ty {
            Some(ScalarType::F64) => Ok(format!("std.f64.exp({recv})")),
            _ => Ok(format!("std.f32.exp({recv})")),
        },
        "powf" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, recv_ty)?;
            match recv_ty {
                Some(ScalarType::F64) => Ok(format!("std.f64.pow({recv}, {a})")),
                _ => Ok(format!("std.f32.pow({recv}, {a})")),
            }
        }
        "log10" => match recv_ty {
            Some(ScalarType::F64) => Ok(format!("std.f64.log10({recv})")),
            _ => Ok(format!("std.f32.log10({recv})")),
        },
        "tanh" => Ok(format!("std.f32.tanh({recv})")),
        "sin" => Ok(format!("std.f32.sin({recv})")),
        "cos" => Ok(format!("std.f32.cos({recv})")),
        "sqrt" => Ok(format!("std.f32.sqrt({recv})")),
        "round" => Ok(format!("std.f32.round({recv})")),
        "floor" => Ok(format!("std.f32.floor({recv})")),
        "ceil" => Ok(format!("std.f32.ceil({recv})")),
        _ => Err(LowerError::UnsupportedConstruct(format!(
            "method `.{method}()`"
        ))),
    }
}

fn lower_lit(lit: &Lit, expected: Option<ScalarType>) -> Result<String, LowerError> {
    match lit {
        Lit::Float(lf) => {
            let digits = lf.base10_digits();
            let suf = lf.suffix();
            if suf == "f64" || (suf.is_empty() && expected == Some(ScalarType::F64)) {
                Ok(digits.to_string())
            } else {
                Ok(format!("{digits}f32"))
            }
        }
        Lit::Int(li) => {
            let digits = li.base10_digits();
            let suf = li.suffix();
            let ty = match suf {
                "u32" => ScalarType::U32,
                "i32" => ScalarType::I32,
                "usize" | "u64" => ScalarType::U64,
                "f32" => ScalarType::F32,
                "f64" => ScalarType::F64,
                "" => expected.unwrap_or(ScalarType::U32),
                other => {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "integer suffix `{other}`"
                    )));
                }
            };
            match ty {
                ScalarType::F32 => Ok(format!("{digits}.0f32")),
                ScalarType::F64 => Ok(format!("{digits}.0")),
                ScalarType::U32 => Ok(format!("{digits}u32")),
                ScalarType::I32 => Ok(format!("{digits}i32")),
                ScalarType::U64 => Ok(format!("{digits}u64")),
                ScalarType::Bool => Err(LowerError::UnsupportedConstruct("int as bool".into())),
            }
        }
        Lit::Bool(lb) => Ok(if lb.value { "true" } else { "false" }.to_string()),
        _ => Err(LowerError::UnsupportedConstruct(
            "unsupported literal".into(),
        )),
    }
}

fn infer_expr_type(expr: &Expr, ctx: &EmitCtx) -> Option<ScalarType> {
    match expr {
        Expr::Lit(ExprLit { lit, .. }) => match lit {
            Lit::Float(lf) => match lf.suffix() {
                "f64" => Some(ScalarType::F64),
                "f32" => Some(ScalarType::F32),
                _ => None,
            },
            Lit::Int(li) => match li.suffix() {
                "u32" => Some(ScalarType::U32),
                "i32" => Some(ScalarType::I32),
                "usize" | "u64" => Some(ScalarType::U64),
                _ => None,
            },
            Lit::Bool(_) => Some(ScalarType::Bool),
            _ => None,
        },
        Expr::Path(ExprPath { path, .. }) => {
            let id = path.segments.last()?.ident.to_string();
            if id == "FRAC_1_SQRT_2" || id == "PI" || id == "TAU" {
                return Some(ScalarType::F32);
            }
            ctx.var_types.get(&id).copied()
        }
        Expr::Field(ExprField { base, member, .. }) => {
            if expr_ident_name(base).as_deref() == Some("self")
                && let Member::Named(id) = member
            {
                return ctx.field_types.get(&id.to_string()).copied();
            }
            None
        }
        Expr::Cast(ExprCast { ty, .. }) => ScalarType::from_syn(ty),
        Expr::Paren(ExprParen { expr: inner, .. }) | Expr::Unary(ExprUnary { expr: inner, .. }) => {
            infer_expr_type(inner, ctx)
        }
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
            | BinOp::Or(_) => Some(ScalarType::Bool),
            _ => infer_expr_type(left, ctx).or_else(|| infer_expr_type(right, ctx)),
        },
        Expr::MethodCall(mc) => match mc.method.to_string().as_str() {
            "is_finite" | "contains" => Some(ScalarType::Bool),
            _ => infer_expr_type(&mc.receiver, ctx),
        },
        Expr::If(if_expr) => if_expr.then_branch.stmts.last().and_then(|st| match st {
            Stmt::Expr(e, None) => infer_expr_type(e, ctx),
            _ => None,
        }),
        Expr::Index(_) => Some(ScalarType::F32),
        _ => None,
    }
}

fn emit_abi_exports(
    config: &LowerConfig<'_>,
    struct_name: &str,
    has_sidechain_arg: bool,
    out: &mut String,
) {
    let in_ports = config.spec.inputs.len().max(1);
    let in_chans = in_ports * 2;
    let total_chans = in_chans + 2; // inputs + stereo output

    writeln!(
        out,
        r#"extern service RtMem {{
    fn alloc(len: std.ffi.CSize, align: std.ffi.CSize) -> std.ffi.MutPtr<u8> = "manifold_blood_alloc"
    fn free(ptr: std.ffi.MutPtr<u8>, len: std.ffi.CSize) = "manifold_blood_free"
    fn scratch(len: std.ffi.CSize) -> std.ffi.MutPtr<u8> = "manifold_blood_scratch"
}}

fn header_bytes() -> u64 {{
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

    // Constructor argument extraction from JSON config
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
    provide {{ std.Unsafe }} {{
        let clen: u64 = cfg_len.to_u64()
        let _ = clen
        let _ = cfg_ptr
{ctor_setup}        let inst: Instance = Instance {{ dsp: dsp_new({ctor_args}), max_frames: mf }}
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
    let total_bytes: u64 = provide {{ std.Unsafe }} {{
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())
        let inst: Instance = inst_ptr.read()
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
    let p: u64 = port.to_u64()
    let ch: u64 = channel.to_u64()
    if handle.is_null() || p >= {in_ports}u64 || ch >= 2u64 {{
        return std.ffi.MutPtr.null<f32>()
    }}
    provide {{ std.Unsafe }} {{
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())
        let mf: u64 = inst_ptr.read().max_frames
        let slot: u64 = p * 2u64 + ch
        std.ffi.MutPtr.from_raw<f32>(handle.raw() + header_bytes() + slot * mf * 4u64)
    }}
}}

@export("manifold_node_output_ptr")
pub fn manifold_node_output_ptr(
    handle: std.ffi.MutPtr<u8>,
    port: std.ffi.CSize,
    channel: std.ffi.CSize
) -> std.ffi.Ptr<f32> {{
    let ch: u64 = channel.to_u64()
    if handle.is_null() || port.to_u64() != 0u64 || ch >= 2u64 {{
        return std.ffi.Ptr.null<f32>()
    }}
    provide {{ std.Unsafe }} {{
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw())
        let mf: u64 = inst_ptr.read().max_frames
        let slot: u64 = {in_chans}u64 + ch
        std.ffi.Ptr.from_raw<f32>(handle.raw() + header_bytes() + slot * mf * 4u64)
    }}
}}"#,
        ctor_args = ctor_call_args.join(", "),
    )
    .unwrap();

    // Emit process / set_parameter / parameter_target / reset / meter / root
    let process_call = if has_sidechain_arg {
        "let sc_l: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + 2u64 * mf * 4u64)\n\
             let sc_r: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + 3u64 * mf * 4u64)\n\
             dsp_process_planar(mut dsp, in_l, in_r, sc_l, sc_r, out_l, out_r, n)"
            .to_string()
    } else {
        "dsp_process_planar(mut dsp, in_l, in_r, out_l, out_r, n)".to_string()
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

    let test_call = if has_sidechain_arg {
        "dsp_process_planar(mut dsp, in_l, in_r, in_l, in_r, out_l, out_r, 128u64)"
    } else {
        "dsp_process_planar(mut dsp, in_l, in_r, out_l, out_r, 128u64)"
    };
    let test_ctor_args = std::iter::once("48000.0f32".to_string())
        .chain(config.ctor_args.iter().map(|b| b.default_blood.clone()))
        .collect::<Vec<_>>()
        .join(", ");

    writeln!(
        out,
        r#"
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
        let in_l: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base)
        let in_r: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + mf * 4u64)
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
pub fn manifold_node_tail(_handle: std.ffi.MutPtr<u8>) -> u32 {{ 0u32 }}

@export("manifold_node_root")
pub fn root(flag: u32) -> u32 {{
    if flag == 0x4d4e_5631 {{
        let _ = manifold_node_abi_version()
        let p = manifold_node_buffer(std.ffi.CSize.from_u64(16u64))
        let n = manifold_node_manifest_len()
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
    out_r: std.ffi.MutPtr<f32>
) needs {{ std.Unsafe }} {{
    {test_call}
}}

test "auto-lowered {struct_name} enforces @budget(max_heap_allocs: 0, max_buffer_copies: 0)" {{
    let arena = std.arena.SlabArena.new()
    let base: u64 = arena.alloc_bytes(128u64 * 4u64 * 4u64, 16u64)
    assert base != 0u64
    provide {{ std.Unsafe }} {{
        let in_l_m: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base)
        let in_r_m: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 128u64 * 4u64)
        let out_l: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 256u64 * 4u64)
        let out_r: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + 384u64 * 4u64)
        let i: u64 = 0u64
        while i < 128u64 {{
            in_l_m.write_at(i, std.f32.sin(i.to_f32() * 0.1f32) * 0.6f32)
            in_r_m.write_at(i, std.f32.cos(i.to_f32() * 0.1f32) * 0.6f32)
            out_l.write_at(i, 0.0f32)
            out_r.write_at(i, 0.0f32)
            i += 1u64
        }}
        let dsp: {struct_name} = dsp_new({test_ctor_args})
        let in_l: std.ffi.Ptr<f32> = std.ffi.Ptr.as_const<f32>(in_l_m)
        let in_r: std.ffi.Ptr<f32> = std.ffi.Ptr.as_const<f32>(in_r_m)
        zero_alloc_budget_check(mut dsp, in_l, in_r, out_l, out_r)
        assert is_finite_f32(out_l.read_at(64u64))
        assert is_finite_f32(out_r.read_at(64u64))
    }}
    std.arena.SlabArena.free(move arena)
}}
"#
    )
    .unwrap();
}

fn map_output_buf(expr: &Expr) -> Option<&'static str> {
    match expr_ident_name(expr)?.as_str() {
        "left" | "out_l" => Some("out_l"),
        "right" | "out_r" => Some("out_r"),
        _ => None,
    }
}

fn map_output_buf_or_slice(expr: &Expr) -> Option<&'static str> {
    if let Some(b) = map_output_buf(expr) {
        return Some(b);
    }
    if let Expr::Index(ExprIndex { expr: inner, .. }) = expr {
        return map_output_buf(inner);
    }
    None
}

fn map_input_buf(expr: &Expr) -> Option<&'static str> {
    if let Some(id) = expr_ident_name(expr) {
        return match id.as_str() {
            "in_l" => Some("in_l"),
            "in_r" => Some("in_r"),
            _ => None,
        };
    }
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = expr
        && let Some(id) = expr_ident_name(base)
        && let Expr::Lit(ExprLit {
            lit: Lit::Int(li), ..
        }) = &**index
    {
        return match (id.as_str(), li.base10_digits()) {
            ("input", "0") => Some("in_l"),
            ("input", "1") => Some("in_r"),
            ("key", "0") => Some("key_l"),
            ("key", "1") => Some("key_r"),
            _ => None,
        };
    }
    None
}

fn expr_ident_name(expr: &Expr) -> Option<String> {
    if let Expr::Path(ExprPath { path, .. }) = expr
        && path.segments.len() == 1
    {
        return Some(path.segments[0].ident.to_string());
    }
    None
}

fn expr_mentions_len(expr: &Expr) -> bool {
    match expr {
        Expr::MethodCall(mc) => {
            mc.method == "len"
                || expr_mentions_len(&mc.receiver)
                || mc.args.iter().any(expr_mentions_len)
        }
        Expr::Path(p) => p.path.is_ident("frames"),
        _ => false,
    }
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

fn is_f32_pair(ty: &Type) -> bool {
    matches!(ty, Type::Array(arr) if matches!(&*arr.elem, Type::Path(tp) if tp.path.is_ident("f32")))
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

const BLOOD_RUNTIME_HELPERS: &str = r#"
@inline fn is_finite_f32(x: f32) -> bool { (x - x) == 0.0f32 }
@inline fn abs_f32(x: f32) -> f32 { if x < 0.0f32 { 0.0f32 - x } else { x } }
@inline fn abs_f64(x: f64) -> f64 { if x < 0.0 { 0.0 - x } else { x } }
@inline fn min_f32(a: f32, b: f32) -> f32 { if a < b { a } else { b } }
@inline fn max_f32(a: f32, b: f32) -> f32 { if a > b { a } else { b } }
@inline fn min_f64(a: f64, b: f64) -> f64 { if a < b { a } else { b } }
@inline fn max_f64(a: f64, b: f64) -> f64 { if a > b { a } else { b } }
@inline fn min_u32(a: u32, b: u32) -> u32 { if a < b { a } else { b } }
@inline fn max_u32(a: u32, b: u32) -> u32 { if a > b { a } else { b } }
@inline fn min_u64(a: u64, b: u64) -> u64 { if a < b { a } else { b } }
@inline fn max_u64(a: u64, b: u64) -> u64 { if a > b { a } else { b } }
@inline fn clamp_f32(x: f32, lo: f32, hi: f32) -> f32 { if x < lo { lo } else if x > hi { hi } else { x } }
@inline fn clamp_f64(x: f64, lo: f64, hi: f64) -> f64 { if x < lo { lo } else if x > hi { hi } else { x } }

@overflow(wrap)
fn fill_buf(dst: std.ffi.MutPtr<f32>, n: u64, v: f32) needs { std.Unsafe } {
    let i: u64 = 0u64
    while i < n {
        dst.write_at(i, v)
        i += 1u64
    }
}

@overflow(wrap)
fn block_peak_buf(in_l: std.ffi.Ptr<f32>, in_r: std.ffi.Ptr<f32>, n: u64) -> f32 needs { std.Unsafe } {
    let peak: f32 = 0.0f32
    let i: u64 = 0u64
    while i < n {
        peak = max_f32(peak, max_f32(abs_f32(in_l.read_at(i)), abs_f32(in_r.read_at(i))))
        i += 1u64
    }
    peak
}

fn bytes_match_str(ptr: std.ffi.Ptr<u8>, len: u64, expected: str) -> bool needs { std.Unsafe } {
    if len != expected.len() { return false }
    let i: u64 = 0u64
    while i < len {
        if ptr.read_at(i) != expected.byte(i) { return false }
        i += 1u64
    }
    true
}

fn parse_json_f32(ptr: std.ffi.Ptr<u8>, len: u64, key: str, fallback: f32) -> f32 needs { std.Unsafe } {
    if ptr.is_null() || len == 0u64 { return fallback }
    let klen: u64 = key.len()
    let i: u64 = 0u64
    while i + klen + 2u64 < len {
        if ptr.read_at(i) == 34u8 {
            let matched: bool = true
            let j: u64 = 0u64
            while j < klen {
                if ptr.read_at(i + 1u64 + j) != key.byte(j) {
                    matched = false
                    break
                }
                j += 1u64
            }
            if matched && ptr.read_at(i + 1u64 + klen) == 34u8 {
                let p: u64 = i + 2u64 + klen
                while p < len && (ptr.read_at(p) == 32u8 || ptr.read_at(p) == 9u8 || ptr.read_at(p) == 10u8 || ptr.read_at(p) == 13u8) {
                    p += 1u64
                }
                if p < len && ptr.read_at(p) == 58u8 {
                    p += 1u64
                    while p < len && (ptr.read_at(p) == 32u8 || ptr.read_at(p) == 9u8 || ptr.read_at(p) == 10u8 || ptr.read_at(p) == 13u8) {
                        p += 1u64
                    }
                    let neg: bool = false
                    if p < len && ptr.read_at(p) == 45u8 {
                        neg = true
                        p += 1u64
                    } else if p < len && ptr.read_at(p) == 43u8 {
                        p += 1u64
                    }
                    let val: f64 = 0.0
                    let digits: u64 = 0u64
                    while p < len {
                        let b: u8 = ptr.read_at(p)
                        if b >= 48u8 && b <= 57u8 {
                            val = val * 10.0 + (b - 48u8).to_f64()
                            digits += 1u64
                            p += 1u64
                        } else {
                            break
                        }
                    }
                    if p < len && ptr.read_at(p) == 46u8 {
                        p += 1u64
                        let scale: f64 = 0.1
                        while p < len {
                            let b: u8 = ptr.read_at(p)
                            if b >= 48u8 && b <= 57u8 {
                                val = val + (b - 48u8).to_f64() * scale
                                scale = scale * 0.1
                                digits += 1u64
                                p += 1u64
                            } else {
                                break
                            }
                        }
                    }
                    if digits > 0u64 {
                        let signed: f64 = if neg { 0.0 - val } else { val }
                        let out: f32 = signed.to_f32()
                        if is_finite_f32(out) { return out }
                    }
                }
            }
        }
        i += 1u64
    }
    fallback
}

"#;

const RT_MEM_C: &str = r#"#include <stddef.h>
#include <stdint.h>

#ifdef __wasm__
extern void *blood_alloc(size_t len, size_t align);
extern void blood_free(void *ptr, size_t len);

static void *g_scratch = NULL;
static size_t g_scratch_cap = 0;

void *manifold_blood_alloc(size_t len, size_t align) {
    return blood_alloc(len ? len : 16, align ? align : 16);
}

void manifold_blood_free(void *ptr, size_t len) {
    if (ptr) {
        blood_free(ptr, len);
    }
}

void *manifold_blood_scratch(size_t len) {
    size_t want = len ? len : 16;
    if (want > g_scratch_cap) {
        void *next = blood_alloc(want, 16);
        if (!next) {
            return NULL;
        }
        if (g_scratch) {
            blood_free(g_scratch, g_scratch_cap);
        }
        g_scratch = next;
        g_scratch_cap = want;
    }
    return g_scratch;
}
#else
#include <stdlib.h>

static _Thread_local void *g_scratch = NULL;
static _Thread_local size_t g_scratch_cap = 0;

void *manifold_blood_alloc(size_t len, size_t align) {
    (void)align;
    return calloc(1, len ? len : 16);
}

void manifold_blood_free(void *ptr, size_t len) {
    (void)len;
    free(ptr);
}

void *manifold_blood_scratch(size_t len) {
    size_t want = len ? len : 16;
    if (want > g_scratch_cap) {
        void *next = realloc(g_scratch, want);
        if (!next) {
            return NULL;
        }
        g_scratch = next;
        g_scratch_cap = want;
    }
    return g_scratch;
}
#endif
"#;
