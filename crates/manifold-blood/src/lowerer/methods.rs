use syn::{
    BinOp, Expr, ExprBinary, ExprClosure, ExprIndex, ExprMethodCall, ExprParen, ExprPath,
    ExprRange, ExprUnary, Pat, PatIdent, PatReference, PatSlice, PatTuple, RangeLimits, UnOp,
};

use super::*;

pub(super) fn lower_method_call(
    mc: &ExprMethodCall,
    ctx: &mut EmitCtx,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    let is_direct_fn_tail = std::mem::replace(&mut ctx.in_fn_tail_expr, false);
    let method = mc.method.to_string();
    if let Some(s) = try_lower_method_p1(mc, &method, ctx, expected, is_direct_fn_tail)? {
        return Ok(s);
    }
    if let Some(s) = try_lower_method_p2(mc, &method, ctx, expected)? {
        return Ok(s);
    }
    if let Some(s) = try_lower_method_p3(mc, &method, ctx, expected)? {
        return Ok(s);
    }
    lower_method_call_tail(mc, &method, ctx, expected)
}

#[inline(never)]
fn try_lower_method_p1(
    mc: &ExprMethodCall,
    method: &str,
    ctx: &mut EmitCtx,
    expected: Option<ValueType>,
    is_direct_fn_tail: bool,
) -> Result<Option<String>, LowerError> {
    let _ = expected;
    // `opt_port.is_some_and(|g| g.iter()[.take(n)].any(|&v| pred))` (mono Control)
    // and `opt_port.is_some_and(|[el, er]| el.iter()[.take(n)].chain(er.iter()[.take(m)]).any(|&v| pred))` (stereo Audio)
    if ctx.current_fn_is_process_planar
        && method == "is_some_and"
        && mc.args.len() == 1
        && let Some(port_name) = expr_ident_name(&mc.receiver)
        && !ctx.shadowed_planar_args.contains(&port_name)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&port_name).cloned()
        && let Expr::Closure(ExprClosure {
            inputs: outer_in,
            body: outer_body,
            ..
        }) = &mc.args[0]
        && outer_in.len() == 1
        && let Some(Expr::MethodCall(mc_any)) = (match &**outer_body {
            Expr::MethodCall(_) => Some(&**outer_body),
            Expr::Block(eb)
                if eb.block.stmts.len() == 1
                    && matches!(
                        eb.block.stmts[0],
                        syn::Stmt::Expr(Expr::MethodCall(_), None)
                    ) =>
            {
                let syn::Stmt::Expr(ref e, None) = eb.block.stmts[0] else {
                    unreachable!()
                };
                Some(e)
            }
            _ => None,
        })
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
        fn extract_iter_take<'a>(e: &'a Expr, expected_buf: &str) -> Option<Option<&'a Expr>> {
            match e {
                Expr::MethodCall(mc_take)
                    if mc_take.method == "take" && mc_take.args.len() == 1 =>
                {
                    if let Expr::MethodCall(mc_it) = &*mc_take.receiver
                        && mc_it.method == "iter"
                        && mc_it.args.is_empty()
                        && expr_ident_name(&mc_it.receiver).as_deref() == Some(expected_buf)
                    {
                        Some(Some(&mc_take.args[0]))
                    } else {
                        None
                    }
                }
                Expr::MethodCall(mc_it) if mc_it.method == "iter" && mc_it.args.is_empty() => {
                    if expr_ident_name(&mc_it.receiver).as_deref() == Some(expected_buf) {
                        Some(None)
                    } else {
                        None
                    }
                }
                _ => None,
            }
        }
        if let Some(vname) = v_ident {
            // Mono optional port: `gate.is_some_and(|g| g.iter()[.take(n)].any(|&v| pred))`
            if slot.chan_count == 1
                && let Pat::Ident(b_pat) = &outer_in[0]
                && let Some(take_opt) =
                    extract_iter_take(&mc_any.receiver, &b_pat.ident.to_string())
            {
                reject_reserved_ident(&vname, ctx, "is_some_and closure param")?;
                let ptr = slot.blood_ptrs[0].clone();
                let lim_s = match take_opt {
                    Some(te) => {
                        let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        format!("min_u64({ts}, frames)")
                    }
                    None => "frames".to_string(),
                };
                let lid = ctx.alloc_loop_id();
                let snap = ctx.snapshot_scope();
                ctx.record_local_rebind(&vname);
                ctx.var_types
                    .insert(vname.clone(), ValueType::Elem(ElemType::F32));
                let pred_res = lower_expr(any_body, ctx, Some(ValueType::Elem(ElemType::Bool)));
                ctx.restore_scope(snap);
                let pred_s = pred_res?;
                return Ok(Some(format!(
                    "{{ if !{ptr}.is_null() {{\n\
                     let __ca_{lid}: bool = false\n\
                     let __cl_{lid}: u64 = {lim_s}\n\
                     let __ci_{lid}: u64 = 0u64\n\
                     while __ci_{lid} < __cl_{lid} {{\n\
                     let {vname}: f32 = {ptr}.read_at(__ci_{lid})\n\
                     if {pred_s} {{ __ca_{lid} = true; break }}\n\
                     __ci_{lid} += 1u64\n\
                     }}\n\
                     __ca_{lid} }} else {{ false }} }}"
                )));
            }
            // Stereo optional port: `exciter.is_some_and(|[el, er]| el.iter()[.take(n)].chain(er.iter()[.take(m)]).any(|&v| pred))`
            if slot.chan_count == 2
                && let Pat::Slice(PatSlice { elems, .. }) = &outer_in[0]
                && elems.len() == 2
                && let (Pat::Ident(l_pat), Pat::Ident(r_pat)) = (&elems[0], &elems[1])
                && let Expr::MethodCall(mc_chain) = &*mc_any.receiver
                && mc_chain.method == "chain"
                && mc_chain.args.len() == 1
                && let Some(take_l) =
                    extract_iter_take(&mc_chain.receiver, &l_pat.ident.to_string())
                && let Some(take_r) = extract_iter_take(&mc_chain.args[0], &r_pat.ident.to_string())
            {
                reject_reserved_ident(&vname, ctx, "is_some_and stereo closure param")?;
                let p0 = slot.blood_ptrs[0].clone();
                let p1 = slot.blood_ptrs[1].clone();
                let lim_l = match take_l {
                    Some(te) => {
                        let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        format!("min_u64({ts}, frames)")
                    }
                    None => "frames".to_string(),
                };
                let lim_r = match take_r {
                    Some(te) => {
                        let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        format!("min_u64({ts}, frames)")
                    }
                    None => "frames".to_string(),
                };
                let lid = ctx.alloc_loop_id();
                let snap = ctx.snapshot_scope();
                ctx.record_local_rebind(&vname);
                ctx.var_types
                    .insert(vname.clone(), ValueType::Elem(ElemType::F32));
                let pred_res = lower_expr(any_body, ctx, Some(ValueType::Elem(ElemType::Bool)));
                ctx.restore_scope(snap);
                let pred_s = pred_res?;
                return Ok(Some(format!(
                    "{{ if !{p0}.is_null() && !{p1}.is_null() {{\n\
                     let __ca_{lid}: bool = false\n\
                     let __cl0_{lid}: u64 = {lim_l}\n\
                     let __ci_{lid}: u64 = 0u64\n\
                     while __ci_{lid} < __cl0_{lid} {{\n\
                     let {vname}: f32 = {p0}.read_at(__ci_{lid})\n\
                     if {pred_s} {{ __ca_{lid} = true; break }}\n\
                     __ci_{lid} += 1u64\n\
                     }}\n\
                     if !__ca_{lid} {{\n\
                     let __cl1_{lid}: u64 = {lim_r}\n\
                     let __cj_{lid}: u64 = 0u64\n\
                     while __cj_{lid} < __cl1_{lid} {{\n\
                     let {vname}: f32 = {p1}.read_at(__cj_{lid})\n\
                     if {pred_s} {{ __ca_{lid} = true; break }}\n\
                     __cj_{lid} += 1u64\n\
                     }}\n\
                     }}\n\
                     __ca_{lid} }} else {{ false }} }}"
                )));
            }
        }
    }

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
            return Ok(Some(format!(
                "{{ if !{ptr}.is_null() {{\n\
                 let __ca_{lid}: bool = false\n\
                 let __ci_{lid}: u64 = 0u64\n\
                 while __ci_{lid} < frames {{\n\
                 let {vname}: f32 = {ptr}.read_at(__ci_{lid})\n\
                 if {pred_s} {{ __ca_{lid} = true; break }}\n\
                 __ci_{lid} += 1u64\n\
                 }}\n\
                 __ca_{lid} }} else {{ {def_s} }} }}"
            )));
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
        return Ok(Some(format!(
            "(if ({idx}) < frames {{ {buf}.read_at({idx}) }} else {{ {def} }})"
        )));
    }

    // `opt.is_none()` / `opt.is_some()` on `OptHelper(hidx)`, `OptF32`, `OptU8`, or `OptArray` -> `!(x).0` / `(x).0`
    if matches!(method, "is_none" | "is_some")
        && mc.args.is_empty()
        && let Some(
            opt_ty @ (ValueType::OptHelper(_)
            | ValueType::OptF32
            | ValueType::OptF64
            | ValueType::OptU8
            | ValueType::OptU64
            | ValueType::OptArray(_, _)),
        ) = infer_expr_type(&mc.receiver, ctx)
    {
        let recv_s = lower_expr(&mc.receiver, ctx, Some(opt_ty))?;
        return if method == "is_none" {
            Ok(Some(format!("(!({recv_s}).0)")))
        } else {
            Ok(Some(format!("(({recv_s}).0)")))
        };
    }

    // `opt.take()` on pure side-effect-free assignable `OptF32` or `OptU8` place ->
    // `{ let __tk = place; place = (false, zero); __tk }`.
    // Rejects any call/method/side-effecting base expression so the place is never evaluated twice.
    fn is_pure_place_expr(e: &Expr) -> bool {
        match e {
            Expr::Path(_) => true,
            Expr::Field(ef) => is_pure_place_expr(&ef.base),
            Expr::Paren(ep) => is_pure_place_expr(&ep.expr),
            Expr::Index(ei) => {
                is_pure_place_expr(&ei.expr) && matches!(&*ei.index, Expr::Path(_) | Expr::Lit(_))
            }
            _ => false,
        }
    }
    if method == "take"
        && mc.args.is_empty()
        && is_pure_place_expr(&mc.receiver)
        && let Some(
            opt_ty @ (ValueType::OptF32 | ValueType::OptF64 | ValueType::OptU8 | ValueType::OptU64),
        ) = infer_expr_type(&mc.receiver, ctx)
    {
        let place_s = lower_expr(&mc.receiver, ctx, Some(opt_ty))?;
        let opt_ty_s = opt_ty.blood_name(&ctx.helpers);
        let zero = match opt_ty {
            ValueType::OptU8 => "0u8",
            ValueType::OptU64 => "0u64",
            ValueType::OptF64 => "0.0",
            _ => "0.0f32",
        };
        let lid = ctx.alloc_loop_id();
        return Ok(Some(format!(
            "{{ let __tk_{lid}: {opt_ty_s} = {place_s}\n {place_s} = (false, {zero})\n __tk_{lid} }}"
        )));
    }

    // `opt_in_port.map(|b| body).unwrap_or(default)` on optional 1-ch input port
    // (e.g. `smear_cv.map(|b| b.iter().take(frames).any(|&v| v > 1e-4)).unwrap_or(false)`)
    if method == "unwrap_or"
        && mc.args.len() == 1
        && ctx.current_fn_is_process_planar
        && let Expr::MethodCall(mc_map) = &*mc.receiver
        && mc_map.method == "map"
        && mc_map.args.len() == 1
        && let Some(pname) = expr_ident_name(&mc_map.receiver)
        && !ctx.shadowed_planar_args.contains(&pname)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&pname).cloned()
        && slot.chan_count == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc_map.args[0]
        && inputs.len() == 1
        && let Pat::Ident(bpat) = &inputs[0]
    {
        let bname = bpat.ident.to_string();
        reject_reserved_ident(&bname, ctx, "opt port map param")?;
        let ptr = &slot.blood_ptrs[0];
        let def_ty = expected.or_else(|| infer_expr_type(&mc.args[0], ctx));
        let def_s = lower_expr(&mc.args[0], ctx, def_ty)?;
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&bname);
        ctx.var_types.remove(&bname);
        ctx.input_buf_bindings.insert(bname, ptr.clone());
        let body_res = lower_expr(body, ctx, def_ty);
        ctx.restore_scope(snap);
        let body_s = body_res?;
        return Ok(Some(format!(
            "(if !{ptr}.is_null() {{ {body_s} }} else {{ {def_s} }})"
        )));
    }

    // `opt.unwrap_or(default)` on `OptF32`, `OptF64`, `OptU8`, `OptU64`, or `OptPartialSet` -> `(bool, T)` unwrap
    if method == "unwrap_or"
        && mc.args.len() == 1
        && let Some(
            opt_ty @ (ValueType::OptF32
            | ValueType::OptF64
            | ValueType::OptU8
            | ValueType::OptU64
            | ValueType::OptPartialSet),
        ) = infer_expr_type(&mc.receiver, ctx)
    {
        let inner_elem = match opt_ty {
            ValueType::OptU8 => ElemType::U8,
            ValueType::OptU64 => ElemType::U64,
            ValueType::OptF64 => ElemType::F64,
            ValueType::OptPartialSet => ElemType::PartialSet,
            _ => ElemType::F32,
        };
        let recv_s = lower_expr(&mc.receiver, ctx, Some(opt_ty))?;
        let def_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(inner_elem)))?;
        let lid = ctx.alloc_loop_id();
        let opt_ty_s = opt_ty.blood_name(&ctx.helpers);
        return Ok(Some(format!(
            "{{ let __of_{lid}: {opt_ty_s} = {recv_s}\n if __of_{lid}.0 {{ __of_{lid}.1 }} else {{ {def_s} }} }}"
        )));
    }

    // `arr.get_mut(idx).map(|slot| body).unwrap_or(default)` on non-heap fixed `[T; N]`.
    // Early `return` inside `body` is permitted strictly when this expression is the function's
    // top-level tail expression (where `Some(v).unwrap_or(def) == v` matches enclosing `return v`).
    if method == "unwrap_or"
        && mc.args.len() == 1
        && let Expr::MethodCall(mc_map) = &*mc.receiver
        && mc_map.method == "map"
        && mc_map.args.len() == 1
        && let Expr::MethodCall(mc_gm) = &*mc_map.receiver
        && mc_gm.method == "get_mut"
        && mc_gm.args.len() == 1
        && let Some(ValueType::Array(elem_ty, arr_n)) = infer_expr_type(&mc_gm.receiver, ctx)
        && !ValueType::Elem(elem_ty).contains_heap(&ctx.helpers)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc_map.args[0]
        && inputs.len() == 1
        && let Pat::Ident(slot_pat) = &inputs[0]
    {
        if expr_contains_return(body) && !is_direct_fn_tail {
            return Err(LowerError::UnsupportedConstruct(
                "`return` inside `get_mut().map().unwrap_or()` is only supported at function tail"
                    .into(),
            ));
        }
        let slot_name = slot_pat.ident.to_string();
        reject_reserved_ident(&slot_name, ctx, "get_mut map param")?;
        if let Some(root) = expr_place_root_ident(&mc_gm.receiver)
            && !root.starts_with("__")
            && root != "self"
        {
            let mut inner_bound = std::collections::HashSet::new();
            collect_bound_idents_expr(body, &mut inner_bound);
            if slot_name == root || inner_bound.contains(&root) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "`get_mut().map()` closure shadows receiver `{root}`"
                )));
            }
        }
        let arr_s = lower_expr(&mc_gm.receiver, ctx, None)?;
        let idx_s = lower_expr(&mc_gm.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let def_ty = expected
            .or_else(|| infer_expr_type(&mc.args[0], ctx))
            .or(Some(ValueType::Elem(ElemType::Bool)));
        let def_s = lower_expr(&mc.args[0], ctx, def_ty)?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_tail = std::mem::replace(&mut ctx.in_fn_tail_expr, false);
        ctx.record_local_rebind(&slot_name);
        ctx.var_types
            .insert(slot_name.clone(), ValueType::Elem(elem_ty));
        ctx.mut_ref_aliases.insert(
            slot_name,
            (ValueType::Elem(elem_ty), format!("{arr_s}[__gmu_{lid}]")),
        );
        let body_res = match &**body {
            Expr::Block(eb) => lower_block(&eb.block, ctx, 2, def_ty),
            other => lower_expr(other, ctx, def_ty).map(|s| format!("        {s}\n")),
        };
        ctx.in_fn_tail_expr = saved_tail;
        ctx.restore_scope(snap);
        let body_s = body_res?;
        return Ok(Some(format!(
            "{{ let __gmu_{lid}: u64 = {idx_s}\n\
             if __gmu_{lid} < {arr_n}u64 {{\n\
             {body_s}\
             }} else {{\n\
                 {def_s}\n\
             }} }}"
        )));
    }

    // `arr.map(FixedTap::new)` / `arr.map(f64::from)` / `arr.map(f32::from)` on fixed-size `[T; N]`
    if method == "map"
        && mc.args.len() == 1
        && let Some(ValueType::Array(_in_elem, n)) = infer_expr_type(&mc.receiver, ctx)
        && let Expr::Path(ExprPath { path, .. }) = &mc.args[0]
    {
        let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        let mapped: Option<(ElemType, String)> = match segs.as_slice() {
            [ty, m] if ty == "FixedTap" && m == "new" => {
                Some((ElemType::FixedTap, "fixed_tap_new(__x)".to_string()))
            }
            [ty, m] if ty == "f64" && m == "from" => {
                Some((ElemType::F64, "(__x).to_f64()".to_string()))
            }
            [ty, m] if ty == "f32" && m == "from" => {
                Some((ElemType::F32, "(__x).to_f32()".to_string()))
            }
            _ => None,
        };
        if let Some((out_elem, expr_tpl)) = mapped {
            let arr_s = lower_expr(&mc.receiver, ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let zero = out_elem.default_zero_blood(&ctx.helpers).ok_or_else(|| {
                LowerError::UnsupportedConstruct(
                    "path `.map()` output lacks zero initializer".into(),
                )
            })?;
            let call_s = expr_tpl.replace("__x", &format!("__msrc_{lid}[__mi_{lid}]"));
            return Ok(Some(format!(
                "{{ let __msrc_{lid} = {arr_s}\n\
                 let __mdst_{lid}: [{}; {n}] = [{zero}; {n}]\n\
                 let __mi_{lid}: u64 = 0u64\n\
                 while __mi_{lid} < {n}u64 {{\n\
                     __mdst_{lid}[__mi_{lid}] = {call_s}\n\
                     __mi_{lid} += 1u64\n\
                 }}\n\
                 __mdst_{lid} }}",
                out_elem.blood_name(&ctx.helpers),
            )));
        }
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
        return Ok(Some(format!(
            "{{ let __oh_{lid} = {recv_s}\n if __oh_{lid}.0 {{ __oh_{lid}.1 }} else {{ {fb_s} }} }}"
        )));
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
        return Ok(Some(out));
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
            return Ok(Some(format!(
                "(if {null_chk} {{ {body_s} }} else {{ {def_s} }})"
            )));
        }
    }

    // `(0..N).map(|k| body).collect()` inside a constructor field initializer -> unrolled `[...]`
    if method == "collect"
        && mc.args.is_empty()
        && let Expr::MethodCall(mc_map) = &*mc.receiver
        && mc_map.method == "map"
        && mc_map.args.len() == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc_map.args[0]
        && inputs.len() == 1
        && let Expr::Range(ExprRange {
            start: Some(st),
            limits: RangeLimits::HalfOpen(_),
            end: Some(en),
            ..
        }) = (match &*mc_map.receiver {
            Expr::Paren(p) => &*p.expr,
            other => other,
        })
        && eval_const_usize(st, &ctx.int_consts) == Some(0)
        && let Some(n) = eval_const_usize(en, &ctx.int_consts)
        && (1..=32).contains(&n)
    {
        if matches!(expected, Some(ValueType::Array(_, arr_n)) if arr_n != n) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`(0..{n}).map(...).collect()` length does not match expected array length"
            )));
        }
        let elem_exp = match expected {
            Some(ValueType::Array(e, arr_n)) if arr_n == n => Some(ValueType::Elem(e)),
            _ => None,
        };
        let pname_opt: Option<String> = match &inputs[0] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Wild(_) => None,
            Pat::Type(pt) => match &*pt.pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                Pat::Wild(_) => None,
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `(0..N).map(...).collect()`".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param in `(0..N).map(...).collect()`".into(),
                ));
            }
        };
        if let Some(ref pname) = pname_opt {
            reject_reserved_ident(pname, ctx, "range-map-collect param")?;
        }
        let snap = ctx.snapshot_scope();
        if let Some(ref pname) = pname_opt {
            ctx.record_local_rebind(pname);
            ctx.var_types
                .insert(pname.clone(), ValueType::Elem(ElemType::U64));
        }
        let elem_ty_eff = elem_exp.or_else(|| infer_expr_type(body, ctx));
        let elem_owns_heap = elem_ty_eff.is_some_and(|vt| vt.contains_heap(&ctx.helpers));
        if elem_owns_heap {
            if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                ctx.restore_scope(snap);
                return Err(LowerError::UnsupportedConstruct(
                    "`(0..N).map(...).collect()` producing heap-owning elements is only allowed inside a constructor field initializer".into(),
                ));
            }
            if expr_contains_return(body) {
                ctx.restore_scope(snap);
                return Err(LowerError::UnsupportedConstruct(
                    "`return` inside heap-owning `(0..N).map(...).collect()` would leak partially allocated elements".into(),
                ));
            }
        } else if elem_ty_eff.is_none()
            && ctx.in_ctor
            && ctx.in_primary_struct_field_init
            && expr_contains_return(body)
        {
            ctx.restore_scope(snap);
            return Err(LowerError::UnsupportedConstruct(
                "`return` inside `(0..N).map(...).collect()` within a constructor field initializer is unsupported".into(),
            ));
        }
        let prev_fi = if !elem_owns_heap && elem_ty_eff.is_some() {
            std::mem::replace(&mut ctx.in_primary_struct_field_init, false)
        } else {
            ctx.in_primary_struct_field_init
        };
        let body_res = match &**body {
            Expr::Block(eb) => lower_block(&eb.block, ctx, 2, elem_exp),
            other => lower_expr(other, ctx, elem_exp),
        };
        ctx.in_primary_struct_field_init = prev_fi;
        ctx.restore_scope(snap);
        let body_s = body_res?;
        let items: Vec<String> = (0..n)
            .map(|i| match &pname_opt {
                Some(pname) => format!("{{ let {pname}: u64 = {i}u64\n {body_s} }}"),
                None => format!("{{ {body_s} }}"),
            })
            .collect();
        return Ok(Some(format!("[{}]", items.join(", "))));
    }

    // `view_a.iter().chain(view_b).map(|s| body).sum()` on two `slice_f32_views`
    // (e.g. `let (recent, delayed) = self.history.split_at(COMPARED); recent.iter().chain(delayed).map(|s| s * s).sum()`)
    if method == "sum"
        && mc.args.is_empty()
        && let Expr::MethodCall(mc_map) = &*mc.receiver
        && mc_map.method == "map"
        && mc_map.args.len() == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc_map.args[0]
        && inputs.len() == 1
        && let Expr::MethodCall(mc_chain) = &*mc_map.receiver
        && mc_chain.method == "chain"
        && mc_chain.args.len() == 1
        && let Expr::MethodCall(mc_iter) = &*mc_chain.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(a_name) = expr_ident_name(&mc_iter.receiver)
        && let Some((a_arr, a_off, a_len, _)) = ctx.slice_f32_views.get(&a_name).cloned()
        && let Some(b_name) = expr_ident_name(&mc_chain.args[0])
        && let Some((b_arr, b_off, b_len, _)) = ctx.slice_f32_views.get(&b_name).cloned()
    {
        if expr_contains_return(body) {
            return Err(LowerError::UnsupportedConstruct(
                "`return` inside chained `.map().sum()` closure is unsupported".into(),
            ));
        }
        let vname = match &inputs[0] {
            Pat::Ident(pi) => pi.ident.to_string(),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in chained `.sum()`".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param in chained `.sum()`".into(),
                ));
            }
        };
        reject_reserved_ident(&vname, ctx, "chain sum map param")?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&vname);
        ctx.var_types
            .insert(vname.clone(), ValueType::Elem(ElemType::F32));
        let acc_elem = match expected
            .or_else(|| infer_expr_type(body, ctx))
            .and_then(ValueType::scalar)
        {
            Some(ElemType::F64) => ElemType::F64,
            _ => ElemType::F32,
        };
        let (acc_ty_s, acc_zero) = if acc_elem == ElemType::F64 {
            ("f64", "0.0")
        } else {
            ("f32", "0.0f32")
        };
        let body_res = lower_expr(body, ctx, Some(ValueType::Elem(acc_elem)));
        ctx.restore_scope(snap);
        let body_s = body_res?;
        return Ok(Some(format!(
            "{{ let __cs_{lid}: {acc_ty_s} = {acc_zero}\n\
             let __ci1_{lid}: u64 = 0u64\n\
             while __ci1_{lid} < {a_len} {{\n\
             let {vname}: f32 = {a_arr}[{a_off} + __ci1_{lid}]\n\
             __cs_{lid} += {body_s}\n\
             __ci1_{lid} += 1u64\n\
             }}\n\
             let __ci2_{lid}: u64 = 0u64\n\
             while __ci2_{lid} < {b_len} {{\n\
             let {vname}: f32 = {b_arr}[{b_off} + __ci2_{lid}]\n\
             __cs_{lid} += {body_s}\n\
             __ci2_{lid} += 1u64\n\
             }}\n\
             __cs_{lid} }}"
        )));
    }

    // `arr.iter().map(|x| body).sum()` / `arr_slice_alias.iter().map(|x| body).sum()`
    if method == "sum"
        && mc.args.is_empty()
        && let Expr::MethodCall(mc_map) = &*mc.receiver
        && mc_map.method == "map"
        && mc_map.args.len() == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc_map.args[0]
        && inputs.len() == 1
        && let Expr::MethodCall(mc_iter) = &*mc_map.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
    {
        let slice_src: Option<(String, ElemType, String)> = if let Some(aname) =
            expr_ident_name(&mc_iter.receiver)
            && let Some((arr_s, elem, _n, len_var)) = ctx.arr_slice_aliases.get(&aname).cloned()
        {
            Some((arr_s, elem, len_var))
        } else if let Some((arr_base, elem, n, dyn_end)) =
            extract_array_or_prefix_slice(&mc_iter.receiver, ctx)
        {
            let arr_s = lower_expr(arr_base, ctx, None)?;
            let len_s = match dyn_end {
                Some(en) => {
                    let es = lower_expr(en, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    format!("min_u64({n}u64, {es})")
                }
                None => format!("{n}u64"),
            };
            Some((arr_s, elem, len_s))
        } else {
            None
        };
        if let Some((arr_s, elem, len_s)) = slice_src {
            if expr_contains_return(body) {
                return Err(LowerError::UnsupportedConstruct(
                    "`return` inside `.iter().map().sum()` closure is unsupported".into(),
                ));
            }
            let vname = match &inputs[0] {
                Pat::Ident(pi) => pi.ident.to_string(),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => pi.ident.to_string(),
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(
                            "complex closure param in `.iter().map(...).sum()`".into(),
                        ));
                    }
                },
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `.iter().map(...).sum()`".into(),
                    ));
                }
            };
            reject_reserved_ident(&vname, ctx, "sum map param")?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&vname);
            ctx.var_types.insert(vname.clone(), ValueType::Elem(elem));
            if ValueType::Elem(elem).contains_heap(&ctx.helpers) {
                ctx.mut_ref_aliases.insert(
                    vname.clone(),
                    (ValueType::Elem(elem), format!("{arr_s}[__si_{lid}]")),
                );
            }
            let sum_ty = expected
                .or_else(|| infer_expr_type(body, ctx))
                .unwrap_or(ValueType::Elem(ElemType::F32));
            let body_res = lower_expr(body, ctx, Some(sum_ty));
            ctx.restore_scope(snap);
            let body_s = body_res?;
            let (ty_s, zero_s) = match sum_ty {
                ValueType::Elem(ElemType::F64) => ("f64", "0.0"),
                ValueType::Elem(ElemType::U64) => ("u64", "0u64"),
                ValueType::Elem(ElemType::U32) => ("u32", "0u32"),
                ValueType::Elem(ElemType::I32) => ("i32", "0i32"),
                _ => ("f32", "0.0f32"),
            };
            let bind_line = if ValueType::Elem(elem).contains_heap(&ctx.helpers) {
                String::new()
            } else {
                format!(
                    "let {vname}: {} = {arr_s}[__si_{lid}]\n",
                    elem.blood_name(&ctx.helpers)
                )
            };
            return Ok(Some(format!(
                "{{ let __sl_{lid}: u64 = {len_s}\n\
                 let __sacc_{lid}: {ty_s} = {zero_s}\n\
                 let __si_{lid}: u64 = 0u64\n\
                 while __si_{lid} < __sl_{lid} {{\n\
                     {bind_line}\
                     __sacc_{lid} += ({body_s})\n\
                     __si_{lid} += 1u64\n\
                 }}\n\
                 __sacc_{lid} }}"
            )));
        }
    }

    // `arr.map(|x| body)` or `arr2d.map(|[a, b]| body)` or `arr2d.map(|row| body)` on fixed-size arrays
    if method == "map"
        && mc.args.len() == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        if let Some(ValueType::Array(in_elem, n)) = infer_expr_type(&mc.receiver, ctx)
            && let Pat::Ident(pi) = &inputs[0]
        {
            if ValueType::Elem(in_elem).contains_heap(&ctx.helpers) {
                return Err(LowerError::UnsupportedConstruct(
                    "array `.map()` over heap-owning elements would shallow-copy and double-free"
                        .into(),
                ));
            }
            if matches!(
                expected,
                Some(ValueType::Array(_, arr_n) | ValueType::Array2D(_, _, arr_n)) if arr_n != n
            ) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "array `.map()` length {n} does not match expected array length"
                )));
            }
            let xname = pi.ident.to_string();
            reject_reserved_ident(&xname, ctx, "array map param")?;
            let prev_recv_fi = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
            let arr_res = lower_expr(&mc.receiver, ctx, Some(ValueType::Array(in_elem, n)));
            ctx.in_primary_struct_field_init = prev_recv_fi;
            let arr_s = arr_res?;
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
            let out_owns_heap = inferred_out.contains_heap(&ctx.helpers);
            if out_owns_heap {
                if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                    ctx.restore_scope(snap);
                    return Err(LowerError::UnsupportedConstruct(
                        "array `.map()` producing heap-owning elements is only allowed inside a constructor field initializer"
                            .into(),
                    ));
                }
                if expr_contains_return(body) {
                    ctx.restore_scope(snap);
                    return Err(LowerError::UnsupportedConstruct(
                        "`return` inside heap-owning array `.map()` would leak partially allocated elements"
                            .into(),
                    ));
                }
            }
            let prev_body_fi = if !out_owns_heap {
                std::mem::replace(&mut ctx.in_primary_struct_field_init, false)
            } else {
                ctx.in_primary_struct_field_init
            };
            let body_res = lower_expr(body, ctx, Some(inferred_out));
            ctx.in_primary_struct_field_init = prev_body_fi;
            ctx.restore_scope(snap);
            let body_s = body_res?;
            let lid = ctx.alloc_loop_id();
            if let Some(zero) = inferred_out.default_zero_blood(&ctx.helpers) {
                let out_arr_ty = match inferred_out {
                    ValueType::Elem(e) => format!("[{}; {n}]", e.blood_name(&ctx.helpers)),
                    ValueType::Array(e, m) => {
                        format!("[[{}; {m}]; {n}]", e.blood_name(&ctx.helpers))
                    }
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(
                            "unsupported array `.map()` output element type".into(),
                        ));
                    }
                };
                return Ok(Some(format!(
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
                )));
            }
            if n <= 8 {
                let items: Vec<String> = (0..n)
                    .map(|i| {
                        format!(
                            "{{ let {xname}: {} = __msrc_{lid}[{i}u64]\n {body_s} }}",
                            in_elem.blood_name(&ctx.helpers)
                        )
                    })
                    .collect();
                return Ok(Some(format!(
                    "{{ let __msrc_{lid} = {arr_s}\n [{}] }}",
                    items.join(", ")
                )));
            }
            return Err(LowerError::UnsupportedConstruct(
                "array `.map()` output element type lacks zero initializer".into(),
            ));
        }
        if let Some(ValueType::Array2D(in_elem, inner_m, n)) = infer_expr_type(&mc.receiver, ctx)
            && let Pat::Ident(pi) = &inputs[0]
        {
            if ValueType::Elem(in_elem).contains_heap(&ctx.helpers) {
                return Err(LowerError::UnsupportedConstruct(
                    "2D array `.map()` over heap-owning elements would shallow-copy and double-free"
                        .into(),
                ));
            }
            if matches!(
                expected,
                Some(ValueType::Array(_, arr_n) | ValueType::Array2D(_, _, arr_n)) if arr_n != n
            ) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "2D array `.map()` length {n} does not match expected array length"
                )));
            }
            let rname = pi.ident.to_string();
            reject_reserved_ident(&rname, ctx, "array2d map param")?;
            let prev_recv_fi = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
            let arr_res = lower_expr(
                &mc.receiver,
                ctx,
                Some(ValueType::Array2D(in_elem, inner_m, n)),
            );
            ctx.in_primary_struct_field_init = prev_recv_fi;
            let arr_s = arr_res?;
            let out_elem_ty = match expected {
                Some(ValueType::Array(e, _)) => Some(ValueType::Elem(e)),
                Some(ValueType::Array2D(e, m, _)) => Some(ValueType::Array(e, m)),
                _ => None,
            };
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&rname);
            ctx.var_types
                .insert(rname.clone(), ValueType::Array(in_elem, inner_m));
            let inferred_out = out_elem_ty
                .or_else(|| infer_expr_type(body, ctx))
                .unwrap_or(ValueType::Array(in_elem, inner_m));
            let out_owns_heap = inferred_out.contains_heap(&ctx.helpers);
            if out_owns_heap {
                if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                    ctx.restore_scope(snap);
                    return Err(LowerError::UnsupportedConstruct(
                        "2D array `.map()` producing heap-owning elements is only allowed inside a constructor field initializer"
                            .into(),
                    ));
                }
                if expr_contains_return(body) {
                    ctx.restore_scope(snap);
                    return Err(LowerError::UnsupportedConstruct(
                        "`return` inside heap-owning 2D array `.map()` would leak partially allocated elements"
                            .into(),
                    ));
                }
            }
            let prev_body_fi = if !out_owns_heap {
                std::mem::replace(&mut ctx.in_primary_struct_field_init, false)
            } else {
                ctx.in_primary_struct_field_init
            };
            let body_res = lower_expr(body, ctx, Some(inferred_out));
            ctx.in_primary_struct_field_init = prev_body_fi;
            ctx.restore_scope(snap);
            let body_s = body_res?;
            let lid = ctx.alloc_loop_id();
            let row_ty_s = format!("[{}; {inner_m}]", in_elem.blood_name(&ctx.helpers));
            if let Some(zero) = inferred_out.default_zero_blood(&ctx.helpers) {
                let out_arr_ty = match inferred_out {
                    ValueType::Elem(e) => format!("[{}; {n}]", e.blood_name(&ctx.helpers)),
                    ValueType::Array(e, m) => {
                        format!("[[{}; {m}]; {n}]", e.blood_name(&ctx.helpers))
                    }
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(
                            "unsupported 2D array `.map()` output element type".into(),
                        ));
                    }
                };
                return Ok(Some(format!(
                    "{{ let __msrc_{lid} = {arr_s}\n\
                     let __mdst_{lid}: {out_arr_ty} = [{zero}; {n}]\n\
                     let __mi_{lid}: u64 = 0u64\n\
                     while __mi_{lid} < {n}u64 {{\n\
                         let {rname}: {row_ty_s} = __msrc_{lid}[__mi_{lid}]\n\
                         __mdst_{lid}[__mi_{lid}] = {body_s}\n\
                         __mi_{lid} += 1u64\n\
                     }}\n\
                     __mdst_{lid} }}"
                )));
            }
            if n <= 8 {
                let items: Vec<String> = (0..n)
                    .map(|i| {
                        format!("{{ let {rname}: {row_ty_s} = __msrc_{lid}[{i}u64]\n {body_s} }}")
                    })
                    .collect();
                return Ok(Some(format!(
                    "{{ let __msrc_{lid} = {arr_s}\n [{}] }}",
                    items.join(", ")
                )));
            }
            return Err(LowerError::UnsupportedConstruct(
                "2D array `.map()` output element type lacks zero initializer".into(),
            ));
        }
        if let Some(ValueType::Array2D(in_elem, inner_m, n)) = infer_expr_type(&mc.receiver, ctx)
            && let Pat::Slice(PatSlice { elems: se, .. }) = &inputs[0]
            && se.len() == inner_m
        {
            if ValueType::Elem(in_elem).contains_heap(&ctx.helpers) {
                return Err(LowerError::UnsupportedConstruct(
                    "2D array `.map()` over heap-owning elements would shallow-copy and double-free"
                        .into(),
                ));
            }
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
            let prev_recv_fi = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
            let arr_res = lower_expr(
                &mc.receiver,
                ctx,
                Some(ValueType::Array2D(in_elem, inner_m, n)),
            );
            ctx.in_primary_struct_field_init = prev_recv_fi;
            let arr_s = arr_res?;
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
            let out_owns_heap = inferred_out.contains_heap(&ctx.helpers);
            if out_owns_heap {
                if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                    ctx.restore_scope(snap);
                    return Err(LowerError::UnsupportedConstruct(
                        "2D array `.map()` producing heap-owning elements is only allowed inside a constructor field initializer"
                            .into(),
                    ));
                }
                if expr_contains_return(body) {
                    ctx.restore_scope(snap);
                    return Err(LowerError::UnsupportedConstruct(
                        "`return` inside heap-owning 2D array `.map()` would leak partially allocated elements"
                            .into(),
                    ));
                }
            }
            let prev_body_fi = if !out_owns_heap {
                std::mem::replace(&mut ctx.in_primary_struct_field_init, false)
            } else {
                ctx.in_primary_struct_field_init
            };
            let body_res = lower_expr(body, ctx, Some(inferred_out));
            ctx.in_primary_struct_field_init = prev_body_fi;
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
            return Ok(Some(format!(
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
            )));
        }
    }

    Ok(None)
}

#[inline(never)]
fn try_lower_method_p2(
    mc: &ExprMethodCall,
    method: &str,
    ctx: &mut EmitCtx,
    expected: Option<ValueType>,
) -> Result<Option<String>, LowerError> {
    let _ = expected;
    // `arr.iter().sum()` on fixed-size numeric array `[T; N]`
    if method == "sum"
        && mc.args.is_empty()
        && let Expr::MethodCall(mc_iter) = &*mc.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(ValueType::Array(el, n)) = infer_expr_type(&mc_iter.receiver, ctx)
        && matches!(
            el,
            ElemType::F32 | ElemType::F64 | ElemType::I32 | ElemType::U32 | ElemType::U64
        )
    {
        let arr_s = lower_expr(&mc_iter.receiver, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let zero = el.default_zero_blood(&ctx.helpers).unwrap();
        let bt = el.blood_name(&ctx.helpers);
        return Ok(Some(format!(
            "{{ let __asa_{lid} = {arr_s}\n\
             let __asum_{lid}: {bt} = {zero}\n\
             let __asi_{lid}: u64 = 0u64\n\
             while __asi_{lid} < {n}u64 {{\n\
                 __asum_{lid} += __asa_{lid}[__asi_{lid}]\n\
                 __asi_{lid} += 1u64\n\
             }}\n\
             __asum_{lid} }}"
        )));
    }

    // `(lo..hi).all(|v| pred)` / `(lo..=hi).any(|v| pred)` on integer ranges
    if matches!(method, "all" | "any")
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
        if expr_contains_return(body) {
            return Err(LowerError::UnsupportedConstruct(
                "`return` inside range `.all()`/`.any()` closure is unsupported".into(),
            ));
        }
        let kname = k_ident.to_string();
        reject_reserved_ident(&kname, ctx, "range all/any param")?;
        let idx_elem = infer_expr_type(lo, ctx)
            .or_else(|| infer_expr_type(hi, ctx))
            .and_then(ValueType::scalar)
            .unwrap_or(ElemType::U64);
        let one = match idx_elem {
            ElemType::U8 => "1u8",
            ElemType::U16 => "1u16",
            ElemType::U32 => "1u32",
            ElemType::I32 => "1i32",
            ElemType::I64 => "1i64",
            ElemType::U64 => "1u64",
            other => {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "non-integer range type `{other:?}` in `.{method}()`"
                )));
            }
        };
        let idx_ty = ValueType::Elem(idx_elem);
        let lo_s = lower_expr(lo, ctx, Some(idx_ty))?;
        let hi_s = lower_expr(hi, ctx, Some(idx_ty))?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&kname);
        ctx.var_types.insert(kname.clone(), idx_ty);
        let pred_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
        ctx.restore_scope(snap);
        let pred_s = pred_res?;
        let idx_bt = idx_elem.blood_name(&ctx.helpers);
        let is_all = method == "all";
        let init_val = if is_all { "true" } else { "false" };
        let short_cond = if is_all {
            format!("!({pred_s})")
        } else {
            pred_s
        };
        let hit_val = if is_all { "false" } else { "true" };
        let step_lines = match limits {
            RangeLimits::HalfOpen(_) => format!("__ra_i_{lid} += {one}"),
            // Guard against `@overflow(wrap)` infinite loop when `__ra_end == T::MAX`.
            RangeLimits::Closed(_) => {
                format!("if __ra_i_{lid} == __ra_end_{lid} {{ break }}\n __ra_i_{lid} += {one}")
            }
        };
        let cmp = match limits {
            RangeLimits::HalfOpen(_) => "<",
            RangeLimits::Closed(_) => "<=",
        };
        return Ok(Some(format!(
            "{{ let __ra_ok_{lid}: bool = {init_val}\n\
             let __ra_end_{lid}: {idx_bt} = {hi_s}\n\
             let __ra_i_{lid}: {idx_bt} = {lo_s}\n\
             while __ra_i_{lid} {cmp} __ra_end_{lid} {{\n\
                 let {kname}: {idx_bt} = __ra_i_{lid}\n\
                 if {short_cond} {{ __ra_ok_{lid} = {hit_val}; break }}\n\
                 {step_lines}\n\
             }}\n\
             __ra_ok_{lid} }}"
        )));
    }

    // `slice.iter()[.take(k)].all(|v| pred)` / `.any(|v| pred)` on `&[f32]` slice parameters
    if matches!(method, "all" | "any")
        && mc.args.len() == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        let (iter_mc_opt, take_arg_opt) = match &*mc.receiver {
            Expr::MethodCall(mc_take) if mc_take.method == "take" && mc_take.args.len() == 1 => {
                if let Expr::MethodCall(mc_iter) = &*mc_take.receiver
                    && mc_iter.method == "iter"
                    && mc_iter.args.is_empty()
                {
                    (Some(mc_iter), Some(&mc_take.args[0]))
                } else {
                    (None, None)
                }
            }
            Expr::MethodCall(mc_iter) if mc_iter.method == "iter" && mc_iter.args.is_empty() => {
                (Some(mc_iter), None)
            }
            _ => (None, None),
        };
        if let Some(mc_iter) = iter_mc_opt
            && let Some(sname) = expr_ident_name(&mc_iter.receiver)
            && let Some(len_var) = ctx.slice_f32_params.get(&sname).cloned()
        {
            if expr_contains_return(body) {
                return Err(LowerError::UnsupportedConstruct(
                    "`return` inside `&[f32]` `.all()`/`.any()` closure is unsupported".into(),
                ));
            }
            let vname = match &inputs[0] {
                Pat::Ident(pi) => pi.ident.to_string(),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => pi.ident.to_string(),
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(
                            "complex closure param in `&[f32]` `.all()`/`.any()`".into(),
                        ));
                    }
                },
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `&[f32]` `.all()`/`.any()`".into(),
                    ));
                }
            };
            reject_reserved_ident(&vname, ctx, "slice all/any param")?;
            let lim_s = match take_arg_opt {
                Some(te) => {
                    let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    format!("min_u64({ts}, {len_var})")
                }
                None => len_var,
            };
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&vname);
            ctx.var_types
                .insert(vname.clone(), ValueType::Elem(ElemType::F32));
            let pred_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
            ctx.restore_scope(snap);
            let pred_s = pred_res?;
            let is_all = method == "all";
            let init_val = if is_all { "true" } else { "false" };
            let short_cond = if is_all {
                format!("!({pred_s})")
            } else {
                pred_s
            };
            let hit_val = if is_all { "false" } else { "true" };
            return Ok(Some(format!(
                "{{ let __sa_ok_{lid}: bool = {init_val}\n\
                 let __sa_lim_{lid}: u64 = if {sname}.is_null() {{ 0u64 }} else {{ {lim_s} }}\n\
                 let __sa_i_{lid}: u64 = 0u64\n\
                 while __sa_i_{lid} < __sa_lim_{lid} {{\n\
                     let {vname}: f32 = {sname}.read_at(__sa_i_{lid})\n\
                     if {short_cond} {{ __sa_ok_{lid} = {hit_val}; break }}\n\
                     __sa_i_{lid} += 1u64\n\
                 }}\n\
                 __sa_ok_{lid} }}"
            )));
        }
    }

    // `self.states.iter().flatten().flatten().fold(init, |acc, v| body)` on 3D fixed array
    if method == "fold"
        && mc.args.len() == 2
        && let Expr::MethodCall(mc_f2) = &*mc.receiver
        && mc_f2.method == "flatten"
        && let Expr::MethodCall(mc_f1) = &*mc_f2.receiver
        && mc_f1.method == "flatten"
        && let Expr::MethodCall(mc_it) = &*mc_f1.receiver
        && mc_it.method == "iter"
        && let Some(ValueType::Array3D(el, k, m, n)) = infer_expr_type(&mc_it.receiver, ctx)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
        && inputs.len() == 2
        && let (Pat::Ident(pa), Pat::Ident(pv)) = (&inputs[0], &inputs[1])
    {
        let aname = pa.ident.to_string();
        let vname = pv.ident.to_string();
        reject_reserved_ident(&aname, ctx, "fold3d acc")?;
        reject_reserved_ident(&vname, ctx, "fold3d elem")?;
        let acc_ty = infer_expr_type(&mc.args[0], ctx)
            .or(expected)
            .unwrap_or(ValueType::Elem(el));
        let init_s = lower_expr(&mc.args[0], ctx, Some(acc_ty))?;
        let arr_s = lower_expr(&mc_it.receiver, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&aname);
        ctx.record_local_rebind(&vname);
        ctx.var_types.insert(aname.clone(), acc_ty);
        ctx.var_types.insert(vname.clone(), ValueType::Elem(el));
        let body_res = lower_expr(body, ctx, Some(acc_ty));
        ctx.restore_scope(snap);
        let body_s = body_res?;
        return Ok(Some(format!(
            "{{ let __f3a_{lid} = {arr_s}\n\
             let __f3acc_{lid}: {} = {init_s}\n\
             let __f3i_{lid}: u64 = 0u64\n\
             while __f3i_{lid} < {n}u64 {{\n\
                 let __f3j_{lid}: u64 = 0u64\n\
                 while __f3j_{lid} < {m}u64 {{\n\
                     let __f3k_{lid}: u64 = 0u64\n\
                     while __f3k_{lid} < {k}u64 {{\n\
                         let {aname}: {} = __f3acc_{lid}\n\
                         let {vname}: {} = __f3a_{lid}[__f3i_{lid}][__f3j_{lid}][__f3k_{lid}]\n\
                         __f3acc_{lid} = {body_s}\n\
                         __f3k_{lid} += 1u64\n\
                     }}\n\
                     __f3j_{lid} += 1u64\n\
                 }}\n\
                 __f3i_{lid} += 1u64\n\
             }}\n\
             __f3acc_{lid} }}",
            acc_ty.blood_name(&ctx.helpers),
            acc_ty.blood_name(&ctx.helpers),
            el.blood_name(&ctx.helpers),
        )));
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
        if expr_contains_return(body) {
            return Err(LowerError::UnsupportedConstruct(
                "`return` inside range `.map().sum()` closure is unsupported".into(),
            ));
        }
        let kname = k_ident.to_string();
        reject_reserved_ident(&kname, ctx, "range sum param")?;
        let idx_elem = infer_expr_type(lo, ctx)
            .or_else(|| infer_expr_type(hi, ctx))
            .and_then(ValueType::scalar)
            .unwrap_or(ElemType::I32);
        let one = match idx_elem {
            ElemType::U8 => "1u8",
            ElemType::U16 => "1u16",
            ElemType::U32 => "1u32",
            ElemType::I32 => "1i32",
            ElemType::I64 => "1i64",
            ElemType::U64 => "1u64",
            other => {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "non-integer range type `{other:?}` in `.map().sum()`"
                )));
            }
        };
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
        let step_lines = match limits {
            RangeLimits::HalfOpen(_) => format!("__si_{lid} += {one}"),
            RangeLimits::Closed(_) => {
                format!("if __si_{lid} == __shi_{lid} {{ break }}\n __si_{lid} += {one}")
            }
        };
        let zero = match acc_elem {
            ElemType::F32 => "0.0f32",
            _ => "0.0",
        };
        let idx_bt = idx_elem.blood_name(&ctx.helpers);
        let acc_bt = acc_elem.blood_name(&ctx.helpers);
        return Ok(Some(format!(
            "{{ let __slo_{lid}: {idx_bt} = {lo_s}\n\
             let __shi_{lid}: {idx_bt} = {hi_s}\n\
             let __sacc_{lid}: {acc_bt} = {zero}\n\
             let __si_{lid}: {idx_bt} = __slo_{lid}\n\
             while __si_{lid} {cmp} __shi_{lid} {{\n\
                 let {kname}: {idx_bt} = __si_{lid}\n\
                 __sacc_{lid} = __sacc_{lid} + ({body_s})\n\
                 {step_lines}\n\
             }}\n\
             __sacc_{lid} }}"
        )));
    }

    // `buf.is_empty()` on planar input/output buffer or stereo port slice
    if ctx.current_fn_is_process_planar && method == "is_empty" && mc.args.is_empty() {
        if map_input_buf(&mc.receiver, ctx).is_some() || map_output_buf(&mc.receiver, ctx).is_some()
        {
            return Ok(Some("(frames == 0u64)".to_string()));
        }
        if let Some(pname) = expr_ident_name(&mc.receiver)
            && !ctx.shadowed_planar_args.contains(&pname)
            && (ctx.port_plan.find_input_by_param(&pname).is_some()
                || ctx.port_plan.find_output_by_param(&pname).is_some()
                || ctx.active_opt_output_ports.contains_key(&pname))
        {
            return Ok(Some("false".to_string()));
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
        return Ok(Some(format!(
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
        )));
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
            return Ok(Some(format!(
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
            )));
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
            return Ok(Some(format!(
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
            )));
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
            return Ok(Some(format!(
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
            )));
        }
    }

    // `slice.iter()[.take(n)].any(|v| body)` on `&[f32]` slice param or planar input buffer
    // (e.g. `packed.iter().any(|v| !v.is_finite())`, `cv.iter().take(frames).any(|v| v.abs() >= 0.002)`)
    if method == "any"
        && mc.args.len() == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        let (iter_recv, take_opt) = match &*mc.receiver {
            Expr::MethodCall(mc_t) if mc_t.method == "take" && mc_t.args.len() == 1 => {
                (&*mc_t.receiver, Some(&mc_t.args[0]))
            }
            other => (other, None),
        };
        if let Expr::MethodCall(mc_iter) = iter_recv
            && mc_iter.method == "iter"
            && mc_iter.args.is_empty()
            && let Some(sname) = expr_ident_name(&mc_iter.receiver)
        {
            let ptr_and_len: Option<(String, String)> = if let Some(len_var) =
                ctx.slice_f32_params.get(&sname).cloned()
            {
                Some((sname.clone(), len_var))
            } else if let Some((ptr, _, len_var)) = ctx.subslice_input_bindings.get(&sname).cloned()
            {
                Some((ptr, len_var))
            } else {
                ctx.input_buf_bindings
                    .get(&sname)
                    .cloned()
                    .map(|ptr| (ptr, "frames".to_string()))
            };
            if let Some((ptr, base_len)) = ptr_and_len {
                let pname = match &inputs[0] {
                    Pat::Ident(pi) => pi.ident.to_string(),
                    Pat::Type(pt) => match &*pt.pat {
                        Pat::Ident(pi) => pi.ident.to_string(),
                        _ => {
                            return Err(LowerError::UnsupportedConstruct(
                                "complex closure param in slice `.any()`".into(),
                            ));
                        }
                    },
                    Pat::Reference(PatReference { pat, .. }) => match &**pat {
                        Pat::Ident(pi) => pi.ident.to_string(),
                        _ => {
                            return Err(LowerError::UnsupportedConstruct(
                                "complex closure param in slice `.any()`".into(),
                            ));
                        }
                    },
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(
                            "complex closure param in slice `.any()`".into(),
                        ));
                    }
                };
                reject_reserved_ident(&pname, ctx, "slice any closure param")?;
                let lim_s = match take_opt {
                    Some(te) => {
                        let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        format!("min_u64({base_len}, {ts})")
                    }
                    None => base_len,
                };
                let lid = ctx.alloc_loop_id();
                let snap = ctx.snapshot_scope();
                ctx.record_local_rebind(&pname);
                ctx.var_types
                    .insert(pname.clone(), ValueType::Elem(ElemType::F32));
                let body_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
                ctx.restore_scope(snap);
                let body_s = body_res?;
                return Ok(Some(format!(
                    "{{ let __yok_{lid}: bool = false\n\
                     let __yn_{lid}: u64 = if {ptr}.is_null() {{ 0u64 }} else {{ {lim_s} }}\n\
                     let __yi_{lid}: u64 = 0u64\n\
                     while __yi_{lid} < __yn_{lid} {{\n\
                     let {pname}: f32 = {ptr}.read_at(__yi_{lid})\n\
                     if {body_s} {{ __yok_{lid} = true\n break }}\n\
                     __yi_{lid} += 1u64\n\
                     }}\n\
                     __yok_{lid} }}"
                )));
            }
        }
    }

    // `arr.iter().all(|x| body)` / `arr.iter().any(|x| body)` on fixed-size `[T; N]`
    if matches!(method, "all" | "any")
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
                        "complex closure param in `.all()`/`.any()`".into(),
                    ));
                }
            },
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `.all()`/`.any()`".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param in `.all()`/`.any()`".into(),
                ));
            }
        };
        if ValueType::Elem(elem).contains_heap(&ctx.helpers) {
            return Err(LowerError::UnsupportedConstruct(
                "`.all()`/`.any()` over heap-owning array elements is unsupported".into(),
            ));
        }
        reject_reserved_ident(&pname, ctx, "all/any closure param")?;
        let arr_s = lower_expr(&mc_iter.receiver, ctx, Some(ValueType::Array(elem, n)))?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&pname);
        ctx.var_types.insert(pname.clone(), ValueType::Elem(elem));
        let body_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
        ctx.restore_scope(snap);
        let body_s = body_res?;
        let is_any = method == "any";
        let init_val = if is_any { "false" } else { "true" };
        let hit_cond = if is_any {
            format!("({body_s})")
        } else {
            format!("!({body_s})")
        };
        let hit_val = if is_any { "true" } else { "false" };
        return Ok(Some(format!(
            "{{ let __aa_{lid} = {arr_s}\n\
             let __aok_{lid}: bool = {init_val}\n\
             let __ai_{lid}: u64 = 0u64\n\
             while __ai_{lid} < {n}u64 {{\n\
                 let {pname}: {} = __aa_{lid}[__ai_{lid}]\n\
                 if {hit_cond} {{ __aok_{lid} = {hit_val}; break }}\n\
                 __ai_{lid} += 1u64\n\
             }}\n\
             __aok_{lid} }}",
            elem.blood_name(&ctx.helpers)
        )));
    }

    // `args.last().unwrap()` / `args.first().unwrap()` on `&[f32]` slice param
    if method == "unwrap"
        && mc.args.is_empty()
        && let Expr::MethodCall(inner) = &*mc.receiver
        && matches!(inner.method.to_string().as_str(), "last" | "first")
        && inner.args.is_empty()
        && let Some(sname) = expr_ident_name(&inner.receiver)
        && let Some(len_var) = ctx.slice_f32_params.get(&sname).cloned()
    {
        if inner.method == "last" {
            return Ok(Some(format!(
                "(if {len_var} > 0u64 {{ {sname}.read_at({len_var} - 1u64) }} else {{ 0.0f32 }})"
            )));
        }
        return Ok(Some(format!(
            "(if {len_var} > 0u64 {{ {sname}.read_at(0u64) }} else {{ 0.0f32 }})"
        )));
    }

    // `self.target.get(id as usize).copied()` -> `OptF32` `(bool, f32)`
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
        let lid = ctx.alloc_loop_id();
        return Ok(Some(format!(
            "{{ let __gi_{lid}: u64 = {idx}\n if __gi_{lid} < {n}u64 {{ (true, {arr}[__gi_{lid}]) }} else {{ (false, 0.0f32) }} }}"
        )));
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
        return Ok(Some(format!(
            "{{ let {tmp} = {base_s}\n [{}] }}",
            items.join(", ")
        )));
    }

    // `arr2d.map(|row| body)` on fixed-size `[[T; M]; N]` (`N <= 8`)
    if method == "map"
        && mc.args.len() == 1
        && let Some(ValueType::Array2D(elem, m, n)) = infer_expr_type(&mc.receiver, ctx)
        && n <= 8
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        let pname = match &inputs[0] {
            Pat::Ident(pi) => pi.ident.to_string(),
            Pat::Type(pt) => match &*pt.pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in 2D `.map()`".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param in 2D `.map()`".into(),
                ));
            }
        };
        reject_reserved_ident(&pname, ctx, "map closure param")?;
        let recv_s = lower_expr(&mc.receiver, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let tmp = format!("__map2d_{lid}");
        let out_row_expected = match expected {
            Some(ValueType::Array2D(oe, om, _)) => Some(ValueType::Array(oe, om)),
            Some(ValueType::Array(oe, _)) => Some(ValueType::Elem(oe)),
            _ => None,
        };
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&pname);
        ctx.var_types
            .insert(pname.clone(), ValueType::Array(elem, m));
        let body_res = lower_expr(body, ctx, out_row_expected);
        ctx.restore_scope(snap);
        let body_s = body_res?;
        let row_ty = ValueType::Array(elem, m).blood_name(&ctx.helpers);
        let items: Vec<String> = (0..n)
            .map(|i| format!("{{ let {pname}: {row_ty} = {tmp}[{i}u64]\n {body_s} }}"))
            .collect();
        return Ok(Some(format!(
            "{{ let {tmp} = {recv_s}\n [{}] }}",
            items.join(", ")
        )));
    }

    // `arr.map(|x| body)` on fixed-size `[T; N]` (`N <= 8`)
    if method == "map"
        && mc.args.len() == 1
        && let Some(ValueType::Array(elem, n)) = infer_expr_type(&mc.receiver, ctx)
        && n <= 8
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
        let out_elem_expected = match expected {
            Some(ValueType::Array(oe, _)) => Some(ValueType::Elem(oe)),
            _ => None,
        };
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&pname);
        ctx.var_types.insert(pname.clone(), ValueType::Elem(elem));
        let body_res = lower_expr(body, ctx, out_elem_expected);
        ctx.restore_scope(snap);
        let body_s = body_res?;
        let items: Vec<String> = (0..n)
            .map(|i| {
                format!(
                    "{{ let {pname}: {} = {tmp}[{i}u64]\n {body_s} }}",
                    elem.blood_name(&ctx.helpers)
                )
            })
            .collect();
        return Ok(Some(format!(
            "{{ let {tmp} = {recv_s}\n [{}] }}",
            items.join(", ")
        )));
    }

    Ok(None)
}

#[inline(never)]
fn try_lower_method_p3(
    mc: &ExprMethodCall,
    method: &str,
    ctx: &mut EmitCtx,
    expected: Option<ValueType>,
) -> Result<Option<String>, LowerError> {
    let _ = expected;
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
        return Ok(Some(format!(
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
        )));
    }

    // `arr1d.iter().chain(arr2d.iter().flatten()).map(BlockAllpass::len).fold(init, usize::min)`
    if method == "fold"
        && mc.args.len() == 2
        && let Expr::MethodCall(mc_map) = &*mc.receiver
        && mc_map.method == "map"
        && mc_map.args.len() == 1
        && let Expr::MethodCall(mc_chain) = &*mc_map.receiver
        && mc_chain.method == "chain"
        && mc_chain.args.len() == 1
        && let Expr::MethodCall(mc_ia) = &*mc_chain.receiver
        && mc_ia.method == "iter"
        && mc_ia.args.is_empty()
        && let Some(ValueType::Array(ElemType::BlockAllpass, na)) =
            infer_expr_type(&mc_ia.receiver, ctx)
        && let Expr::MethodCall(mc_flat) = &mc_chain.args[0]
        && mc_flat.method == "flatten"
        && mc_flat.args.is_empty()
        && let Expr::MethodCall(mc_ib) = &*mc_flat.receiver
        && mc_ib.method == "iter"
        && mc_ib.args.is_empty()
        && let Some(ValueType::Array2D(ElemType::BlockAllpass, mb, nb)) =
            infer_expr_type(&mc_ib.receiver, ctx)
        && let Expr::Path(ExprPath { path: map_p, .. }) = &mc_map.args[0]
        && let Expr::Path(ExprPath { path: fold_p, .. }) = &mc.args[1]
    {
        let map_segs: Vec<String> = map_p.segments.iter().map(|s| s.ident.to_string()).collect();
        let fold_segs: Vec<String> = fold_p
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if map_segs.as_slice() == ["BlockAllpass", "len"]
            && fold_segs.as_slice() == ["usize", "min"]
        {
            let a_s = lower_expr(&mc_ia.receiver, ctx, None)?;
            let b_s = lower_expr(&mc_ib.receiver, ctx, None)?;
            let init_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lid = ctx.alloc_loop_id();
            return Ok(Some(format!(
                "{{ let __facc_{lid}: u64 = {init_s}\n\
                 let __fa_{lid}: u64 = 0u64\n\
                 while __fa_{lid} < {na}u64 {{\n\
                     __facc_{lid} = min_u64(__facc_{lid}, block_allpass_len({a_s}[__fa_{lid}]))\n\
                     __fa_{lid} += 1u64\n\
                 }}\n\
                 let __fi0_{lid}: u64 = 0u64\n\
                 while __fi0_{lid} < {nb}u64 {{\n\
                     let __fi1_{lid}: u64 = 0u64\n\
                     while __fi1_{lid} < {mb}u64 {{\n\
                         __facc_{lid} = min_u64(__facc_{lid}, block_allpass_len({b_s}[__fi0_{lid}][__fi1_{lid}]))\n\
                         __fi1_{lid} += 1u64\n\
                     }}\n\
                     __fi0_{lid} += 1u64\n\
                 }}\n\
                 __facc_{lid} }}"
            )));
        }
    }

    // `arr.iter().copied().fold(init, f32::max)` (or `f32::min` / `usize::min`)
    if method == "fold"
        && mc.args.len() == 2
        && let Expr::MethodCall(mc_cop) = &*mc.receiver
        && mc_cop.method == "copied"
        && mc_cop.args.is_empty()
        && let Expr::MethodCall(mc_iter) = &*mc_cop.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(ValueType::Array(elem_ty, n)) = infer_expr_type(&mc_iter.receiver, ctx)
        && let Expr::Path(ExprPath { path: fold_p, .. }) = &mc.args[1]
    {
        let fold_segs: Vec<String> = fold_p
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        let combine: Option<(ElemType, &str)> = match (elem_ty, fold_segs.as_slice()) {
            (ElemType::F32, [t, f]) if t == "f32" && f == "max" => Some((ElemType::F32, "max_f32")),
            (ElemType::F32, [t, f]) if t == "f32" && f == "min" => Some((ElemType::F32, "min_f32")),
            (ElemType::F64, [t, f]) if t == "f64" && f == "max" => Some((ElemType::F64, "max_f64")),
            (ElemType::F64, [t, f]) if t == "f64" && f == "min" => Some((ElemType::F64, "min_f64")),
            (ElemType::U64, [t, f]) if (t == "usize" || t == "u64") && f == "min" => {
                Some((ElemType::U64, "min_u64"))
            }
            (ElemType::U64, [t, f]) if (t == "usize" || t == "u64") && f == "max" => {
                Some((ElemType::U64, "max_u64"))
            }
            _ => None,
        };
        if let Some((et, helper)) = combine {
            let arr_s = lower_expr(&mc_iter.receiver, ctx, None)?;
            let init_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(et)))?;
            let lid = ctx.alloc_loop_id();
            let ty_s = et.blood_name(&ctx.helpers);
            return Ok(Some(format!(
                "{{ let __farr_{lid} = {arr_s}\n\
                 let __facc_{lid}: {ty_s} = {init_s}\n\
                 let __fi_{lid}: u64 = 0u64\n\
                 while __fi_{lid} < {n}u64 {{\n\
                     __facc_{lid} = {helper}(__facc_{lid}, __farr_{lid}[__fi_{lid}])\n\
                     __fi_{lid} += 1u64\n\
                 }}\n\
                 __facc_{lid} }}"
            )));
        }
    }

    // `arr2d.iter().flatten().map(BlockAllpass::len).fold(init, usize::min)`
    if method == "fold"
        && mc.args.len() == 2
        && let Expr::MethodCall(mc_map) = &*mc.receiver
        && mc_map.method == "map"
        && mc_map.args.len() == 1
        && let Expr::MethodCall(mc_flat) = &*mc_map.receiver
        && mc_flat.method == "flatten"
        && mc_flat.args.is_empty()
        && let Expr::MethodCall(mc_iter) = &*mc_flat.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(ValueType::Array2D(ElemType::BlockAllpass, m, n)) =
            infer_expr_type(&mc_iter.receiver, ctx)
        && let Expr::Path(ExprPath { path: map_p, .. }) = &mc_map.args[0]
        && let Expr::Path(ExprPath { path: fold_p, .. }) = &mc.args[1]
    {
        let map_segs: Vec<String> = map_p.segments.iter().map(|s| s.ident.to_string()).collect();
        let fold_segs: Vec<String> = fold_p
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect();
        if map_segs.as_slice() == ["BlockAllpass", "len"]
            && fold_segs.as_slice() == ["usize", "min"]
        {
            let arr_s = lower_expr(&mc_iter.receiver, ctx, None)?;
            let init_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lid = ctx.alloc_loop_id();
            return Ok(Some(format!(
                "{{ let __facc_{lid}: u64 = {init_s}\n\
                 let __fi0_{lid}: u64 = 0u64\n\
                 while __fi0_{lid} < {n}u64 {{\n\
                     let __fi1_{lid}: u64 = 0u64\n\
                     while __fi1_{lid} < {m}u64 {{\n\
                         __facc_{lid} = min_u64(__facc_{lid}, block_allpass_len({arr_s}[__fi0_{lid}][__fi1_{lid}]))\n\
                         __fi1_{lid} += 1u64\n\
                     }}\n\
                     __fi0_{lid} += 1u64\n\
                 }}\n\
                 __facc_{lid} }}"
            )));
        }
    }

    // `arr_a.iter().map(f).chain(arr_b.iter().map(g)).fold(init, f32::max)`
    if method == "fold"
        && mc.args.len() == 2
        && let Expr::Path(ExprPath { path, .. }) = &mc.args[1]
        && path
            .segments
            .iter()
            .map(|s| s.ident.to_string())
            .collect::<Vec<_>>()
            == ["f32", "max"]
        && let Expr::MethodCall(mc_chain) = &*mc.receiver
        && mc_chain.method == "chain"
        && mc_chain.args.len() == 1
    {
        let lower_mapped_max = |map_expr: &Expr,
                                acc_var: &str,
                                ctx: &mut EmitCtx|
         -> Result<Option<String>, LowerError> {
            let Expr::MethodCall(mc_map) = map_expr else {
                return Ok(None);
            };
            if mc_map.method != "map" || mc_map.args.len() != 1 {
                return Ok(None);
            }
            let Expr::MethodCall(mc_iter) = &*mc_map.receiver else {
                return Ok(None);
            };
            if mc_iter.method != "iter" || !mc_iter.args.is_empty() {
                return Ok(None);
            }
            let Some(ValueType::Array(elem, n)) = infer_expr_type(&mc_iter.receiver, ctx) else {
                return Ok(None);
            };
            let arr_s = lower_expr(&mc_iter.receiver, ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let val_s = match &mc_map.args[0] {
                Expr::Path(ExprPath { path, .. }) => {
                    let segs: Vec<String> =
                        path.segments.iter().map(|s| s.ident.to_string()).collect();
                    match (elem, segs.as_slice()) {
                        (ElemType::DcBlocker, [ty, m]) if ty == "DcBlocker" && m == "level" => {
                            format!("dc_blocker_level({arr_s}[__mi_{lid}])")
                        }
                        _ => return Ok(None),
                    }
                }
                Expr::Closure(ExprClosure { inputs, body, .. }) if inputs.len() == 1 => {
                    let vname = match &inputs[0] {
                        Pat::Ident(pi) => pi.ident.to_string(),
                        Pat::Reference(PatReference { pat, .. }) => match &**pat {
                            Pat::Ident(pi) => pi.ident.to_string(),
                            _ => return Ok(None),
                        },
                        _ => return Ok(None),
                    };
                    reject_reserved_ident(&vname, ctx, "map item")?;
                    let snap = ctx.snapshot_scope();
                    ctx.record_local_rebind(&vname);
                    ctx.var_types.insert(vname.clone(), ValueType::Elem(elem));
                    let b_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::F32)));
                    ctx.restore_scope(snap);
                    let b_s = b_res?;
                    let el_s = elem.blood_name(&ctx.helpers);
                    format!("{{ let {vname}: {el_s} = {arr_s}[__mi_{lid}]\n {b_s} }}")
                }
                _ => return Ok(None),
            };
            Ok(Some(format!(
                "let __mi_{lid}: u64 = 0u64\n\
                 while __mi_{lid} < {n}u64 {{\n\
                 {acc_var} = max_f32({acc_var}, {val_s})\n\
                 __mi_{lid} += 1u64\n\
                 }}\n"
            )))
        };
        let lid = ctx.alloc_loop_id();
        let acc = format!("__cm_{lid}");
        if let (Some(loop_a), Some(loop_b)) = (
            lower_mapped_max(&mc_chain.receiver, &acc, ctx)?,
            lower_mapped_max(&mc_chain.args[0], &acc, ctx)?,
        ) {
            let init_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            return Ok(Some(format!(
                "{{ let {acc}: f32 = {init_s}\n{loop_a}{loop_b}{acc} }}"
            )));
        }
    }

    // N-way `a.iter().chain(b.iter()).chain(...).fold(init, |acc, item| body)` on fixed arrays/slices
    if method == "fold"
        && mc.args.len() == 2
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
        && inputs.len() == 2
    {
        let mut rev_parts: Vec<&Expr> = Vec::new();
        let mut cur: &Expr = &mc.receiver;
        while let Expr::MethodCall(mc_chain) = cur
            && mc_chain.method == "chain"
            && mc_chain.args.len() == 1
        {
            rev_parts.push(&mc_chain.args[0]);
            cur = &mc_chain.receiver;
        }
        if !rev_parts.is_empty()
            && let Expr::MethodCall(mc_ia) = cur
            && mc_ia.method == "iter"
            && mc_ia.args.is_empty()
        {
            let mut extracted: Vec<(&Expr, ElemType, usize, Option<&Expr>)> =
                Vec::with_capacity(rev_parts.len() + 1);
            let mut all_ok = true;
            if let Some(first) = extract_array_or_prefix_slice(&mc_ia.receiver, ctx) {
                extracted.push(first);
            } else {
                all_ok = false;
            }
            if all_ok {
                for raw_arg in rev_parts.into_iter().rev() {
                    let unwrapped = match raw_arg {
                        Expr::Reference(er) => &*er.expr,
                        Expr::MethodCall(mc_ib)
                            if mc_ib.method == "iter" && mc_ib.args.is_empty() =>
                        {
                            &*mc_ib.receiver
                        }
                        other => other,
                    };
                    if let Some(item) = extract_array_or_prefix_slice(unwrapped, ctx)
                        && item.1 == extracted[0].1
                    {
                        extracted.push(item);
                    } else {
                        all_ok = false;
                        break;
                    }
                }
            }
            if all_ok {
                let elem_ty = extracted[0].1;
                if ValueType::Elem(elem_ty).contains_heap(&ctx.helpers) {
                    return Err(LowerError::UnsupportedConstruct(
                        "`.iter().chain(...).fold(...)` over heap-owning elements is unsupported"
                            .into(),
                    ));
                }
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
                let mut lowered_parts: Vec<(String, String)> = Vec::with_capacity(extracted.len());
                for (base, _, static_n, dyn_end) in &extracted {
                    let arr_s = lower_expr(base, ctx, None)?;
                    let len_s = if let Some(en) = dyn_end {
                        let e = lower_expr(en, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        format!("min_u64({static_n}u64, {e})")
                    } else {
                        format!("{static_n}u64")
                    };
                    lowered_parts.push((arr_s, len_s));
                }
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
                    .insert(item_name.clone(), ValueType::Elem(elem_ty));
                let body_res = lower_expr(body, ctx, Some(acc_ty));
                ctx.restore_scope(snap);
                let body_s = body_res?;
                let acc_ty_s = acc_ty.blood_name(&ctx.helpers);
                let elem_ty_s = elem_ty.blood_name(&ctx.helpers);
                let mut out = String::from("{ ");
                for (k, (arr_s, len_s)) in lowered_parts.iter().enumerate() {
                    writeln!(out, "let __fa_{lid}_{k} = {arr_s}").unwrap();
                    writeln!(out, "let __fl_{lid}_{k}: u64 = {len_s}").unwrap();
                }
                writeln!(out, "let __facc_{lid}: {acc_ty_s} = {init_s}").unwrap();
                writeln!(out, "let __fi_{lid}: u64 = 0u64").unwrap();
                for k in 0..lowered_parts.len() {
                    if k > 0 {
                        writeln!(out, "__fi_{lid} = 0u64").unwrap();
                    }
                    writeln!(
                        out,
                        "while __fi_{lid} < __fl_{lid}_{k} {{\n\
                             let {acc_name}: {acc_ty_s} = __facc_{lid}\n\
                             let {item_name}: {elem_ty_s} = __fa_{lid}_{k}[__fi_{lid}]\n\
                             __facc_{lid} = {body_s}\n\
                             __fi_{lid} += 1u64\n\
                         }}"
                    )
                    .unwrap();
                }
                write!(out, "__facc_{lid} }}").unwrap();
                return Ok(Some(out));
            }
        }
    }

    // `arr[..k].iter().fold(init, |acc, item| body)` on fixed-size `[T; N]` or prefix slice
    if method == "fold"
        && mc.args.len() == 2
        && let Expr::MethodCall(mc_iter) = &*mc.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some((arr_base, elem, n, dyn_end)) =
            extract_array_or_prefix_slice(&mc_iter.receiver, ctx)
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
        let arr_s = lower_expr(arr_base, ctx, None)?;
        let len_s = if let Some(en) = dyn_end {
            let e = lower_expr(en, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            format!("min_u64({n}u64, {e})")
        } else {
            format!("{n}u64")
        };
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
            .insert(item_name.clone(), ValueType::Elem(elem));
        let body_res = lower_expr(body, ctx, Some(acc_ty));
        ctx.restore_scope(snap);
        let body_s = body_res?;
        return Ok(Some(format!(
            "{{ let __fa_{lid} = {arr_s}\n\
             let __fl_{lid}: u64 = {len_s}\n\
             let __facc_{lid}: {} = {init_s}\n\
             let __fi_{lid}: u64 = 0u64\n\
             while __fi_{lid} < __fl_{lid} {{\n\
                 let {acc_name}: {} = __facc_{lid}\n\
                 let {item_name}: {} = __fa_{lid}[__fi_{lid}]\n\
                 __facc_{lid} = {body_s}\n\
                 __fi_{lid} += 1u64\n\
             }}\n\
             __facc_{lid} }}",
            acc_ty.blood_name(&ctx.helpers),
            acc_ty.blood_name(&ctx.helpers),
            elem.blood_name(&ctx.helpers),
        )));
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
            return Ok(Some(format!("({}.is_null())", slot.blood_ptrs[0])));
        }
        return Ok(Some(format!("(!{}.is_null())", slot.blood_ptrs[0])));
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
        return Ok(Some(format!(
            "({p0}.is_null() || (block_peak_buf({p0}, {p1}, frames) {op_s} {rhs}))"
        )));
    }

    // `bus_b.map_or(default, |bus| bus[channel][frame])`
    if ctx.current_fn_is_process_planar
        && method == "map_or"
        && mc.args.len() == 2
        && let Some(rname) = expr_ident_name(&mc.receiver)
        && !ctx.shadowed_planar_args.contains(&rname)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&rname).cloned()
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
        && inputs.len() == 1
        && let Pat::Ident(PatIdent { ident: b_ident, .. }) = &inputs[0]
    {
        if slot.chan_count == 1 {
            let ptr = slot.blood_ptrs[0].clone();
            let bname = b_ident.to_string();
            reject_reserved_ident(&bname, ctx, "map_or closure param")?;
            let res_ty = expected
                .or_else(|| infer_expr_type(&mc.args[0], ctx))
                .or_else(|| infer_expr_type(body, ctx))
                .or(Some(ValueType::Elem(ElemType::F32)));
            let def_s = lower_expr(&mc.args[0], ctx, res_ty)?;
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&bname);
            ctx.input_buf_bindings.insert(bname, ptr.clone());
            let body_res = lower_expr(body, ctx, res_ty);
            ctx.restore_scope(snap);
            let body_s = body_res?;
            return Ok(Some(format!(
                "(if {ptr}.is_null() {{ {def_s} }} else {{ {body_s} }})"
            )));
        }
        if slot.chan_count == 2
            && let Expr::Index(outer_idx) = &**body
            && let Expr::Index(inner_idx) = &*outer_idx.expr
            && expr_ident_name(&inner_idx.expr).as_deref() == Some(b_ident.to_string().as_str())
        {
            let p0 = slot.blood_ptrs[0].clone();
            let p1 = slot.blood_ptrs[1].clone();
            let def_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            let ch_s = lower_expr(&inner_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let fr_s = lower_expr(&outer_idx.index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            return Ok(Some(format!(
                "(if {p0}.is_null() {{ {def_s} }} else if ({ch_s}) == 0u64 {{ {p0}.read_at({fr_s}) }} else {{ {p1}.read_at({fr_s}) }})"
            )));
        }
    }

    // `slice.is_empty()` on `&[f32]` slice parameter or `slice_f32_views`
    if method == "is_empty"
        && mc.args.is_empty()
        && let Some(sname) = expr_ident_name(&mc.receiver)
    {
        if let Some(len_var) = ctx.slice_f32_params.get(&sname) {
            return Ok(Some(format!("({len_var} == 0u64)")));
        }
        if let Some(len_var) = ctx.slice_tf_params.get(&sname) {
            return Ok(Some(format!("({len_var} == 0u64)")));
        }
        if let Some((_, _, len_var, _)) = ctx
            .slice_f32_views
            .get(&sname)
            .or_else(|| ctx.mut_slice_f32_views.get(&sname))
        {
            return Ok(Some(format!("({len_var} == 0u64)")));
        }
    }

    // `slice.first().copied()` and `slice.get(idx).copied()` on `&[f32]` slice parameter -> `OptF32`
    if method == "copied"
        && mc.args.is_empty()
        && let Expr::MethodCall(inner_mc) = &*mc.receiver
        && let Some(sname) = expr_ident_name(&inner_mc.receiver)
        && let Some(len_var) = ctx.slice_f32_params.get(&sname).cloned()
    {
        if inner_mc.method == "first" && inner_mc.args.is_empty() {
            return Ok(Some(format!(
                "(if {len_var} > 0u64 {{ (true, {sname}.read_at(0u64)) }} else {{ (false, 0.0f32) }})"
            )));
        }
        if inner_mc.method == "get" && inner_mc.args.len() == 1 {
            let idx_s = lower_expr(&inner_mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lid = ctx.alloc_loop_id();
            return Ok(Some(format!(
                "{{ let __sgi_{lid}: u64 = {idx_s}\n\
                 if __sgi_{lid} < {len_var} {{ (true, {sname}.read_at(__sgi_{lid})) }} else {{ (false, 0.0f32) }} }}"
            )));
        }
    }

    // `opt_f32.filter(|v| pred)` -> `OptF32`
    if method == "filter"
        && mc.args.len() == 1
        && infer_expr_type(&mc.receiver, ctx) == Some(ValueType::OptF32)
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
        && inputs.len() == 1
    {
        if expr_contains_return(body) {
            return Err(LowerError::UnsupportedConstruct(
                "`return` inside `Option<f32>::filter` closure is unsupported".into(),
            ));
        }
        let vname = match &inputs[0] {
            Pat::Ident(pi) => pi.ident.to_string(),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => pi.ident.to_string(),
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `Option<f32>::filter`".into(),
                    ));
                }
            },
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex closure param in `Option<f32>::filter`".into(),
                ));
            }
        };
        reject_reserved_ident(&vname, ctx, "option filter param")?;
        let opt_s = lower_expr(&mc.receiver, ctx, Some(ValueType::OptF32))?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        ctx.record_local_rebind(&vname);
        ctx.var_types
            .insert(vname.clone(), ValueType::Elem(ElemType::F32));
        let pred_res = lower_expr(body, ctx, Some(ValueType::Elem(ElemType::Bool)));
        ctx.restore_scope(snap);
        let pred_s = pred_res?;
        return Ok(Some(format!(
            "{{ let __of_{lid}: (bool, f32) = {opt_s}\n\
             if __of_{lid}.0 {{ let {vname}: f32 = __of_{lid}.1\n\
             if {pred_s} {{ (true, {vname}) }} else {{ (false, 0.0f32) }} }} else {{ (false, 0.0f32) }} }}"
        )));
    }

    // `opt_f32.map(|v| body).unwrap_or(def)` and `opt_f32.unwrap_or(def)`
    if method == "unwrap_or" && mc.args.len() == 1 {
        if let Expr::MethodCall(mc_map) = &*mc.receiver
            && mc_map.method == "map"
            && mc_map.args.len() == 1
            && infer_expr_type(&mc_map.receiver, ctx) == Some(ValueType::OptF32)
            && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc_map.args[0]
            && inputs.len() == 1
        {
            let vname = match &inputs[0] {
                Pat::Ident(pi) => pi.ident.to_string(),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => pi.ident.to_string(),
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(
                            "complex closure param in `Option<f32>::map`".into(),
                        ));
                    }
                },
                _ => {
                    return Err(LowerError::UnsupportedConstruct(
                        "complex closure param in `Option<f32>::map`".into(),
                    ));
                }
            };
            reject_reserved_ident(&vname, ctx, "option map param")?;
            let opt_s = lower_expr(&mc_map.receiver, ctx, Some(ValueType::OptF32))?;
            let out_ty = expected
                .or_else(|| infer_expr_type(&mc.args[0], ctx))
                .or_else(|| infer_expr_type(body, ctx));
            let def_s = lower_expr(&mc.args[0], ctx, out_ty)?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&vname);
            ctx.var_types
                .insert(vname.clone(), ValueType::Elem(ElemType::F32));
            let body_res = lower_expr(body, ctx, out_ty);
            ctx.restore_scope(snap);
            let body_s = body_res?;
            return Ok(Some(format!(
                "{{ let __om_{lid}: (bool, f32) = {opt_s}\n\
                 if __om_{lid}.0 {{ let {vname}: f32 = __om_{lid}.1\n {body_s} }} else {{ {def_s} }} }}"
            )));
        }
        if infer_expr_type(&mc.receiver, ctx) == Some(ValueType::OptF32) {
            let opt_s = lower_expr(&mc.receiver, ctx, Some(ValueType::OptF32))?;
            let def_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            let lid = ctx.alloc_loop_id();
            return Ok(Some(format!(
                "{{ let __ou_{lid}: (bool, f32) = {opt_s}\n if __ou_{lid}.0 {{ __ou_{lid}.1 }} else {{ {def_s} }} }}"
            )));
        }
    }

    // `slice.len()` on `&[f32]` slice parameter (e.g. `packed.len()` in `receive_resource` methods),
    // `drain_midi_output` `out.len()`, or monomorphized `slice_f32_views` / `mut_slice_f32_views` / `static_tuple3_slices`
    if method == "len"
        && mc.args.is_empty()
        && let Some(sname) = expr_ident_name(&mc.receiver)
    {
        if let Some((mparam, _, cap_var)) = &ctx.midi_out_param
            && sname == *mparam
        {
            return Ok(Some(cap_var.clone()));
        }
        if let Some((_, len_var, _, _)) = ctx.static_tuple_slices.get(&sname) {
            return Ok(Some(len_var.clone()));
        }
        if let Some(len_var) = ctx.slice_f32_params.get(&sname) {
            return Ok(Some(len_var.clone()));
        }
        if let Some((_, _, len_var, _)) = ctx
            .slice_f32_views
            .get(&sname)
            .or_else(|| ctx.mut_slice_f32_views.get(&sname))
        {
            return Ok(Some(len_var.clone()));
        }
    }

    // `in_l.len()` / `out_l.len()` inside `process_planar` -> `frames`,
    // subblock pair `dry[0].len()` -> `pair.len_var`,
    // and stereo slice port `input.len()` / `output.len()` -> `2u64`
    if ctx.current_fn_is_process_planar && method == "len" && mc.args.is_empty() {
        if let Expr::Index(ExprIndex { expr: base, .. }) = &*mc.receiver
            && let Some(pname) = expr_ident_name(base)
            && let Some(pair) = ctx.planar_subblock_pairs.get(&pname)
        {
            return Ok(Some(pair.len_var.clone()));
        }
        if map_input_buf(&mc.receiver, ctx).is_some() || map_output_buf(&mc.receiver, ctx).is_some()
        {
            return Ok(Some("frames".to_string()));
        }
        if let Some(pname) = expr_ident_name(&mc.receiver)
            && !ctx.shadowed_planar_args.contains(&pname)
            && let Some(slot) = ctx
                .active_opt_output_ports
                .get(&pname)
                .or_else(|| ctx.port_plan.find_input_by_param(&pname))
                .or_else(|| ctx.port_plan.find_output_by_param(&pname))
        {
            return Ok(Some(format!("{}u64", slot.chan_count)));
        }
    }

    // Fixed-size array / static slice `.len()` (e.g. `DIVISIONS_BEATS.len()`, `self.buf.len()`, `degs.len()`)
    if method == "len"
        && mc.args.is_empty()
        && let Some(vt) = infer_expr_type(&mc.receiver, ctx)
    {
        match vt {
            ValueType::Array(_, n)
            | ValueType::Array2D(_, _, n)
            | ValueType::Array3D(_, _, _, n)
            | ValueType::ArrayTuple2(_, _, n)
            | ValueType::ArrayTuple3(_, _, _, n) => return Ok(Some(format!("{n}u64"))),
            ValueType::StaticSlice(_, _) => {
                let r = lower_expr(&mc.receiver, ctx, Some(vt))?;
                return Ok(Some(format!("({r}).1")));
            }
            _ => {}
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
        return Ok(Some(format!(
            "(({v}) >= ({lo_s}) && ({v}) {upper_cmp} ({hi_s}))"
        )));
    }

    Ok(None)
}

#[inline(never)]
fn lower_method_call_tail(
    mc: &ExprMethodCall,
    method: &str,
    ctx: &mut EmitCtx,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    // Builtin DSP struct methods: `SleepGate`, `Clock`, `Ring`, `DcBlocker`
    if let Some(ValueType::Elem(elem)) = infer_expr_type(&mc.receiver, ctx) {
        let recv = lower_expr(&mc.receiver, ctx, None)?;
        match (elem, method) {
            (ElemType::SleepGate, "wake_offset")
                if mc.args.len() == 2 && ctx.current_fn_is_process_planar =>
            {
                // Only whole, bound planar inputs can be scanned for all frames.
                // In particular, an insert may wake a tank ahead of the main input.
                let input = &mc.args[0];
                let slot = if let Some((name, slot)) = &ctx.active_opt_input_port
                    && is_full_stereo_pair(input, name)
                {
                    Some(slot)
                } else {
                    ctx.port_plan.inputs.iter().find(|slot| {
                        slot.chan_count == 2
                            && !slot.is_optional
                            && !ctx.shadowed_planar_args.contains(&slot.rust_param)
                            && (expr_ident_name(input).as_ref() == Some(&slot.rust_param)
                                || matches!(input, Expr::Array(a) if a.elems.len() == 2
                                && a.elems.iter().zip(&slot.blood_ptrs).all(|(el, ptr)|
                                    map_full_input_buf_or_slice(el,ctx).as_ref() == Some(ptr))))
                    })
                };
                let slot = slot.filter(|s| s.chan_count == 2).ok_or_else(|| {
                    LowerError::UnsupportedConstruct(
                        "wake_offset requires a full stereo input".into(),
                    )
                })?;
                let [left, right] = [slot.blood_ptrs[0].clone(), slot.blood_ptrs[1].clone()];
                let peak = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!(
                    "sleep_gate_wake_offset({recv}, {left}, {right}, frames, {peak})"
                ));
            }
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
            (ElemType::TailFlusher, "arm") => {
                let a = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!(
                    "{{ let __a0 = {a}\n tail_flusher_arm(mut {recv}, __a0) }}"
                ));
            }
            (ElemType::TailFlusher, "reset") => {
                return Ok(format!("tail_flusher_reset(mut {recv})"));
            }
            (ElemType::TailFlusher, "is_active") => {
                return Ok(format!("tail_flusher_is_active({recv})"));
            }
            (ElemType::TailFlusher, "remaining") => {
                return Ok(format!("tail_flusher_remaining({recv})"));
            }
            (ElemType::TailFlusher, "step") => {
                return Ok(format!("tail_flusher_step(mut {recv})"));
            }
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
            (ElemType::Ring, "capacity") => return Ok(format!("ring_capacity({recv})")),
            (ElemType::Ring, "put_block") if mc.args.len() == 2 => {
                let clk = lower_expr(&mc.args[0], ctx, None)?;
                // Case 1: `&channel[start..end]` where `channel` is a planar input buffer `Ptr<f32>`
                if ctx.current_fn_is_process_planar
                    && let Expr::Reference(er) = &mc.args[1]
                    && let Expr::Index(ExprIndex {
                        expr: base, index, ..
                    }) = &*er.expr
                    && let Some(ptr) = map_input_buf(base, ctx)
                    && let Expr::Range(ExprRange {
                        start: Some(st_e),
                        limits: RangeLimits::HalfOpen(_),
                        end: Some(en_e),
                        ..
                    }) = &**index
                {
                    let st_s = lower_expr(st_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let en_s = lower_expr(en_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let lid = ctx.alloc_loop_id();
                    return Ok(format!(
                        "{{ let __rps_{lid}: u64 = min_u64({st_s}, frames)\n\
                         let __rpe_{lid}: u64 = min_u64({en_s}, frames)\n\
                         let __rpl_{lid}: u64 = if __rpe_{lid} > __rps_{lid} {{ __rpe_{lid} - __rps_{lid} }} else {{ 0u64 }}\n\
                         ring_put_ptr({recv}, {clk}, {ptr}, __rps_{lid}, __rpl_{lid}) }}"
                    ));
                }
                if ctx.current_fn_is_process_planar
                    && let Some(ptr) = map_full_input_buf_or_slice(&mc.args[1], ctx)
                {
                    return Ok(format!("ring_put_ptr({recv}, {clk}, {ptr}, 0u64, frames)"));
                }
                let Some((arr_e, len_e)) = extract_array_prefix_slice(&mc.args[1], ctx)? else {
                    return Err(LowerError::UnsupportedConstruct(
                        "Ring::put_block requires `&arr[..len]` of `[f32; 32]` or planar `&ch[start..end]`".into(),
                    ));
                };
                let arr_s = lower_expr(arr_e, ctx, None)?;
                return Ok(format!(
                    "ring_put_block_32({recv}, {clk}, {arr_s}, {len_e})"
                ));
            }
            (ElemType::Ring, "read_glide") if mc.args.len() == 4 => {
                let clk = lower_expr(&mc.args[0], ctx, None)?;
                let d = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let step = lower_expr(&mc.args[2], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let Some((arr_e, len_e)) = extract_array_prefix_slice(&mc.args[3], ctx)? else {
                    return Err(LowerError::UnsupportedConstruct(
                        "Ring::read_glide requires `&mut arr[..len]` of `[f32; 32]`".into(),
                    ));
                };
                let arr_s = lower_expr(arr_e, ctx, None)?;
                return Ok(format!(
                    "ring_read_glide_32({recv}, {clk}, {d}, {step}, mut {arr_s}, {len_e})"
                ));
            }
            (ElemType::Ring, "accumulate_tap") if mc.args.len() == 4 => {
                let clk = lower_expr(&mc.args[0], ctx, None)?;
                let tap_arg = match &mc.args[1] {
                    Expr::Reference(er) => &*er.expr,
                    other => other,
                };
                let tap = lower_expr(tap_arg, ctx, Some(ValueType::Elem(ElemType::FixedTap)))?;
                let gain = lower_expr(&mc.args[2], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let Some((arr_e, len_e)) = extract_array_prefix_slice(&mc.args[3], ctx)? else {
                    return Err(LowerError::UnsupportedConstruct(
                        "Ring::accumulate_tap requires `&mut arr[..len]` of `[f32; 32]`".into(),
                    ));
                };
                let arr_s = lower_expr(arr_e, ctx, None)?;
                return Ok(format!(
                    "ring_accumulate_tap_32({recv}, {clk}, {tap}, {gain}, mut {arr_s}, {len_e})"
                ));
            }
            (ElemType::DcBlocker, "process") => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!(
                    "{{ let __a0 = {x}\n dc_blocker_process(mut {recv}, __a0) }}"
                ));
            }
            (ElemType::DcBlocker, "reset") => return Ok(format!("dc_blocker_reset(mut {recv})")),
            (ElemType::DcBlocker, "level") => return Ok(format!("dc_blocker_level({recv})")),
            (ElemType::DcBlocker, "state") if mc.args.is_empty() => {
                return Ok(format!("dc_blocker_state({recv})"));
            }
            (ElemType::DcBlocker, "set_state") if mc.args.len() == 2 => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let y = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let lid = ctx.alloc_loop_id();
                return Ok(format!(
                    "{{ let __dcx_{lid}: f32 = {x}\n let __dcy_{lid}: f32 = {y}\n dc_blocker_set_state(mut {recv}, __dcx_{lid}, __dcy_{lid}) }}"
                ));
            }
            (ElemType::QuadraturePhasor, "step") => {
                return Ok(format!("quad_phasor_step(mut {recv})"));
            }
            (ElemType::PartialSet, "validate") if mc.args.is_empty() => {
                return Ok(format!("partial_set_validate({recv})"));
            }
            (ElemType::TemporalFrameBuf, "len") if mc.args.is_empty() => {
                if let Some(aname) = expr_ident_name(&mc.receiver)
                    && let Some(len_var) = ctx.slice_tf_params.get(&aname)
                {
                    return Ok(len_var.clone());
                }
                return Ok(format!("{recv}.len"));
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
            (ElemType::F32Buf, "fill") if mc.args.len() == 1 => {
                let v = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!("f32_buf_fill({recv}, {v})"));
            }
            (ElemType::F32Buf, "len") if mc.args.is_empty() => {
                return Ok(format!("{recv}.len"));
            }
            (ElemType::F32Buf, "copy_from_slice") if mc.args.len() == 1 => {
                let inner = match &mc.args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                let src_buf = match inner {
                    Expr::Index(ExprIndex {
                        expr: base, index, ..
                    }) if matches!(
                        &**index,
                        Expr::Range(ExprRange {
                            start: None,
                            end: None,
                            ..
                        })
                    ) && infer_expr_type(base, ctx)
                        == Some(ValueType::Elem(ElemType::F32Buf)) =>
                    {
                        Some(&**base)
                    }
                    other
                        if infer_expr_type(other, ctx)
                            == Some(ValueType::Elem(ElemType::F32Buf)) =>
                    {
                        Some(other)
                    }
                    _ => None,
                };
                if let Some(sb) = src_buf {
                    let src_s = lower_expr(sb, ctx, Some(ValueType::Elem(ElemType::F32Buf)))?;
                    return Ok(format!("f32_buf_copy_from({recv}, {src_s})"));
                }
                return Err(LowerError::UnsupportedConstruct(
                    "`F32Buf::copy_from_slice` only supports full-buffer `&other[..]` copies"
                        .into(),
                ));
            }
            (ElemType::F32Buf, "is_empty") if mc.args.is_empty() => {
                return Ok(format!("({recv}.len == 0u64)"));
            }
            (ElemType::F32Buf, bad) => {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "dynamic `Vec<f32>` method `.{bad}()` is unsupported on RT-fixed `F32Buf`"
                )));
            }
            (ElemType::U64Buf, "fill") if mc.args.len() == 1 => {
                let v = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!("u64_buf_fill({recv}, {v})"));
            }
            (ElemType::U64Buf, "len") if mc.args.is_empty() => {
                return Ok(format!("{recv}.len"));
            }
            (ElemType::U64Buf, "is_empty") if mc.args.is_empty() => {
                return Ok(format!("({recv}.len == 0u64)"));
            }
            (ElemType::U64Buf, bad) => {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "dynamic `Vec<u64>` method `.{bad}()` is unsupported on RT-fixed `U64Buf`"
                )));
            }
            (ElemType::BlockAllpass, "len") => return Ok(format!("block_allpass_len({recv})")),
            (ElemType::BlockAllpass, "is_empty") => {
                return Ok(format!("block_allpass_is_empty({recv})"));
            }
            (ElemType::BlockAllpass, "clear") => {
                return Ok(format!("block_allpass_clear(mut {recv})"));
            }
            (ElemType::BlockAllpass, "process") if mc.args.len() == 3 => {
                let arg0 = match &mc.args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                let (arr_s, len_s) = if let Some(aname) = expr_ident_name(arg0)
                    && let Some((a, l)) = ctx.mut_row_slice_aliases.get(&aname).cloned()
                {
                    (a, l)
                } else if let Some((arr_e, ElemType::F32, 32, len_e)) =
                    extract_array_or_prefix_slice(arg0, ctx)
                {
                    let a = lower_expr(arr_e, ctx, None)?;
                    let l = match len_e {
                        Some(le) => {
                            let ls = lower_expr(le, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                            format!("min_u64({ls}, 32u64)")
                        }
                        None => "32u64".to_string(),
                    };
                    (a, l)
                } else {
                    return Err(LowerError::UnsupportedConstruct(
                        "BlockAllpass::process expects a `[f32; 32]` slice or row alias".into(),
                    ));
                };
                let g = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let step = lower_expr(&mc.args[2], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!(
                    "{arr_s} = block_allpass_process_32(mut {recv}, {arr_s}, {len_s}, {g}, {step})"
                ));
            }
            (ElemType::DelayBank, "clear") => {
                return Ok(format!("delay_bank_clear(mut {recv})"));
            }
            (ElemType::DelayBank, "same_shape") if mc.args.len() == 1 => {
                let inner = match &mc.args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                let other_s = lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::DelayBank)))?;
                return Ok(format!("delay_bank_same_shape({recv}, {other_s})"));
            }
            (ElemType::DelayBank, "read") if mc.args.len() == 3 => {
                let delays =
                    lower_expr(&mc.args[0], ctx, Some(ValueType::Array(ElemType::F32, 8)))?;
                let frames_s = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let rows_inner = match &mc.args[2] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                let rows_s = lower_expr(
                    rows_inner,
                    ctx,
                    Some(ValueType::Array2D(ElemType::F32, 32, 8)),
                )?;
                return Ok(format!(
                    "{rows_s} = delay_bank_read(mut {recv}, {delays}, {frames_s}, {rows_s})"
                ));
            }
            (ElemType::DelayBank, "write") if mc.args.len() == 2 => {
                let rows_inner = match &mc.args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                let rows_s = lower_expr(
                    rows_inner,
                    ctx,
                    Some(ValueType::Array2D(ElemType::F32, 32, 8)),
                )?;
                let frames_s = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!(
                    "delay_bank_write(mut {recv}, {rows_s}, {frames_s})"
                ));
            }
            (ElemType::Wander, "reset") => return Ok(format!("wander_reset(mut {recv})")),
            (ElemType::Wander, "advance") if mc.args.len() == 2 => {
                let rate = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let fr = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!("wander_advance(mut {recv}, {rate}, {fr})"));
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
            (ElemType::Curve, "value") if mc.args.len() == 1 => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!("adaa_curve_value({recv}, {x})"));
            }
            (ElemType::Emphasis, "process") if mc.args.len() == 1 => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!("emphasis_process(mut {recv}, {x})"));
            }
            (ElemType::Emphasis, "level") => return Ok(format!("emphasis_level({recv})")),
            (ElemType::Shaper, "reset") => return Ok(format!("shaper_reset(mut {recv})")),
            (ElemType::Shaper, "level") => return Ok(format!("shaper_level({recv})")),
            (ElemType::Shaper, "settle_at") if mc.args.len() == 1 => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!("shaper_settle_at(mut {recv}, {x})"));
            }
            (ElemType::Shaper, "process") if mc.args.len() == 4 => {
                let c = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::Curve)))?;
                let sig = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let g = lower_expr(&mc.args[2], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let off = lower_expr(&mc.args[3], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let lid = ctx.alloc_loop_id();
                return Ok(format!(
                    "{{ let __sp0_{lid}: u8 = {c}\n let __sp1_{lid}: f32 = {sig}\n let __sp2_{lid}: f32 = {g}\n let __sp3_{lid}: f32 = {off}\n shaper_process(mut {recv}, __sp0_{lid}, __sp1_{lid}, __sp2_{lid}, __sp3_{lid}) }}"
                ));
            }
            (ElemType::Simd4, "store") if mc.args.len() == 1 => {
                let inner = match &mc.args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                if let Some(cname) = expr_ident_name(inner)
                    && let Some(cur) = ctx.chunk4_cursor.get(&cname).cloned()
                    && cur.is_mut
                {
                    let lid = ctx.alloc_loop_id();
                    let tgt = cur.target;
                    let off = cur.off;
                    if cur.is_row {
                        return Ok(format!(
                            "{{ let __st_{lid}: Simd4 = {recv}\n\
                             {tgt}[{off}] = __st_{lid}.v[0u64]\n\
                             {tgt}[{off} + 1u64] = __st_{lid}.v[1u64]\n\
                             {tgt}[{off} + 2u64] = __st_{lid}.v[2u64]\n\
                             {tgt}[{off} + 3u64] = __st_{lid}.v[3u64] }}"
                        ));
                    }
                    return Ok(format!(
                        "{{ let __st_{lid}: Simd4 = {recv}\n\
                         {tgt}.write_at({off}, __st_{lid}.v[0u64])\n\
                         {tgt}.write_at({off} + 1u64, __st_{lid}.v[1u64])\n\
                         {tgt}.write_at({off} + 2u64, __st_{lid}.v[2u64])\n\
                         {tgt}.write_at({off} + 3u64, __st_{lid}.v[3u64]) }}"
                    ));
                }
                let dst = lower_expr(inner, ctx, Some(ValueType::Array(ElemType::F32, 4)))?;
                return Ok(format!("{dst} = simd4_to_array({recv})"));
            }
            (ElemType::Simd4, "store_slice") if mc.args.len() == 1 => {
                let inner = match &mc.args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                let (base_e, off_e) = match inner {
                    Expr::Index(ExprIndex { expr: b, index, .. })
                        if matches!(
                            &**index,
                            Expr::Range(ExprRange {
                                start: Some(_),
                                end: None,
                                ..
                            })
                        ) =>
                    {
                        let Expr::Range(ExprRange {
                            start: Some(st), ..
                        }) = &**index
                        else {
                            unreachable!()
                        };
                        (&**b, Some(&**st))
                    }
                    other => (other, None),
                };
                let lid = ctx.alloc_loop_id();
                let off_s = match off_e {
                    Some(o) => lower_expr(o, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                    None => "0u64".to_string(),
                };
                if ctx.current_fn_is_process_planar
                    && let Some(ptr) = map_output_buf(base_e, ctx)
                {
                    return Ok(format!(
                        "{{ let __st_{lid}: Simd4 = {recv}\n\
                         let __so_{lid}: u64 = {off_s}\n\
                         if frames >= 4u64 && __so_{lid} <= frames - 4u64 {{\n\
                         {ptr}.write_at(__so_{lid}, __st_{lid}.v[0u64])\n\
                         {ptr}.write_at(__so_{lid} + 1u64, __st_{lid}.v[1u64])\n\
                         {ptr}.write_at(__so_{lid} + 2u64, __st_{lid}.v[2u64])\n\
                         {ptr}.write_at(__so_{lid} + 3u64, __st_{lid}.v[3u64])\n\
                         }} }}"
                    ));
                }
                if let Some(ValueType::Array(ElemType::F32, n)) = infer_expr_type(base_e, ctx)
                    && n >= 4
                {
                    let arr_s = lower_expr(base_e, ctx, None)?;
                    let max_off = n - 4;
                    return Ok(format!(
                        "{{ let __st_{lid}: Simd4 = {recv}\n\
                         let __so_{lid}: u64 = {off_s}\n\
                         if __so_{lid} <= {max_off}u64 {{\n\
                         {arr_s}[__so_{lid}] = __st_{lid}.v[0u64]\n\
                         {arr_s}[__so_{lid} + 1u64] = __st_{lid}.v[1u64]\n\
                         {arr_s}[__so_{lid} + 2u64] = __st_{lid}.v[2u64]\n\
                         {arr_s}[__so_{lid} + 3u64] = __st_{lid}.v[3u64]\n\
                         }} }}"
                    ));
                }
                return Err(LowerError::UnsupportedConstruct(
                    "Simd4::store_slice expects a planar output buffer or `[f32; N]` slice".into(),
                ));
            }
            (ElemType::Helper(hidx), mname)
                if ctx.helpers[hidx].method_mut_self.contains_key(mname) =>
            {
                let hname = ctx.helpers[hidx].name.clone();
                let is_mut = ctx.helpers[hidx].method_mut_self[mname];
                let has_slice_io = ctx.helpers[hidx].method_has_slice_io.contains(mname);
                let slice_f32_flags = ctx.helpers[hidx]
                    .method_slice_f32_params
                    .get(mname)
                    .cloned()
                    .unwrap_or_default();
                let planar_arrays = ctx.helpers[hidx].method_planar_arrays.get(mname).cloned();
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
                let mut arg_list = Vec::with_capacity(mc.args.len() + 8);
                if is_mut {
                    arg_list.push(format!("mut {recv}"));
                } else {
                    arg_list.push(recv);
                }
                let lid = ctx.alloc_loop_id();
                let mut scalar_idx = 0usize;
                let mut planar_arr_matched = 0usize;
                let mut slice_len_exprs: Vec<String> = Vec::new();
                for (idx, a) in mc.args.iter().enumerate() {
                    if let Some((is_mut_out, expected_k)) = planar_arrays
                        .as_ref()
                        .and_then(|specs| specs.get(idx).copied().flatten())
                    {
                        let Expr::Array(arr) = a else {
                            return Err(LowerError::UnsupportedConstruct(format!(
                                "call to `{hname}::{mname}` arg {idx} must be a planar slice array literal"
                            )));
                        };
                        if arr.elems.len() != expected_k {
                            return Err(LowerError::UnsupportedConstruct(format!(
                                "call to `{hname}::{mname}` arg {idx} expected {expected_k} planar channels, got {}",
                                arr.elems.len()
                            )));
                        }
                        planar_arr_matched += 1;
                        for (cidx, el) in arr.elems.iter().enumerate() {
                            let inner = match el {
                                Expr::Reference(r) => {
                                    if is_mut_out && r.mutability.is_none() {
                                        return Err(LowerError::UnsupportedConstruct(
                                            "helper planar output array element must be `&mut`"
                                                .into(),
                                        ));
                                    }
                                    &*r.expr
                                }
                                other if !is_mut_out => other,
                                _ => {
                                    return Err(LowerError::UnsupportedConstruct(
                                        "helper planar output array element must be `&mut`".into(),
                                    ));
                                }
                            };
                            let (base_e, end_opt): (&Expr, Option<&Expr>) = match inner {
                                Expr::Index(ExprIndex {
                                    expr: b, index: ix, ..
                                }) => {
                                    let Expr::Range(ExprRange {
                                        start: None,
                                        limits: RangeLimits::HalfOpen(_),
                                        end: ee,
                                        ..
                                    }) = &**ix
                                    else {
                                        return Err(LowerError::UnsupportedConstruct(
                                            "helper planar slice array only supports `..end` prefix slices"
                                                .into(),
                                        ));
                                    };
                                    (b, ee.as_deref())
                                }
                                other => (other, None),
                            };
                            if infer_expr_type(base_e, ctx)
                                == Some(ValueType::Elem(ElemType::F32Buf))
                            {
                                let buf_s = lower_expr(
                                    base_e,
                                    ctx,
                                    Some(ValueType::Elem(ElemType::F32Buf)),
                                )?;
                                let btmp = format!("__hpb_{lid}_{idx}_{cidx}");
                                let ptmp = format!("__hpp_{lid}_{idx}_{cidx}");
                                writeln!(lets, "let {btmp}: F32Buf = {buf_s}").unwrap();
                                if is_mut_out {
                                    writeln!(lets, "let {ptmp}: std.ffi.MutPtr<f32> = {btmp}.ptr")
                                        .unwrap();
                                } else {
                                    writeln!(
                                        lets,
                                        "let {ptmp}: std.ffi.Ptr<f32> = std.ffi.Ptr.as_const<f32>({btmp}.ptr)"
                                    )
                                    .unwrap();
                                }
                                let blen = match end_opt {
                                    Some(ee) => {
                                        let es = lower_expr(
                                            ee,
                                            ctx,
                                            Some(ValueType::Elem(ElemType::U64)),
                                        )?;
                                        format!("min_u64({es}, {btmp}.len)")
                                    }
                                    None => format!("{btmp}.len"),
                                };
                                slice_len_exprs.push(format!(
                                    "(if {btmp}.ptr.is_null() {{ 0u64 }} else {{ {blen} }})"
                                ));
                                arg_list.push(ptmp);
                            } else if !is_mut_out
                                && let Some(bname) = expr_ident_name(base_e)
                                && let Some((in_ptr, _, sub_len)) =
                                    ctx.subslice_input_bindings.get(&bname).cloned()
                            {
                                let plen = match end_opt {
                                    Some(ee) => {
                                        let es = lower_expr(
                                            ee,
                                            ctx,
                                            Some(ValueType::Elem(ElemType::U64)),
                                        )?;
                                        format!("min_u64({es}, {sub_len})")
                                    }
                                    None => sub_len,
                                };
                                slice_len_exprs.push(format!(
                                    "(if {in_ptr}.is_null() {{ 0u64 }} else {{ {plen} }})"
                                ));
                                arg_list.push(in_ptr);
                            } else if is_mut_out
                                && let Some(bname) = expr_ident_name(base_e)
                                && let Some((out_ptr, _, sub_len)) =
                                    ctx.subslice_output_bindings.get(&bname).cloned()
                            {
                                let plen = match end_opt {
                                    Some(ee) => {
                                        let es = lower_expr(
                                            ee,
                                            ctx,
                                            Some(ValueType::Elem(ElemType::U64)),
                                        )?;
                                        format!("min_u64({es}, {sub_len})")
                                    }
                                    None => sub_len,
                                };
                                slice_len_exprs.push(format!(
                                    "(if {out_ptr}.is_null() {{ 0u64 }} else {{ {plen} }})"
                                ));
                                arg_list.push(out_ptr);
                            } else if !is_mut_out && let Some(in_ptr) = map_input_buf(base_e, ctx) {
                                let plen = match end_opt {
                                    Some(ee) => {
                                        let es = lower_expr(
                                            ee,
                                            ctx,
                                            Some(ValueType::Elem(ElemType::U64)),
                                        )?;
                                        format!("min_u64({es}, frames)")
                                    }
                                    None => "frames".to_string(),
                                };
                                slice_len_exprs.push(format!(
                                    "(if {in_ptr}.is_null() {{ 0u64 }} else {{ {plen} }})"
                                ));
                                arg_list.push(in_ptr);
                            } else if is_mut_out && let Some(out_ptr) = map_output_buf(base_e, ctx)
                            {
                                let plen = match end_opt {
                                    Some(ee) => {
                                        let es = lower_expr(
                                            ee,
                                            ctx,
                                            Some(ValueType::Elem(ElemType::U64)),
                                        )?;
                                        format!("min_u64({es}, frames)")
                                    }
                                    None => "frames".to_string(),
                                };
                                slice_len_exprs.push(format!(
                                    "(if {out_ptr}.is_null() {{ 0u64 }} else {{ {plen} }})"
                                ));
                                arg_list.push(out_ptr);
                            } else {
                                return Err(LowerError::UnsupportedConstruct(
                                    "helper planar slice array element must be an `F32Buf` or planar audio buffer"
                                        .into(),
                                ));
                            }
                        }
                        continue;
                    }
                    if slice_f32_flags.get(idx).copied().unwrap_or(false) {
                        if infer_expr_type(a, ctx) == Some(ValueType::Elem(ElemType::F32Buf)) {
                            let e = lower_expr(a, ctx, None)?;
                            let btmp = format!("__hsb_{lid}_{idx}");
                            writeln!(lets, "let {btmp}: F32Buf = {e}").unwrap();
                            arg_list.push(format!("std.ffi.Ptr.as_const<f32>({btmp}.ptr)"));
                            arg_list.push(format!("{btmp}.len"));
                            continue;
                        }
                        if let Some(aname) = expr_ident_name(a)
                            && let Some(len_var) = ctx.slice_f32_params.get(&aname).cloned()
                        {
                            arg_list.push(aname);
                            arg_list.push(len_var);
                            continue;
                        }
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "unsupported `&[f32]` argument to `{hname}::{mname}`"
                        )));
                    }
                    if has_slice_io && let Some(aname) = expr_ident_name(a) {
                        if let Some((ptr, _, len)) = ctx.subslice_input_bindings.get(&aname) {
                            arg_list.push(ptr.clone());
                            slice_len_exprs
                                .push(format!("(if {ptr}.is_null() {{ 0u64 }} else {{ {len} }})"));
                            continue;
                        }
                        if let Some((ptr, _, len)) = ctx.subslice_output_bindings.get(&aname) {
                            arg_list.push(ptr.clone());
                            slice_len_exprs
                                .push(format!("(if {ptr}.is_null() {{ 0u64 }} else {{ {len} }})"));
                            continue;
                        }
                        if let Some(ptr) = ctx.input_buf_bindings.get(&aname) {
                            arg_list.push(ptr.clone());
                            slice_len_exprs
                                .push(format!("(if {ptr}.is_null() {{ 0u64 }} else {{ frames }})"));
                            continue;
                        }
                        if let Some(ptr) = ctx.output_buf_bindings.get(&aname) {
                            arg_list.push(ptr.clone());
                            slice_len_exprs
                                .push(format!("(if {ptr}.is_null() {{ 0u64 }} else {{ frames }})"));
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
                if let Some(ref pa_specs) = planar_arrays {
                    let expected_planar_count = pa_specs.iter().filter(|s| s.is_some()).count();
                    if planar_arr_matched != expected_planar_count {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "call to `{hname}::{mname}` did not provide all {expected_planar_count} planar slice array arguments"
                        )));
                    }
                }
                if has_slice_io {
                    let frames_expr = if let Some((first, rest)) = slice_len_exprs.split_first() {
                        rest.iter()
                            .fold(first.clone(), |acc, x| format!("min_u64({acc}, {x})"))
                    } else {
                        "frames".to_string()
                    };
                    let ltmp = format!("__hfl_{lid}");
                    writeln!(lets, "let {ltmp}: u64 = {frames_expr}").unwrap();
                    arg_list.push(ltmp);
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

    // Generalized stereo planar helper calls on `self`:
    // handles any mix of `[&[f32]; 2]`, `[&mut [f32]; 2]`, and ordinary `ValueType` arguments
    // (`process_chunk`, `process_tank`, `mix`, `skip`, `settle`, `process_planar_inner`, etc.).
    if ctx.current_fn_is_process_planar
        && expr_ident_name(&mc.receiver).as_deref() == Some("self")
        && let Some(sig) = ctx.planar_helpers.get(method).cloned()
        && mc.args.len() == sig.params.len()
    {
        let extract_pair = |e: &Expr,
                            is_out: bool,
                            ctx: &EmitCtx|
         -> Option<(String, String, Option<String>)> {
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
                return Some((resolve(&arr.elems[0])?, resolve(&arr.elems[1])?, None));
            }
            if let Some(pname) = expr_ident_name(e) {
                if let Some(sb) = ctx.planar_subblock_pairs.get(&pname)
                    && sb.is_out == is_out
                {
                    return Some((sb.ptr_l.clone(), sb.ptr_r.clone(), Some(sb.len_var.clone())));
                }
                if !ctx.shadowed_planar_args.contains(&pname) {
                    let slot = if is_out {
                        ctx.port_plan.find_output_by_param(&pname)
                    } else {
                        ctx.port_plan.find_input_by_param(&pname)
                    };
                    if let Some(slot) = slot
                        && slot.chan_count == 2
                    {
                        return Some((
                            slot.blood_ptrs[0].clone(),
                            slot.blood_ptrs[1].clone(),
                            None,
                        ));
                    }
                }
            }
            None
        };
        let mut arg_list = Vec::with_capacity(sig.params.len() + 4);
        let mut lets = String::new();
        let lid = ctx.alloc_loop_id();
        if sig.self_is_mut {
            arg_list.push("mut __self".to_string());
        } else {
            arg_list.push("__self".to_string());
        }
        let mut len_vars: Vec<String> = Vec::new();
        let mut ok = true;
        for (idx, (p, a)) in sig.params.iter().zip(mc.args.iter()).enumerate() {
            match &p.kind {
                PlanarHelperParamKind::InputStereo => {
                    if let Some((il, ir, len_opt)) = extract_pair(a, false, ctx) {
                        arg_list.push(il);
                        arg_list.push(ir);
                        if let Some(l) = len_opt {
                            len_vars.push(l);
                        }
                    } else {
                        ok = false;
                        break;
                    }
                }
                PlanarHelperParamKind::OptInputStereo => {
                    if expr_ident_name(a).as_deref() == Some("None") {
                        arg_list.push("std.ffi.Ptr.null<f32>()".to_string());
                        arg_list.push("std.ffi.Ptr.null<f32>()".to_string());
                    } else {
                        let unwrapped = match a {
                            syn::Expr::Call(syn::ExprCall { func, args, .. })
                                if args.len() == 1
                                    && matches!(
                                        &**func,
                                        Expr::Path(ExprPath { path, .. })
                                            if path
                                                .segments
                                                .last()
                                                .is_some_and(|s| s.ident == "Some")
                                    ) =>
                            {
                                &args[0]
                            }
                            other => other,
                        };
                        if let Some((il, ir, len_opt)) = extract_pair(unwrapped, false, ctx) {
                            if let Some(l) = len_opt {
                                len_vars.push(format!(
                                    "(if !{il}.is_null() {{ {l} }} else {{ frames }})"
                                ));
                            }
                            arg_list.push(il);
                            arg_list.push(ir);
                        } else {
                            ok = false;
                            break;
                        }
                    }
                }
                PlanarHelperParamKind::OutputStereo => {
                    if let Some((ol, or, len_opt)) = extract_pair(a, true, ctx) {
                        arg_list.push(ol);
                        arg_list.push(or);
                        if let Some(l) = len_opt {
                            len_vars.push(l);
                        }
                    } else {
                        ok = false;
                        break;
                    }
                }
                PlanarHelperParamKind::Value { vt, is_mut } => {
                    let lowered = lower_expr(a, ctx, Some(*vt))?;
                    if *is_mut {
                        arg_list.push(format!("mut {lowered}"));
                    } else if sig.self_is_mut {
                        let tmp = format!("__pa_{lid}_{idx}");
                        writeln!(lets, "let {tmp} = {lowered}").unwrap();
                        arg_list.push(tmp);
                    } else {
                        arg_list.push(lowered);
                    }
                }
            }
        }
        if ok {
            let frames_arg = if let Some((first, rest)) = len_vars.split_first() {
                rest.iter()
                    .fold(first.clone(), |acc, x| format!("min_u64({acc}, {x})"))
            } else {
                "frames".to_string()
            };
            arg_list.push(frames_arg);
            if lets.is_empty() {
                return Ok(format!("dsp_{method}({})", arg_list.join(", ")));
            }
            return Ok(format!(
                "{{ {lets} dsp_{method}({}) }}",
                arg_list.join(", ")
            ));
        }
    }

    // `self.helper(...)` calls (hoist read args to avoid aliasing `mut __self`)
    if expr_ident_name(&mc.receiver).as_deref() == Some("self")
        && ctx.known_methods.contains(method)
    {
        let is_mut = ctx.method_mut_self.get(method).copied().unwrap_or(false);
        let lid = ctx.alloc_loop_id();
        let mut lets = String::new();
        let mut arg_list = Vec::new();
        if is_mut {
            arg_list.push("mut __self".to_string());
        } else {
            arg_list.push("__self".to_string());
        }
        let param_tys = ctx
            .method_param_types
            .get(method)
            .cloned()
            .unwrap_or_default();
        let mut_params = ctx
            .method_mut_params
            .get(method)
            .cloned()
            .unwrap_or_default();
        for (idx, a) in mc.args.iter().enumerate() {
            let exp_arg = param_tys.get(idx).copied().flatten();
            let lowered = lower_expr(a, ctx, exp_arg)?;
            if mut_params.get(idx).copied().unwrap_or(false) {
                arg_list.push(format!("mut {lowered}"));
            } else if is_mut {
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
        && ctx.known_methods.contains(method)
    {
        let mut arg_list = Vec::new();
        if ctx.method_mut_self.get(method).copied().unwrap_or(false) {
            arg_list.push(format!("mut {var}"));
        } else {
            arg_list.push(var);
        }
        let param_tys = ctx
            .method_param_types
            .get(method)
            .cloned()
            .unwrap_or_default();
        for (idx, a) in mc.args.iter().enumerate() {
            let exp_arg = param_tys.get(idx).copied().flatten();
            arg_list.push(lower_expr(a, ctx, exp_arg)?);
        }
        return Ok(format!("dsp_{method}({})", arg_list.join(", ")));
    }

    let recv_ty = infer_expr_type(&mc.receiver, ctx).or(expected);
    let recv_scalar = recv_ty.and_then(ValueType::scalar);
    let recv = lower_expr(&mc.receiver, ctx, recv_ty)?;

    match method {
        "is_finite" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("is_finite_f64({recv})")),
            _ => Ok(format!("is_finite_f32({recv})")),
        },
        "is_nan" => Ok(format!("(({recv}) != ({recv}))")),
        "is_multiple_of" if mc.args.len() == 1 => {
            let r_ty = infer_expr_type(&mc.receiver, ctx)
                .or_else(|| infer_expr_type(&mc.args[0], ctx))
                .unwrap_or(ValueType::Elem(ElemType::U64));
            let recv_m = lower_expr(&mc.receiver, ctx, Some(r_ty))?;
            let a = lower_expr(&mc.args[0], ctx, Some(r_ty))?;
            let lid = ctx.alloc_loop_id();
            let bt = r_ty.blood_name(&ctx.helpers);
            let zero = match r_ty {
                ValueType::Elem(ElemType::U32) => "0u32",
                ValueType::Elem(ElemType::U8) => "0u8",
                ValueType::Elem(ElemType::I32) => "0i32",
                _ => "0u64",
            };
            // Rust's `is_multiple_of` is total (never divides by 0 and handles `i32::MIN % -1`).
            if r_ty == ValueType::Elem(ElemType::I32) {
                Ok(format!(
                    "{{ let __mr_{lid}: {bt} = {recv_m}\n\
                     let __md_{lid}: {bt} = {a}\n\
                     if __md_{lid} == {zero} {{ __mr_{lid} == {zero} }} else if __md_{lid} == -1i32 {{ true }} else {{ (__mr_{lid} % __md_{lid}) == {zero} }} }}"
                ))
            } else {
                Ok(format!(
                    "{{ let __mr_{lid}: {bt} = {recv_m}\n\
                     let __md_{lid}: {bt} = {a}\n\
                     if __md_{lid} == {zero} {{ __mr_{lid} == {zero} }} else {{ (__mr_{lid} % __md_{lid}) == {zero} }} }}"
                ))
            }
        }
        "wrapping_mul" if mc.args.len() == 1 => {
            let r_ty = recv_ty.unwrap_or(ValueType::Elem(ElemType::U32));
            let a = lower_expr(&mc.args[0], ctx, Some(r_ty))?;
            Ok(format!("(({recv}) * ({a}))"))
        }
        "wrapping_sub" if mc.args.len() == 1 => {
            let r_ty = recv_ty.unwrap_or(ValueType::Elem(ElemType::U64));
            let a = lower_expr(&mc.args[0], ctx, Some(r_ty))?;
            Ok(format!("(({recv}) - ({a}))"))
        }
        "wrapping_add" if mc.args.len() == 1 => {
            let r_ty = recv_ty.unwrap_or(ValueType::Elem(ElemType::U64));
            let a = lower_expr(&mc.args[0], ctx, Some(r_ty))?;
            Ok(format!("(({recv}) + ({a}))"))
        }
        "next_power_of_two" if mc.args.is_empty() => Ok(format!("next_pow2_u64({recv})")),
        "saturating_add" if mc.args.len() == 1 => match recv_scalar {
            Some(ElemType::U32) => {
                let a = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U32)))?;
                Ok(format!("sat_add_u32({recv}, {a})"))
            }
            _ => {
                let a = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                Ok(format!("sat_add_u64({recv}, {a})"))
            }
        },
        "saturating_sub" if mc.args.len() == 1 => match recv_scalar {
            Some(ElemType::U32) => {
                let a = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U32)))?;
                Ok(format!("sat_sub_u32({recv}, {a})"))
            }
            _ => {
                let a = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                Ok(format!("sat_sub_u64({recv}, {a})"))
            }
        },
        "abs" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("abs_f64({recv})")),
            Some(ElemType::I32) => Ok(format!("abs_i32({recv})")),
            Some(ElemType::I64) => Ok(format!("abs_i64({recv})")),
            _ => Ok(format!("abs_f32({recv})")),
        },
        "div_euclid" if mc.args.len() == 1 => match recv_scalar {
            Some(ElemType::I32) => {
                let b = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::I32)))?;
                Ok(format!("div_euclid_i32({recv}, {b})"))
            }
            _ => Err(LowerError::UnsupportedConstruct(
                "`.div_euclid()` only supported on `i32`".into(),
            )),
        },
        "min" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, recv_ty)?;
            match recv_scalar {
                Some(ElemType::U8) => Ok(format!("min_u8({recv}, {a})")),
                Some(ElemType::U16) => Ok(format!("min_u16({recv}, {a})")),
                Some(ElemType::U32) => Ok(format!("min_u32({recv}, {a})")),
                Some(ElemType::I32) => Ok(format!("min_i32({recv}, {a})")),
                Some(ElemType::I64) => Ok(format!("min_i64({recv}, {a})")),
                Some(ElemType::U64) => Ok(format!("min_u64({recv}, {a})")),
                Some(ElemType::F64) => Ok(format!("min_f64({recv}, {a})")),
                _ => Ok(format!("min_f32({recv}, {a})")),
            }
        }
        "max" if mc.args.len() == 1 => {
            let a = lower_expr(&mc.args[0], ctx, recv_ty)?;
            match recv_scalar {
                Some(ElemType::U8) => Ok(format!("max_u8({recv}, {a})")),
                Some(ElemType::U16) => Ok(format!("max_u16({recv}, {a})")),
                Some(ElemType::U32) => Ok(format!("max_u32({recv}, {a})")),
                Some(ElemType::I32) => Ok(format!("max_i32({recv}, {a})")),
                Some(ElemType::I64) => Ok(format!("max_i64({recv}, {a})")),
                Some(ElemType::U64) => Ok(format!("max_u64({recv}, {a})")),
                Some(ElemType::F64) => Ok(format!("max_f64({recv}, {a})")),
                _ => Ok(format!("max_f32({recv}, {a})")),
            }
        }
        "clamp" if mc.args.len() == 2 => {
            let lo = lower_expr(&mc.args[0], ctx, recv_ty)?;
            let hi = lower_expr(&mc.args[1], ctx, recv_ty)?;
            match recv_scalar {
                Some(ElemType::U8) => Ok(format!("clamp_u8({recv}, {lo}, {hi})")),
                Some(ElemType::U16) => Ok(format!("clamp_u16({recv}, {lo}, {hi})")),
                Some(ElemType::I32) => Ok(format!("clamp_i32({recv}, {lo}, {hi})")),
                Some(ElemType::I64) => Ok(format!("clamp_i64({recv}, {lo}, {hi})")),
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
        "ln" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.ln({recv})")),
            _ => Ok(format!("std.f64.ln(({recv}).to_f64()).to_f32()")),
        },
        "exp2" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.pow(2.0, {recv})")),
            _ => Ok(format!("std.f64.pow(2.0, ({recv}).to_f64()).to_f32()")),
        },
        "log2" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.log2({recv})")),
            _ => Ok(format!("std.f64.log2(({recv}).to_f64()).to_f32()")),
        },
        "log10" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.log10({recv})")),
            _ => Ok(format!("std.f32.log10({recv})")),
        },
        "tanh" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.tanh({recv})")),
            _ => Ok(format!("std.f32.tanh({recv})")),
        },
        "cosh" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("cosh_f64({recv})")),
            _ => Ok(format!("cosh_f32({recv})")),
        },
        "ln_1p" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("ln_1p_f64({recv})")),
            _ => Ok(format!("ln_1p_f32({recv})")),
        },
        "acos" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.acos({recv})")),
            _ => Ok(format!("std.f32.acos({recv})")),
        },
        "recip" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("(1.0 / ({recv}))")),
            _ => Ok(format!("(1.0f32 / ({recv}))")),
        },
        "atan" => match recv_scalar {
            Some(ElemType::F64) => Ok(format!("std.f64.atan({recv})")),
            _ => Ok(format!("std.f32.atan({recv})")),
        },
        "atan2" if mc.args.len() == 1 => match recv_scalar {
            Some(ElemType::F64) => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F64)))?;
                Ok(format!("std.f64.atan2({recv}, {x})"))
            }
            _ => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                Ok(format!("std.f32.atan2({recv}, {x})"))
            }
        },
        "hypot" if mc.args.len() == 1 => match recv_scalar {
            Some(ElemType::F64) => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F64)))?;
                Ok(format!("hypot_f64({recv}, {x})"))
            }
            _ => {
                let x = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                Ok(format!("hypot_f32({recv}, {x})"))
            }
        },
        "trailing_zeros" if mc.args.is_empty() => match recv_scalar {
            Some(ElemType::U32) => Ok(format!("trailing_zeros_u32({recv})")),
            Some(ElemType::U64) => Ok(format!("trailing_zeros_u64({recv})")),
            _ => Err(LowerError::UnsupportedConstruct(
                "`.trailing_zeros()` is only supported on `u32` and `usize`/`u64`".into(),
            )),
        },
        "reverse_bits" if mc.args.is_empty() => match recv_scalar {
            Some(ElemType::U32) => Ok(format!("reverse_bits_u32({recv})")),
            Some(ElemType::U64) => Ok(format!("reverse_bits_u64({recv})")),
            _ => Err(LowerError::UnsupportedConstruct(
                "`.reverse_bits()` is only supported on `u32` and `usize`/`u64`".into(),
            )),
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
        "rem_euclid" if mc.args.len() == 1 => match recv_scalar {
            Some(ElemType::F64) => {
                let b = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F64)))?;
                Ok(format!("rem_euclid_f64({recv}, {b})"))
            }
            Some(ElemType::I32) => {
                let b = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::I32)))?;
                Ok(format!("rem_euclid_i32({recv}, {b})"))
            }
            Some(ElemType::I64) => {
                let b = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::I64)))?;
                Ok(format!("rem_euclid_i64({recv}, {b})"))
            }
            _ => {
                let b = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                Ok(format!("rem_euclid_f32({recv}, {b})"))
            }
        },
        _ => Err(LowerError::UnsupportedConstruct(format!(
            "method `.{method}()`"
        ))),
    }
}

/// Extract `(array_expr, lowered_len_u64)` from `&arr[..len]`, `&mut arr[..len]`, or `&arr` / `&mut arr`
/// where `arr` has type `[f32; 32]`.
fn extract_array_prefix_slice<'a>(
    expr: &'a Expr,
    ctx: &mut EmitCtx,
) -> Result<Option<(&'a Expr, String)>, LowerError> {
    let inner = match expr {
        Expr::Reference(er) => &*er.expr,
        other => other,
    };
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = inner
        && let Expr::Range(ExprRange {
            start: None,
            limits: RangeLimits::HalfOpen(_),
            end: Some(end_e),
            ..
        }) = &**index
        && matches!(
            infer_expr_type(base, ctx),
            Some(ValueType::Array(ElemType::F32, 32))
        )
    {
        let len_s = lower_expr(end_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        return Ok(Some((base, len_s)));
    }
    if matches!(
        infer_expr_type(inner, ctx),
        Some(ValueType::Array(ElemType::F32, 32))
    ) {
        return Ok(Some((inner, "32u64".to_string())));
    }
    Ok(None)
}

/// Extract `(base_expr, elem_ty, static_len, Option<dyn_end_expr>)` from either a fixed array
/// `arr` or a prefix slice `arr[..n]`.
pub(super) fn extract_array_or_prefix_slice<'a>(
    expr: &'a Expr,
    ctx: &EmitCtx,
) -> Option<(&'a Expr, ElemType, usize, Option<&'a Expr>)> {
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = expr
        && let Expr::Range(ExprRange {
            start: None,
            limits: RangeLimits::HalfOpen(_),
            end: Some(end_e),
            ..
        }) = &**index
        && let Some(ValueType::Array(elem, n)) = infer_expr_type(base, ctx)
    {
        return Some((base, elem, n, Some(end_e)));
    }
    if let Some(ValueType::Array(elem, n)) = infer_expr_type(expr, ctx) {
        return Some((expr, elem, n, None));
    }
    None
}
