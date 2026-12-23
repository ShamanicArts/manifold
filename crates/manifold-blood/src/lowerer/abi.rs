use manifold_node::SignalKind;
use syn::{FnArg, ImplItemFn, ItemFn, Pat, ReturnType, Type};

use super::*;

pub(super) fn emit_free_fn(
    func: &ItemFn,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.reset_fn_scope(None);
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

pub(super) fn emit_helper_method(
    hidx: usize,
    name: &str,
    func: &ImplItemFn,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.reset_fn_scope(Some(hidx));

    let hname = ctx.helpers[hidx].name.clone();
    let mut params: Vec<String> = Vec::new();
    let mut has_slice_io = false;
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

pub(super) fn emit_method(
    name: &str,
    func: &ImplItemFn,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.reset_fn_scope(None);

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

    if let Some(in_param) = is_planar_stereo_input_only_sig(func, &ctx.int_consts) {
        let (ret_clause, ret_ty) = match &func.sig.output {
            ReturnType::Default => (String::new(), None),
            ReturnType::Type(_, ty) => {
                if let Some(vt) = ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map) {
                    (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
                } else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported return type `{}` in stereo-input method `{name}`",
                        type_summary(ty)
                    )));
                }
            }
        };
        let saved_port_plan = ctx.port_plan.clone();
        if let Some(inp) = ctx.port_plan.inputs.first_mut() {
            inp.rust_param = in_param;
        }
        ctx.current_fn_is_process_planar = true;
        ctx.input_buf_bindings.clear();
        ctx.output_buf_bindings.clear();
        writeln!(out, "@overflow(wrap)").unwrap();
        writeln!(
            out,
            "fn dsp_{name}(mut __self: {}, in_l: std.ffi.Ptr<f32>, in_r: std.ffi.Ptr<f32>, frames: u64){ret_clause} needs {{ std.Unsafe }} {{",
            ctx.struct_name
        )
        .unwrap();
        let body_res = lower_block(&func.block, ctx, 1, ret_ty);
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

pub(super) fn emit_process_planar(
    func: &ImplItemFn,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.reset_fn_scope(None);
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

// Codegen entry point assembling the lowered ABI surface from precomputed plan pieces.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_abi_exports(
    config: &LowerConfig<'_>,
    struct_name: &str,
    port_plan: &PortPlan,
    meter: LowerMeterSpec<'_>,
    has_latency_method: bool,
    uses_ring: bool,
    oversample_wrap: Option<OversampleWrapSpec>,
    out: &mut String,
) {
    let total_chans = port_plan.total_chans.max(1);
    let body_ty = if oversample_wrap.is_some() {
        "Instance"
    } else {
        struct_name
    };

    // Emit oversampled block runner when wrapped in Manifold's `OversampleStage`.
    if let Some(os_spec) = oversample_wrap {
        let kernel_call = match os_spec.kernel {
            OversampleKernelKind::SampleArray2 => {
                "dsp_process_sample(mut inst.dsp, sample)".to_string()
            }
            OversampleKernelKind::FrameTuple2 => {
                "{ let __kf: (f32, f32) = dsp_process_frame(mut inst.dsp, sample[0u64], sample[1u64])\n [__kf.0, __kf.1] }".to_string()
            }
        };
        let skip_block = if os_spec.has_skip {
            "    if dsp_skip(mut inst.dsp, in_l, in_r, frames) {\n\
             \x20       fill_buf(out_l, frames, 0.0f32)\n\
             \x20       fill_buf(out_r, frames, 0.0f32)\n\
             \x20       dsp_reset(mut inst.dsp)\n\
             \x20       oversampler2x_reset(mut inst.os_x2)\n\
             \x20       oversampler4x_reset(mut inst.os_x4)\n\
             \x20       oversampler8x_reset(mut inst.os_x8)\n\
             \x20       return\n\
             \x20   }\n"
        } else {
            ""
        };
        let settle_block = if os_spec.has_settle {
            "    dsp_settle(mut inst.dsp, in_l, in_r, frames)\n"
        } else {
            ""
        };
        let off_branch = if os_spec.has_planar {
            "    if inst.os_factor == 1u32 {\n\
             \x20       dsp_process_planar(mut inst.dsp, in_l, in_r, out_l, out_r, frames)\n\
             \x20       return\n\
             \x20   }\n"
                .to_string()
        } else {
            format!(
                "    if inst.os_factor == 1u32 {{\n\
                 {skip_block}\
                 \x20       let i: u64 = 0u64\n\
                 \x20       while i < frames {{\n\
                 \x20           let y: [f32; 2] = os_run_kernel(mut inst, [in_l.read_at(i), in_r.read_at(i)])\n\
                 \x20           out_l.write_at(i, y[0u64])\n\
                 \x20           out_r.write_at(i, y[1u64])\n\
                 \x20           i += 1u64\n\
                 \x20       }}\n\
                 {settle_block}\
                 \x20       return\n\
                 \x20   }}\n"
            )
        };
        writeln!(
            out,
            r#"@inline @overflow(wrap)
fn os_run_kernel(mut inst: Instance, sample: [f32; 2]) -> [f32; 2] {{
    {kernel_call}
}}

@inline @overflow(wrap)
fn os_x4_process_2x(mut inst: Instance, sample: [f32; 2]) -> [f32; 2] {{
    let delayed: [f32; 2] = inst.os_x4.align
    inst.os_x4.align = sample
    let up: [[f32; 2]; 2] = os_interp_process(mut inst.os_x4.up2, delayed)
    let first: [f32; 2] = os_run_kernel(mut inst, up[0u64])
    let second: [f32; 2] = os_run_kernel(mut inst, up[1u64])
    os_decim_process(mut inst.os_x4.down2, first, second)
}}

@inline @overflow(wrap)
fn os_x8_process_4x(mut inst: Instance, sample: [f32; 2]) -> [f32; 2] {{
    let delayed: [f32; 2] = inst.os_x8.align4
    inst.os_x8.align4 = sample
    let up: [[f32; 2]; 2] = os_interp_process(mut inst.os_x8.up3, delayed)
    let first: [f32; 2] = os_run_kernel(mut inst, up[0u64])
    let second: [f32; 2] = os_run_kernel(mut inst, up[1u64])
    os_decim_process(mut inst.os_x8.down3, first, second)
}}

@inline @overflow(wrap)
fn os_x8_process_2x(mut inst: Instance, sample: [f32; 2]) -> [f32; 2] {{
    let up: [[f32; 2]; 2] = os_interp_process(mut inst.os_x8.up2, sample)
    let first: [f32; 2] = os_x8_process_4x(mut inst, up[0u64])
    let second: [f32; 2] = os_x8_process_4x(mut inst, up[1u64])
    os_decim_process(mut inst.os_x8.down2, first, second)
}}

@overflow(wrap)
fn os_process_planar(
    mut inst: Instance,
    in_l: std.ffi.Ptr<f32>,
    in_r: std.ffi.Ptr<f32>,
    out_l: std.ffi.MutPtr<f32>,
    out_r: std.ffi.MutPtr<f32>,
    frames: u64
) needs {{ std.Unsafe }} {{
{off_branch}{skip_block}    if inst.os_factor == 2u32 {{
        let i: u64 = 0u64
        while i < frames {{
            let up: [[f32; 2]; 2] = os_interp_process(mut inst.os_x2.up, [in_l.read_at(i), in_r.read_at(i)])
            let first: [f32; 2] = os_run_kernel(mut inst, up[0u64])
            let second: [f32; 2] = os_run_kernel(mut inst, up[1u64])
            let y: [f32; 2] = os_decim_process(mut inst.os_x2.down, first, second)
            out_l.write_at(i, y[0u64])
            out_r.write_at(i, y[1u64])
            i += 1u64
        }}
    }} else if inst.os_factor == 4u32 {{
        let i: u64 = 0u64
        while i < frames {{
            let up: [[f32; 2]; 2] = os_interp_process(mut inst.os_x4.up1, [in_l.read_at(i), in_r.read_at(i)])
            let first: [f32; 2] = os_x4_process_2x(mut inst, up[0u64])
            let second: [f32; 2] = os_x4_process_2x(mut inst, up[1u64])
            let y: [f32; 2] = os_decim_process(mut inst.os_x4.down1, first, second)
            out_l.write_at(i, y[0u64])
            out_r.write_at(i, y[1u64])
            i += 1u64
        }}
    }} else {{
        let i: u64 = 0u64
        while i < frames {{
            let up: [[f32; 2]; 2] = os_interp_process(mut inst.os_x8.up1, [in_l.read_at(i), in_r.read_at(i)])
            let first: [f32; 2] = os_x8_process_2x(mut inst, up[0u64])
            let second: [f32; 2] = os_x8_process_2x(mut inst, up[1u64])
            let y: [f32; 2] = os_decim_process(mut inst.os_x8.down1, first, second)
            out_l.write_at(i, y[0u64])
            out_r.write_at(i, y[1u64])
            i += 1u64
        }}
    }}
{settle_block}}}
"#
        )
        .unwrap();
    }

    writeln!(
        out,
        r#"fn meta_bytes() -> u64 {{
    let sz: u64 = std.mem.size_of<InstanceMeta>()
    ((sz + 15u64) / 16u64) * 16u64
}}

fn header_bytes() -> u64 {{
    let sz: u64 = std.mem.size_of<{body_ty}>()
    meta_bytes() + ((sz + 15u64) / 16u64) * 16u64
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
}}

@export("manifold_node_set_port_masks")
pub fn manifold_node_set_port_masks(handle: std.ffi.MutPtr<u8>, in_mask: u32, out_mask: u32) {{
    if handle.is_null() {{ return }}
    provide {{ std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let meta: InstanceMeta = meta_ptr.read()
        meta.connected_in_mask = in_mask
        meta.connected_out_mask = out_mask
        meta_ptr.write(meta)
    }}
}}"#
    )
    .unwrap();

    let mut ctor_setup = String::new();
    let mut ctor_call_args = if let Some(os_spec) = oversample_wrap {
        let def = os_spec.default_factor;
        writeln!(
            ctor_setup,
            "        let os_raw: i32 = std.f32.round(parse_json_f32(cfg_ptr, clen, \"oversample\", {def}.0f32)).to_i32()\n\
             \x20       let os_factor: u32 = if os_raw == 8i32 {{ 8u32 }} else if os_raw == 4i32 {{ 4u32 }} else if os_raw == 2i32 {{ 2u32 }} else if os_raw == 1i32 {{ 1u32 }} else {{ {def}u32 }}\n\
             \x20       let eff_sr: f32 = sample_rate * os_factor.to_f32()"
        )
        .unwrap();
        vec!["eff_sr".to_string()]
    } else {
        vec!["sample_rate".to_string()]
    };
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

    let process_call = if oversample_wrap.is_some() {
        "        if (meta.connected_in_mask & 1u32) == 0u32 || (meta.connected_out_mask & 1u32) == 0u32 { return 0u32 }\n\
         \x20       let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw() + meta_bytes())\n\
         \x20       let inst: Instance = inst_ptr.read()\n\
         \x20       let in_l: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base)\n\
         \x20       let in_r: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + 1u64 * mf * 4u64)\n\
         \x20       let out_l: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + 2u64 * mf * 4u64)\n\
         \x20       let out_r: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + 3u64 * mf * 4u64)\n\
         \x20       os_process_planar(mut inst, in_l, in_r, out_l, out_r, n)\n\
         \x20       inst_ptr.write(inst)"
            .to_string()
    } else {
        let mut lines = String::new();
        for (pidx, inp) in port_plan.inputs.iter().enumerate() {
            if !inp.is_optional {
                let bit = 1u32 << pidx;
                writeln!(
                    lines,
                    "        if (meta.connected_in_mask & {bit}u32) == 0u32 {{ return 0u32 }}"
                )
                .unwrap();
            }
        }
        for (pidx, outp) in port_plan.outputs.iter().enumerate() {
            if !outp.is_optional {
                let bit = 1u32 << pidx;
                writeln!(
                    lines,
                    "        if (meta.connected_out_mask & {bit}u32) == 0u32 {{ return 0u32 }}"
                )
                .unwrap();
            }
        }
        writeln!(
            lines,
            "        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       let dsp: {struct_name} = dsp_ptr.read()"
        )
        .unwrap();
        let mut args = vec!["mut dsp".to_string()];
        for (pidx, inp) in port_plan.inputs.iter().enumerate() {
            let bit = 1u32 << pidx;
            for (c, ptr_name) in inp.blood_ptrs.iter().enumerate() {
                let ptr_expr = if inp.signal == SignalKind::Ambisonics {
                    // Canonical `manifold-node-v1` FOA layout: 4 contiguous planes `[W, Y, Z, X]`
                    // of stride `n` (current block `frames`) starting at `slot_offset * mf`.
                    let base_slot = inp.slot_offset;
                    format!(
                        "std.ffi.Ptr.from_raw<f32>(buf_base + {base_slot}u64 * mf * 4u64 + {c}u64 * n * 4u64)"
                    )
                } else {
                    let slot = inp.slot_offset + c;
                    format!("std.ffi.Ptr.from_raw<f32>(buf_base + {slot}u64 * mf * 4u64)")
                };
                if inp.is_optional {
                    writeln!(
                        lines,
                        "        let {ptr_name}: std.ffi.Ptr<f32> = if (meta.connected_in_mask & {bit}u32) != 0u32 {{ {ptr_expr} }} else {{ std.ffi.Ptr.null<f32>() }}"
                    )
                    .unwrap();
                } else {
                    writeln!(
                        lines,
                        "        let {ptr_name}: std.ffi.Ptr<f32> = {ptr_expr}"
                    )
                    .unwrap();
                }
                args.push(ptr_name.clone());
            }
        }
        for (pidx, outp) in port_plan.outputs.iter().enumerate() {
            let bit = 1u32 << pidx;
            for (c, ptr_name) in outp.blood_ptrs.iter().enumerate() {
                let ptr_expr = if outp.signal == SignalKind::Ambisonics {
                    let base_slot = outp.slot_offset;
                    format!(
                        "std.ffi.MutPtr.from_raw<f32>(buf_base + {base_slot}u64 * mf * 4u64 + {c}u64 * n * 4u64)"
                    )
                } else {
                    let slot = outp.slot_offset + c;
                    format!("std.ffi.MutPtr.from_raw<f32>(buf_base + {slot}u64 * mf * 4u64)")
                };
                if outp.is_optional {
                    writeln!(
                        lines,
                        "        let {ptr_name}: std.ffi.MutPtr<f32> = if (meta.connected_out_mask & {bit}u32) != 0u32 {{ {ptr_expr} }} else {{ std.ffi.MutPtr.null<f32>() }}"
                    )
                    .unwrap();
                } else {
                    writeln!(
                        lines,
                        "        let {ptr_name}: std.ffi.MutPtr<f32> = {ptr_expr}"
                    )
                    .unwrap();
                }
                args.push(ptr_name.clone());
            }
        }
        args.push("n".to_string());
        writeln!(lines, "        dsp_process_planar({})", args.join(", ")).unwrap();
        write!(lines, "        dsp_ptr.write(dsp)").unwrap();
        lines
    };

    let meter_body = match meter {
        LowerMeterSpec::None => {
            "    let _ = handle\n    let _ = band\n    0.0f32 / 0.0f32".to_string()
        }
        LowerMeterSpec::Single(mm) => format!(
            "    if handle.is_null() || band.to_u64() != 0u64 {{ return 0.0f32 / 0.0f32 }}\n\
             \x20   provide {{ std.Unsafe }} {{\n\
             \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       dsp_{mm}(dsp_ptr.read())\n\
             \x20   }}"
        ),
        LowerMeterSpec::Indexed(mm) => format!(
            "    if handle.is_null() {{ return 0.0f32 / 0.0f32 }}\n\
             \x20   provide {{ std.Unsafe }} {{\n\
             \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       dsp_{mm}(dsp_ptr.read(), band.to_u64())\n\
             \x20   }}"
        ),
        LowerMeterSpec::LogFreqResponse {
            method,
            bins,
            min_hz,
            max_hz,
        } => {
            let ratio = f64::from(max_hz) / f64::from(min_hz.max(1e-6));
            let denom = (bins.saturating_sub(1).max(1)) as f64;
            format!(
                "    let b: u64 = band.to_u64()\n\
                 \x20   if handle.is_null() || b >= {bins}u64 {{ return 0.0f32 / 0.0f32 }}\n\
                 \x20   let freq: f32 = ({min_hz:?}f32.to_f64() * std.f64.pow({ratio:?}, b.to_f64() / {denom:?})).to_f32()\n\
                 \x20   provide {{ std.Unsafe }} {{\n\
                 \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
                 \x20       dsp_{method}(dsp_ptr.read(), freq)\n\
                 \x20   }}"
            )
        }
    };

    let latency_body = if oversample_wrap.is_some() {
        let extra = if has_latency_method {
            " + dsp_latency_samples(inst.dsp).to_u32()"
        } else {
            ""
        };
        format!(
            "    if handle.is_null() {{ return 0u32 }}\n\
             \x20   provide {{ std.Unsafe }} {{\n\
             \x20       let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw() + meta_bytes())\n\
             \x20       let inst: Instance = inst_ptr.read()\n\
             \x20       let os_lat: u32 = if inst.os_factor == 2u32 {{ oversampler2x_latency(inst.os_x2).to_u32() }} else if inst.os_factor == 4u32 {{ oversampler4x_latency(inst.os_x4).to_u32() }} else if inst.os_factor == 8u32 {{ oversampler8x_latency(inst.os_x8).to_u32() }} else {{ 0u32 }}\n\
             \x20       os_lat{extra}\n\
             \x20   }}"
        )
    } else if has_latency_method {
        format!(
            "    if handle.is_null() {{ return 0u32 }}\n\
             \x20   provide {{ std.Unsafe }} {{\n\
             \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       dsp_latency_samples(dsp_ptr.read()).to_u32()\n\
             \x20   }}"
        )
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
                 let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())\n\
                 let mf: u64 = meta_ptr.read().max_frames\n\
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
                 let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())\n\
                 let mf: u64 = meta_ptr.read().max_frames\n\
                 std.ffi.Ptr.from_raw<f32>(handle.raw() + header_bytes() + slot * mf * 4u64)\n\
             }}"
        )
    };

    // Generalized zero-allocation `@budget` test over all declared input/output planes.
    let mut budget_fn_params = if oversample_wrap.is_some() {
        vec!["    mut inst: Instance".to_string()]
    } else {
        vec![format!("    mut dsp: {struct_name}")]
    };
    let mut budget_call_args = if oversample_wrap.is_some() {
        vec!["mut inst".to_string()]
    } else {
        vec!["mut dsp".to_string()]
    };
    let mut budget_test_args = if oversample_wrap.is_some() {
        vec!["mut inst".to_string()]
    } else {
        vec!["mut dsp".to_string()]
    };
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
    let test_call = if oversample_wrap.is_some() {
        format!("os_process_planar({})", budget_call_args.join(", "))
    } else {
        format!("dsp_process_planar({})", budget_call_args.join(", "))
    };
    let budget_test_call_s = budget_test_args.join(", ");

    let test_sr_expr = if let Some(os_spec) = oversample_wrap {
        format!("(48000.0f32 * {}.0f32)", os_spec.default_factor)
    } else {
        "48000.0f32".to_string()
    };
    let test_ctor_args = std::iter::once(test_sr_expr)
        .chain(config.ctor_args.iter().map(|b| b.default_blood.clone()))
        .collect::<Vec<_>>()
        .join(", ");

    let tail_init_expr = match config.tail {
        LowerTailSpec::Zero => {
            if oversample_wrap.is_some() {
                let os_lat = "if os_factor == 2u32 { oversampler2x_latency(os_x2_init).to_u32() } else if os_factor == 4u32 { oversampler4x_latency(os_x4_init).to_u32() } else if os_factor == 8u32 { oversampler8x_latency(os_x8_init).to_u32() } else { 0u32 }";
                if has_latency_method {
                    format!(
                        "({os_lat}) + min_u64(dsp_latency_samples(dsp), 0xffff_fffeu64).to_u32()"
                    )
                } else {
                    os_lat.to_string()
                }
            } else if has_latency_method {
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

    let os_init_locals = if oversample_wrap.is_some() {
        "        let os_x2_init: Oversampler2x = oversampler2x_new()\n\
         \x20       let os_x4_init: Oversampler4x = oversampler4x_new()\n\
         \x20       let os_x8_init: Oversampler8x = oversampler8x_new()\n"
    } else {
        ""
    };
    let meta_os_factor = if oversample_wrap.is_some() {
        "os_factor"
    } else {
        "0u32"
    };
    let body_write_lines = if oversample_wrap.is_some() {
        "        let inst: Instance = Instance { dsp: dsp, os_factor: os_factor, os_x2: os_x2_init, os_x4: os_x4_init, os_x8: os_x8_init }\n\
         \x20       let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(raw_ptr.raw() + meta_bytes())\n\
         \x20       inst_ptr.write(inst)"
            .to_string()
    } else {
        format!(
            "        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(raw_ptr.raw() + meta_bytes())\n\
             \x20       dsp_ptr.write(dsp)"
        )
    };
    let reset_body = if oversample_wrap.is_some() {
        "        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw() + meta_bytes())\n\
         \x20       let inst: Instance = inst_ptr.read()\n\
         \x20       let dsp: {struct_name} = inst.dsp\n\
         \x20       dsp_reset(mut dsp)\n\
         \x20       inst.dsp = dsp\n\
         \x20       oversampler2x_reset(mut inst.os_x2)\n\
         \x20       oversampler4x_reset(mut inst.os_x4)\n\
         \x20       oversampler8x_reset(mut inst.os_x8)\n\
         \x20       inst_ptr.write(inst)"
            .replace("{struct_name}", struct_name)
    } else {
        format!(
            "        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       let dsp: {struct_name} = dsp_ptr.read()\n\
             \x20       dsp_reset(mut dsp)\n\
             \x20       dsp_ptr.write(dsp)"
        )
    };
    let budget_inst_setup = if let Some(os_spec) = oversample_wrap {
        format!(
            "        let inst: Instance = Instance {{ dsp: dsp, os_factor: {}u32, os_x2: oversampler2x_new(), os_x4: oversampler4x_new(), os_x8: oversampler8x_new() }}\n",
            os_spec.default_factor
        )
    } else {
        String::new()
    };
    let budget_drop_line = if oversample_wrap.is_some() {
        "        dsp_drop(mut inst.dsp)"
    } else {
        "        dsp_drop(mut dsp)"
    };

    let state_handoff_exports = if config.capabilities.transfers_live_state {
        if oversample_wrap.is_some() {
            format!(
                r#"
@export("manifold_node_state_schema")
pub fn manifold_node_state_schema(handle: std.ffi.MutPtr<u8>) -> u64 {{
    if handle.is_null() {{ return 0u64 }}
    provide {{ std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        STATE_SCHEMA ^ (meta_ptr.read().os_factor.to_u64() * 0x9e37_79b9_7f4a_7c15u64)
    }}
}}

@export("manifold_node_state_size")
pub fn manifold_node_state_size(handle: std.ffi.MutPtr<u8>) -> std.ffi.CSize {{
    if handle.is_null() {{ return std.ffi.CSize.from_u64(0u64) }}
    let sz: u64 = provide {{ std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let f: u32 = meta_ptr.read().os_factor
        let dsp_sz: u64 = std.mem.size_of<{struct_name}>()
        if f == 2u32 {{ dsp_sz + std.mem.size_of<Oversampler2x>() }}
        else if f == 4u32 {{ dsp_sz + std.mem.size_of<Oversampler4x>() }}
        else if f == 8u32 {{ dsp_sz + std.mem.size_of<Oversampler8x>() }}
        else {{ dsp_sz }}
    }}
    std.ffi.CSize.from_u64(sz)
}}

@export("manifold_node_export_state")
pub fn manifold_node_export_state(
    handle: std.ffi.MutPtr<u8>,
    dst: std.ffi.MutPtr<u8>,
    cap: std.ffi.CSize
) -> std.ffi.CSize {{
    if handle.is_null() || dst.is_null() {{ return std.ffi.CSize.from_u64(0u64) }}
    let sz: u64 = manifold_node_state_size(handle).to_u64()
    if sz == 0u64 || cap.to_u64() < sz {{ return std.ffi.CSize.from_u64(0u64) }}
    provide {{ std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let f: u32 = meta_ptr.read().os_factor
        let dsp_sz: u64 = std.mem.size_of<{struct_name}>()
        let dsp_src: std.ffi.Ptr<u8> = std.ffi.Ptr.from_raw<u8>(handle.raw() + meta_bytes())
        let i: u64 = 0u64
        while i < dsp_sz {{
            dst.write_at(i, dsp_src.read_at(i))
            i += 1u64
        }}
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw() + meta_bytes())
        let inst: Instance = inst_ptr.read()
        if f == 2u32 {{
            let os_dst: std.ffi.MutPtr<Oversampler2x> = std.ffi.MutPtr.from_raw<Oversampler2x>(dst.raw() + dsp_sz)
            os_dst.write(inst.os_x2)
        }} else if f == 4u32 {{
            let os_dst: std.ffi.MutPtr<Oversampler4x> = std.ffi.MutPtr.from_raw<Oversampler4x>(dst.raw() + dsp_sz)
            os_dst.write(inst.os_x4)
        }} else if f == 8u32 {{
            let os_dst: std.ffi.MutPtr<Oversampler8x> = std.ffi.MutPtr.from_raw<Oversampler8x>(dst.raw() + dsp_sz)
            os_dst.write(inst.os_x8)
        }}
    }}
    std.ffi.CSize.from_u64(sz)
}}

@export("manifold_node_import_state")
pub fn manifold_node_import_state(
    handle: std.ffi.MutPtr<u8>,
    schema: u64,
    src: std.ffi.Ptr<u8>,
    len: std.ffi.CSize
) -> u32 {{
    if handle.is_null() || src.is_null() {{ return 0u32 }}
    if schema != manifold_node_state_schema(handle) {{ return 0u32 }}
    let sz: u64 = manifold_node_state_size(handle).to_u64()
    if sz == 0u64 || len.to_u64() != sz {{ return 0u32 }}
    provide {{ std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let f: u32 = meta_ptr.read().os_factor
        let dsp_sz: u64 = std.mem.size_of<{struct_name}>()
        let dsp_dst: std.ffi.MutPtr<u8> = std.ffi.MutPtr.from_raw<u8>(handle.raw() + meta_bytes())
        let i: u64 = 0u64
        while i < dsp_sz {{
            dsp_dst.write_at(i, src.read_at(i))
            i += 1u64
        }}
        let inst_ptr: std.ffi.MutPtr<Instance> = std.ffi.MutPtr.from_raw<Instance>(handle.raw() + meta_bytes())
        let inst: Instance = inst_ptr.read()
        if f == 2u32 {{
            let os_src: std.ffi.Ptr<Oversampler2x> = std.ffi.Ptr.from_raw<Oversampler2x>(src.raw() + dsp_sz)
            inst.os_x2 = os_src.read()
            inst_ptr.write(inst)
        }} else if f == 4u32 {{
            let os_src: std.ffi.Ptr<Oversampler4x> = std.ffi.Ptr.from_raw<Oversampler4x>(src.raw() + dsp_sz)
            inst.os_x4 = os_src.read()
            inst_ptr.write(inst)
        }} else if f == 8u32 {{
            let os_src: std.ffi.Ptr<Oversampler8x> = std.ffi.Ptr.from_raw<Oversampler8x>(src.raw() + dsp_sz)
            inst.os_x8 = os_src.read()
            inst_ptr.write(inst)
        }}
    }}
    1u32
}}
"#
            )
        } else {
            format!(
                r#"
@export("manifold_node_state_schema")
pub fn manifold_node_state_schema(handle: std.ffi.MutPtr<u8>) -> u64 {{
    if handle.is_null() {{ return 0u64 }}
    STATE_SCHEMA
}}

@export("manifold_node_state_size")
pub fn manifold_node_state_size(handle: std.ffi.MutPtr<u8>) -> std.ffi.CSize {{
    if handle.is_null() {{ return std.ffi.CSize.from_u64(0u64) }}
    std.ffi.CSize.from_u64(std.mem.size_of<{struct_name}>())
}}

@export("manifold_node_export_state")
pub fn manifold_node_export_state(
    handle: std.ffi.MutPtr<u8>,
    dst: std.ffi.MutPtr<u8>,
    cap: std.ffi.CSize
) -> std.ffi.CSize {{
    if handle.is_null() || dst.is_null() {{ return std.ffi.CSize.from_u64(0u64) }}
    let sz: u64 = std.mem.size_of<{struct_name}>()
    if cap.to_u64() < sz {{ return std.ffi.CSize.from_u64(0u64) }}
    provide {{ std.Unsafe }} {{
        let src: std.ffi.Ptr<u8> = std.ffi.Ptr.from_raw<u8>(handle.raw() + meta_bytes())
        let i: u64 = 0u64
        while i < sz {{
            dst.write_at(i, src.read_at(i))
            i += 1u64
        }}
    }}
    std.ffi.CSize.from_u64(sz)
}}

@export("manifold_node_import_state")
pub fn manifold_node_import_state(
    handle: std.ffi.MutPtr<u8>,
    schema: u64,
    src: std.ffi.Ptr<u8>,
    len: std.ffi.CSize
) -> u32 {{
    if handle.is_null() || src.is_null() {{ return 0u32 }}
    if schema != STATE_SCHEMA {{ return 0u32 }}
    let sz: u64 = std.mem.size_of<{struct_name}>()
    if len.to_u64() != sz {{ return 0u32 }}
    provide {{ std.Unsafe }} {{
        let dst: std.ffi.MutPtr<u8> = std.ffi.MutPtr.from_raw<u8>(handle.raw() + meta_bytes())
        let i: u64 = 0u64
        while i < sz {{
            dst.write_at(i, src.read_at(i))
            i += 1u64
        }}
    }}
    1u32
}}
"#
            )
        }
    } else {
        String::new()
    };
    let root_state_calls = if config.capabilities.transfers_live_state {
        "        let _ = manifold_node_state_schema(h)\n\
         \x20       let ssz = manifold_node_state_size(h)\n\
         \x20       let sp = manifold_node_buffer(ssz)\n\
         \x20       let _ = manifold_node_export_state(h, sp, ssz)\n\
         \x20       let _ = manifold_node_import_state(h, manifold_node_state_schema(h), std.ffi.Ptr.as_const<u8>(sp), ssz)\n"
    } else {
        ""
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
{os_init_locals}        let tail_samples: u32 = {tail_init_expr}
        let meta: InstanceMeta = InstanceMeta {{
            max_frames: mf,
            tail_samples: tail_samples,
            connected_in_mask: 0xffff_ffffu32,
            connected_out_mask: 0xffff_ffffu32,
            os_factor: {meta_os_factor},
        }}
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(raw_ptr.raw())
        meta_ptr.write(meta)
{body_write_lines}
        let buf_ptr: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(raw_ptr.raw() + header_bytes())
        fill_buf(buf_ptr, mf * {total_chans}u64, 0.0f32)
    }}
    raw_ptr
}}

@export("manifold_node_destroy")
pub fn manifold_node_destroy(handle: std.ffi.MutPtr<u8>) {{
    if handle.is_null() {{ return }}
    let total_bytes: u64 = provide {{ RtMem, std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let mf: u64 = meta_ptr.read().max_frames
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        dsp_drop(mut dsp)
        header_bytes() + mf * {total_chans}u64 * 4u64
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
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let meta: InstanceMeta = meta_ptr.read()
        let mf: u64 = meta.max_frames
        let req: u64 = frames.to_u64()
        let n: u64 = if req < mf {{ req }} else {{ mf }}
        let buf_base: u64 = handle.raw() + header_bytes()
{process_call}
    }}
    1u32
}}

@export("manifold_node_set_parameter")
pub fn manifold_node_set_parameter(handle: std.ffi.MutPtr<u8>, id: u32, value: f32) -> u32 {{
    if handle.is_null() {{ return 0u32 }}
    let ok: bool = provide {{ std.Unsafe }} {{
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        let res: bool = dsp_set_parameter(mut dsp, id, value)
        dsp_ptr.write(dsp)
        res
    }}
    if ok {{ 1u32 }} else {{ 0u32 }}
}}

@export("manifold_node_parameter_target")
pub fn manifold_node_parameter_target(handle: std.ffi.MutPtr<u8>, id: u32) -> f32 {{
    if handle.is_null() {{ return 0.0f32 / 0.0f32 }}
    provide {{ std.Unsafe }} {{
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        dsp_target_parameter(dsp_ptr.read(), id)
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
{reset_body}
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
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        meta_ptr.read().tail_samples
    }}
}}
{state_handoff_exports}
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
        manifold_node_set_port_masks(h, 0xffff_ffffu32, 0xffff_ffffu32)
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
{root_state_calls}        manifold_node_destroy(h)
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
{budget_inst_setup}{budget_const_casts}        zero_alloc_budget_check({budget_test_call_s})
{budget_asserts}{budget_drop_line}
    }}
    std.arena.SlabArena.free(move arena)
}}
"#,
        ctor_args = ctor_call_args.join(", "),
    )
    .unwrap();
}
