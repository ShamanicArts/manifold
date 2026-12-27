use manifold_node::SignalKind;
use syn::{FnArg, ImplItemFn, ItemFn, Pat, ReturnType, Type};

use super::*;

pub(super) fn emit_free_fn(
    func: &ItemFn,
    static_slice_caps: &HashMap<ElemType, usize>,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.reset_fn_scope(None);
    let name = func.sig.ident.to_string();

    let mut params = Vec::new();
    let mut mut_val_copies = String::new();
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
        let is_mut_binding = pi.mutability.is_some() && !is_mut;
        let inner_ty = match &*pt.ty {
            Type::Reference(r) => &*r.elem,
            other => other,
        };
        let Some(vt) = ValueType::from_syn(
            inner_ty,
            &ctx.int_consts,
            &ctx.helper_map,
            &ctx.type_aliases,
        ) else {
            return Err(LowerError::UnsupportedConstruct(format!(
                "param `{pname}` in `{name}` has unsupported type `{}`",
                type_summary(&pt.ty)
            )));
        };
        if is_mut_binding && vt.contains_heap(&ctx.helpers) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "by-value `mut` heap-owning param `{pname}` in `{name}` is unsupported"
            )));
        }
        ctx.var_types.insert(pname.clone(), vt);
        let bty = vt.blood_name(&ctx.helpers);
        if is_mut {
            params.push(format!("mut {pname}: {bty}"));
        } else {
            params.push(format!("{pname}: {bty}"));
            if is_mut_binding {
                let copy_name = format!("__mv_{pname}");
                ctx.local_renames.insert(pname.clone(), copy_name.clone());
                writeln!(mut_val_copies, "    let {copy_name}: {bty} = {pname}").unwrap();
            }
        }
    }

    let (ret_clause, ret_ty) = match &func.sig.output {
        ReturnType::Default => (String::new(), None),
        ReturnType::Type(_, ty) => {
            if let Some(vt) =
                ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
            {
                (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
            } else if let Type::Reference(r) = &**ty
                && r.mutability.is_none()
                && let Type::Slice(sl) = &*r.elem
                && let Some(elem) = ElemType::from_syn(&sl.elem, &ctx.helper_map)
                && let Some(&cap) = static_slice_caps.get(&elem)
            {
                let vt = ValueType::StaticSlice(elem, cap);
                (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "free fn `{name}` return type `{}`",
                    type_summary(ty)
                )));
            }
        }
    };

    ctx.current_fn_ret_ty = ret_ty;
    ctx.in_fn_tail_expr = true;
    writeln!(out, "@overflow(wrap)").unwrap();
    writeln!(out, "fn fn_{name}({}){ret_clause} {{", params.join(", ")).unwrap();
    out.push_str(&mut_val_copies);
    let body_res = lower_block(&func.block, ctx, 1, ret_ty);
    ctx.in_fn_tail_expr = false;
    let body = body_res?;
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
    let saved_port_plan = ctx.port_plan.clone();
    let has_planar_arrays = func.sig.inputs.iter().any(|arg| {
        matches!(
            arg,
            FnArg::Typed(pt)
                if is_planar_slice_array_ref(&pt.ty, false, &ctx.int_consts).is_some()
                    || is_planar_slice_array_ref(&pt.ty, true, &ctx.int_consts).is_some()
        )
    });
    if has_planar_arrays {
        ctx.port_plan.inputs.clear();
        ctx.port_plan.outputs.clear();
        ctx.port_plan.input_array_param = None;
        ctx.port_plan.transport_param = None;
        ctx.port_plan.frames_param = None;
    }
    let is_block_slice_io = has_planar_arrays
        || func
            .sig
            .inputs
            .iter()
            .any(|arg| matches!(arg, FnArg::Typed(pt) if is_f32_slice_ref(&pt.ty, true)));
    let mut params: Vec<String> = Vec::new();
    let mut has_slice_io = false;
    let mut has_slice_f32_param = false;
    let mut planar_in_idx = 0usize;
    let mut planar_out_idx = 0usize;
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
                    ctx.port_plan = saved_port_plan;
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "complex param pattern in `{hname}::{name}`"
                    )));
                };
                let pname = pi.ident.to_string();
                reject_reserved_ident(&pname, ctx, "parameter")?;
                if is_f32_slice_ref(&pt.ty, false) {
                    if is_block_slice_io {
                        has_slice_io = true;
                        ctx.input_buf_bindings.insert(pname.clone(), pname.clone());
                        params.push(format!("{pname}: std.ffi.Ptr<f32>"));
                    } else {
                        let len_name = format!("__len_{pname}");
                        ctx.slice_f32_params.insert(pname.clone(), len_name.clone());
                        params.push(format!("{pname}: std.ffi.Ptr<f32>"));
                        params.push(format!("{len_name}: u64"));
                        has_slice_f32_param = true;
                    }
                    continue;
                }
                if is_f32_slice_ref(&pt.ty, true) {
                    has_slice_io = true;
                    ctx.output_buf_bindings.insert(pname.clone(), pname.clone());
                    params.push(format!("{pname}: std.ffi.MutPtr<f32>"));
                    continue;
                }
                if let Some(k) = is_planar_slice_array_ref(&pt.ty, false, &ctx.int_consts) {
                    has_slice_io = true;
                    let mut ptrs = Vec::with_capacity(k);
                    for c in 0..k {
                        let ptr = format!("__hpi_{planar_in_idx}_{c}");
                        ctx.input_buf_bindings.insert(ptr.clone(), ptr.clone());
                        params.push(format!("{ptr}: std.ffi.Ptr<f32>"));
                        ptrs.push(ptr);
                    }
                    ctx.port_plan.inputs.push(PortSlot {
                        signal: if k == 4 {
                            SignalKind::Ambisonics
                        } else {
                            SignalKind::Audio
                        },
                        rust_param: pname,
                        is_optional: false,
                        chan_count: k,
                        slot_offset: 0,
                        blood_ptrs: ptrs,
                    });
                    planar_in_idx += 1;
                    continue;
                }
                if let Some(k) = is_planar_slice_array_ref(&pt.ty, true, &ctx.int_consts) {
                    has_slice_io = true;
                    let mut ptrs = Vec::with_capacity(k);
                    for c in 0..k {
                        let ptr = format!("__hpo_{planar_out_idx}_{c}");
                        ctx.output_buf_bindings.insert(ptr.clone(), ptr.clone());
                        params.push(format!("{ptr}: std.ffi.MutPtr<f32>"));
                        ptrs.push(ptr);
                    }
                    ctx.port_plan.outputs.push(PortSlot {
                        signal: if k == 4 {
                            SignalKind::Ambisonics
                        } else {
                            SignalKind::Audio
                        },
                        rust_param: pname,
                        is_optional: false,
                        chan_count: k,
                        slot_offset: 0,
                        blood_ptrs: ptrs,
                    });
                    planar_out_idx += 1;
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
                    let Some(v) = ValueType::from_syn(
                        &pt.ty,
                        &ctx.int_consts,
                        &ctx.helper_map,
                        &ctx.type_aliases,
                    ) else {
                        ctx.port_plan = saved_port_plan;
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
        ctx.var_types
            .insert("frames".to_string(), ValueType::Elem(ElemType::U64));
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
            } else if let Some(vt) =
                ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
            {
                (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
            } else {
                ctx.port_plan = saved_port_plan;
                return Err(LowerError::UnsupportedConstruct(format!(
                    "unsupported return type `{}` in `{hname}::{name}`",
                    type_summary(ty)
                )));
            }
        }
    };

    let helper_owns_heap = ctx.helpers[hidx].owns_heap;
    let is_helper_ctor = matches!(&func.sig.output, ReturnType::Type(_, ty) if is_self_type(ty, &hname))
        && func
            .sig
            .inputs
            .first()
            .is_none_or(|a| !matches!(a, FnArg::Receiver(_)));
    ctx.current_fn_ret_ty = ret_ty;
    ctx.in_ctor = is_helper_ctor;
    ctx.in_ctor_return_expr = is_helper_ctor;
    let needs_clause = if helper_owns_heap && is_helper_ctor {
        " needs { RtMem, std.Unsafe }"
    } else if has_slice_io || has_slice_f32_param || helper_owns_heap {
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
    ctx.port_plan = saved_port_plan;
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
    allow_rtmem: bool,
) -> Result<(), LowerError> {
    ctx.reset_fn_scope(None);

    if let Some(sig) =
        detect_planar_helper_sig(func, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
    {
        let (ret_clause, ret_ty) = match &func.sig.output {
            ReturnType::Default => (String::new(), None),
            ReturnType::Type(_, ty) => {
                if let Some(vt) =
                    ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
                {
                    (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
                } else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported return type `{}` in stereo planar method `{name}`",
                        type_summary(ty)
                    )));
                }
            }
        };
        let saved_port_plan = ctx.port_plan.clone();
        ctx.port_plan.inputs.clear();
        ctx.port_plan.outputs.clear();
        ctx.port_plan.input_array_param = None;
        if let Some(ref in_param) = sig.in_param {
            ctx.port_plan.inputs.push(PortSlot {
                signal: SignalKind::Audio,
                slot_offset: 0,
                chan_count: 2,
                rust_param: in_param.clone(),
                blood_ptrs: vec!["in_l".to_string(), "in_r".to_string()],
                is_optional: false,
            });
        }
        if let Some(ref opt_in_param) = sig.opt_in_param {
            ctx.port_plan.inputs.push(PortSlot {
                signal: SignalKind::Audio,
                slot_offset: 2,
                chan_count: 2,
                rust_param: opt_in_param.clone(),
                blood_ptrs: vec!["in2_l".to_string(), "in2_r".to_string()],
                is_optional: true,
            });
        }
        if let Some(ref out_param) = sig.out_param {
            ctx.port_plan.outputs.push(PortSlot {
                signal: SignalKind::Audio,
                slot_offset: 0,
                chan_count: 2,
                rust_param: out_param.clone(),
                blood_ptrs: vec!["out_l".to_string(), "out_r".to_string()],
                is_optional: false,
            });
        }
        ctx.current_fn_is_process_planar = true;
        ctx.current_fn_ret_ty = ret_ty;
        ctx.input_buf_bindings.clear();
        ctx.output_buf_bindings.clear();
        let mut params = Vec::new();
        if sig.self_is_mut {
            params.push(format!("mut __self: {}", ctx.struct_name));
        } else {
            params.push(format!("__self: {}", ctx.struct_name));
        }
        for p in &sig.params {
            match &p.kind {
                PlanarHelperParamKind::InputStereo => {
                    params.push("in_l: std.ffi.Ptr<f32>".to_string());
                    params.push("in_r: std.ffi.Ptr<f32>".to_string());
                }
                PlanarHelperParamKind::OptInputStereo => {
                    params.push("in2_l: std.ffi.Ptr<f32>".to_string());
                    params.push("in2_r: std.ffi.Ptr<f32>".to_string());
                }
                PlanarHelperParamKind::OutputStereo => {
                    params.push("out_l: std.ffi.MutPtr<f32>".to_string());
                    params.push("out_r: std.ffi.MutPtr<f32>".to_string());
                }
                PlanarHelperParamKind::Value { vt, is_mut } => {
                    reject_reserved_ident(&p.name, ctx, "parameter")?;
                    ctx.var_types.insert(p.name.clone(), *vt);
                    if *is_mut {
                        params.push(format!("mut {}: {}", p.name, vt.blood_name(&ctx.helpers)));
                    } else {
                        params.push(format!("{}: {}", p.name, vt.blood_name(&ctx.helpers)));
                    }
                }
            }
        }
        ctx.var_types
            .insert("frames".to_string(), ValueType::Elem(ElemType::U64));
        params.push("frames: u64".to_string());
        writeln!(out, "@overflow(wrap)").unwrap();
        writeln!(
            out,
            "fn dsp_{name}({}){ret_clause} needs {{ std.Unsafe }} {{",
            params.join(", ")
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
    let mut has_slice_f32_param = false;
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
                let inner_ty = match &*pt.ty {
                    Type::Reference(r) => &*r.elem,
                    other => other,
                };
                if is_self_type(inner_ty, &ctx.struct_name) {
                    ctx.local_self_vars.insert(pname.clone());
                    if is_mut_param {
                        params.push(format!("mut {pname}: {}", ctx.struct_name));
                    } else {
                        params.push(format!("{pname}: {}", ctx.struct_name));
                    }
                } else if is_f32_slice_ref(&pt.ty, false) {
                    let len_name = format!("__len_{pname}");
                    ctx.slice_f32_params.insert(pname.clone(), len_name.clone());
                    params.push(format!("{pname}: std.ffi.Ptr<f32>"));
                    params.push(format!("{len_name}: u64"));
                    has_slice_f32_param = true;
                } else if let Some(vt) =
                    ValueType::from_syn(&pt.ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
                {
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
            } else if let Some(vt) =
                ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
            {
                (format!(" -> {}", vt.blood_name(&ctx.helpers)), Some(vt))
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "unsupported return type `{}` in `{name}`",
                    type_summary(ty)
                )));
            }
        }
    };

    let is_ctor_fn = matches!(&func.sig.output, ReturnType::Type(_, ty) if is_self_type(ty, &ctx.struct_name))
        && func
            .sig
            .inputs
            .first()
            .is_none_or(|a| !matches!(a, FnArg::Receiver(_)));
    ctx.current_fn_ret_ty = ret_ty;
    ctx.in_ctor = is_ctor_fn;
    ctx.in_ctor_return_expr = is_ctor_fn;
    ctx.in_fn_tail_expr = true;
    ctx.in_rtmem_method = allow_rtmem;
    let needs_clause = if (ctx.uses_ring && is_ctor_fn) || allow_rtmem {
        " needs { RtMem, std.Unsafe }"
    } else if has_slice_f32_param || ctx.uses_ring {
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
    let body_res = lower_block(&func.block, ctx, 1, ret_ty);
    ctx.in_fn_tail_expr = false;
    ctx.in_rtmem_method = false;
    let body = body_res?;
    out.push_str(&body);
    writeln!(out, "}}\n").unwrap();
    Ok(())
}

pub(super) fn emit_drain_midi_method(
    func: &ImplItemFn,
    ctx: &mut EmitCtx,
    out: &mut String,
) -> Result<(), LowerError> {
    ctx.reset_fn_scope(None);
    let out_param = match func.sig.inputs.get(1) {
        Some(FnArg::Typed(pt)) => match &*pt.pat {
            Pat::Ident(pi) => pi.ident.to_string(),
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex param pattern in `drain_midi_output`".into(),
                ));
            }
        },
        _ => {
            return Err(LowerError::UnsupportedConstruct(
                "`drain_midi_output` missing output slice param".into(),
            ));
        }
    };
    reject_reserved_ident(&out_param, ctx, "drain_midi_output param")?;
    ctx.midi_out_param = Some((
        out_param,
        "__midi_words".to_string(),
        "__midi_cap".to_string(),
    ));
    ctx.current_fn_ret_ty = Some(ValueType::Elem(ElemType::U64));
    writeln!(out, "@overflow(wrap)").unwrap();
    writeln!(
        out,
        "fn dsp_drain_midi_output(mut __self: {}, __midi_words: std.ffi.MutPtr<u32>, __midi_cap: u64) -> u64 needs {{ std.Unsafe }} {{",
        ctx.struct_name
    )
    .unwrap();
    let body = lower_block(&func.block, ctx, 1, Some(ValueType::Elem(ElemType::U64)))?;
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
        if !inp.is_optional && inp.blood_ptrs.len() == 1 && !inp.rust_param.is_empty() {
            ctx.scope
                .input_buf_bindings
                .insert(inp.rust_param.clone(), inp.blood_ptrs[0].clone());
        }
        for ptr_name in &inp.blood_ptrs {
            ctx.scope
                .input_buf_bindings
                .insert(ptr_name.clone(), ptr_name.clone());
        }
    }
    for outp in &ctx.port_plan.outputs {
        if !outp.is_optional && outp.blood_ptrs.len() == 1 && !outp.rust_param.is_empty() {
            ctx.scope
                .output_buf_bindings
                .insert(outp.rust_param.clone(), outp.blood_ptrs[0].clone());
        }
        for ptr_name in &outp.blood_ptrs {
            ctx.scope
                .output_buf_bindings
                .insert(ptr_name.clone(), ptr_name.clone());
        }
    }
    ctx.current_fn_is_process_planar = true;
    ctx.var_types
        .insert("frames".into(), ValueType::Elem(ElemType::U64));

    let mut params = vec![format!("mut __self: {}", ctx.struct_name)];
    if let Some(tparam) = ctx.port_plan.transport_param.clone() {
        if tparam == "_" {
            params.push("_transport: TransportState".to_string());
        } else {
            reject_reserved_ident(&tparam, ctx, "transport parameter")?;
            ctx.var_types
                .insert(tparam.clone(), ValueType::Elem(ElemType::TransportState));
            params.push(format!("{tparam}: TransportState"));
        }
    }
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
    let mut frames_alias = String::new();
    if let Some(fp) = ctx.port_plan.frames_param.clone()
        && fp != "frames"
        && fp != "_"
    {
        reject_reserved_ident(&fp, ctx, "frames parameter")?;
        ctx.var_types
            .insert(fp.clone(), ValueType::Elem(ElemType::U64));
        writeln!(frames_alias, "    let {fp}: u64 = frames").unwrap();
    }

    writeln!(out, "@overflow(wrap)").unwrap();
    writeln!(
        out,
        "fn dsp_process_planar({}) needs {{ std.Unsafe }} {{",
        params.join(", ")
    )
    .unwrap();
    out.push_str(&frames_alias);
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
    planar_method_name: &str,
    port_plan: &PortPlan,
    meter: LowerMeterSpec<'_>,
    meter_returns_opt: bool,
    has_latency_method: bool,
    tail_method_is_u64: bool,
    has_send_event_method: bool,
    has_drain_midi: bool,
    uses_transport: bool,
    has_apply_host_transport: bool,
    has_apply_command: bool,
    resource_takes_meta: &[bool],
    uses_ring: bool,
    ctor_sr_type: Option<ElemType>,
    oversample_wrap: Option<OversampleWrapSpec>,
    live_state_transfer: Option<LiveStateTransferSpec<'_>>,
    out: &mut String,
) {
    let total_chans = port_plan.total_chans.max(1);
    let has_partials_port = port_plan
        .inputs
        .iter()
        .any(|i| i.signal == SignalKind::Partials)
        || port_plan
            .outputs
            .iter()
            .any(|o| o.signal == SignalKind::Partials);
    let plane_floats_fn = if has_partials_port {
        "\nfn plane_floats(mf: u64) -> u64 {\n    if mf < 131u64 { 131u64 } else { mf }\n}"
    } else {
        "\nfn plane_floats(mf: u64) -> u64 {\n    mf\n}"
    };

    // Emit active-only oversampled block runners when wrapped in Manifold's `OversampleStage`.
    // Each factor (`1x`, `2x`, `4x`, `8x`) operates ONLY on `dsp` and its own single active
    // oversampler — zero 11 KB `Instance` struct, zero unused filter initializations/copies!
    if let Some(os_spec) = oversample_wrap {
        let kernel_call = match os_spec.kernel {
            OversampleKernelKind::SampleArray2 => {
                "dsp_process_sample(mut dsp, sample)".to_string()
            }
            OversampleKernelKind::FrameTuple2 => {
                "{ let __kf: (f32, f32) = dsp_process_frame(mut dsp, sample[0u64], sample[1u64])\n [__kf.0, __kf.1] }".to_string()
            }
        };
        let skip_1x = if os_spec.has_skip {
            "    if dsp_skip(mut dsp, in_l, in_r, frames) {\n\
             \x20       fill_buf(out_l, frames, 0.0f32)\n\
             \x20       fill_buf(out_r, frames, 0.0f32)\n\
             \x20       dsp_reset(mut dsp)\n\
             \x20       return\n\
             \x20   }\n"
        } else {
            ""
        };
        let skip_2x = if os_spec.has_skip {
            "    if dsp_skip(mut dsp, in_l, in_r, frames) {\n\
             \x20       fill_buf(out_l, frames, 0.0f32)\n\
             \x20       fill_buf(out_r, frames, 0.0f32)\n\
             \x20       dsp_reset(mut dsp)\n\
             \x20       oversampler2x_reset(mut os)\n\
             \x20       return\n\
             \x20   }\n"
        } else {
            ""
        };
        let skip_4x = if os_spec.has_skip {
            "    if dsp_skip(mut dsp, in_l, in_r, frames) {\n\
             \x20       fill_buf(out_l, frames, 0.0f32)\n\
             \x20       fill_buf(out_r, frames, 0.0f32)\n\
             \x20       dsp_reset(mut dsp)\n\
             \x20       oversampler4x_reset(mut os)\n\
             \x20       return\n\
             \x20   }\n"
        } else {
            ""
        };
        let skip_8x = if os_spec.has_skip {
            "    if dsp_skip(mut dsp, in_l, in_r, frames) {\n\
             \x20       fill_buf(out_l, frames, 0.0f32)\n\
             \x20       fill_buf(out_r, frames, 0.0f32)\n\
             \x20       dsp_reset(mut dsp)\n\
             \x20       oversampler8x_reset(mut os)\n\
             \x20       return\n\
             \x20   }\n"
        } else {
            ""
        };
        let settle_block = if os_spec.has_settle {
            "    dsp_settle(mut dsp, in_l, in_r, frames)\n"
        } else {
            ""
        };
        let fn_1x_body = if os_spec.has_planar {
            "    dsp_process_planar(mut dsp, in_l, in_r, out_l, out_r, frames)\n".to_string()
        } else {
            format!(
                "{skip_1x}    let i: u64 = 0u64\n\
                 \x20   while i < frames {{\n\
                 \x20       let y: [f32; 2] = os_run_kernel(mut dsp, [in_l.read_at(i), in_r.read_at(i)])\n\
                 \x20       out_l.write_at(i, y[0u64])\n\
                 \x20       out_r.write_at(i, y[1u64])\n\
                 \x20       i += 1u64\n\
                 \x20   }}\n\
                 {settle_block}"
            )
        };
        writeln!(
            out,
            r#"@inline @overflow(wrap)
fn os_run_kernel(mut dsp: {struct_name}, sample: [f32; 2]) -> [f32; 2] {{
    {kernel_call}
}}

@inline @overflow(wrap)
fn os_x4_process_2x(mut dsp: {struct_name}, mut os: Oversampler4x, sample: [f32; 2]) -> [f32; 2] {{
    let delayed: [f32; 2] = os.align
    os.align = sample
    let up: [[f32; 2]; 2] = os_interp_process(mut os.up2, delayed)
    let first: [f32; 2] = os_run_kernel(mut dsp, up[0u64])
    let second: [f32; 2] = os_run_kernel(mut dsp, up[1u64])
    os_decim_process(mut os.down2, first, second)
}}

@inline @overflow(wrap)
fn os_x8_process_4x(mut dsp: {struct_name}, mut os: Oversampler8x, sample: [f32; 2]) -> [f32; 2] {{
    let delayed: [f32; 2] = os.align4
    os.align4 = sample
    let up: [[f32; 2]; 2] = os_interp_process(mut os.up3, delayed)
    let first: [f32; 2] = os_run_kernel(mut dsp, up[0u64])
    let second: [f32; 2] = os_run_kernel(mut dsp, up[1u64])
    os_decim_process(mut os.down3, first, second)
}}

@inline @overflow(wrap)
fn os_x8_process_2x(mut dsp: {struct_name}, mut os: Oversampler8x, sample: [f32; 2]) -> [f32; 2] {{
    let up: [[f32; 2]; 2] = os_interp_process(mut os.up2, sample)
    let first: [f32; 2] = os_x8_process_4x(mut dsp, mut os, up[0u64])
    let second: [f32; 2] = os_x8_process_4x(mut dsp, mut os, up[1u64])
    os_decim_process(mut os.down2, first, second)
}}

@overflow(wrap)
fn os_process_1x(
    mut dsp: {struct_name},
    in_l: std.ffi.Ptr<f32>,
    in_r: std.ffi.Ptr<f32>,
    out_l: std.ffi.MutPtr<f32>,
    out_r: std.ffi.MutPtr<f32>,
    frames: u64
) needs {{ std.Unsafe }} {{
{fn_1x_body}}}

@overflow(wrap)
fn os_process_2x(
    mut dsp: {struct_name},
    mut os: Oversampler2x,
    in_l: std.ffi.Ptr<f32>,
    in_r: std.ffi.Ptr<f32>,
    out_l: std.ffi.MutPtr<f32>,
    out_r: std.ffi.MutPtr<f32>,
    frames: u64
) needs {{ std.Unsafe }} {{
{skip_2x}    let i: u64 = 0u64
    while i < frames {{
        let up: [[f32; 2]; 2] = os_interp_process(mut os.up, [in_l.read_at(i), in_r.read_at(i)])
        let first: [f32; 2] = os_run_kernel(mut dsp, up[0u64])
        let second: [f32; 2] = os_run_kernel(mut dsp, up[1u64])
        let y: [f32; 2] = os_decim_process(mut os.down, first, second)
        out_l.write_at(i, y[0u64])
        out_r.write_at(i, y[1u64])
        i += 1u64
    }}
{settle_block}}}

@overflow(wrap)
fn os_process_4x(
    mut dsp: {struct_name},
    mut os: Oversampler4x,
    in_l: std.ffi.Ptr<f32>,
    in_r: std.ffi.Ptr<f32>,
    out_l: std.ffi.MutPtr<f32>,
    out_r: std.ffi.MutPtr<f32>,
    frames: u64
) needs {{ std.Unsafe }} {{
{skip_4x}    let i: u64 = 0u64
    while i < frames {{
        let up: [[f32; 2]; 2] = os_interp_process(mut os.up1, [in_l.read_at(i), in_r.read_at(i)])
        let first: [f32; 2] = os_x4_process_2x(mut dsp, mut os, up[0u64])
        let second: [f32; 2] = os_x4_process_2x(mut dsp, mut os, up[1u64])
        let y: [f32; 2] = os_decim_process(mut os.down1, first, second)
        out_l.write_at(i, y[0u64])
        out_r.write_at(i, y[1u64])
        i += 1u64
    }}
{settle_block}}}

@overflow(wrap)
fn os_process_8x(
    mut dsp: {struct_name},
    mut os: Oversampler8x,
    in_l: std.ffi.Ptr<f32>,
    in_r: std.ffi.Ptr<f32>,
    out_l: std.ffi.MutPtr<f32>,
    out_r: std.ffi.MutPtr<f32>,
    frames: u64
) needs {{ std.Unsafe }} {{
{skip_8x}    let i: u64 = 0u64
    while i < frames {{
        let up: [[f32; 2]; 2] = os_interp_process(mut os.up1, [in_l.read_at(i), in_r.read_at(i)])
        let first: [f32; 2] = os_x8_process_2x(mut dsp, mut os, up[0u64])
        let second: [f32; 2] = os_x8_process_2x(mut dsp, mut os, up[1u64])
        let y: [f32; 2] = os_decim_process(mut os.down1, first, second)
        out_l.write_at(i, y[0u64])
        out_r.write_at(i, y[1u64])
        i += 1u64
    }}
{settle_block}}}
"#
        )
        .unwrap();
    }

    let midi_bytes_expr = if has_drain_midi {
        "align16(64u64 * 6u64 * 4u64)"
    } else {
        "0u64"
    };
    let layout_fns = if oversample_wrap.is_some() {
        format!(
            r#"fn align16(sz: u64) -> u64 {{
    ((sz + 15u64) / 16u64) * 16u64
}}

fn meta_bytes() -> u64 {{
    align16(std.mem.size_of<InstanceMeta>())
}}

fn dsp_bytes_aligned() -> u64 {{
    align16(std.mem.size_of<{struct_name}>())
}}

fn os_raw_size_for(f: u32) -> u64 {{
    if f == 2u32 {{ std.mem.size_of<Oversampler2x>() }}
    else if f == 4u32 {{ std.mem.size_of<Oversampler4x>() }}
    else if f == 8u32 {{ std.mem.size_of<Oversampler8x>() }}
    else {{ 0u64 }}
}}

fn midi_out_offset_for(f: u32) -> u64 {{
    meta_bytes() + dsp_bytes_aligned() + align16(os_raw_size_for(f))
}}

fn header_bytes_for(f: u32) -> u64 {{
    midi_out_offset_for(f) + {midi_bytes_expr}
}}"#
        )
    } else {
        format!(
            r#"fn align16(sz: u64) -> u64 {{
    ((sz + 15u64) / 16u64) * 16u64
}}

fn meta_bytes() -> u64 {{
    align16(std.mem.size_of<InstanceMeta>())
}}

fn dsp_bytes_aligned() -> u64 {{
    align16(std.mem.size_of<{struct_name}>())
}}

fn midi_out_offset_for(_f: u32) -> u64 {{
    meta_bytes() + dsp_bytes_aligned()
}}

fn header_bytes_for(_f: u32) -> u64 {{
    meta_bytes() + dsp_bytes_aligned() + {midi_bytes_expr}
}}"#
        )
    };

    writeln!(
        out,
        r#"{layout_fns}{plane_floats_fn}

@export("manifold_node_abi_version")
pub fn manifold_node_abi_version() -> u32 {{ 1u32 }}

@export("manifold_node_buffer")
pub fn manifold_node_buffer(len: std.ffi.CSize) -> std.ffi.MutPtr<u8> {{
    provide {{ RtMem }} {{ RtMem.scratch(len) }}
}}

@export("manifold_node_resource_buffer")
pub fn manifold_node_resource_buffer(len: std.ffi.CSize) -> std.ffi.MutPtr<f32> {{
    if len.to_u64() > 57601024u64 {{ return std.ffi.MutPtr.null<f32>() }}
    provide {{ RtMem }} {{
        let bytes: u64 = len.to_u64() * 4u64
        let raw: std.ffi.MutPtr<u8> = RtMem.scratch(std.ffi.CSize.from_u64(bytes))
        if raw.is_null() {{ return std.ffi.MutPtr.null<f32>() }}
        std.ffi.MutPtr.from_raw<f32>(raw.raw())
    }}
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
    let os_factor_pre_alloc = if let Some(os_spec) = oversample_wrap {
        let def = os_spec.default_factor;
        format!(
            "    let os_factor: u32 = provide {{ std.Unsafe }} {{\n\
             \x20       let os_raw: i32 = std.f32.round(parse_json_f32(cfg_ptr, cfg_len.to_u64(), \"oversample\", {def}.0f32)).to_i32()\n\
             \x20       if os_raw == 8i32 {{ 8u32 }} else if os_raw == 4i32 {{ 4u32 }} else if os_raw == 2i32 {{ 2u32 }} else if os_raw == 1i32 {{ 1u32 }} else {{ {def}u32 }}\n\
             \x20   }}\n"
        )
    } else {
        "    let os_factor: u32 = 0u32\n".to_string()
    };
    let mut ctor_call_args = if oversample_wrap.is_some() {
        writeln!(
            ctor_setup,
            "        let eff_sr: f32 = sample_rate * os_factor.to_f32()"
        )
        .unwrap();
        match ctor_sr_type {
            Some(ElemType::F64) => vec!["eff_sr.to_f64()".to_string()],
            _ => vec!["eff_sr".to_string()],
        }
    } else {
        match ctor_sr_type {
            Some(ElemType::F32) => vec!["sample_rate".to_string()],
            Some(ElemType::F64) => vec!["sample_rate.to_f64()".to_string()],
            _ => Vec::new(),
        }
    };
    for (idx, binding) in config.ctor_args.iter().enumerate() {
        let vname = format!("arg_{idx}");
        if let Some(key) = &binding.config_key {
            let def_f32 = binding.default_blood.clone();
            if binding.blood_type == "bool" {
                let def_num = if def_f32 == "true" {
                    "1.0f32"
                } else if def_f32 == "false" {
                    "0.0f32"
                } else {
                    def_f32.as_str()
                };
                writeln!(
                    ctor_setup,
                    "        let {vname}: bool = parse_json_f32(cfg_ptr, clen, {key:?}, {def_num}) >= 0.5f32"
                )
                .unwrap();
            } else if let Some((lo, hi)) = binding.clamp_range {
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
        } else if binding.default_blood == "__max_frames__" {
            writeln!(ctor_setup, "        let {vname}: u64 = mf").unwrap();
        } else if binding.default_blood == "__max_frames_min_4096__" {
            writeln!(
                ctor_setup,
                "        let {vname}: u64 = max_u64(mf, 4096u64)"
            )
            .unwrap();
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

    let ctor_fn_name = format!("dsp_{}", config.ctor_method.unwrap_or("new"));
    let _ = uses_ring;
    let create_provide = "provide { RtMem, std.Unsafe }";

    let process_call = if oversample_wrap.is_some() {
        let os_transport_call = if has_apply_host_transport {
            "        dsp_apply_host_transport(mut dsp, meta.transport)\n"
        } else {
            ""
        };
        format!(
            "        if (meta.connected_in_mask & 1u32) == 0u32 || (meta.connected_out_mask & 1u32) == 0u32 {{ return 0u32 }}\n\
             \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       let dsp: {struct_name} = dsp_ptr.read()\n\
             {os_transport_call}\
             \x20       let in_l: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base)\n\
             \x20       let in_r: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(buf_base + 1u64 * pf * 4u64)\n\
             \x20       let out_l: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + 2u64 * pf * 4u64)\n\
             \x20       let out_r: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + 3u64 * pf * 4u64)\n\
             \x20       let os_base: u64 = handle.raw() + meta_bytes() + dsp_bytes_aligned()\n\
             \x20       if meta.os_factor == 1u32 {{\n\
             \x20           os_process_1x(mut dsp, in_l, in_r, out_l, out_r, n)\n\
             \x20       }} else if meta.os_factor == 2u32 {{\n\
             \x20           let os_ptr: std.ffi.MutPtr<Oversampler2x> = std.ffi.MutPtr.from_raw<Oversampler2x>(os_base)\n\
             \x20           let os: Oversampler2x = os_ptr.read()\n\
             \x20           os_process_2x(mut dsp, mut os, in_l, in_r, out_l, out_r, n)\n\
             \x20           os_ptr.write(os)\n\
             \x20       }} else if meta.os_factor == 4u32 {{\n\
             \x20           let os_ptr: std.ffi.MutPtr<Oversampler4x> = std.ffi.MutPtr.from_raw<Oversampler4x>(os_base)\n\
             \x20           let os: Oversampler4x = os_ptr.read()\n\
             \x20           os_process_4x(mut dsp, mut os, in_l, in_r, out_l, out_r, n)\n\
             \x20           os_ptr.write(os)\n\
             \x20       }} else {{\n\
             \x20           let os_ptr: std.ffi.MutPtr<Oversampler8x> = std.ffi.MutPtr.from_raw<Oversampler8x>(os_base)\n\
             \x20           let os: Oversampler8x = os_ptr.read()\n\
             \x20           os_process_8x(mut dsp, mut os, in_l, in_r, out_l, out_r, n)\n\
             \x20           os_ptr.write(os)\n\
             \x20       }}\n\
             \x20       dsp_ptr.write(dsp)"
        )
    } else if port_plan.is_partials_output_node {
        let mut lines = String::new();
        writeln!(
            lines,
            "        if (meta.connected_out_mask & 1u32) == 0u32 {{ return 0u32 }}\n\
             \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       let dsp: {struct_name} = dsp_ptr.read()"
        )
        .unwrap();
        let mut call_args = vec![if port_plan.partials_process_mut_self {
            "mut dsp".to_string()
        } else {
            "dsp".to_string()
        }];
        for (pidx, inp) in port_plan.inputs.iter().enumerate() {
            let bit = 1u32 << pidx;
            let slot = inp.slot_offset;
            match inp.signal {
                SignalKind::Partials => {
                    writeln!(
                        lines,
                        "        let __pin_{pidx}: (bool, PartialSet) = if (meta.connected_in_mask & {bit}u32) != 0u32 {{\n\
                         \x20           let __up_{pidx}: (bool, u32, PartialSet) = unpack_partial_set(std.ffi.Ptr.from_raw<f32>(buf_base + {slot}u64 * pf * 4u64))\n\
                         \x20           (__up_{pidx}.0, __up_{pidx}.2)\n\
                         \x20       }} else {{\n\
                         \x20           (false, partial_set_default())\n\
                         \x20       }}"
                    )
                    .unwrap();
                    call_args.push(format!("__pin_{pidx}"));
                }
                SignalKind::Control => {
                    writeln!(
                        lines,
                        "        let __cin_{pidx}: f32 = if (meta.connected_in_mask & {bit}u32) != 0u32 && n > 0u64 {{\n\
                         \x20           std.ffi.Ptr.from_raw<f32>(buf_base + {slot}u64 * pf * 4u64).read_at(0u64)\n\
                         \x20       }} else {{\n\
                         \x20           0.0f32\n\
                         \x20       }}"
                    )
                    .unwrap();
                    call_args.push(format!("__cin_{pidx}"));
                }
                _ => {}
            }
        }
        let out_slot = port_plan.outputs[0].slot_offset;
        writeln!(
            lines,
            "        let __pout: PartialSet = dsp_{planar_method_name}({})\n\
             \x20       let __pout_ptr: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + {out_slot}u64 * pf * 4u64)\n\
             \x20       pack_partial_set(__pout, meta.partials_rev, __pout_ptr)",
            call_args.join(", ")
        )
        .unwrap();
        if port_plan.partials_process_mut_self {
            write!(lines, "        dsp_ptr.write(dsp)").unwrap();
        }
        lines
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
        if let Some(hook) = &config.partials_input_hook {
            let pidx = hook.port_idx;
            let bit = 1u32 << pidx;
            let slot = port_plan.inputs[pidx].slot_offset;
            writeln!(
                lines,
                "        if (meta.connected_in_mask & {bit}u32) != 0u32 {{\n\
                 \x20           let __up: (bool, u32, PartialSet) = unpack_partial_set(std.ffi.Ptr.from_raw<f32>(buf_base + {slot}u64 * pf * 4u64))\n\
                 \x20           if __up.0 && __up.1 != meta.seen_partials_rev {{\n\
                 \x20               meta.seen_partials_rev = __up.1\n\
                 \x20               meta_ptr.write(meta)\n\
                 \x20               let _ = dsp_{}(mut dsp, __up.2)\n\
                 \x20           }}\n\
                 \x20       }}",
                hook.method
            )
            .unwrap();
        }
        if has_apply_host_transport {
            writeln!(
                lines,
                "        dsp_apply_host_transport(mut dsp, meta.transport)"
            )
            .unwrap();
        }
        let mut args = vec!["mut dsp".to_string()];
        if port_plan.transport_param.is_some() {
            args.push("meta.transport".to_string());
        }
        for (pidx, inp) in port_plan.inputs.iter().enumerate() {
            let bit = 1u32 << pidx;
            for (c, ptr_name) in inp.blood_ptrs.iter().enumerate() {
                let ptr_expr = if inp.signal == SignalKind::Ambisonics {
                    // Canonical `manifold-node-v1` FOA layout: 4 contiguous planes `[W, Y, Z, X]`
                    // of stride `n` (current block `frames`) starting at `slot_offset * pf`.
                    let base_slot = inp.slot_offset;
                    format!(
                        "std.ffi.Ptr.from_raw<f32>(buf_base + {base_slot}u64 * pf * 4u64 + {c}u64 * n * 4u64)"
                    )
                } else {
                    let slot = inp.slot_offset + c;
                    format!("std.ffi.Ptr.from_raw<f32>(buf_base + {slot}u64 * pf * 4u64)")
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
                        "std.ffi.MutPtr.from_raw<f32>(buf_base + {base_slot}u64 * pf * 4u64 + {c}u64 * n * 4u64)"
                    )
                } else {
                    let slot = outp.slot_offset + c;
                    format!("std.ffi.MutPtr.from_raw<f32>(buf_base + {slot}u64 * pf * 4u64)")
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
        if let Some(bco) = &config.buffered_control_outputs {
            let bf = &bco.buf_field;
            let sf = &bco.stride_field;
            writeln!(
                lines,
                "        let __bco_buf: F32Buf = dsp.{bf}\n\
                 \x20       let __bco_stride: u64 = dsp.{sf}\n\
                 \x20       let __bco_copy: u64 = min_u64(n, __bco_stride)"
            )
            .unwrap();
            for (pidx, outp) in port_plan.outputs.iter().enumerate() {
                let bit = 1u32 << pidx;
                let slot = outp.slot_offset;
                writeln!(
                    lines,
                    "        if (meta.connected_out_mask & {bit}u32) != 0u32 {{\n\
                     \x20           let __bco_dst: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(buf_base + {slot}u64 * pf * 4u64)\n\
                     \x20           let __bco_base: u64 = {pidx}u64 * __bco_stride\n\
                     \x20           let __bco_k: u64 = 0u64\n\
                     \x20           while __bco_k < __bco_copy {{\n\
                     \x20               __bco_dst.write_at(__bco_k, f32_buf_get(__bco_buf, __bco_base + __bco_k))\n\
                     \x20               __bco_k += 1u64\n\
                     \x20           }}\n\
                     \x20           while __bco_k < n {{\n\
                     \x20               __bco_dst.write_at(__bco_k, 0.0f32)\n\
                     \x20               __bco_k += 1u64\n\
                     \x20           }}\n\
                     \x20       }}"
                )
                .unwrap();
            }
        }
        write!(lines, "        dsp_ptr.write(dsp)").unwrap();
        lines
    };

    let unwrap_meter = |call: String| -> String {
        if meter_returns_opt {
            format!(
                "let __mv: (bool, f32) = {call}\n        if __mv.0 {{ __mv.1 }} else {{ 0.0f32 / 0.0f32 }}"
            )
        } else {
            call
        }
    };
    let meter_body = match meter {
        LowerMeterSpec::None => {
            "    let _ = handle\n    let _ = band\n    0.0f32 / 0.0f32".to_string()
        }
        LowerMeterSpec::Single(mm) => {
            let expr = unwrap_meter(format!("dsp_{mm}(dsp_ptr.read())"));
            format!(
                "    if handle.is_null() || band.to_u64() != 0u64 {{ return 0.0f32 / 0.0f32 }}\n\
                 \x20   provide {{ std.Unsafe }} {{\n\
                 \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
                 \x20       {expr}\n\
                 \x20   }}"
            )
        }
        LowerMeterSpec::Indexed(mm) => {
            let expr = unwrap_meter(format!("dsp_{mm}(dsp_ptr.read(), band.to_u64())"));
            format!(
                "    if handle.is_null() {{ return 0.0f32 / 0.0f32 }}\n\
                 \x20   provide {{ std.Unsafe }} {{\n\
                 \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
                 \x20       {expr}\n\
                 \x20   }}"
            )
        }
        LowerMeterSpec::LogFreqResponse {
            method,
            bins,
            min_hz,
            max_hz,
        } => {
            let ratio = f64::from(max_hz) / f64::from(min_hz.max(1e-6));
            let denom = (bins.saturating_sub(1).max(1)) as f64;
            let expr = unwrap_meter(format!("dsp_{method}(dsp_ptr.read(), freq)"));
            format!(
                "    let b: u64 = band.to_u64()\n\
                 \x20   if handle.is_null() || b >= {bins}u64 {{ return 0.0f32 / 0.0f32 }}\n\
                 \x20   let freq: f32 = ({min_hz:?}f32.to_f64() * std.f64.pow({ratio:?}, b.to_f64() / {denom:?})).to_f32()\n\
                 \x20   provide {{ std.Unsafe }} {{\n\
                 \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
                 \x20       {expr}\n\
                 \x20   }}"
            )
        }
    };

    let latency_body = if oversample_wrap.is_some() {
        let extra = if has_latency_method {
            format!(
                "\n        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
                 \x20       os_lat + dsp_latency_samples(dsp_ptr.read()).to_u32()"
            )
        } else {
            "\n        os_lat".to_string()
        };
        format!(
            "    if handle.is_null() {{ return 0u32 }}\n\
             \x20   provide {{ std.Unsafe }} {{\n\
             \x20       let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())\n\
             \x20       let os_lat: u32 = meta_ptr.read().os_latency{extra}\n\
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
    let has_buf_inputs = port_plan.inputs.iter().any(|i| i.chan_count > 0);
    let input_ptr_body = if !has_buf_inputs {
        "    let _ = handle\n    let _ = port\n    let _ = channel\n    std.ffi.MutPtr.null<f32>()"
            .to_string()
    } else {
        let mut conds = String::new();
        let mut first = true;
        for (pidx, inp) in port_plan.inputs.iter().enumerate() {
            if inp.chan_count == 0 {
                continue;
            }
            let kw = if first {
                first = false;
                "if"
            } else {
                "} else if"
            };
            let off = inp.slot_offset;
            match inp.signal {
                SignalKind::Audio => {
                    writeln!(
                        conds,
                        "    {kw} p == {pidx}u64 && ch < 2u64 {{\n        {off}u64 + ch"
                    )
                    .unwrap();
                }
                SignalKind::Ambisonics | SignalKind::Control | SignalKind::Partials => {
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
                 let meta: InstanceMeta = meta_ptr.read()\n\
                 let pf: u64 = plane_floats(meta.max_frames)\n\
                 std.ffi.MutPtr.from_raw<f32>(handle.raw() + header_bytes_for(meta.os_factor) + slot * pf * 4u64)\n\
             }}"
        )
    };

    let has_buf_outputs = port_plan.outputs.iter().any(|o| o.chan_count > 0);
    let output_ptr_body = if !has_buf_outputs {
        "    let _ = handle\n    let _ = port\n    let _ = channel\n    std.ffi.Ptr.null<f32>()"
            .to_string()
    } else {
        let mut conds = String::new();
        let mut first = true;
        for (pidx, outp) in port_plan.outputs.iter().enumerate() {
            if outp.chan_count == 0 {
                continue;
            }
            let kw = if first {
                first = false;
                "if"
            } else {
                "} else if"
            };
            let off = outp.slot_offset;
            match outp.signal {
                SignalKind::Audio => {
                    writeln!(
                        conds,
                        "    {kw} p == {pidx}u64 && ch < 2u64 {{\n        {off}u64 + ch"
                    )
                    .unwrap();
                }
                SignalKind::Ambisonics | SignalKind::Control | SignalKind::Partials => {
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
                 let meta: InstanceMeta = meta_ptr.read()\n\
                 let pf: u64 = plane_floats(meta.max_frames)\n\
                 std.ffi.Ptr.from_raw<f32>(handle.raw() + header_bytes_for(meta.os_factor) + slot * pf * 4u64)\n\
             }}"
        )
    };

    // Generalized zero-allocation `@budget` test over all declared input/output planes.
    let budget_plane: u64 = if has_partials_port { 131u64 } else { 128u64 };
    let mut budget_fn_params = if let Some(os_spec) = oversample_wrap {
        let mut p = vec![format!("    mut dsp: {struct_name}")];
        match os_spec.default_factor {
            2 => p.push("    mut os: Oversampler2x".to_string()),
            4 => p.push("    mut os: Oversampler4x".to_string()),
            8 => p.push("    mut os: Oversampler8x".to_string()),
            _ => {}
        }
        p
    } else if port_plan.is_partials_output_node && !port_plan.partials_process_mut_self {
        vec![format!("    dsp: {struct_name}")]
    } else {
        vec![format!("    mut dsp: {struct_name}")]
    };
    let mut budget_call_args = if let Some(os_spec) = oversample_wrap {
        let mut a = vec!["mut dsp".to_string()];
        if matches!(os_spec.default_factor, 2 | 4 | 8) {
            a.push("mut os".to_string());
        }
        a
    } else if port_plan.is_partials_output_node && !port_plan.partials_process_mut_self {
        vec!["dsp".to_string()]
    } else {
        vec!["mut dsp".to_string()]
    };
    let mut budget_test_args = budget_call_args.clone();
    if oversample_wrap.is_none()
        && !port_plan.is_partials_output_node
        && port_plan.transport_param.is_some()
    {
        budget_call_args.push("transport_default()".to_string());
    }
    let mut budget_ptr_decls = String::new();
    let mut budget_init_loop = String::new();
    let mut budget_post_init = String::new();
    let mut budget_const_casts = String::new();
    let mut budget_asserts = String::new();

    for (pidx, inp) in port_plan.inputs.iter().enumerate() {
        if inp.signal == SignalKind::Partials && inp.blood_ptrs.is_empty() {
            // `partials_input_hook` port: exercise `unpack_partial_set` + hook under `@budget`.
            let ptr_name = format!("partials_hook_in_{pidx}");
            let slot = inp.slot_offset;
            budget_fn_params.push(format!("    {ptr_name}: std.ffi.Ptr<f32>"));
            budget_test_args.push(ptr_name.clone());
            writeln!(
                budget_ptr_decls,
                "        let {ptr_name}_m: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + {slot}u64 * {budget_plane}u64 * 4u64)"
            )
            .unwrap();
            writeln!(
                budget_post_init,
                "        let __bp_{pidx}: PartialSet = partial_set_default()\n\
                 \x20       __bp_{pidx}.count = 1u64\n\
                 \x20       __bp_{pidx}.partials[0u64] = Partial {{ frequency: 440.0f32, amplitude: 1.0f32, phase: 0.0f32, decay_rate: 0.0f32 }}\n\
                 \x20       pack_partial_set(__bp_{pidx}, 1u32, {ptr_name}_m)"
            )
            .unwrap();
            writeln!(
                budget_const_casts,
                "        let {ptr_name}: std.ffi.Ptr<f32> = std.ffi.Ptr.as_const<f32>({ptr_name}_m)"
            )
            .unwrap();
            continue;
        }
        for (c, ptr_name) in inp.blood_ptrs.iter().enumerate() {
            let slot = inp.slot_offset + c;
            budget_fn_params.push(format!("    {ptr_name}: std.ffi.Ptr<f32>"));
            if !port_plan.is_partials_output_node {
                budget_call_args.push(ptr_name.clone());
            }
            budget_test_args.push(ptr_name.clone());
            writeln!(
                budget_ptr_decls,
                "        let {ptr_name}_m: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + {slot}u64 * {budget_plane}u64 * 4u64)"
            )
            .unwrap();
            if inp.signal == SignalKind::Partials {
                writeln!(
                    budget_post_init,
                    "        let __bp_{pidx}: PartialSet = partial_set_default()\n\
                     \x20       __bp_{pidx}.count = 1u64\n\
                     \x20       __bp_{pidx}.partials[0u64] = Partial {{ frequency: 440.0f32, amplitude: 1.0f32, phase: 0.0f32, decay_rate: 0.0f32 }}\n\
                     \x20       pack_partial_set(__bp_{pidx}, 1u32, {ptr_name}_m)"
                )
                .unwrap();
            } else {
                let freq = 0.1f32 + 0.03f32 * (slot as f32);
                writeln!(
                    budget_init_loop,
                    "            {ptr_name}_m.write_at(i, std.f32.sin(i.to_f32() * {freq:?}f32) * 0.6f32)"
                )
                .unwrap();
            }
            writeln!(
                budget_const_casts,
                "        let {ptr_name}: std.ffi.Ptr<f32> = std.ffi.Ptr.as_const<f32>({ptr_name}_m)"
            )
            .unwrap();
        }
    }
    for (pidx, outp) in port_plan.outputs.iter().enumerate() {
        if config.buffered_control_outputs.is_some() && outp.blood_ptrs.is_empty() {
            let ptr_name = format!("bco_out_{pidx}");
            let slot = outp.slot_offset;
            budget_fn_params.push(format!("    {ptr_name}: std.ffi.MutPtr<f32>"));
            budget_test_args.push(ptr_name.clone());
            writeln!(
                budget_ptr_decls,
                "        let {ptr_name}: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + {slot}u64 * {budget_plane}u64 * 4u64)"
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
            continue;
        }
        for (c, ptr_name) in outp.blood_ptrs.iter().enumerate() {
            let slot = outp.slot_offset + c;
            budget_fn_params.push(format!("    {ptr_name}: std.ffi.MutPtr<f32>"));
            if !port_plan.is_partials_output_node {
                budget_call_args.push(ptr_name.clone());
            }
            budget_test_args.push(ptr_name.clone());
            writeln!(
                budget_ptr_decls,
                "        let {ptr_name}: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(base + {slot}u64 * {budget_plane}u64 * 4u64)"
            )
            .unwrap();
            writeln!(
                budget_init_loop,
                "            {ptr_name}.write_at(i, 0.0f32)"
            )
            .unwrap();
            let assert_idx = if outp.signal == SignalKind::Partials {
                "0u64"
            } else {
                "64u64"
            };
            writeln!(
                budget_asserts,
                "        assert is_finite_f32({ptr_name}.read_at({assert_idx}))"
            )
            .unwrap();
        }
    }
    if has_drain_midi {
        budget_fn_params.push("    midi_words: std.ffi.MutPtr<u32>".to_string());
        budget_test_args.push("midi_words".to_string());
        writeln!(
            budget_ptr_decls,
            "        let midi_words: std.ffi.MutPtr<u32> = std.ffi.MutPtr.from_raw<u32>(base + {total_chans}u64 * {budget_plane}u64 * 4u64)"
        )
        .unwrap();
    }
    if !port_plan.is_partials_output_node {
        budget_call_args.push("128u64".to_string());
    }
    let budget_fn_params_s = budget_fn_params.join(",\n");
    let mut test_call = String::new();
    if let Some(hook) = &config.partials_input_hook {
        let pidx = hook.port_idx;
        writeln!(
            test_call,
            "let __up: (bool, u32, PartialSet) = unpack_partial_set(partials_hook_in_{pidx})\n    if __up.0 {{ let _ = dsp_{}(mut dsp, __up.2) }}",
            hook.method
        )
        .unwrap();
        test_call.push_str("    ");
    }
    if has_apply_host_transport {
        test_call.push_str("dsp_apply_host_transport(mut dsp, transport_default())\n    ");
    }
    if let Some(os_spec) = oversample_wrap {
        let runner = match os_spec.default_factor {
            2 => "os_process_2x",
            4 => "os_process_4x",
            8 => "os_process_8x",
            _ => "os_process_1x",
        };
        write!(test_call, "{runner}({})", budget_call_args.join(", ")).unwrap();
    } else if port_plan.is_partials_output_node {
        for (pidx, inp) in port_plan.inputs.iter().enumerate() {
            let ptr_name = &inp.blood_ptrs[0];
            match inp.signal {
                SignalKind::Partials => {
                    writeln!(
                        test_call,
                        "let __up_{pidx}: (bool, u32, PartialSet) = unpack_partial_set({ptr_name})\n    let __pin_{pidx}: (bool, PartialSet) = (__up_{pidx}.0, __up_{pidx}.2)"
                    )
                    .unwrap();
                    test_call.push_str("    ");
                    budget_call_args.push(format!("__pin_{pidx}"));
                }
                SignalKind::Control => {
                    writeln!(
                        test_call,
                        "let __cin_{pidx}: f32 = {ptr_name}.read_at(0u64)"
                    )
                    .unwrap();
                    test_call.push_str("    ");
                    budget_call_args.push(format!("__cin_{pidx}"));
                }
                _ => {}
            }
        }
        let pout_ptr = &port_plan.outputs[0].blood_ptrs[0];
        write!(
            test_call,
            "let __pout: PartialSet = dsp_{planar_method_name}({})\n    pack_partial_set(__pout, 1u32, {pout_ptr})",
            budget_call_args.join(", ")
        )
        .unwrap();
    } else {
        write!(
            test_call,
            "dsp_process_planar({})",
            budget_call_args.join(", ")
        )
        .unwrap();
        if let Some(bco) = &config.buffered_control_outputs {
            let bf = &bco.buf_field;
            let sf = &bco.stride_field;
            write!(
                test_call,
                "\n    let __bco_buf: F32Buf = dsp.{bf}\n    let __bco_stride: u64 = dsp.{sf}\n    let __bco_copy: u64 = min_u64(128u64, __bco_stride)"
            )
            .unwrap();
            for pidx in 0..port_plan.outputs.len() {
                write!(
                    test_call,
                    "\n    let __bco_k_{pidx}: u64 = 0u64\n    while __bco_k_{pidx} < __bco_copy {{ bco_out_{pidx}.write_at(__bco_k_{pidx}, f32_buf_get(__bco_buf, {pidx}u64 * __bco_stride + __bco_k_{pidx})); __bco_k_{pidx} += 1u64 }}"
                )
                .unwrap();
            }
        }
    }
    if has_drain_midi {
        test_call.push_str("\n    let _ = dsp_drain_midi_output(mut dsp, midi_words, 64u64)");
    }
    let budget_test_call_s = budget_test_args.join(", ");
    let budget_arena_bytes: u64 = (budget_plane * (total_chans as u64) * 4u64
        + if has_drain_midi { 64 * 6 * 4 } else { 0 })
    .max(16);

    let test_sr_expr = match (oversample_wrap, ctor_sr_type) {
        (Some(os_spec), Some(ElemType::F64)) => format!("(48000.0 * {}.0)", os_spec.default_factor),
        (Some(os_spec), _) => format!("(48000.0f32 * {}.0f32)", os_spec.default_factor),
        (None, Some(ElemType::F64)) => "48000.0".to_string(),
        _ => "48000.0f32".to_string(),
    };
    let budget_arg = |b: &CtorArgBinding| -> String {
        if b.default_blood == "__max_frames__" {
            "128u64".to_string()
        } else if b.default_blood == "__max_frames_min_4096__" {
            "4096u64".to_string()
        } else {
            b.default_blood.clone()
        }
    };
    let test_ctor_args = if ctor_sr_type.is_some() || oversample_wrap.is_some() {
        std::iter::once(test_sr_expr)
            .chain(config.ctor_args.iter().map(budget_arg))
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        config
            .ctor_args
            .iter()
            .map(budget_arg)
            .collect::<Vec<_>>()
            .join(", ")
    };

    let os_init_and_write = if oversample_wrap.is_some() {
        "        let os_base: u64 = raw_ptr.raw() + meta_bytes() + dsp_bytes_aligned()\n\
         \x20       let os_lat: u32 = if os_factor == 2u32 {\n\
         \x20           let os: Oversampler2x = oversampler2x_new()\n\
         \x20           let lat: u32 = oversampler2x_latency(os).to_u32()\n\
         \x20           let os_ptr: std.ffi.MutPtr<Oversampler2x> = std.ffi.MutPtr.from_raw<Oversampler2x>(os_base)\n\
         \x20           os_ptr.write(os)\n\
         \x20           lat\n\
         \x20       } else if os_factor == 4u32 {\n\
         \x20           let os: Oversampler4x = oversampler4x_new()\n\
         \x20           let lat: u32 = oversampler4x_latency(os).to_u32()\n\
         \x20           let os_ptr: std.ffi.MutPtr<Oversampler4x> = std.ffi.MutPtr.from_raw<Oversampler4x>(os_base)\n\
         \x20           os_ptr.write(os)\n\
         \x20           lat\n\
         \x20       } else if os_factor == 8u32 {\n\
         \x20           let os: Oversampler8x = oversampler8x_new()\n\
         \x20           let lat: u32 = oversampler8x_latency(os).to_u32()\n\
         \x20           let os_ptr: std.ffi.MutPtr<Oversampler8x> = std.ffi.MutPtr.from_raw<Oversampler8x>(os_base)\n\
         \x20           os_ptr.write(os)\n\
         \x20           lat\n\
         \x20       } else {\n\
         \x20           0u32\n\
         \x20       }\n"
    } else {
        "        let os_lat: u32 = 0u32\n"
    };
    let tail_init_expr = match config.tail {
        LowerTailSpec::Zero => {
            if oversample_wrap.is_some() {
                if has_latency_method {
                    "os_lat + min_u64(dsp_latency_samples(dsp), 0xffff_fffeu64).to_u32()"
                        .to_string()
                } else {
                    "os_lat".to_string()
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
        LowerTailSpec::Method(_) => "0u32".to_string(),
        LowerTailSpec::Infinite => "0xffff_ffffu32".to_string(),
    };
    let tail_body = if let LowerTailSpec::Method(tail_m) = config.tail {
        let tail_expr = if tail_method_is_u64 {
            format!("min_u64(dsp_{tail_m}(dsp_ptr.read()), 0xffff_fffeu64).to_u32()")
        } else {
            format!("dsp_{tail_m}(dsp_ptr.read())")
        };
        format!(
            "    if handle.is_null() {{ return 0u32 }}\n\
             \x20   provide {{ std.Unsafe }} {{\n\
             \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       {tail_expr}\n\
             \x20   }}"
        )
    } else {
        "    if handle.is_null() { return 0u32 }\n\
         \x20   provide { std.Unsafe } {\n\
         \x20       let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())\n\
         \x20       meta_ptr.read().tail_samples\n\
         \x20   }"
        .to_string()
    };
    let body_write_lines = format!(
        "        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(raw_ptr.raw() + meta_bytes())\n\
         \x20       dsp_ptr.write(dsp)"
    );
    let reset_body = if oversample_wrap.is_some() {
        format!(
            "        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())\n\
             \x20       let f: u32 = meta_ptr.read().os_factor\n\
             \x20       let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       let dsp: {struct_name} = dsp_ptr.read()\n\
             \x20       dsp_reset(mut dsp)\n\
             \x20       dsp_ptr.write(dsp)\n\
             \x20       let os_base: u64 = handle.raw() + meta_bytes() + dsp_bytes_aligned()\n\
             \x20       if f == 2u32 {{\n\
             \x20           let os_ptr: std.ffi.MutPtr<Oversampler2x> = std.ffi.MutPtr.from_raw<Oversampler2x>(os_base)\n\
             \x20           let os: Oversampler2x = os_ptr.read()\n\
             \x20           oversampler2x_reset(mut os)\n\
             \x20           os_ptr.write(os)\n\
             \x20       }} else if f == 4u32 {{\n\
             \x20           let os_ptr: std.ffi.MutPtr<Oversampler4x> = std.ffi.MutPtr.from_raw<Oversampler4x>(os_base)\n\
             \x20           let os: Oversampler4x = os_ptr.read()\n\
             \x20           oversampler4x_reset(mut os)\n\
             \x20           os_ptr.write(os)\n\
             \x20       }} else if f == 8u32 {{\n\
             \x20           let os_ptr: std.ffi.MutPtr<Oversampler8x> = std.ffi.MutPtr.from_raw<Oversampler8x>(os_base)\n\
             \x20           let os: Oversampler8x = os_ptr.read()\n\
             \x20           oversampler8x_reset(mut os)\n\
             \x20           os_ptr.write(os)\n\
             \x20       }}"
        )
    } else {
        format!(
            "        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())\n\
             \x20       let dsp: {struct_name} = dsp_ptr.read()\n\
             \x20       dsp_reset(mut dsp)\n\
             \x20       dsp_ptr.write(dsp)"
        )
    };
    let post_ctor_lines = match config.post_ctor {
        LowerPostCtor::None => String::new(),
        LowerPostCtor::PreloadSingleSine(method) => format!(
            "        let __init_ps: PartialSet = partial_set_default()\n\
             \x20       __init_ps.count = 1u64\n\
             \x20       __init_ps.partials[0u64] = Partial {{ frequency: 440.0f32, amplitude: 1.0f32, phase: 0.0f32, decay_rate: 0.0f32 }}\n\
             \x20       let _ = dsp_{method}(mut dsp, __init_ps)\n"
        ),
    };
    let budget_inst_setup = if let Some(os_spec) = oversample_wrap {
        match os_spec.default_factor {
            2 => format!("{post_ctor_lines}        let os: Oversampler2x = oversampler2x_new()\n"),
            4 => format!("{post_ctor_lines}        let os: Oversampler4x = oversampler4x_new()\n"),
            8 => format!("{post_ctor_lines}        let os: Oversampler8x = oversampler8x_new()\n"),
            _ => post_ctor_lines.clone(),
        }
    } else {
        post_ctor_lines.clone()
    };
    let budget_drop_line = "        dsp_drop(mut dsp)";

    let state_handoff_exports = if config.capabilities.transfers_live_state {
        let ls = live_state_transfer.expect("validated before emit_abi_exports");
        if uses_ring {
            let prev_arg = if ls.prev_is_mut {
                "mut src_dsp"
            } else {
                "src_dsp"
            };
            let call = if ls.returns_bool {
                format!(
                    "let transferred: bool = dsp_{}(mut dst_dsp, {prev_arg})",
                    ls.method_name
                )
            } else {
                format!(
                    "dsp_{}(mut dst_dsp, {prev_arg})\n\
                     \x20       let transferred: bool = true",
                    ls.method_name
                )
            };
            let src_writeback = if ls.prev_is_mut {
                "\n            src_ptr.write(src_dsp)"
            } else {
                ""
            };
            format!(
                r#"
@export("manifold_node_transfer_state")
pub fn manifold_node_transfer_state(
    dst: std.ffi.MutPtr<u8>,
    src: std.ffi.MutPtr<u8>
) -> u32 {{
    if dst.is_null() || src.is_null() || dst.raw() == src.raw() {{ return 0u32 }}
    let ok: bool = provide {{ std.Unsafe }} {{
        let dst_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(dst.raw() + meta_bytes())
        let src_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(src.raw() + meta_bytes())
        let dst_dsp: {struct_name} = dst_ptr.read()
        let src_dsp: {struct_name} = src_ptr.read()
        {call}
        if transferred {{
            dst_ptr.write(dst_dsp){src_writeback}
        }}
        transferred
    }}
    if ok {{ 1u32 }} else {{ 0u32 }}
}}
"#
            )
        } else {
            let transfer_call = if ls.returns_bool {
                format!("let ok: bool = dsp_{}(mut dsp, prev)", ls.method_name)
            } else {
                format!(
                    "dsp_{}(mut dsp, prev)\n\
                     \x20       let ok: bool = true",
                    ls.method_name
                )
            };
            if oversample_wrap.is_some() {
                format!(
                    r#"
@export("manifold_node_state_schema")
@overflow(wrap)
pub fn manifold_node_state_schema(handle: std.ffi.MutPtr<u8>) -> u64 {{
    if handle.is_null() {{ return 0u64 }}
    provide {{ std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let h: u64 = STATE_SCHEMA ^ (meta_ptr.read().os_factor.to_u64() * 0x9e37_79b9_7f4a_7c15u64)
        if h == 0u64 {{ 1u64 }} else {{ h }}
    }}
}}

@export("manifold_node_state_size")
pub fn manifold_node_state_size(handle: std.ffi.MutPtr<u8>) -> std.ffi.CSize {{
    if handle.is_null() {{ return std.ffi.CSize.from_u64(0u64) }}
    let sz: u64 = provide {{ std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let f: u32 = meta_ptr.read().os_factor
        dsp_bytes_aligned() + os_raw_size_for(f)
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
        let dsp_al: u64 = dsp_bytes_aligned()
        let dsp_src: std.ffi.Ptr<u8> = std.ffi.Ptr.from_raw<u8>(handle.raw() + meta_bytes())
        let i: u64 = 0u64
        while i < dsp_sz {{
            dst.write_at(i, dsp_src.read_at(i))
            i += 1u64
        }}
        while i < dsp_al {{
            dst.write_at(i, 0u8)
            i += 1u64
        }}
        let os_sz: u64 = os_raw_size_for(f)
        if os_sz > 0u64 {{
            let os_src: std.ffi.Ptr<u8> = std.ffi.Ptr.from_raw<u8>(handle.raw() + meta_bytes() + dsp_al)
            let j: u64 = 0u64
            while j < os_sz {{
                dst.write_at(dsp_al + j, os_src.read_at(j))
                j += 1u64
            }}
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
    let ok: bool = provide {{ RtMem, std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let f: u32 = meta_ptr.read().os_factor
        let dsp_sz: u64 = std.mem.size_of<{struct_name}>()
        let dsp_al: u64 = dsp_bytes_aligned()
        let prev_addr: u64 = if (src.raw() & 15u64) == 0u64 {{
            src.raw()
        }} else {{
            let tmp: std.ffi.MutPtr<u8> = RtMem.scratch(std.ffi.CSize.from_u64(dsp_sz))
            if tmp.is_null() || (tmp.raw() & 15u64) != 0u64 {{ return 0u32 }}
            let k: u64 = 0u64
            while k < dsp_sz {{
                tmp.write_at(k, src.read_at(k))
                k += 1u64
            }}
            tmp.raw()
        }}
        let prev: {struct_name} = std.ffi.Ptr.from_raw<{struct_name}>(prev_addr).read()
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        {transfer_call}
        if !ok {{ return 0u32 }}
        dsp_ptr.write(dsp)
        let os_sz: u64 = os_raw_size_for(f)
        if os_sz > 0u64 {{
            let os_dst: std.ffi.MutPtr<u8> = std.ffi.MutPtr.from_raw<u8>(handle.raw() + meta_bytes() + dsp_al)
            let j: u64 = 0u64
            while j < os_sz {{
                os_dst.write_at(j, src.read_at(dsp_al + j))
                j += 1u64
            }}
        }}
        true
    }}
    if ok {{ 1u32 }} else {{ 0u32 }}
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
    let ok: bool = provide {{ RtMem, std.Unsafe }} {{
        let prev_addr: u64 = if (src.raw() & 15u64) == 0u64 {{
            src.raw()
        }} else {{
            let tmp: std.ffi.MutPtr<u8> = RtMem.scratch(std.ffi.CSize.from_u64(sz))
            if tmp.is_null() || (tmp.raw() & 15u64) != 0u64 {{ return 0u32 }}
            let k: u64 = 0u64
            while k < sz {{
                tmp.write_at(k, src.read_at(k))
                k += 1u64
            }}
            tmp.raw()
        }}
        let prev: {struct_name} = std.ffi.Ptr.from_raw<{struct_name}>(prev_addr).read()
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        {transfer_call}
        if !ok {{ return 0u32 }}
        dsp_ptr.write(dsp)
        true
    }}
    if ok {{ 1u32 }} else {{ 0u32 }}
}}
"#
                )
            }
        }
    } else {
        String::new()
    };
    let rev_bump_block = if port_plan.is_partials_output_node {
        "\n        if res {\n\
         \x20           let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())\n\
         \x20           let meta: InstanceMeta = meta_ptr.read()\n\
         \x20           meta.partials_rev = bump_partials_rev(meta.partials_rev)\n\
         \x20           meta_ptr.write(meta)\n\
         \x20       }"
    } else {
        ""
    };
    let has_any_resource_receiver = !config.resource_receivers.is_empty()
        || config.partial_resource.is_some()
        || config.stereo_pcm_resource.is_some();
    let resource_exports = if has_any_resource_receiver {
        let any_takes_meta = resource_takes_meta.iter().any(|&b| b)
            || config.partial_resource.is_some()
            || config.stereo_pcm_resource.is_some();
        let meta_null_check = if any_takes_meta {
            "    if mlen > 0u64 && meta_ptr.is_null() { return 0u32 }\n"
        } else {
            ""
        };
        let mut dispatch = String::new();
        let mut branch_idx = 0usize;
        for (idx, rr) in config.resource_receivers.iter().enumerate() {
            let kw = if branch_idx == 0 { "if" } else { "else if" };
            branch_idx += 1;
            let takes_meta = resource_takes_meta.get(idx).copied().unwrap_or(false);
            if takes_meta {
                writeln!(
                    dispatch,
                    "        {kw} slot == {}u32 && kind == {}u32 {{\n\
                     \x20           res = dsp_{}(mut dsp, meta_ptr, mlen, data_ptr, dlen)\n\
                     \x20       }}",
                    rr.slot, rr.kind, rr.method
                )
                .unwrap();
            } else {
                writeln!(
                    dispatch,
                    "        {kw} slot == {}u32 && kind == {}u32 {{\n\
                     \x20           res = dsp_{}(mut dsp, data_ptr, dlen)\n\
                     \x20       }}",
                    rr.slot, rr.kind, rr.method
                )
                .unwrap();
            }
        }
        if let Some(pr) = &config.partial_resource {
            let kw = if branch_idx == 0 { "if" } else { "else if" };
            branch_idx += 1;
            let ps_kind = manifold_node::resource::PARTIAL_SET;
            let cond = match pr.slot {
                Some(s) => format!("slot == {s}u32 && kind == {ps_kind}u32"),
                None => format!("kind == {ps_kind}u32"),
            };
            let call = if pr.slot.is_some() {
                format!("dsp_{}(mut dsp, __pr.1)", pr.method)
            } else {
                format!("dsp_{}(mut dsp, slot.to_u64(), __pr.1)", pr.method)
            };
            writeln!(
                dispatch,
                "        {kw} {cond} {{\n\
                 \x20           let __pr: (bool, PartialSet) = parse_partial_resource(meta_ptr, mlen, data_ptr, dlen)\n\
                 \x20           if __pr.0 {{\n\
                 \x20               res = {call}\n\
                 \x20           }}\n\
                 \x20       }}"
            )
            .unwrap();
        }
        if let Some(spr) = &config.stereo_pcm_resource {
            let kw = if branch_idx == 0 { "if" } else { "else if" };
            let pcm_kind = manifold_node::resource::STEREO_PCM;
            let slot_cond = spr
                .slots
                .iter()
                .map(|s| format!("slot == {s}u32"))
                .collect::<Vec<_>>()
                .join(" || ");
            writeln!(
                dispatch,
                "        {kw} ({slot_cond}) && kind == {pcm_kind}u32 && mlen == 1u64 {{\n\
                 \x20           res = dsp_{}(mut dsp, data_ptr, dlen, meta_ptr.read_at(0u64))\n\
                 \x20       }}",
                spr.method
            )
            .unwrap();
        }
        let res_provide = if config.stereo_pcm_resource.is_some() {
            "provide { RtMem, std.Unsafe }"
        } else {
            "provide { std.Unsafe }"
        };
        format!(
            r#"
@export("manifold_node_receive_resource")
pub fn manifold_node_receive_resource(
    handle: std.ffi.MutPtr<u8>,
    slot: u32,
    kind: u32,
    meta_ptr: std.ffi.Ptr<f32>,
    meta_len: std.ffi.CSize,
    data_ptr: std.ffi.Ptr<f32>,
    data_len: std.ffi.CSize
) -> u32 {{
    let _ = meta_ptr
    let mlen: u64 = meta_len.to_u64()
    let _ = mlen
    if handle.is_null() {{ return 0u32 }}
{meta_null_check}    let dlen: u64 = data_len.to_u64()
    if dlen > 0u64 && data_ptr.is_null() {{ return 0u32 }}
    let ok: bool = {res_provide} {{
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        let res: bool = false
{dispatch}        dsp_ptr.write(dsp){rev_bump_block}
        res
    }}
    if ok {{ 1u32 }} else {{ 0u32 }}
}}
"#
        )
    } else {
        String::new()
    };
    let transport_export = if uses_transport {
        r#"
@export("manifold_node_set_handle_transport")
pub fn manifold_node_set_handle_transport(
    handle: std.ffi.MutPtr<u8>,
    playing: u32,
    tempo_bpm: f64,
    ppq_position: f64,
    bar_start_ppq: f64,
    time_sig_num: u32,
    time_sig_den: u32,
    valid: u32
) {
    if handle.is_null() { return }
    provide { std.Unsafe } {
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let meta: InstanceMeta = meta_ptr.read()
        meta.transport = TransportState {
            playing: playing != 0u32,
            tempo_bpm: tempo_bpm,
            ppq_position: ppq_position,
            bar_start_ppq: bar_start_ppq,
            time_sig_num: min_u32(time_sig_num, 65535u32).to_u16(),
            time_sig_den: min_u32(time_sig_den, 65535u32).to_u16(),
            valid: valid != 0u32,
        }
        meta_ptr.write(meta)
    }
}
"#
        .to_string()
    } else {
        String::new()
    };
    let has_any_command = has_apply_command || !config.commands.is_empty();
    let command_export = if has_apply_command {
        format!(
            r#"
@export("manifold_node_apply_command")
pub fn manifold_node_apply_command(
    handle: std.ffi.MutPtr<u8>,
    opcode: u32,
    args_ptr: std.ffi.Ptr<f32>,
    args_len: std.ffi.CSize
) -> u32 {{
    if handle.is_null() {{ return 0u32 }}
    let alen: u64 = args_len.to_u64()
    if alen > 0u64 && args_ptr.is_null() {{ return 0u32 }}
    let ok: bool = provide {{ std.Unsafe }} {{
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        let res: bool = dsp_apply_command(mut dsp, opcode, args_ptr, alen)
        dsp_ptr.write(dsp)
        if res {{{rev_bump_block}
        }}
        res
    }}
    if ok {{ 1u32 }} else {{ 0u32 }}
}}
"#
        )
    } else if !config.commands.is_empty() {
        let mut dispatch = String::new();
        for (idx, cmd) in config.commands.iter().enumerate() {
            let kw = if idx == 0 { "if" } else { "else if" };
            writeln!(
                dispatch,
                "        {kw} opcode == {}u32 && alen == 0u64 {{\n\
                 \x20           dsp_{}(mut dsp)\n\
                 \x20           res = true\n\
                 \x20       }}",
                cmd.opcode, cmd.method
            )
            .unwrap();
        }
        format!(
            r#"
@export("manifold_node_apply_command")
pub fn manifold_node_apply_command(
    handle: std.ffi.MutPtr<u8>,
    opcode: u32,
    args_ptr: std.ffi.Ptr<f32>,
    args_len: std.ffi.CSize
) -> u32 {{
    if handle.is_null() {{ return 0u32 }}
    let alen: u64 = args_len.to_u64()
    if alen > 0u64 && args_ptr.is_null() {{ return 0u32 }}
    let ok: bool = provide {{ std.Unsafe }} {{
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        let res: bool = false
{dispatch}        dsp_ptr.write(dsp){rev_bump_block}
        res
    }}
    if ok {{ 1u32 }} else {{ 0u32 }}
}}
"#
        )
    } else {
        String::new()
    };
    let meta_partials_init = {
        let mut s = String::new();
        if config.partials_input_hook.is_some() {
            s.push_str("\n            seen_partials_rev: 0u32,");
        }
        if port_plan.is_partials_output_node {
            s.push_str("\n            partials_rev: 1u32,");
        }
        s
    };
    let meta_transport_init = if uses_transport {
        "\n            transport: transport_default(),"
    } else {
        ""
    };
    let root_transport_call = if uses_transport {
        "        manifold_node_set_handle_transport(h, 0u32, 120.0, 0.0, 0.0, 4u32, 4u32, 0u32)\n"
    } else {
        ""
    };
    let drain_midi_export = if has_drain_midi {
        format!(
            r#"
@export("manifold_node_drain_midi")
pub fn manifold_node_drain_midi(
    handle: std.ffi.MutPtr<u8>,
    max_events: std.ffi.CSize
) -> std.ffi.CSize {{
    if handle.is_null() {{ return std.ffi.CSize.from_u64(0u64) }}
    let cap: u64 = min_u64(max_events.to_u64(), 64u64)
    if cap == 0u64 {{ return std.ffi.CSize.from_u64(0u64) }}
    let count: u64 = provide {{ std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let meta: InstanceMeta = meta_ptr.read()
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        let words_ptr: std.ffi.MutPtr<u32> = std.ffi.MutPtr.from_raw<u32>(handle.raw() + midi_out_offset_for(meta.os_factor))
        let written: u64 = dsp_drain_midi_output(mut dsp, words_ptr, cap)
        dsp_ptr.write(dsp)
        min_u64(written, cap)
    }}
    std.ffi.CSize.from_u64(count)
}}

@export("manifold_node_handle_midi_out_ptr")
pub fn manifold_node_handle_midi_out_ptr(handle: std.ffi.MutPtr<u8>) -> std.ffi.Ptr<u32> {{
    if handle.is_null() {{ return std.ffi.Ptr.null<u32>() }}
    provide {{ std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let meta: InstanceMeta = meta_ptr.read()
        std.ffi.Ptr.from_raw<u32>(handle.raw() + midi_out_offset_for(meta.os_factor))
    }}
}}
"#
        )
    } else {
        String::new()
    };
    let root_drain_midi_call = if has_drain_midi {
        "        let _ = manifold_node_drain_midi(h, std.ffi.CSize.from_u64(0u64))\n\
         \x20       let _ = manifold_node_handle_midi_out_ptr(h)\n"
    } else {
        ""
    };
    let root_command_call = if has_any_command {
        "        let _ = manifold_node_apply_command(h, 0u32, std.ffi.Ptr.null<f32>(), std.ffi.CSize.from_u64(0u64))\n"
    } else {
        ""
    };
    let send_event_export = if has_send_event_method {
        format!(
            r#"@export("manifold_node_send_event")
pub fn manifold_node_send_event(
    handle: std.ffi.MutPtr<u8>,
    k: u32,
    a: u32,
    b: u32,
    c: u32,
    v: f32
) -> u32 {{
    if handle.is_null() {{ return 0u32 }}
    provide {{ std.Unsafe }} {{
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        let ev: EventKind = EventKind {{ kind: k, a: a, b: b, c: c, value: v }}
        dsp_send_event(mut dsp, ev)
        dsp_ptr.write(dsp)
    }}
    1u32
}}"#
        )
    } else {
        r#"@export("manifold_node_send_event")
pub fn manifold_node_send_event(
    _h: std.ffi.MutPtr<u8>,
    _k: u32,
    _a: u32,
    _b: u32,
    _c: u32,
    _v: f32
) -> u32 { 0u32 }"#
            .to_string()
    };
    let root_resource_call = if has_any_resource_receiver {
        "        let _ = manifold_node_receive_resource(h, 0u32, 0u32, std.ffi.Ptr.null<f32>(), std.ffi.CSize.from_u64(0u64), std.ffi.Ptr.null<f32>(), std.ffi.CSize.from_u64(0u64))\n"
    } else {
        ""
    };
    let root_state_calls = if config.capabilities.transfers_live_state {
        if uses_ring {
            "        let _ = manifold_node_transfer_state(h, h)\n"
        } else {
            "        let _ = manifold_node_state_schema(h)\n\
             \x20       let ssz = manifold_node_state_size(h)\n\
             \x20       let sp = manifold_node_buffer(ssz)\n\
             \x20       let _ = manifold_node_export_state(h, sp, ssz)\n\
             \x20       let _ = manifold_node_import_state(h, manifold_node_state_schema(h), std.ffi.Ptr.as_const<u8>(sp), ssz)\n"
        }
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
{os_factor_pre_alloc}    let pf: u64 = plane_floats(mf)
    let hdr_bytes: u64 = header_bytes_for(os_factor)
    let total_bytes: u64 = hdr_bytes + pf * {total_chans}u64 * 4u64
    let raw_ptr: std.ffi.MutPtr<u8> = provide {{ RtMem }} {{
        RtMem.alloc(std.ffi.CSize.from_u64(total_bytes), std.ffi.CSize.from_u64(16u64))
    }}
    if raw_ptr.is_null() {{ return std.ffi.MutPtr.null<u8>() }}
    {create_provide} {{
        let clen: u64 = cfg_len.to_u64()
        let _ = clen
        let _ = cfg_ptr
{ctor_setup}        let dsp: {struct_name} = {ctor_fn_name}({ctor_args})
        if !dsp_is_valid(dsp) {{
            dsp_drop(mut dsp)
            RtMem.free(raw_ptr, std.ffi.CSize.from_u64(total_bytes))
            return std.ffi.MutPtr.null<u8>()
        }}
{post_ctor_lines}{os_init_and_write}        let tail_samples: u32 = {tail_init_expr}
        let meta: InstanceMeta = InstanceMeta {{
            max_frames: mf,
            tail_samples: tail_samples,
            connected_in_mask: 0xffff_ffffu32,
            connected_out_mask: 0xffff_ffffu32,
            os_factor: os_factor,
            os_latency: os_lat,{meta_partials_init}{meta_transport_init}
        }}
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(raw_ptr.raw())
        meta_ptr.write(meta)
{body_write_lines}
        let buf_ptr: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(raw_ptr.raw() + hdr_bytes)
        fill_buf(buf_ptr, pf * {total_chans}u64, 0.0f32)
    }}
    raw_ptr
}}

@export("manifold_node_destroy")
pub fn manifold_node_destroy(handle: std.ffi.MutPtr<u8>) {{
    if handle.is_null() {{ return }}
    let total_bytes: u64 = provide {{ RtMem, std.Unsafe }} {{
        let meta_ptr: std.ffi.MutPtr<InstanceMeta> = std.ffi.MutPtr.from_raw<InstanceMeta>(handle.raw())
        let meta: InstanceMeta = meta_ptr.read()
        let pf: u64 = plane_floats(meta.max_frames)
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let dsp: {struct_name} = dsp_ptr.read()
        dsp_drop(mut dsp)
        header_bytes_for(meta.os_factor) + pf * {total_chans}u64 * 4u64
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
        let pf: u64 = plane_floats(mf)
        let req: u64 = frames.to_u64()
        let n: u64 = if req < mf {{ req }} else {{ mf }}
        let buf_base: u64 = handle.raw() + header_bytes_for(meta.os_factor)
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
        if res {{{rev_bump_block}
        }}
        res
    }}
    if ok {{ 1u32 }} else {{ 0u32 }}
}}

@export("manifold_node_parameter_target")
pub fn manifold_node_parameter_target(handle: std.ffi.MutPtr<u8>, id: u32) -> f32 {{
    if handle.is_null() {{ return 0.0f32 / 0.0f32 }}
    provide {{ std.Unsafe }} {{
        let dsp_ptr: std.ffi.MutPtr<{struct_name}> = std.ffi.MutPtr.from_raw<{struct_name}>(handle.raw() + meta_bytes())
        let __pt: (bool, f32) = dsp_target_parameter(dsp_ptr.read(), id)
        if __pt.0 {{ __pt.1 }} else {{ 0.0f32 / 0.0f32 }}
    }}
}}

{send_event_export}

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
{tail_body}
}}
{state_handoff_exports}{resource_exports}{transport_export}{command_export}{drain_midi_export}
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
{root_state_calls}{root_resource_call}{root_transport_call}{root_command_call}{root_drain_midi_call}        manifold_node_destroy(h)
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
    let base: u64 = arena.alloc_bytes({budget_arena_bytes}u64, 16u64)
    assert base != 0u64
    provide {{ RtMem, std.Unsafe }} {{
{budget_ptr_decls}        let i: u64 = 0u64
        while i < 128u64 {{
{budget_init_loop}            i += 1u64
        }}
{budget_post_init}        let dsp: {struct_name} = {ctor_fn_name}({test_ctor_args})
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
