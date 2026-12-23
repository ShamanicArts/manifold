use syn::{
    Expr, ExprForLoop, ExprIndex, ExprLit, ExprParen, ExprRange, ExprReference, ExprUnary, Lit,
    Pat, PatIdent, PatReference, PatTuple, RangeLimits, UnOp,
};

use super::*;

fn reject_mut_alias_shadow(
    arr_e: &Expr,
    body: &syn::Block,
    loop_binds: &[&str],
    ctx: &EmitCtx,
) -> Result<(), LowerError> {
    if let Some(root) = expr_place_root_ident(arr_e)
        && !root.starts_with("__")
        && root != "self"
        && !ctx.local_renames.contains_key(&root)
    {
        let mut inner_bound = std::collections::HashSet::new();
        collect_bound_idents_block(body, &mut inner_bound);
        if loop_binds.contains(&root.as_str()) || inner_bound.contains(&root) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "mutable loop body shadows aliased array `{root}`"
            )));
        }
    }
    Ok(())
}

pub(super) fn lower_for_loop(
    fl: &ExprForLoop,
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<String, LowerError> {
    if let Some(out) = try_lower_for_loop_p0(fl, ctx, indent)? {
        return Ok(out);
    }
    if let Some(out) = try_lower_prefix_for_loop(fl, ctx, indent)? {
        return Ok(out);
    }
    if let Some(out) = try_lower_for_loop_p1(fl, ctx, indent)? {
        return Ok(out);
    }
    if let Some(out) = try_lower_for_loop_p2(fl, ctx, indent)? {
        return Ok(out);
    }
    lower_for_loop_tail(fl, ctx, indent)
}

#[inline(never)]
fn try_lower_for_loop_p0(
    fl: &ExprForLoop,
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<Option<String>, LowerError> {
    let pad = "    ".repeat(indent);

    // Pattern 0-tfbuf-enum:
    // `for (index, frame) in self.frames[..self.count].iter_mut().enumerate() { ... }`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(idx_pat) = &elems[0]
        && let Pat::Ident(val_pat) = &elems[1]
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && mc_enum.args.is_empty()
        && let Expr::MethodCall(mc_im) = &*mc_enum.receiver
        && mc_im.method == "iter_mut"
        && mc_im.args.is_empty()
        && let Expr::Index(ExprIndex {
            expr: buf_e,
            index: range_e,
            ..
        }) = &*mc_im.receiver
        && let Expr::Range(ExprRange {
            start: None,
            limits: RangeLimits::HalfOpen(_),
            end: Some(end_e),
            ..
        }) = &**range_e
        && infer_expr_type(buf_e, ctx) == Some(ValueType::Elem(ElemType::TemporalFrameBuf))
    {
        let idx_name = idx_pat.ident.to_string();
        let val_name = val_pat.ident.to_string();
        reject_reserved_ident(&idx_name, ctx, "tfbuf enum idx")?;
        reject_reserved_ident(&val_name, ctx, "tfbuf enum val")?;
        if block_contains_loop_ctrl(&fl.body, true, true)
            || fl.body.stmts.iter().any(stmt_contains_return)
        {
            return Err(LowerError::UnsupportedConstruct(
                "`break`/`continue`/`return` inside `TemporalFrameBuf` `.iter_mut().enumerate()` is unsupported"
                    .into(),
            ));
        }
        let buf_s = lower_expr(buf_e, ctx, None)?;
        let end_s = lower_expr(end_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let lid = ctx.alloc_loop_id();
        let vtmp = format!("__tfv_{lid}");
        let snap = ctx.snapshot_scope();
        let saved_wb = ctx.loop_writeback.take();
        ctx.record_local_rebind(&idx_name);
        ctx.record_local_rebind(&val_name);
        ctx.var_types
            .insert(idx_name.clone(), ValueType::Elem(ElemType::U64));
        ctx.var_types
            .insert(val_name.clone(), ValueType::Elem(ElemType::TemporalFrame));
        ctx.mut_ref_aliases.insert(
            val_name,
            (ValueType::Elem(ElemType::TemporalFrame), vtmp.clone()),
        );
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_wb;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(Some(format!(
            "{pad}let __tfn_{lid}: u64 = if {buf_s}.ptr.is_null() {{ 0u64 }} else {{ min_u64({buf_s}.len, {end_s}) }}\n\
             {pad}let __tfi_{lid}: u64 = 0u64\n\
             {pad}while __tfi_{lid} < __tfn_{lid} {{\n\
             {pad}    let __tfc_{lid}: u64 = __tfi_{lid}\n\
             {pad}    let {idx_name}: u64 = __tfc_{lid}\n\
             {pad}    __tfi_{lid} += 1u64\n\
             {pad}    let {vtmp}: TemporalFrame = temporal_frame_buf_get({buf_s}, __tfc_{lid})\n\
             {inner}\
             {pad}    temporal_frame_buf_set(mut {buf_s}, __tfc_{lid}, {vtmp})\n\
             {pad}}}\n"
        )));
    }

    // Pattern 0-arr2d-mut-row:
    // `for row in &mut arr2d { ... }` on non-heap `[[T; M]; N]`
    if let Pat::Ident(row_pat) = &*fl.pat
        && let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: arr_e,
            ..
        }) = &*fl.expr
        && let Some(ValueType::Array2D(elem_ty, inner_m, outer_n)) = infer_expr_type(arr_e, ctx)
        && !ValueType::Elem(elem_ty).contains_heap(&ctx.helpers)
    {
        let rname = row_pat.ident.to_string();
        reject_reserved_ident(&rname, ctx, "arr2d mut row")?;
        reject_mut_alias_shadow(arr_e, &fl.body, &[rname.as_str()], ctx)?;
        let arr_s = lower_expr(arr_e, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_wb = ctx.loop_writeback.take();
        ctx.record_local_rebind(&rname);
        ctx.var_types
            .insert(rname.clone(), ValueType::Array(elem_ty, inner_m));
        ctx.mut_ref_aliases.insert(
            rname,
            (
                ValueType::Array(elem_ty, inner_m),
                format!("{arr_s}[__a2c_{lid}]"),
            ),
        );
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_wb;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(Some(format!(
            "{pad}let __a2i_{lid}: u64 = 0u64\n\
             {pad}while __a2i_{lid} < {outer_n}u64 {{\n\
             {pad}    let __a2c_{lid}: u64 = __a2i_{lid}\n\
             {pad}    __a2i_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n"
        )));
    }

    // Pattern 0-arr-subrange-zip:
    // `for (dst, prev) in a[lo..hi].iter_mut().zip(&b[lo2..hi2]) { ... }` on non-heap `[T; N]`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(dst_pat) = &elems[0]
        && let Some(prev_name) = match &elems[1] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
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
        && let Expr::Index(ExprIndex {
            expr: dst_arr_e,
            index: dst_rng_e,
            ..
        }) = &*mc_im.receiver
        && let Expr::Range(ExprRange {
            start: dst_lo_opt,
            limits: RangeLimits::HalfOpen(_),
            end: dst_hi_opt,
            ..
        }) = &**dst_rng_e
        && let Some(ValueType::Array(dst_el, dst_n)) = infer_expr_type(dst_arr_e, ctx)
        && !ValueType::Elem(dst_el).contains_heap(&ctx.helpers)
    {
        let src_unwrapped = match &mc_zip.args[0] {
            Expr::Reference(r) => &*r.expr,
            other => other,
        };
        if let Expr::Index(ExprIndex {
            expr: src_arr_e,
            index: src_rng_e,
            ..
        }) = src_unwrapped
            && let Expr::Range(ExprRange {
                start: src_lo_opt,
                limits: RangeLimits::HalfOpen(_),
                end: src_hi_opt,
                ..
            }) = &**src_rng_e
            && let Some(ValueType::Array(src_el, src_n)) = infer_expr_type(src_arr_e, ctx)
            && !ValueType::Elem(src_el).contains_heap(&ctx.helpers)
        {
            let dst_name = dst_pat.ident.to_string();
            reject_reserved_ident(&dst_name, ctx, "subrange zip dst")?;
            reject_reserved_ident(&prev_name, ctx, "subrange zip src")?;
            reject_mut_alias_shadow(
                dst_arr_e,
                &fl.body,
                &[dst_name.as_str(), prev_name.as_str()],
                ctx,
            )?;
            let dst_arr_s = lower_expr(dst_arr_e, ctx, None)?;
            let src_arr_s = lower_expr(src_arr_e, ctx, None)?;
            let dst_lo_s = match dst_lo_opt {
                Some(e) => lower_expr(e, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                None => "0u64".to_string(),
            };
            let dst_hi_s = match dst_hi_opt {
                Some(e) => lower_expr(e, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                None => format!("{dst_n}u64"),
            };
            let src_lo_s = match src_lo_opt {
                Some(e) => lower_expr(e, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                None => "0u64".to_string(),
            };
            let src_hi_s = match src_hi_opt {
                Some(e) => lower_expr(e, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                None => format!("{src_n}u64"),
            };
            let lid = ctx.alloc_loop_id();
            let src_bt = src_el.blood_name(&ctx.helpers);
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&dst_name);
            ctx.record_local_rebind(&prev_name);
            ctx.var_types
                .insert(dst_name.clone(), ValueType::Elem(dst_el));
            ctx.var_types
                .insert(prev_name.clone(), ValueType::Elem(src_el));
            ctx.mut_ref_aliases.insert(
                dst_name,
                (
                    ValueType::Elem(dst_el),
                    format!("{dst_arr_s}[__sz_dl_{lid} + __sz_c_{lid}]"),
                ),
            );
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            return Ok(Some(format!(
                "{pad}let __sz_dl_{lid}: u64 = min_u64({dst_lo_s}, {dst_n}u64)\n\
                 {pad}let __sz_dh_{lid}: u64 = min_u64({dst_hi_s}, {dst_n}u64)\n\
                 {pad}let __sz_sl_{lid}: u64 = min_u64({src_lo_s}, {src_n}u64)\n\
                 {pad}let __sz_sh_{lid}: u64 = min_u64({src_hi_s}, {src_n}u64)\n\
                 {pad}let __sz_n_{lid}: u64 = min_u64(sat_sub_u64(__sz_dh_{lid}, __sz_dl_{lid}), sat_sub_u64(__sz_sh_{lid}, __sz_sl_{lid}))\n\
                 {pad}let __sz_i_{lid}: u64 = 0u64\n\
                 {pad}while __sz_i_{lid} < __sz_n_{lid} {{\n\
                 {pad}    let __sz_c_{lid}: u64 = __sz_i_{lid}\n\
                 {pad}    __sz_i_{lid} += 1u64\n\
                 {pad}    let {prev_name}: {src_bt} = {src_arr_s}[__sz_sl_{lid} + __sz_c_{lid}]\n\
                 {inner}\
                 {pad}}}\n"
            )));
        }
    }

    // Pattern 0-arr-mut-enum-skip:
    // `for (index, slot) in arr.iter_mut().enumerate().skip(k) { ... }`
    // and `for (index, slot) in arr[..lim].iter_mut().enumerate() { ... }`
    // on non-heap fixed `[T; N]`.
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(idx_pat) = &elems[0]
        && let Pat::Ident(val_pat) = &elems[1]
    {
        let (enum_e, skip_opt) = match &*fl.expr {
            Expr::MethodCall(mc_sk) if mc_sk.method == "skip" && mc_sk.args.len() == 1 => {
                (&*mc_sk.receiver, Some(&mc_sk.args[0]))
            }
            other => (other, None),
        };
        if let Expr::MethodCall(mc_enum) = enum_e
            && mc_enum.method == "enumerate"
            && mc_enum.args.is_empty()
            && let Expr::MethodCall(mc_im) = &*mc_enum.receiver
            && mc_im.method == "iter_mut"
            && mc_im.args.is_empty()
        {
            let arr_and_lim = if let Some(ValueType::Array(el, n)) =
                infer_expr_type(&mc_im.receiver, ctx)
                && !ValueType::Elem(el).contains_heap(&ctx.helpers)
                && skip_opt.is_some()
            {
                Some((&*mc_im.receiver, el, n, None))
            } else if skip_opt.is_none()
                && let Expr::Index(ExprIndex {
                    expr: arr_e, index, ..
                }) = &*mc_im.receiver
                && let Expr::Range(ExprRange {
                    start: None,
                    limits: RangeLimits::HalfOpen(_),
                    end: Some(end_e),
                    ..
                }) = &**index
                && let Some(ValueType::Array(el, n)) = infer_expr_type(arr_e, ctx)
                && !ValueType::Elem(el).contains_heap(&ctx.helpers)
            {
                Some((&**arr_e, el, n, Some(&**end_e)))
            } else {
                None
            };
            if let Some((arr_e, elem_ty, arr_n, lim_opt)) = arr_and_lim {
                let idx_name = idx_pat.ident.to_string();
                let val_name = val_pat.ident.to_string();
                reject_reserved_ident(&idx_name, ctx, "arr mut enum idx")?;
                reject_reserved_ident(&val_name, ctx, "arr mut enum val")?;
                reject_mut_alias_shadow(
                    arr_e,
                    &fl.body,
                    &[idx_name.as_str(), val_name.as_str()],
                    ctx,
                )?;
                let arr_s = lower_expr(arr_e, ctx, None)?;
                let start_s = match skip_opt {
                    Some(se) => {
                        let ss = lower_expr(se, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        format!("min_u64({ss}, {arr_n}u64)")
                    }
                    None => "0u64".to_string(),
                };
                let end_s = match lim_opt {
                    Some(ee) => {
                        let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        format!("min_u64({es}, {arr_n}u64)")
                    }
                    None => format!("{arr_n}u64"),
                };
                let lid = ctx.alloc_loop_id();
                let snap = ctx.snapshot_scope();
                let saved_wb = ctx.loop_writeback.take();
                ctx.record_local_rebind(&idx_name);
                ctx.record_local_rebind(&val_name);
                ctx.var_types
                    .insert(idx_name.clone(), ValueType::Elem(ElemType::U64));
                ctx.var_types
                    .insert(val_name.clone(), ValueType::Elem(elem_ty));
                ctx.mut_ref_aliases.insert(
                    val_name,
                    (ValueType::Elem(elem_ty), format!("{arr_s}[__amc_{lid}]")),
                );
                let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.loop_writeback = saved_wb;
                ctx.restore_scope(snap);
                let inner = inner_res?;
                return Ok(Some(format!(
                    "{pad}let __ame_{lid}: u64 = {end_s}\n\
                     {pad}let __ami_{lid}: u64 = {start_s}\n\
                     {pad}while __ami_{lid} < __ame_{lid} {{\n\
                     {pad}    let __amc_{lid}: u64 = __ami_{lid}\n\
                     {pad}    let {idx_name}: u64 = __amc_{lid}\n\
                     {pad}    __ami_{lid} += 1u64\n\
                     {inner}\
                     {pad}}}\n"
                )));
            }
        }
    }

    // Pattern 0-arr-prefix-mut / 0-arr-prefix-copied:
    // `for p in &mut arr[..lim]` and `for p in arr[..lim].iter().copied()` on non-heap `[T; N]`
    if let Pat::Ident(val_pat) = &*fl.pat {
        if let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: idx_e,
            ..
        }) = &*fl.expr
            && let Expr::Index(ExprIndex {
                expr: arr_e, index, ..
            }) = &**idx_e
            && let Expr::Range(ExprRange {
                start: None,
                limits: RangeLimits::HalfOpen(_),
                end: Some(end_e),
                ..
            }) = &**index
            && let Some(ValueType::Array(elem_ty, arr_n)) = infer_expr_type(arr_e, ctx)
            && !ValueType::Elem(elem_ty).contains_heap(&ctx.helpers)
        {
            let vname = val_pat.ident.to_string();
            reject_reserved_ident(&vname, ctx, "arr prefix mut val")?;
            reject_mut_alias_shadow(arr_e, &fl.body, &[vname.as_str()], ctx)?;
            let arr_s = lower_expr(arr_e, ctx, None)?;
            let end_s = lower_expr(end_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&vname);
            ctx.var_types
                .insert(vname.clone(), ValueType::Elem(elem_ty));
            ctx.mut_ref_aliases.insert(
                vname,
                (ValueType::Elem(elem_ty), format!("{arr_s}[__apc_{lid}]")),
            );
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            return Ok(Some(format!(
                "{pad}let __apn_{lid}: u64 = min_u64({end_s}, {arr_n}u64)\n\
                 {pad}let __api_{lid}: u64 = 0u64\n\
                 {pad}while __api_{lid} < __apn_{lid} {{\n\
                 {pad}    let __apc_{lid}: u64 = __api_{lid}\n\
                 {pad}    __api_{lid} += 1u64\n\
                 {inner}\
                 {pad}}}\n"
            )));
        }
        if let Expr::MethodCall(mc_cp) = &*fl.expr
            && mc_cp.method == "copied"
            && mc_cp.args.is_empty()
            && let Expr::MethodCall(mc_it) = &*mc_cp.receiver
            && mc_it.method == "iter"
            && mc_it.args.is_empty()
            && let Expr::Index(ExprIndex {
                expr: arr_e, index, ..
            }) = &*mc_it.receiver
            && let Expr::Range(ExprRange {
                start: None,
                limits: RangeLimits::HalfOpen(_),
                end: Some(end_e),
                ..
            }) = &**index
            && let Some(ValueType::Array(elem_ty, arr_n)) = infer_expr_type(arr_e, ctx)
            && !ValueType::Elem(elem_ty).contains_heap(&ctx.helpers)
        {
            let vname = val_pat.ident.to_string();
            reject_reserved_ident(&vname, ctx, "arr prefix copied val")?;
            let arr_s = lower_expr(arr_e, ctx, None)?;
            let end_s = lower_expr(end_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lid = ctx.alloc_loop_id();
            let bt = elem_ty.blood_name(&ctx.helpers);
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&vname);
            ctx.var_types
                .insert(vname.clone(), ValueType::Elem(elem_ty));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            return Ok(Some(format!(
                "{pad}let __apn_{lid}: u64 = min_u64({end_s}, {arr_n}u64)\n\
                 {pad}let __api_{lid}: u64 = 0u64\n\
                 {pad}while __api_{lid} < __apn_{lid} {{\n\
                 {pad}    let {vname}: {bt} = {arr_s}[__api_{lid}]\n\
                 {pad}    __api_{lid} += 1u64\n\
                 {inner}\
                 {pad}}}\n"
            )));
        }
    }

    // Pattern 0-arr-ref-imm:
    // `for x in &arr` / `for &x in &arr` on non-heap fixed `[T; N]`
    if let Expr::Reference(ExprReference {
        mutability: None,
        expr: arr_e,
        ..
    }) = &*fl.expr
        && let Some(ValueType::Array(elem_ty, arr_n)) = infer_expr_type(arr_e, ctx)
        && !ValueType::Elem(elem_ty).contains_heap(&ctx.helpers)
        && let Some(val_name) = match &*fl.pat {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                _ => None,
            },
            _ => None,
        }
    {
        reject_reserved_ident(&val_name, ctx, "arr ref loop val")?;
        let arr_s = lower_expr(arr_e, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let bt = elem_ty.blood_name(&ctx.helpers);
        let snap = ctx.snapshot_scope();
        let saved_wb = ctx.loop_writeback.take();
        ctx.record_local_rebind(&val_name);
        ctx.var_types
            .insert(val_name.clone(), ValueType::Elem(elem_ty));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_wb;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(Some(format!(
            "{pad}let __ari_{lid}: u64 = 0u64\n\
             {pad}while __ari_{lid} < {arr_n}u64 {{\n\
             {pad}    let {val_name}: {bt} = {arr_s}[__ari_{lid}]\n\
             {pad}    __ari_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n"
        )));
    }

    // Pattern 0-buf-enum:
    // `for (i, w) in f32_or_u64_buf.iter_mut().enumerate()[.take(n)]`
    // and `for (i, &v) in f32_or_u64_buf.iter().enumerate()[.take(n)]`
    {
        let (enum_expr, take_opt) = match &*fl.expr {
            Expr::MethodCall(mc_t) if mc_t.method == "take" && mc_t.args.len() == 1 => {
                (&*mc_t.receiver, Some(&mc_t.args[0]))
            }
            other => (other, None),
        };
        if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
            && elems.len() == 2
            && let Pat::Ident(idx_pat) = &elems[0]
            && let Some(val_name) = match &elems[1] {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => Some(pi.ident.to_string()),
                    _ => None,
                },
                _ => None,
            }
            && let Expr::MethodCall(mc_enum) = enum_expr
            && mc_enum.method == "enumerate"
            && mc_enum.args.is_empty()
            && let Expr::MethodCall(mc_it) = &*mc_enum.receiver
            && matches!(mc_it.method.to_string().as_str(), "iter" | "iter_mut")
            && mc_it.args.is_empty()
            && let Some(ValueType::Elem(buf_kind @ (ElemType::F32Buf | ElemType::U64Buf))) =
                infer_expr_type(&mc_it.receiver, ctx)
        {
            let is_mut = mc_it.method == "iter_mut";
            let idx_name = idx_pat.ident.to_string();
            reject_reserved_ident(&idx_name, ctx, "buf enum index")?;
            reject_reserved_ident(&val_name, ctx, "buf enum val")?;
            let buf_s = lower_expr(&mc_it.receiver, ctx, Some(ValueType::Elem(buf_kind)))?;
            let lid = ctx.alloc_loop_id();
            let btmp = format!("__beb_{lid}");
            let (buf_ty_s, elem_ty, elem_blood, get_fn, set_fn) = if buf_kind == ElemType::F32Buf {
                ("F32Buf", ElemType::F32, "f32", "f32_buf_get", "f32_buf_set")
            } else {
                ("U64Buf", ElemType::U64, "u64", "u64_buf_get", "u64_buf_set")
            };
            let lim_s = match take_opt {
                Some(te) => {
                    let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    format!("min_u64({btmp}.len, {ts})")
                }
                None => format!("{btmp}.len"),
            };
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&idx_name);
            ctx.record_local_rebind(&val_name);
            ctx.var_types
                .insert(idx_name.clone(), ValueType::Elem(ElemType::U64));
            ctx.var_types
                .insert(val_name.clone(), ValueType::Elem(elem_ty));
            if is_mut {
                if block_contains_loop_ctrl(&fl.body, true, true)
                    || fl.body.stmts.iter().any(stmt_contains_return)
                {
                    ctx.loop_writeback = saved_wb;
                    ctx.restore_scope(snap);
                    return Err(LowerError::UnsupportedConstruct(
                        "`break`/`continue`/`return` inside `F32Buf`/`U64Buf` `.iter_mut().enumerate()` is unsupported"
                            .into(),
                    ));
                }
                let vtmp = format!("__bev_{lid}");
                ctx.mut_ref_aliases
                    .insert(val_name.clone(), (ValueType::Elem(elem_ty), vtmp.clone()));
                let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.loop_writeback = saved_wb;
                ctx.restore_scope(snap);
                let inner = inner_res?;
                return Ok(Some(format!(
                    "{pad}let {btmp}: {buf_ty_s} = {buf_s}\n\
                     {pad}let __ben_{lid}: u64 = if {btmp}.ptr.is_null() {{ 0u64 }} else {{ {lim_s} }}\n\
                     {pad}let __bei_{lid}: u64 = 0u64\n\
                     {pad}while __bei_{lid} < __ben_{lid} {{\n\
                     {pad}    let __bec_{lid}: u64 = __bei_{lid}\n\
                     {pad}    let {idx_name}: u64 = __bec_{lid}\n\
                     {pad}    __bei_{lid} += 1u64\n\
                     {pad}    let {vtmp}: {elem_blood} = {get_fn}({btmp}, __bec_{lid})\n\
                     {inner}\
                     {pad}    {set_fn}({btmp}, __bec_{lid}, {vtmp})\n\
                     {pad}}}\n"
                )));
            }
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            return Ok(Some(format!(
                "{pad}let {btmp}: {buf_ty_s} = {buf_s}\n\
                 {pad}let __ben_{lid}: u64 = if {btmp}.ptr.is_null() {{ 0u64 }} else {{ {lim_s} }}\n\
                 {pad}let __bei_{lid}: u64 = 0u64\n\
                 {pad}while __bei_{lid} < __ben_{lid} {{\n\
                 {pad}    let __bec_{lid}: u64 = __bei_{lid}\n\
                 {pad}    let {idx_name}: u64 = __bec_{lid}\n\
                 {pad}    __bei_{lid} += 1u64\n\
                 {pad}    let {val_name}: {elem_blood} = {get_fn}({btmp}, __bec_{lid})\n\
                 {inner}\
                 {pad}}}\n"
            )));
        }
    }

    // Pattern 0-opt-in-flatten:
    // `for cv in [opt_in_0, opt_in_1, ...].into_iter().flatten() { ... }`
    // Uses a real `while` loop so `break` and `continue` match exact Rust semantics.
    if ctx.current_fn_is_process_planar
        && let Pat::Ident(bpat) = &*fl.pat
        && let Expr::MethodCall(mc_flat) = &*fl.expr
        && mc_flat.method == "flatten"
        && mc_flat.args.is_empty()
        && let Expr::MethodCall(mc_ii) = &*mc_flat.receiver
        && mc_ii.method == "into_iter"
        && mc_ii.args.is_empty()
        && let Expr::Array(arr) = &*mc_ii.receiver
        && !arr.elems.is_empty()
    {
        let mut ptrs: Vec<String> = Vec::with_capacity(arr.elems.len());
        let mut all_opt_inputs = true;
        for el in &arr.elems {
            if let Some(pname) = expr_ident_name(el)
                && !ctx.shadowed_planar_args.contains(&pname)
                && let Some(slot) = ctx.port_plan.find_input_by_param(&pname)
                && slot.chan_count == 1
            {
                ptrs.push(slot.blood_ptrs[0].clone());
            } else {
                all_opt_inputs = false;
                break;
            }
        }
        if all_opt_inputs {
            let bname = bpat.ident.to_string();
            reject_reserved_ident(&bname, ctx, "flatten loop binding")?;
            let lid = ctx.alloc_loop_id();
            let k_var = format!("__flk_{lid}");
            let ptr_var = format!("__flp_{lid}");
            let mut sel = String::new();
            for (i, p) in ptrs.iter().enumerate() {
                if i == 0 {
                    write!(sel, "if {k_var} == 0u64 {{ {p} }}").unwrap();
                } else {
                    write!(sel, " else if {k_var} == {i}u64 {{ {p} }}").unwrap();
                }
            }
            write!(sel, " else {{ std.ffi.Ptr.null<f32>() }}").unwrap();
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&bname);
            ctx.var_types.remove(&bname);
            ctx.input_buf_bindings.insert(bname, ptr_var.clone());
            let inner_res = lower_block(&fl.body, ctx, indent + 2, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            let count = ptrs.len();
            return Ok(Some(format!(
                "{pad}let {k_var}: u64 = 0u64\n\
                 {pad}while {k_var} < {count}u64 {{\n\
                 {pad}    let {ptr_var}: std.ffi.Ptr<f32> = {sel}\n\
                 {pad}    {k_var} += 1u64\n\
                 {pad}    if !{ptr_var}.is_null() {{\n\
                 {inner}\
                 {pad}    }}\n\
                 {pad}}}\n"
            )));
        }
    }

    // Pattern 0-zip-as-chunks-views:
    // `for (a, b) in lhs.as_chunks::<K>().0.iter().zip(rhs.as_chunks::<K>().0) { ... }`
    // where `lhs` and `rhs` are `slice_f32_views` (e.g. `PitchDetector::squared_difference`).
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Some(aname) = match &elems[0] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                _ => None,
            },
            _ => None,
        }
        && let Some(bname) = match &elems[1] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                _ => None,
            },
            _ => None,
        }
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_it) = &*mc_zip.receiver
        && mc_it.method == "iter"
        && mc_it.args.is_empty()
    {
        let extract_chunks_0 = |e: &Expr| -> Option<(String, usize)> {
            let Expr::Field(ef) = e else {
                return None;
            };
            let syn::Member::Unnamed(idx) = &ef.member else {
                return None;
            };
            if idx.index != 0 {
                return None;
            }
            let Expr::MethodCall(mc_ac) = &*ef.base else {
                return None;
            };
            if mc_ac.method != "as_chunks" || !mc_ac.args.is_empty() {
                return None;
            }
            let k = extract_method_turbofish_usize(mc_ac, &ctx.int_consts)?;
            if !(1..=16).contains(&k) {
                return None;
            }
            let vname = expr_ident_name(&mc_ac.receiver)?;
            Some((vname, k))
        };
        if let Some((lhs_v, k1)) = extract_chunks_0(&mc_it.receiver)
            && let Some((rhs_v, k2)) = extract_chunks_0(&mc_zip.args[0])
            && k1 == k2
            && let Some((la, lo, ll, _)) = ctx.slice_f32_views.get(&lhs_v).cloned()
            && let Some((ra, ro, rl, _)) = ctx.slice_f32_views.get(&rhs_v).cloned()
        {
            reject_reserved_ident(&aname, ctx, "chunks zip lhs")?;
            reject_reserved_ident(&bname, ctx, "chunks zip rhs")?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&aname);
            ctx.record_local_rebind(&bname);
            ctx.var_types
                .insert(aname.clone(), ValueType::Array(ElemType::F32, k1));
            ctx.var_types
                .insert(bname.clone(), ValueType::Array(ElemType::F32, k1));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            let a_elems: Vec<String> = (0..k1)
                .map(|j| format!("{la}[{lo} + __zc_{lid} * {k1}u64 + {j}u64]"))
                .collect();
            let b_elems: Vec<String> = (0..k1)
                .map(|j| format!("{ra}[{ro} + __zc_{lid} * {k1}u64 + {j}u64]"))
                .collect();
            return Ok(Some(format!(
                "{pad}let __zn_{lid}: u64 = min_u64({ll} / {k1}u64, {rl} / {k1}u64)\n\
                 {pad}let __zi_{lid}: u64 = 0u64\n\
                 {pad}while __zi_{lid} < __zn_{lid} {{\n\
                 {pad}    let __zc_{lid}: u64 = __zi_{lid}\n\
                 {pad}    __zi_{lid} += 1u64\n\
                 {pad}    let {aname}: [f32; {k1}] = [{}]\n\
                 {pad}    let {bname}: [f32; {k1}] = [{}]\n\
                 {inner}\
                 {pad}}}\n",
                a_elems.join(", "),
                b_elems.join(", "),
            )));
        }
    }

    // Pattern 0-arr-enum-take-skip:
    // `for (t, &val) in arr.iter().enumerate().take(hi).skip(lo)`
    // or `for (t, &val) in arr.iter().enumerate().skip(lo).take(cnt)`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(idx_pat) = &elems[0]
        && let Some(val_name) = match &elems[1] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                _ => None,
            },
            _ => None,
        }
        && let Expr::MethodCall(mc_outer) = &*fl.expr
        && matches!(mc_outer.method.to_string().as_str(), "skip" | "take")
        && mc_outer.args.len() == 1
        && let Expr::MethodCall(mc_mid) = &*mc_outer.receiver
        && matches!(mc_mid.method.to_string().as_str(), "skip" | "take")
        && mc_mid.method != mc_outer.method
        && mc_mid.args.len() == 1
        && let Expr::MethodCall(mc_enum) = &*mc_mid.receiver
        && mc_enum.method == "enumerate"
        && mc_enum.args.is_empty()
        && let Expr::MethodCall(mc_iter) = &*mc_enum.receiver
        && mc_iter.method == "iter"
        && mc_iter.args.is_empty()
        && let Some(ValueType::Array(elem_ty, arr_n)) = infer_expr_type(&mc_iter.receiver, ctx)
        && !ValueType::Elem(elem_ty).contains_heap(&ctx.helpers)
    {
        let idx_name = idx_pat.ident.to_string();
        reject_reserved_ident(&idx_name, ctx, "enumerate take/skip index")?;
        reject_reserved_ident(&val_name, ctx, "enumerate take/skip val")?;
        let arr_s = lower_expr(&mc_iter.receiver, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let (st_s, en_s) = if mc_mid.method == "take" && mc_outer.method == "skip" {
            // `.take(hi).skip(lo)` -> indices `min(lo, hi, N) .. min(hi, N)`
            let hi_s = lower_expr(&mc_mid.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lo_s = lower_expr(&mc_outer.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            (
                format!("min_u64({lo_s}, {arr_n}u64)"),
                format!("min_u64({hi_s}, {arr_n}u64)"),
            )
        } else {
            // `.skip(lo).take(cnt)` -> indices `min(lo, N) .. min(min(lo, N) + cnt, N)`
            let lo_s = lower_expr(&mc_mid.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let cnt_s = lower_expr(&mc_outer.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            (
                format!("min_u64({lo_s}, {arr_n}u64)"),
                format!("min_u64(__ts_{lid} + min_u64({cnt_s}, {arr_n}u64), {arr_n}u64)"),
            )
        };
        let bt = elem_ty.blood_name(&ctx.helpers);
        let snap = ctx.snapshot_scope();
        let saved_wb = ctx.loop_writeback.take();
        ctx.record_local_rebind(&idx_name);
        ctx.record_local_rebind(&val_name);
        ctx.var_types
            .insert(idx_name.clone(), ValueType::Elem(ElemType::U64));
        ctx.var_types
            .insert(val_name.clone(), ValueType::Elem(elem_ty));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_wb;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(Some(format!(
            "{pad}let __ts_{lid}: u64 = {st_s}\n\
             {pad}let __te_{lid}: u64 = {en_s}\n\
             {pad}let __ti_{lid}: u64 = __ts_{lid}\n\
             {pad}while __ti_{lid} < __te_{lid} {{\n\
             {pad}    let {idx_name}: u64 = __ti_{lid}\n\
             {pad}    __ti_{lid} += 1u64\n\
             {pad}    let {val_name}: {bt} = {arr_s}[{idx_name}]\n\
             {inner}\
             {pad}}}\n"
        )));
    }

    Ok(None)
}

#[inline(never)]
fn try_lower_prefix_for_loop(
    fl: &ExprForLoop,
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<Option<String>, LowerError> {
    let pad = "    ".repeat(indent);

    // Pattern 0-midi-drain: `for (dst, &ev) in out.iter_mut().zip(&self.queue[..n]) { *dst = (port, ev); }`
    // inside `drain_midi_output`.
    if let Some((mparam, words_var, cap_var)) = ctx.midi_out_param.clone()
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(dst_pat) = &elems[0]
        && let Some(ev_name) = match &elems[1] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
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
        && expr_ident_name(&mc_im.receiver).as_deref() == Some(mparam.as_str())
    {
        let src_inner = match &mc_zip.args[0] {
            Expr::Reference(r) => &*r.expr,
            other => other,
        };
        if let Some((arr_base, ElemType::EventKind, arr_n, end_opt)) =
            extract_array_or_prefix_slice(src_inner, ctx)
            && fl.body.stmts.len() == 1
            && let syn::Stmt::Expr(Expr::Assign(syn::ExprAssign { left, right, .. }), _) =
                &fl.body.stmts[0]
            && let Expr::Unary(ExprUnary {
                op: UnOp::Deref(_),
                expr: d_inner,
                ..
            }) = &**left
            && expr_ident_name(d_inner).as_deref() == Some(dst_pat.ident.to_string().as_str())
            && let Expr::Tuple(syn::ExprTuple {
                elems: tup_elems, ..
            }) = &**right
            && tup_elems.len() == 2
            && expr_ident_name(&tup_elems[1]).as_deref() == Some(ev_name.as_str())
        {
            let arr_s = lower_expr(arr_base, ctx, None)?;
            let src_len = match end_opt {
                Some(ee) => {
                    let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    format!("min_u64({es}, {arr_n}u64)")
                }
                None => format!("{arr_n}u64"),
            };
            let port_ty = infer_expr_type(&tup_elems[0], ctx);
            let is_unsuffixed_int = matches!(
                &tup_elems[0],
                Expr::Lit(ExprLit {
                    lit: Lit::Int(li),
                    ..
                }) if li.suffix().is_empty()
            );
            let port_raw = lower_expr(&tup_elems[0], ctx, Some(ValueType::Elem(ElemType::U32)))?;
            let port_s = if is_unsuffixed_int || port_ty == Some(ValueType::Elem(ElemType::U32)) {
                port_raw
            } else {
                format!("({port_raw}).to_u32()")
            };
            let lid = ctx.alloc_loop_id();
            return Ok(Some(format!(
                "{pad}let __mn_{lid}: u64 = min_u64({cap_var}, {src_len})\n\
                 {pad}let __mi_{lid}: u64 = 0u64\n\
                 {pad}while __mi_{lid} < __mn_{lid} {{\n\
                 {pad}    event_write_words({words_var}, __mi_{lid}, {port_s}, {arr_s}[__mi_{lid}])\n\
                 {pad}    __mi_{lid} += 1u64\n\
                 {pad}}}\n"
            )));
        }
    }

    // Pattern 0-static-slice:
    // `for &x in s.iter()[.take(N)]`,
    // `for (i, &x) in s.iter().enumerate()[.take(N)]`,
    // `for (i, &x) in s.iter()[.take(N)].enumerate()`
    // on `ValueType::StaticSlice(elem, cap)`.
    {
        let mut ss_src: Option<(&Expr, ElemType, Option<&Expr>, bool)> = None;
        if let Expr::MethodCall(mc_top) = &*fl.expr {
            if mc_top.method == "enumerate" && mc_top.args.is_empty() {
                if let Expr::MethodCall(mc_mid) = &*mc_top.receiver {
                    if mc_mid.method == "take"
                        && mc_mid.args.len() == 1
                        && let Expr::MethodCall(mc_it) = &*mc_mid.receiver
                        && mc_it.method == "iter"
                        && mc_it.args.is_empty()
                        && let Some(ValueType::StaticSlice(el, _)) =
                            infer_expr_type(&mc_it.receiver, ctx)
                    {
                        ss_src = Some((&mc_it.receiver, el, Some(&mc_mid.args[0]), true));
                    } else if mc_mid.method == "iter"
                        && mc_mid.args.is_empty()
                        && let Some(ValueType::StaticSlice(el, _)) =
                            infer_expr_type(&mc_mid.receiver, ctx)
                    {
                        ss_src = Some((&mc_mid.receiver, el, None, true));
                    }
                }
            } else if mc_top.method == "take" && mc_top.args.len() == 1 {
                if let Expr::MethodCall(mc_mid) = &*mc_top.receiver {
                    if mc_mid.method == "enumerate"
                        && mc_mid.args.is_empty()
                        && let Expr::MethodCall(mc_it) = &*mc_mid.receiver
                        && mc_it.method == "iter"
                        && mc_it.args.is_empty()
                        && let Some(ValueType::StaticSlice(el, _)) =
                            infer_expr_type(&mc_it.receiver, ctx)
                    {
                        ss_src = Some((&mc_it.receiver, el, Some(&mc_top.args[0]), true));
                    } else if mc_mid.method == "iter"
                        && mc_mid.args.is_empty()
                        && let Some(ValueType::StaticSlice(el, _)) =
                            infer_expr_type(&mc_mid.receiver, ctx)
                    {
                        ss_src = Some((&mc_mid.receiver, el, Some(&mc_top.args[0]), false));
                    }
                }
            } else if mc_top.method == "iter"
                && mc_top.args.is_empty()
                && let Some(ValueType::StaticSlice(el, _)) = infer_expr_type(&mc_top.receiver, ctx)
            {
                ss_src = Some((&mc_top.receiver, el, None, false));
            }
        }
        if let Some((base_expr, el, take_opt, has_enum)) = ss_src {
            let unwrap_el_pat = |p: &Pat| -> Option<Option<String>> {
                let inner = match p {
                    Pat::Reference(PatReference { pat, .. }) => &**pat,
                    other => other,
                };
                match inner {
                    Pat::Ident(pi) => Some(Some(pi.ident.to_string())),
                    Pat::Wild(_) => Some(None),
                    _ => None,
                }
            };
            let parsed_pat = if has_enum {
                if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
                    && elems.len() == 2
                    && let Some(el_opt) = unwrap_el_pat(&elems[1])
                {
                    let idx_opt = match &elems[0] {
                        Pat::Ident(pi) => Some(Some(pi.ident.to_string())),
                        Pat::Wild(_) => Some(None),
                        _ => None,
                    };
                    idx_opt.map(|io| (io, el_opt))
                } else {
                    None
                }
            } else {
                unwrap_el_pat(&fl.pat).map(|eo| (None, eo))
            };
            if let Some((idx_opt, el_opt)) = parsed_pat {
                for nm in [&idx_opt, &el_opt].into_iter().flatten() {
                    reject_reserved_ident(nm, ctx, "static slice loop var")?;
                }
                let base_s = lower_expr(base_expr, ctx, None)?;
                let lid = ctx.alloc_loop_id();
                let sl_tmp = format!("__ssv_{lid}");
                let lim_s = if let Some(te) = take_opt {
                    let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    format!("min_u64({sl_tmp}.1, {ts})")
                } else {
                    format!("{sl_tmp}.1")
                };
                let snap = ctx.snapshot_scope();
                let saved_wb = ctx.loop_writeback.take();
                if let Some(ref idn) = idx_opt {
                    ctx.record_local_rebind(idn);
                    ctx.var_types
                        .insert(idn.clone(), ValueType::Elem(ElemType::U64));
                }
                if let Some(ref en) = el_opt {
                    ctx.record_local_rebind(en);
                    ctx.var_types.insert(en.clone(), ValueType::Elem(el));
                }
                let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.loop_writeback = saved_wb;
                ctx.restore_scope(snap);
                let inner = inner_res?;
                let mut binds = String::new();
                if let Some(ref idn) = idx_opt {
                    writeln!(binds, "{pad}    let {idn}: u64 = __ssc_{lid}").unwrap();
                }
                if let Some(ref en) = el_opt {
                    writeln!(
                        binds,
                        "{pad}    let {en}: {} = {sl_tmp}.0[__ssc_{lid}]",
                        el.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
                return Ok(Some(format!(
                    "{pad}let {sl_tmp} = {base_s}\n\
                     {pad}let __ssn_{lid}: u64 = {lim_s}\n\
                     {pad}let __ssi_{lid}: u64 = 0u64\n\
                     {pad}while __ssi_{lid} < __ssn_{lid} {{\n\
                     {pad}    let __ssc_{lid}: u64 = __ssi_{lid}\n\
                     {pad}    __ssi_{lid} += 1u64\n\
                     {binds}\
                     {inner}\
                     {pad}}}\n"
                )));
            }
        }
    }

    // Pattern 0-arr-zip-slice-param:
    // `for (dst, &v) in arr.iter_mut().zip(args)[.take(N)]` where `arr: [f32; M]` and `args: &[f32]` param
    {
        let (zip_expr, take_opt) = match &*fl.expr {
            Expr::MethodCall(mc_t) if mc_t.method == "take" && mc_t.args.len() == 1 => {
                (&*mc_t.receiver, Some(&mc_t.args[0]))
            }
            other => (other, None),
        };
        if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
            && elems.len() == 2
            && let Pat::Ident(dst_pat) = &elems[0]
            && let Some(val_name) = match &elems[1] {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => Some(pi.ident.to_string()),
                    _ => None,
                },
                _ => None,
            }
            && let Expr::MethodCall(mc_zip) = zip_expr
            && mc_zip.method == "zip"
            && mc_zip.args.len() == 1
            && let Expr::MethodCall(mc_im) = &*mc_zip.receiver
            && mc_im.method == "iter_mut"
            && mc_im.args.is_empty()
            && let Some(ValueType::Array(ElemType::F32, arr_n)) =
                infer_expr_type(&mc_im.receiver, ctx)
            && let Some(sname) = expr_ident_name(&mc_zip.args[0])
            && let Some(len_var) = ctx.slice_f32_params.get(&sname).cloned()
        {
            let dst_name = dst_pat.ident.to_string();
            reject_reserved_ident(&dst_name, ctx, "arr zip slice dst")?;
            reject_reserved_ident(&val_name, ctx, "arr zip slice val")?;
            let arr_s = lower_expr(&mc_im.receiver, ctx, None)?;
            let mut lim_s = format!("min_u64({arr_n}u64, {len_var})");
            if let Some(te) = take_opt {
                let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                lim_s = format!("min_u64({lim_s}, {ts})");
            }
            let lid = ctx.alloc_loop_id();
            let idx_v = format!("__azc_{lid}");
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&dst_name);
            ctx.record_local_rebind(&val_name);
            ctx.deref_row_bindings.insert(
                dst_name.clone(),
                (arr_s.clone(), idx_v.clone(), ElemType::F32),
            );
            ctx.mut_ref_aliases.insert(
                dst_name.clone(),
                (ValueType::Elem(ElemType::F32), format!("{arr_s}[{idx_v}]")),
            );
            ctx.var_types
                .insert(dst_name.clone(), ValueType::Elem(ElemType::F32));
            ctx.var_types
                .insert(val_name.clone(), ValueType::Elem(ElemType::F32));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            return Ok(Some(format!(
                "{pad}let __azn_{lid}: u64 = {lim_s}\n\
                 {pad}let __azi_{lid}: u64 = 0u64\n\
                 {pad}while __azi_{lid} < __azn_{lid} {{\n\
                 {pad}    let {idx_v}: u64 = __azi_{lid}\n\
                 {pad}    __azi_{lid} += 1u64\n\
                 {pad}    let {val_name}: f32 = {sname}.read_at({idx_v})\n\
                 {inner}\
                 {pad}}}\n"
            )));
        }
    }

    // Pattern 0-arr-subrange:
    // Fixed-array subrange loops:
    // - `for &x in &arr[st..en]`
    // - `for &x in arr[st..en].iter()` / `for (k, &x) in arr[st..en].iter().enumerate()`
    // - `for x in arr[st..en].iter_mut()` / `for (k, x) in arr[st..en].iter_mut().enumerate()`
    {
        let mut is_mut = false;
        let mut has_enum = false;
        let mut range_target: Option<&Expr> = None;
        if let Expr::Reference(er) = &*fl.expr
            && er.mutability.is_none()
            && matches!(&*er.expr, Expr::Index(_))
        {
            range_target = Some(&*er.expr);
        } else if let Expr::MethodCall(mc_top) = &*fl.expr {
            if mc_top.method == "enumerate" && mc_top.args.is_empty() {
                if let Expr::MethodCall(mc_it) = &*mc_top.receiver
                    && mc_it.args.is_empty()
                    && matches!(mc_it.method.to_string().as_str(), "iter" | "iter_mut")
                    && matches!(&*mc_it.receiver, Expr::Index(_))
                {
                    has_enum = true;
                    is_mut = mc_it.method == "iter_mut";
                    range_target = Some(&*mc_it.receiver);
                }
            } else if mc_top.args.is_empty()
                && matches!(mc_top.method.to_string().as_str(), "iter" | "iter_mut")
                && matches!(&*mc_top.receiver, Expr::Index(_))
            {
                is_mut = mc_top.method == "iter_mut";
                range_target = Some(&*mc_top.receiver);
            }
        }
        if let Some(Expr::Index(ExprIndex {
            expr: arr_base,
            index: rng_expr,
            ..
        })) = range_target
            && let Expr::Range(ExprRange {
                start: st_opt,
                limits: RangeLimits::HalfOpen(_),
                end: en_opt,
                ..
            }) = &**rng_expr
            && let Some(ValueType::Array(el_ty, arr_n)) = infer_expr_type(arr_base, ctx)
            && !ValueType::Elem(el_ty).contains_heap(&ctx.helpers)
        {
            let unwrap_el = |p: &Pat| -> Option<Option<String>> {
                let inner = match p {
                    Pat::Reference(PatReference { pat, .. }) => &**pat,
                    other => other,
                };
                match inner {
                    Pat::Ident(pi) => Some(Some(pi.ident.to_string())),
                    Pat::Wild(_) => Some(None),
                    _ => None,
                }
            };
            let parsed_pat = if has_enum {
                if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
                    && elems.len() == 2
                    && let Some(el_opt) = unwrap_el(&elems[1])
                {
                    let idx_opt = match &elems[0] {
                        Pat::Ident(pi) => Some(Some(pi.ident.to_string())),
                        Pat::Wild(_) => Some(None),
                        _ => None,
                    };
                    idx_opt.map(|io| (io, el_opt))
                } else {
                    None
                }
            } else {
                unwrap_el(&fl.pat).map(|eo| (None, eo))
            };
            if let Some((idx_opt, el_opt)) = parsed_pat {
                for nm in [&idx_opt, &el_opt].into_iter().flatten() {
                    reject_reserved_ident(nm, ctx, "array subrange loop var")?;
                }
                let arr_s = lower_expr(arr_base, ctx, None)?;
                let st_s = match st_opt {
                    Some(se) => lower_expr(se, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                    None => "0u64".to_string(),
                };
                let en_s = match en_opt {
                    Some(ee) => lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                    None => format!("{arr_n}u64"),
                };
                let lid = ctx.alloc_loop_id();
                let pos_v = format!("__arp_{lid}");
                let snap = ctx.snapshot_scope();
                let saved_wb = ctx.loop_writeback.take();
                if let Some(ref idn) = idx_opt {
                    ctx.record_local_rebind(idn);
                    ctx.var_types
                        .insert(idn.clone(), ValueType::Elem(ElemType::U64));
                }
                if let Some(ref en) = el_opt {
                    ctx.record_local_rebind(en);
                    if is_mut {
                        ctx.deref_row_bindings
                            .insert(en.clone(), (arr_s.clone(), pos_v.clone(), el_ty));
                        ctx.mut_ref_aliases.insert(
                            en.clone(),
                            (ValueType::Elem(el_ty), format!("{arr_s}[{pos_v}]")),
                        );
                    }
                    ctx.var_types.insert(en.clone(), ValueType::Elem(el_ty));
                }
                let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.loop_writeback = saved_wb;
                ctx.restore_scope(snap);
                let inner = inner_res?;
                let mut binds = String::new();
                if let Some(ref idn) = idx_opt {
                    writeln!(binds, "{pad}    let {idn}: u64 = __arc_{lid}").unwrap();
                }
                if !is_mut && let Some(ref en) = el_opt {
                    writeln!(
                        binds,
                        "{pad}    let {en}: {} = {arr_s}[{pos_v}]",
                        el_ty.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
                return Ok(Some(format!(
                    "{pad}let __ars_{lid}: u64 = min_u64({st_s}, {arr_n}u64)\n\
                     {pad}let __are_{lid}: u64 = min_u64({en_s}, {arr_n}u64)\n\
                     {pad}let __arn_{lid}: u64 = sat_sub_u64(__are_{lid}, __ars_{lid})\n\
                     {pad}let __ari_{lid}: u64 = 0u64\n\
                     {pad}while __ari_{lid} < __arn_{lid} {{\n\
                     {pad}    let __arc_{lid}: u64 = __ari_{lid}\n\
                     {pad}    let {pos_v}: u64 = __ars_{lid} + __arc_{lid}\n\
                     {pad}    __ari_{lid} += 1u64\n\
                     {binds}\
                     {inner}\
                     {pad}}}\n"
                )));
            }
        }
    }

    // Pattern 0-tuple: `for &(a, b, ...) in pts.iter()[.take(N)]` and
    // `for (i, &(a, b, ...)) in pts.iter()[.take(N)].enumerate()` on `static_tuple_slices` (arity 2..=4)
    {
        let mut t3_src: Option<(String, Option<&Expr>, bool)> = None;
        if let Expr::MethodCall(mc_top) = &*fl.expr {
            if mc_top.method == "enumerate" && mc_top.args.is_empty() {
                if let Expr::MethodCall(mc_mid) = &*mc_top.receiver {
                    if mc_mid.method == "take"
                        && mc_mid.args.len() == 1
                        && let Expr::MethodCall(mc_it) = &*mc_mid.receiver
                        && mc_it.method == "iter"
                        && mc_it.args.is_empty()
                        && let Some(sname) = expr_ident_name(&mc_it.receiver)
                        && ctx.static_tuple_slices.contains_key(&sname)
                    {
                        t3_src = Some((sname, Some(&mc_mid.args[0]), true));
                    } else if mc_mid.method == "iter"
                        && mc_mid.args.is_empty()
                        && let Some(sname) = expr_ident_name(&mc_mid.receiver)
                        && ctx.static_tuple_slices.contains_key(&sname)
                    {
                        t3_src = Some((sname, None, true));
                    }
                }
            } else if mc_top.method == "take"
                && mc_top.args.len() == 1
                && let Expr::MethodCall(mc_it) = &*mc_top.receiver
                && mc_it.method == "iter"
                && mc_it.args.is_empty()
                && let Some(sname) = expr_ident_name(&mc_it.receiver)
                && ctx.static_tuple_slices.contains_key(&sname)
            {
                t3_src = Some((sname, Some(&mc_top.args[0]), false));
            } else if mc_top.method == "iter"
                && mc_top.args.is_empty()
                && let Some(sname) = expr_ident_name(&mc_top.receiver)
                && ctx.static_tuple_slices.contains_key(&sname)
            {
                t3_src = Some((sname, None, false));
            }
        }
        if let Some((sname, take_opt, has_enum)) = t3_src {
            let (arr_v, len_v, elem_tys, _) = ctx.static_tuple_slices[&sname].clone();
            let arity = elem_tys.len();
            let unwrap_tuple = |p: &Pat| -> Option<Vec<Option<String>>> {
                let inner = match p {
                    Pat::Reference(PatReference { pat, .. }) => &**pat,
                    other => other,
                };
                let Pat::Tuple(PatTuple { elems, .. }) = inner else {
                    return None;
                };
                if elems.len() != arity {
                    return None;
                }
                let mut out = Vec::with_capacity(arity);
                for ep in elems {
                    match ep {
                        Pat::Ident(pi) => out.push(Some(pi.ident.to_string())),
                        Pat::Wild(_) => out.push(None),
                        _ => return None,
                    }
                }
                Some(out)
            };
            let parsed_pat = if has_enum {
                if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
                    && elems.len() == 2
                    && let Pat::Ident(id_p) = &elems[0]
                    && let Some(binds) = unwrap_tuple(&elems[1])
                {
                    Some((Some(id_p.ident.to_string()), binds))
                } else {
                    None
                }
            } else {
                unwrap_tuple(&fl.pat).map(|binds| (None, binds))
            };
            if let Some((id_opt, elem_names)) = parsed_pat {
                if let Some(ref idn) = id_opt {
                    reject_reserved_ident(idn, ctx, "tuple slice loop index")?;
                }
                for nm in elem_names.iter().flatten() {
                    reject_reserved_ident(nm, ctx, "tuple slice loop var")?;
                }
                let lim_s = if let Some(te) = take_opt {
                    let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    format!("min_u64({len_v}, {ts})")
                } else {
                    len_v.clone()
                };
                let lid = ctx.alloc_loop_id();
                let snap = ctx.snapshot_scope();
                let saved_wb = ctx.loop_writeback.take();
                if let Some(ref idn) = id_opt {
                    ctx.record_local_rebind(idn);
                    ctx.var_types
                        .insert(idn.clone(), ValueType::Elem(ElemType::U64));
                }
                for (opt_n, &ty) in elem_names.iter().zip(&elem_tys) {
                    if let Some(nm) = opt_n {
                        ctx.record_local_rebind(nm);
                        ctx.var_types.insert(nm.clone(), ValueType::Elem(ty));
                    }
                }
                let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.loop_writeback = saved_wb;
                ctx.restore_scope(snap);
                let inner = inner_res?;
                let mut binds = String::new();
                if let Some(ref idn) = id_opt {
                    writeln!(binds, "{pad}    let {idn}: u64 = __t3c_{lid}").unwrap();
                }
                writeln!(binds, "{pad}    let __t3e_{lid} = {arr_v}[__t3c_{lid}]").unwrap();
                for (fidx, (opt_n, &ty)) in elem_names.iter().zip(&elem_tys).enumerate() {
                    if let Some(nm) = opt_n {
                        writeln!(
                            binds,
                            "{pad}    let {nm}: {} = __t3e_{lid}.{fidx}",
                            ty.blood_name(&ctx.helpers)
                        )
                        .unwrap();
                    }
                }
                return Ok(Some(format!(
                    "{pad}let __t3n_{lid}: u64 = {lim_s}\n\
                     {pad}let __t3i_{lid}: u64 = 0u64\n\
                     {pad}while __t3i_{lid} < __t3n_{lid} {{\n\
                     {pad}    let __t3c_{lid}: u64 = __t3i_{lid}\n\
                     {pad}    __t3i_{lid} += 1u64\n\
                     {binds}\
                     {inner}\
                     {pad}}}\n"
                )));
            }
        }
    }

    // Pattern 0-chunk-slice:
    // `for chunk in args.as_chunks::<K>().0.iter()[.take(N)]`,
    // `for (i, chunk) in args.as_chunks::<K>().0.iter()[.take(N)].enumerate()`,
    // `for (i, chunk) in args.as_chunks::<K>().0.iter().enumerate()[.take(N)]`
    {
        let mut iter_expr: &Expr = &fl.expr;
        let mut take_opt: Option<&Expr> = None;
        let mut has_enum = false;
        if let Expr::MethodCall(mc_top) = iter_expr {
            if mc_top.method == "enumerate" && mc_top.args.is_empty() {
                has_enum = true;
                iter_expr = &mc_top.receiver;
                if let Expr::MethodCall(mc_t) = iter_expr
                    && mc_t.method == "take"
                    && mc_t.args.len() == 1
                {
                    take_opt = Some(&mc_t.args[0]);
                    iter_expr = &mc_t.receiver;
                }
            } else if mc_top.method == "take" && mc_top.args.len() == 1 {
                take_opt = Some(&mc_top.args[0]);
                iter_expr = &mc_top.receiver;
                if let Expr::MethodCall(mc_e) = iter_expr
                    && mc_e.method == "enumerate"
                    && mc_e.args.is_empty()
                {
                    has_enum = true;
                    iter_expr = &mc_e.receiver;
                }
            }
        }
        let parsed_chunk_pat: Option<(Option<String>, String)> = if has_enum {
            if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
                && elems.len() == 2
                && let Pat::Ident(cname) = &elems[1]
            {
                match &elems[0] {
                    Pat::Ident(iname) => {
                        Some((Some(iname.ident.to_string()), cname.ident.to_string()))
                    }
                    Pat::Wild(_) => Some((None, cname.ident.to_string())),
                    _ => None,
                }
            } else {
                None
            }
        } else if let Pat::Ident(PatIdent { ident: cname, .. }) = &*fl.pat {
            Some((None, cname.to_string()))
        } else {
            None
        };
        if let Some((idx_var_opt, chunk_var)) = parsed_chunk_pat
            && let Expr::MethodCall(mc_it) = iter_expr
            && mc_it.method == "iter"
            && mc_it.args.is_empty()
            && let Expr::Field(syn::ExprField {
                base: ac_base,
                member: syn::Member::Unnamed(u0),
                ..
            }) = &*mc_it.receiver
            && u0.index == 0
            && let Expr::MethodCall(mc_ac) = &**ac_base
            && mc_ac.method == "as_chunks"
            && mc_ac.args.is_empty()
            && let Some(k) = extract_method_turbofish_usize(mc_ac, &ctx.int_consts)
            && (1..=16).contains(&k)
            && let Some(sname) = expr_ident_name(&mc_ac.receiver)
            && let Some(len_var) = ctx.slice_f32_params.get(&sname).cloned()
        {
            if let Some(ref iv) = idx_var_opt {
                reject_reserved_ident(iv, ctx, "as_chunks slice loop index")?;
            }
            reject_reserved_ident(&chunk_var, ctx, "as_chunks slice loop var")?;
            let lim_s = if let Some(te) = take_opt {
                let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                format!("min_u64({len_var} / {k}u64, {ts})")
            } else {
                format!("{len_var} / {k}u64")
            };
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            if let Some(ref iv) = idx_var_opt {
                ctx.record_local_rebind(iv);
                ctx.var_types
                    .insert(iv.clone(), ValueType::Elem(ElemType::U64));
            }
            ctx.record_local_rebind(&chunk_var);
            ctx.var_types
                .insert(chunk_var.clone(), ValueType::Array(ElemType::F32, k));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            let elems: Vec<String> = (0..k)
                .map(|j| {
                    if j == 0 {
                        format!("{sname}.read_at(__sco_{lid})")
                    } else {
                        format!("{sname}.read_at(__sco_{lid} + {j}u64)")
                    }
                })
                .collect();
            let idx_bind = if let Some(ref iv) = idx_var_opt {
                format!("{pad}    let {iv}: u64 = __scc_{lid}\n")
            } else {
                String::new()
            };
            return Ok(Some(format!(
                "{pad}let __scn_{lid}: u64 = {lim_s}\n\
                 {pad}let __sci_{lid}: u64 = 0u64\n\
                 {pad}while __sci_{lid} < __scn_{lid} {{\n\
                 {pad}    let __scc_{lid}: u64 = __sci_{lid}\n\
                 {pad}    let __sco_{lid}: u64 = __scc_{lid} * {k}u64\n\
                 {pad}    __sci_{lid} += 1u64\n\
                 {idx_bind}\
                 {pad}    let {chunk_var}: [f32; {k}] = [{}]\n\
                 {inner}\
                 {pad}}}\n",
                elems.join(", ")
            )));
        }
    }

    Ok(None)
}

#[inline(never)]
fn try_lower_for_loop_p1(
    fl: &ExprForLoop,
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<Option<String>, LowerError> {
    let pad = "    ".repeat(indent);
    // Pattern 0-out-enum: `for (i, sample) in out.iter_mut().enumerate()[.take(n)]` on 1-ch planar output buffer
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(id_pat), Pat::Ident(s_pat)) = (&elems[0], &elems[1])
    {
        let (enum_expr, take_opt) = match &*fl.expr {
            Expr::MethodCall(mc_t) if mc_t.method == "take" && mc_t.args.len() == 1 => {
                (&*mc_t.receiver, Some(&mc_t.args[0]))
            }
            other => (other, None),
        };
        if let Expr::MethodCall(mc_enum) = enum_expr
            && mc_enum.method == "enumerate"
            && mc_enum.args.is_empty()
            && let Expr::MethodCall(mc_im) = &*mc_enum.receiver
            && mc_im.method == "iter_mut"
            && mc_im.args.is_empty()
            && let Some(out_ptr) = map_output_buf(&mc_im.receiver, ctx)
        {
            let id_name = id_pat.ident.to_string();
            let s_name = s_pat.ident.to_string();
            reject_reserved_ident(&id_name, ctx, "output enumerate index")?;
            reject_reserved_ident(&s_name, ctx, "output enumerate sample")?;
            let lim_s = if let Some(te) = take_opt {
                let ts = lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                format!("min_u64(frames, {ts})")
            } else {
                "frames".to_string()
            };
            let lid = ctx.alloc_loop_id();
            let cur_v = format!("__oec_{lid}");
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&id_name);
            ctx.record_local_rebind(&s_name);
            ctx.var_types
                .insert(id_name.clone(), ValueType::Elem(ElemType::U64));
            ctx.var_types
                .insert(s_name.clone(), ValueType::Elem(ElemType::F32));
            ctx.deref_out_bindings
                .insert(s_name, (out_ptr, cur_v.clone()));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            return Ok(Some(format!(
                "{pad}let __oen_{lid}: u64 = {lim_s}\n\
                 {pad}let __oei_{lid}: u64 = 0u64\n\
                 {pad}while __oei_{lid} < __oen_{lid} {{\n\
                 {pad}    let {cur_v}: u64 = __oei_{lid}\n\
                 {pad}    __oei_{lid} += 1u64\n\
                 {pad}    let {id_name}: u64 = {cur_v}\n\
                 {inner}\
                 {pad}}}\n"
            )));
        }
    }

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
        if block_contains_loop_ctrl(&fl.body, true, true) {
            return Err(LowerError::UnsupportedConstruct(
                "`break`/`continue` inside unrolled bundled input port loop is unsupported".into(),
            ));
        }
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
        return Ok(Some(s));
    }

    // Pattern 0e: `for ((a, b), c) in arr_a.iter_mut().zip(&mut arr_b).zip(stereo_in) { ... }`
    // Unrolled over `ch in 0..2` using in-place `mut_ref_aliases` for `a`/`b` (safe for heap-owning `Ring`/`BlockAllpass`)
    // and `input_buf_bindings` for `c`.
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple {
            elems: outer_elems, ..
        }) = &*fl.pat
        && outer_elems.len() == 2
        && let Pat::Tuple(PatTuple {
            elems: inner_elems, ..
        }) = &outer_elems[0]
        && inner_elems.len() == 2
        && let (Pat::Ident(pa), Pat::Ident(pb), Pat::Ident(pc)) =
            (&inner_elems[0], &inner_elems[1], &outer_elems[1])
        && let Expr::MethodCall(mc_zip2) = &*fl.expr
        && mc_zip2.method == "zip"
        && mc_zip2.args.len() == 1
        && let Expr::MethodCall(mc_zip1) = &*mc_zip2.receiver
        && mc_zip1.method == "zip"
        && mc_zip1.args.len() == 1
        && let Expr::MethodCall(mc_ima) = &*mc_zip1.receiver
        && mc_ima.method == "iter_mut"
        && mc_ima.args.is_empty()
        && let Some(c_port) = expr_ident_name(&mc_zip2.args[0])
        && !ctx.shadowed_planar_args.contains(&c_port)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&c_port).cloned()
        && slot.chan_count == 2
    {
        let arr_item_ty_2 = |vt: ValueType| -> Option<ValueType> {
            match vt {
                ValueType::Array(e, 2) => Some(ValueType::Elem(e)),
                ValueType::Array2D(e, m, 2) => Some(ValueType::Array(e, m)),
                _ => None,
            }
        };
        let b_inner = match &mc_zip1.args[0] {
            Expr::Reference(r) => &*r.expr,
            Expr::MethodCall(mc) if mc.method == "iter_mut" && mc.args.is_empty() => &*mc.receiver,
            other => other,
        };
        if let Some(ta) = infer_expr_type(&mc_ima.receiver, ctx).and_then(arr_item_ty_2)
            && let Some(tb) = infer_expr_type(b_inner, ctx).and_then(arr_item_ty_2)
        {
            if block_contains_loop_ctrl(&fl.body, true, true) {
                return Err(LowerError::UnsupportedConstruct(
                    "`break`/`continue` inside unrolled stereo triple-zip loop is not supported"
                        .into(),
                ));
            }
            let aname = pa.ident.to_string();
            let bname = pb.ident.to_string();
            let cname = pc.ident.to_string();
            reject_reserved_ident(&aname, ctx, "triple-zip a")?;
            reject_reserved_ident(&bname, ctx, "triple-zip b")?;
            reject_reserved_ident(&cname, ctx, "triple-zip c")?;
            let a_s = lower_expr(&mc_ima.receiver, ctx, None)?;
            let b_s = lower_expr(b_inner, ctx, None)?;
            let mut out = String::new();
            for (ch, ptr) in slot.blood_ptrs.iter().enumerate().take(2) {
                let snap = ctx.snapshot_scope();
                let saved_wb = ctx.loop_writeback.take();
                ctx.record_local_rebind(&aname);
                ctx.record_local_rebind(&bname);
                ctx.record_local_rebind(&cname);
                ctx.var_types.insert(aname.clone(), ta);
                ctx.mut_ref_aliases
                    .insert(aname.clone(), (ta, format!("{a_s}[{ch}u64]")));
                ctx.var_types.insert(bname.clone(), tb);
                ctx.mut_ref_aliases
                    .insert(bname.clone(), (tb, format!("{b_s}[{ch}u64]")));
                ctx.var_types.remove(&cname);
                ctx.input_buf_bindings.insert(cname.clone(), ptr.clone());
                let body_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.loop_writeback = saved_wb;
                ctx.restore_scope(snap);
                let body = body_res?;
                writeln!(out, "{pad}{{\n{body}{pad}}}").unwrap();
            }
            return Ok(Some(out));
        }
    }

    // Pattern 0b-chunk4/8: `for (o, x) in o_chunks.iter_mut().zip(i_chunks.iter())`
    // and immutable `for (x, y) in a_chunks.iter().zip(b_chunks.iter())`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(op), Pat::Ident(xp)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_om) = &*mc_zip.receiver
        && matches!(mc_om.method.to_string().as_str(), "iter_mut" | "iter")
        && let Some(oname_c) = expr_ident_name(&mc_om.receiver)
        && let Some(out_src) = ctx.chunk4_bufs.get(&oname_c).cloned()
        && out_src.is_mut == (mc_om.method == "iter_mut")
        && let Some(xname_c) = match &mc_zip.args[0] {
            Expr::MethodCall(mc_i) if mc_i.method == "iter" => expr_ident_name(&mc_i.receiver),
            other => expr_ident_name(other),
        }
        && let Some(in_src) = ctx.chunk4_bufs.get(&xname_c).cloned()
        && !in_src.is_mut
        && out_src.chunk_size == in_src.chunk_size
    {
        let oname = op.ident.to_string();
        let xname = xp.ident.to_string();
        reject_reserved_ident(&oname, ctx, "chunk4 out var")?;
        reject_reserved_ident(&xname, ctx, "chunk4 in var")?;
        let chunk_sz = out_src.chunk_size;
        let lid = ctx.alloc_loop_id();
        let idx_v = format!("__c4_{lid}");
        let cur_o = format!("__c4o_{lid}");
        let cur_i = format!("__c4i_{lid}");
        let lim_v = format!("__c4lim_{lid}");
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&oname);
        ctx.record_local_rebind(&xname);
        ctx.chunk4_cursor.insert(
            oname,
            Chunk4Cursor {
                is_mut: out_src.is_mut,
                is_row: out_src.is_row,
                target: out_src.target.clone(),
                off: cur_o.clone(),
                chunk_size: chunk_sz,
            },
        );
        ctx.chunk4_cursor.insert(
            xname,
            Chunk4Cursor {
                is_mut: false,
                is_row: in_src.is_row,
                target: in_src.target.clone(),
                off: cur_i.clone(),
                chunk_size: chunk_sz,
            },
        );
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(Some(format!(
            "{pad}let {lim_v}: u64 = min_u64({}, {})\n\
             {pad}let {idx_v}: u64 = 0u64\n\
             {pad}while {idx_v} + {chunk_sz}u64 <= {lim_v} {{\n\
             {pad}    let {cur_o}: u64 = {} + {idx_v}\n\
             {pad}    let {cur_i}: u64 = {} + {idx_v}\n\
             {pad}    {idx_v} += {chunk_sz}u64\n\
             {inner}\
             {pad}}}\n",
            out_src.len, in_src.len, out_src.base_off, in_src.base_off
        )));
    }

    // Pattern 0b-rem4/8: `for (sample, &x) in o_rem.iter_mut().zip(i_rem.iter())`
    // and immutable `for (&x, &y) in a_rem.iter().zip(b_rem.iter())`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Some(sp) = match &elems[0] {
            Pat::Ident(pi) => Some(pi),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(pi),
                _ => None,
            },
            _ => None,
        }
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
        && matches!(mc_om.method.to_string().as_str(), "iter_mut" | "iter")
        && let Some(oname_r) = expr_ident_name(&mc_om.receiver)
        && let Some(out_src) = ctx.rem4_bufs.get(&oname_r).cloned()
        && out_src.is_mut == (mc_om.method == "iter_mut")
        && let Some(xname_r) = match &mc_zip.args[0] {
            Expr::MethodCall(mc_i) if mc_i.method == "iter" => expr_ident_name(&mc_i.receiver),
            other => expr_ident_name(other),
        }
        && let Some(in_src) = ctx.rem4_bufs.get(&xname_r).cloned()
        && !in_src.is_mut
        && out_src.chunk_size == in_src.chunk_size
    {
        let sname = sp.ident.to_string();
        let xname = xp.ident.to_string();
        reject_reserved_ident(&sname, ctx, "rem4 out var")?;
        reject_reserved_ident(&xname, ctx, "rem4 in var")?;
        let chunk_sz = out_src.chunk_size;
        let lid = ctx.alloc_loop_id();
        let idx_v = format!("__r4_{lid}");
        let oc_v = format!("__r4o_{lid}");
        let ic_v = format!("__r4i_{lid}");
        let os_v = format!("__r4os_{lid}");
        let is_v = format!("__r4is_{lid}");
        let rn_v = format!("__r4n_{lid}");
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&sname);
        ctx.record_local_rebind(&xname);
        ctx.var_types
            .insert(sname.clone(), ValueType::Elem(ElemType::F32));
        ctx.var_types
            .insert(xname.clone(), ValueType::Elem(ElemType::F32));
        if out_src.is_mut {
            if out_src.is_row {
                ctx.mut_ref_aliases.insert(
                    sname.clone(),
                    (
                        ValueType::Elem(ElemType::F32),
                        format!("{}[{oc_v}]", out_src.target),
                    ),
                );
            } else {
                ctx.deref_out_bindings
                    .insert(sname.clone(), (out_src.target.clone(), oc_v.clone()));
            }
        }
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        let out_let = if out_src.is_mut {
            String::new()
        } else if out_src.is_row {
            format!("{pad}    let {sname}: f32 = {}[{oc_v}]\n", out_src.target)
        } else {
            format!(
                "{pad}    let {sname}: f32 = {}.read_at({oc_v})\n",
                out_src.target
            )
        };
        let in_read = if in_src.is_row {
            format!("{}[{ic_v}]", in_src.target)
        } else {
            format!("{}.read_at({ic_v})", in_src.target)
        };
        return Ok(Some(format!(
            "{pad}let {os_v}: u64 = ({} / {chunk_sz}u64) * {chunk_sz}u64\n\
             {pad}let {is_v}: u64 = ({} / {chunk_sz}u64) * {chunk_sz}u64\n\
             {pad}let {rn_v}: u64 = min_u64(sat_sub_u64({}, {os_v}), sat_sub_u64({}, {is_v}))\n\
             {pad}let {idx_v}: u64 = 0u64\n\
             {pad}while {idx_v} < {rn_v} {{\n\
             {pad}    let {oc_v}: u64 = {} + {os_v} + {idx_v}\n\
             {pad}    let {ic_v}: u64 = {} + {is_v} + {idx_v}\n\
             {pad}    {idx_v} += 1u64\n\
             {out_let}\
             {pad}    let {xname}: f32 = {in_read}\n\
             {inner}\
             {pad}}}\n",
            out_src.len, in_src.len, out_src.len, in_src.len, out_src.base_off, in_src.base_off
        )));
    }

    // Pattern 0c: `for (side, wet) in send.iter_mut().zip(&wet) { ... }` (active optional stereo output port zipped with `[Row; 2]`)
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(sp), Pat::Ident(wp)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_om) = &*mc_zip.receiver
        && mc_om.method == "iter_mut"
        && mc_om.args.is_empty()
        && let Some(oname) = expr_ident_name(&mc_om.receiver)
        && let Some(slot) = ctx.active_opt_output_ports.get(&oname).cloned()
        && slot.chan_count == 2
    {
        let w_inner = match &mc_zip.args[0] {
            Expr::Reference(r) => &*r.expr,
            other => other,
        };
        if let Some(ValueType::Array2D(w_elem, w_m, 2)) = infer_expr_type(w_inner, ctx) {
            if block_contains_loop_ctrl(&fl.body, true, true) {
                return Err(LowerError::UnsupportedConstruct(
                    "`break`/`continue` inside unrolled optional stereo output zip loop is not supported"
                        .into(),
                ));
            }
            let sname = sp.ident.to_string();
            let wname = wp.ident.to_string();
            reject_reserved_ident(&sname, ctx, "zipped output side var")?;
            reject_reserved_ident(&wname, ctx, "zipped wet row var")?;
            let w_s = lower_expr(w_inner, ctx, None)?;
            let w_row_ty = ValueType::Array(w_elem, w_m);
            let w_row_ty_s = w_row_ty.blood_name(&ctx.helpers);
            let mut out = String::new();
            for (ch, ptr) in slot.blood_ptrs.iter().enumerate().take(2) {
                let snap = ctx.snapshot_scope();
                let saved_wb = ctx.loop_writeback.take();
                ctx.record_local_rebind(&sname);
                ctx.record_local_rebind(&wname);
                ctx.var_types.remove(&sname);
                ctx.output_buf_bindings.insert(sname.clone(), ptr.clone());
                ctx.var_types.insert(wname.clone(), w_row_ty);
                let body_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.loop_writeback = saved_wb;
                ctx.restore_scope(snap);
                let body = body_res?;
                writeln!(
                    out,
                    "{pad}{{\n{pad}    let {wname}: {w_row_ty_s} = {w_s}[{ch}u64]\n{body}{pad}}}"
                )
                .unwrap();
            }
            return Ok(Some(out));
        }
    }

    // Pattern 0d: `for (&l, &r) in a[st..en].iter().zip(&b[st..en]) { ... }` (two fixed `[f32; N]` sub-ranges)
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_it) = &*mc_zip.receiver
        && mc_it.method == "iter"
        && mc_it.args.is_empty()
    {
        let pat_ident = |p: &Pat| -> Option<String> {
            match p {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => Some(pi.ident.to_string()),
                    _ => None,
                },
                _ => None,
            }
        };
        fn extract_range_slice<'a>(
            e: &'a Expr,
            ctx: &EmitCtx,
        ) -> Option<(&'a Expr, ElemType, usize, &'a Expr, &'a Expr)> {
            let inner = match e {
                Expr::Reference(r) => &*r.expr,
                Expr::MethodCall(mc) if mc.method == "iter" && mc.args.is_empty() => &*mc.receiver,
                other => other,
            };
            let Expr::Index(ExprIndex {
                expr: base, index, ..
            }) = inner
            else {
                return None;
            };
            let Expr::Range(ExprRange {
                start: Some(st),
                limits: RangeLimits::HalfOpen(_),
                end: Some(en),
                ..
            }) = &**index
            else {
                return None;
            };
            let Some(ValueType::Array(elem, n)) = infer_expr_type(base, ctx) else {
                return None;
            };
            Some((base, elem, n, st, en))
        }
        if let (Some(ln), Some(rn)) = (pat_ident(&elems[0]), pat_ident(&elems[1]))
            && let Some((ab, ae, an, ast, aen)) = extract_range_slice(&mc_it.receiver, ctx)
            && let Some((bb, be, bn, bst, ben)) = extract_range_slice(&mc_zip.args[0], ctx)
        {
            reject_reserved_ident(&ln, ctx, "zipped slice lhs var")?;
            reject_reserved_ident(&rn, ctx, "zipped slice rhs var")?;
            let a_s = lower_expr(ab, ctx, None)?;
            let b_s = lower_expr(bb, ctx, None)?;
            let ast_s = lower_expr(ast, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let aen_s = lower_expr(aen, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let bst_s = lower_expr(bst, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let ben_s = lower_expr(ben, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&ln);
            ctx.record_local_rebind(&rn);
            ctx.var_types.insert(ln.clone(), ValueType::Elem(ae));
            ctx.var_types.insert(rn.clone(), ValueType::Elem(be));
            let body_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let body = body_res?;
            let ae_s = ae.blood_name(&ctx.helpers);
            let be_s = be.blood_name(&ctx.helpers);
            return Ok(Some(format!(
                "{pad}let __zas_{lid}: u64 = min_u64({ast_s}, {an}u64)\n\
                 {pad}let __zae_{lid}: u64 = min_u64({aen_s}, {an}u64)\n\
                 {pad}let __zbs_{lid}: u64 = min_u64({bst_s}, {bn}u64)\n\
                 {pad}let __zbe_{lid}: u64 = min_u64({ben_s}, {bn}u64)\n\
                 {pad}let __zn_{lid}: u64 = min_u64(sat_sub_u64(__zae_{lid}, __zas_{lid}), sat_sub_u64(__zbe_{lid}, __zbs_{lid}))\n\
                 {pad}let __zi_{lid}: u64 = 0u64\n\
                 {pad}while __zi_{lid} < __zn_{lid} {{\n\
                 {pad}    let __zc_{lid}: u64 = __zi_{lid}\n\
                 {pad}    __zi_{lid} += 1u64\n\
                 {pad}    let {ln}: {ae_s} = {a_s}[__zas_{lid} + __zc_{lid}]\n\
                 {pad}    let {rn}: {be_s} = {b_s}[__zbs_{lid} + __zc_{lid}]\n\
                 {body}\
                 {pad}}}\n"
            )));
        }
    }

    // Pattern 0b-ring-zip: `for (ring, channel) in self.rings.iter_mut().zip(input)`
    // over a 2-element Ring array and a stereo planar input parameter.
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(rp), Pat::Ident(cp)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_rm) = &*mc_zip.receiver
        && mc_rm.method == "iter_mut"
        && mc_rm.args.is_empty()
        && let Some(ValueType::Array(ElemType::Ring, 2)) = infer_expr_type(&mc_rm.receiver, ctx)
        && let in_arg = match &mc_zip.args[0] {
            Expr::MethodCall(mc_it)
                if matches!(mc_it.method.to_string().as_str(), "into_iter" | "iter")
                    && mc_it.args.is_empty() =>
            {
                &*mc_it.receiver
            }
            other => other,
        }
        && let Some(in_param) = expr_ident_name(in_arg)
        && !ctx.shadowed_planar_args.contains(&in_param)
        && let Some(in_slot) = ctx.port_plan.find_input_by_param(&in_param).cloned()
        && in_slot.chan_count == 2
    {
        if block_contains_loop_ctrl(&fl.body, true, true) {
            return Err(LowerError::UnsupportedConstruct(
                "break/continue inside unrolled stereo ring zip loop is unsupported".into(),
            ));
        }
        let rname = rp.ident.to_string();
        let cname = cp.ident.to_string();
        reject_reserved_ident(&rname, ctx, "ring zip var")?;
        reject_reserved_ident(&cname, ctx, "ring zip channel var")?;
        let rings_expr = lower_expr(&mc_rm.receiver, ctx, None)?;
        let mut out = String::new();
        for (ch, ptr) in in_slot.blood_ptrs.iter().enumerate().take(2) {
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.take();
            ctx.record_local_rebind(&rname);
            ctx.record_local_rebind(&cname);
            ctx.var_types
                .insert(rname.clone(), ValueType::Elem(ElemType::Ring));
            ctx.mut_ref_aliases.insert(
                rname.clone(),
                (
                    ValueType::Elem(ElemType::Ring),
                    format!("{rings_expr}[{ch}u64]"),
                ),
            );
            ctx.input_buf_bindings.insert(cname.clone(), ptr.clone());
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            out.push_str(&format!("{pad}{{\n{inner}{pad}}}\n"));
        }
        return Ok(Some(out));
    }

    // Pattern 0b-zip: `for (ch, (dry, out)) in dry.into_iter().zip(out).enumerate()`
    // over stereo planar input/output parameters
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(chp) = &elems[0]
        && let Pat::Tuple(PatTuple { elems: pe, .. }) = &elems[1]
        && pe.len() == 2
        && let (Pat::Ident(ip), Pat::Ident(op)) = (&pe[0], &pe[1])
        && let Expr::MethodCall(mc_en) = &*fl.expr
        && mc_en.method == "enumerate"
        && mc_en.args.is_empty()
        && let Expr::MethodCall(mc_zip) = &*mc_en.receiver
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_it) = &*mc_zip.receiver
        && matches!(mc_it.method.to_string().as_str(), "into_iter" | "iter")
        && mc_it.args.is_empty()
        && let Some(in_param) = expr_ident_name(&mc_it.receiver)
        && !ctx.shadowed_planar_args.contains(&in_param)
        && let Some(in_slot) = ctx.port_plan.find_input_by_param(&in_param).cloned()
        && in_slot.chan_count == 2
        && let out_arg = match &mc_zip.args[0] {
            Expr::MethodCall(mc_oit)
                if matches!(mc_oit.method.to_string().as_str(), "into_iter" | "iter_mut")
                    && mc_oit.args.is_empty() =>
            {
                &*mc_oit.receiver
            }
            other => other,
        }
        && let Some(out_param) = expr_ident_name(out_arg)
        && !ctx.shadowed_planar_args.contains(&out_param)
        && let Some(out_slot) = ctx.port_plan.find_output_by_param(&out_param).cloned()
        && out_slot.chan_count == 2
    {
        if block_contains_loop_ctrl(&fl.body, true, true) {
            return Err(LowerError::UnsupportedConstruct(
                "`break`/`continue` inside unrolled stereo zip loop is not supported".into(),
            ));
        }
        let ch = chp.ident.to_string();
        let in_bname = ip.ident.to_string();
        let out_bname = op.ident.to_string();
        reject_reserved_ident(&ch, ctx, "zip channel index")?;
        reject_reserved_ident(&in_bname, ctx, "zip input buffer")?;
        reject_reserved_ident(&out_bname, ctx, "zip output buffer")?;
        let pairs = [
            (
                in_slot.blood_ptrs[0].clone(),
                out_slot.blood_ptrs[0].clone(),
            ),
            (
                in_slot.blood_ptrs[1].clone(),
                out_slot.blood_ptrs[1].clone(),
            ),
        ];
        let mut s = String::new();
        for (ch_idx, (ib, ob)) in pairs.into_iter().enumerate() {
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.take();
            ctx.record_local_rebind(&ch);
            ctx.var_types
                .insert(ch.clone(), ValueType::Elem(ElemType::U64));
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
            writeln!(s, "{pad}    let {ch}: u64 = {ch_idx}u64").unwrap();
            s.push_str(&inner);
            writeln!(s, "{pad}}}").unwrap();
        }
        return Ok(Some(s));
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
                if block_contains_loop_ctrl(&fl.body, true, true) {
                    return Err(LowerError::UnsupportedConstruct(
                        "`break`/`continue` inside unrolled stereo pair loop is not supported"
                            .into(),
                    ));
                }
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
                return Ok(Some(s));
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
                if block_contains_loop_ctrl(&fl.body, true, true) {
                    return Err(LowerError::UnsupportedConstruct(
                        "`break`/`continue` inside unrolled stereo sample pair loop is not supported"
                            .into(),
                    ));
                }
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
                return Ok(Some(s));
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
        return Ok(Some(s));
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
        return Ok(Some(format!(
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
        )));
    }

    // Pattern 0d: `for sample in output.iter_mut() { ... }` on 1D planar output buffer
    if ctx.current_fn_is_process_planar
        && let Pat::Ident(s_pat) = &*fl.pat
        && let Expr::MethodCall(mc_im) = &*fl.expr
        && mc_im.method == "iter_mut"
        && mc_im.args.is_empty()
        && let Some(out_buf) = map_output_buf(&mc_im.receiver, ctx)
    {
        if block_contains_loop_ctrl(&fl.body, false, true) {
            return Err(LowerError::UnsupportedConstruct(
                "`continue` inside writeback `output.iter_mut()` loop is not supported".into(),
            ));
        }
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
        return Ok(Some(format!(
            "{pad}let __oi_{lid}: u64 = 0u64\n\
             {pad}while __oi_{lid} < frames {{\n\
             {pad}    let __oc_{lid}: u64 = __oi_{lid}\n\
             {pad}    __oi_{lid} += 1u64\n\
             {pad}    let {sname}: f32 = {out_buf}.read_at(__oc_{lid})\n\
             {inner}\
             {pad}    {out_buf}.write_at(__oc_{lid}, {sname})\n\
             {pad}}}\n"
        )));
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
        if block_contains_loop_ctrl(&fl.body, false, true) {
            return Err(LowerError::UnsupportedConstruct(
                "`continue` inside writeback `output.iter_mut().zip(...)` loop is not supported"
                    .into(),
            ));
        }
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
        return Ok(Some(format!(
            "{pad}let __oi_{lid}: u64 = 0u64\n\
             {pad}while __oi_{lid} < frames {{\n\
             {pad}    let __oc_{lid}: u64 = __oi_{lid}\n\
             {pad}    __oi_{lid} += 1u64\n\
             {pad}    let {oname}: f32 = {out_buf}.read_at(__oc_{lid})\n\
             {pad}    let {iname}: f32 = {in_buf}.read_at(__oc_{lid})\n\
             {inner}\
             {pad}    {out_buf}.write_at(__oc_{lid}, {oname})\n\
             {pad}}}\n"
        )));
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
            return Ok(Some(s));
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
        return Ok(Some(format!(
            "{pad}let __al_{lid}: [{}; {n}] = {arr_s}\n\
             {pad}let __ai_{lid}: u64 = 0u64\n\
             {pad}while __ai_{lid} < {n}u64 {{\n\
             {pad}    let {vname}: {} = __al_{lid}[__ai_{lid}]\n\
             {pad}    __ai_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n",
            elem_ty.blood_name(&ctx.helpers),
            elem_ty.blood_name(&ctx.helpers),
        )));
    }

    Ok(None)
}

#[inline(never)]
fn try_lower_for_loop_p2(
    fl: &ExprForLoop,
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<Option<String>, LowerError> {
    let pad = "    ".repeat(indent);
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
        return Ok(Some(format!(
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
        )));
    }

    // Pattern 1c-mut-slice-enum: `for (offset, slot) in out.iter_mut().enumerate()` on `mut_slice_f32_views`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(id_pat), Pat::Ident(slot_pat)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_im) = &*mc_enum.receiver
        && mc_im.method == "iter_mut"
        && mc_im.args.is_empty()
        && let Some(vname) = expr_ident_name(&mc_im.receiver)
        && let Some((arr_place, off_s, len_s, _)) = ctx.mut_slice_f32_views.get(&vname).cloned()
    {
        let id_name = id_pat.ident.to_string();
        let slot_name = slot_pat.ident.to_string();
        reject_reserved_ident(&id_name, ctx, "mut-slice enumerate index")?;
        reject_reserved_ident(&slot_name, ctx, "mut-slice enumerate slot")?;
        let lid = ctx.alloc_loop_id();
        let idx_v = format!("__msei_{lid}");
        let cur_v = format!("__msec_{lid}");
        let elem_idx = format!("({off_s} + {cur_v})");
        let snap = ctx.snapshot_scope();
        let saved_wb = ctx.loop_writeback.take();
        ctx.record_local_rebind(&id_name);
        ctx.record_local_rebind(&slot_name);
        ctx.var_types
            .insert(id_name.clone(), ValueType::Elem(ElemType::U64));
        ctx.var_types
            .insert(slot_name.clone(), ValueType::Elem(ElemType::F32));
        ctx.mut_ref_aliases.insert(
            slot_name,
            (
                ValueType::Elem(ElemType::F32),
                format!("{arr_place}[{elem_idx}]"),
            ),
        );
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_wb;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(Some(format!(
            "{pad}let {idx_v}: u64 = 0u64\n\
             {pad}while {idx_v} < {len_s} {{\n\
             {pad}    let {cur_v}: u64 = {idx_v}\n\
             {pad}    {idx_v} += 1u64\n\
             {pad}    let {id_name}: u64 = {cur_v}\n\
             {inner}\
             {pad}}}\n"
        )));
    }

    // Pattern 1d-tuple-arr2d: `for (a, states) in &mut self.stages` and
    // `for (stage, damping) in self.stages.iter_mut().zip(arr)` on `ArrayTupleArr2D`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(pa), Pat::Ident(pb)) = (&elems[0], &elems[1])
    {
        if let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: inner,
            ..
        }) = &*fl.expr
            && let Some(ValueType::ArrayTupleArr2D(e, a_n, b_n, c_n, outer_n)) =
                infer_expr_type(inner, ctx)
        {
            let aname = pa.ident.to_string();
            let bname = pb.ident.to_string();
            reject_reserved_ident(&aname, ctx, "tuple-arr2d first var")?;
            reject_reserved_ident(&bname, ctx, "tuple-arr2d second var")?;
            let arr_s = lower_expr(inner, ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&aname);
            ctx.record_local_rebind(&bname);
            let ty_a = ValueType::Array(e, a_n);
            let ty_b = ValueType::Array2D(e, b_n, c_n);
            ctx.var_types.insert(aname.clone(), ty_a);
            ctx.var_types.insert(bname.clone(), ty_b);
            ctx.mut_ref_aliases
                .insert(aname, (ty_a, format!("{arr_s}[__tc_{lid}].0")));
            ctx.mut_ref_aliases
                .insert(bname, (ty_b, format!("{arr_s}[__tc_{lid}].1")));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let body = inner_res?;
            return Ok(Some(format!(
                "{pad}let __ti_{lid}: u64 = 0u64\n\
                 {pad}while __ti_{lid} < {outer_n}u64 {{\n\
                 {pad}    let __tc_{lid}: u64 = __ti_{lid}\n\
                 {pad}    __ti_{lid} += 1u64\n\
                 {body}\
                 {pad}}}\n"
            )));
        }
        if let Expr::MethodCall(mc_zip) = &*fl.expr
            && mc_zip.method == "zip"
            && mc_zip.args.len() == 1
            && let Expr::MethodCall(mc_im) = &*mc_zip.receiver
            && mc_im.method == "iter_mut"
            && mc_im.args.is_empty()
            && let Some(ValueType::ArrayTupleArr2D(e, a_n, b_n, c_n, outer_n)) =
                infer_expr_type(&mc_im.receiver, ctx)
            && let Some((rhs_base, rhs_elem, rhs_n, rhs_end_opt)) =
                extract_array_or_prefix_slice(&mc_zip.args[0], ctx)
        {
            if ValueType::Elem(rhs_elem).contains_heap(&ctx.helpers) {
                return Err(LowerError::UnsupportedConstruct(
                    "zip over heap-owning array elements is unsupported".into(),
                ));
            }
            let sname = pa.ident.to_string();
            let rname = pb.ident.to_string();
            reject_reserved_ident(&sname, ctx, "tuple-arr2d zip stage var")?;
            reject_reserved_ident(&rname, ctx, "tuple-arr2d zip rhs var")?;
            let arr_s = lower_expr(&mc_im.receiver, ctx, None)?;
            let rhs_s = lower_expr(rhs_base, ctx, Some(ValueType::Array(rhs_elem, rhs_n)))?;
            let rhs_len = match rhs_end_opt {
                Some(ee) => {
                    let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    format!("min_u64({es}, {rhs_n}u64)")
                }
                None => format!("{rhs_n}u64"),
            };
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            let stage_ty = ValueType::TupleArrArr2D(e, a_n, b_n, c_n);
            ctx.record_local_rebind(&sname);
            ctx.record_local_rebind(&rname);
            ctx.var_types.insert(sname.clone(), stage_ty);
            ctx.var_types
                .insert(rname.clone(), ValueType::Elem(rhs_elem));
            ctx.mut_ref_aliases
                .insert(sname, (stage_ty, format!("{arr_s}[__tc_{lid}]")));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let body = inner_res?;
            return Ok(Some(format!(
                "{pad}let __zr_{lid} = {rhs_s}\n\
                 {pad}let __zn_{lid}: u64 = min_u64({outer_n}u64, {rhs_len})\n\
                 {pad}let __ti_{lid}: u64 = 0u64\n\
                 {pad}while __ti_{lid} < __zn_{lid} {{\n\
                 {pad}    let __tc_{lid}: u64 = __ti_{lid}\n\
                 {pad}    __ti_{lid} += 1u64\n\
                 {pad}    let {rname}: {} = __zr_{lid}[__tc_{lid}]\n\
                 {body}\
                 {pad}}}\n",
                rhs_elem.blood_name(&ctx.helpers),
            )));
        }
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
            return Ok(Some(format!(
                "{pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {arr_len}u64 {{\n\
                 {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {pad}    let {id_name}: u64 = __cur_{lid}\n\
                 {inner}\
                 {pad}}}\n"
            )));
        }
        return Ok(Some(format!(
            "{pad}let __enum_arr_{lid} = {arr_expr}\n\
             {pad}let __idx_{lid}: u64 = 0u64\n\
             {pad}while __idx_{lid} < {arr_len}u64 {{\n\
             {pad}    let {id_name}: u64 = __idx_{lid}\n\
             {pad}    let {val_name}: [{}; {inner_m}] = __enum_arr_{lid}[__idx_{lid}]\n\
             {pad}    __idx_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n",
            elem_ty.blood_name(&ctx.helpers)
        )));
    }

    // Pattern 1-arr-refs: `for (idx, arr) in [&a, &b].into_iter().enumerate()` where
    // every array element is a reference to `[T; M]` of identical type and length.
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(id_pat), Pat::Ident(val_pat)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_enum) = &*fl.expr
        && mc_enum.method == "enumerate"
        && mc_enum.args.is_empty()
        && let Expr::MethodCall(mc_into) = &*mc_enum.receiver
        && matches!(mc_into.method.to_string().as_str(), "into_iter" | "iter")
        && mc_into.args.is_empty()
        && let Expr::Array(arr_lit) = &*mc_into.receiver
        && !arr_lit.elems.is_empty()
    {
        let mut elem_spec: Option<(ElemType, usize)> = None;
        let mut all_match = true;
        let mut inner_exprs = Vec::with_capacity(arr_lit.elems.len());
        for el in &arr_lit.elems {
            let unref = match el {
                Expr::Reference(r) => &*r.expr,
                other => other,
            };
            if let Some(ValueType::Array(et, len)) = infer_expr_type(unref, ctx) {
                if let Some(prev) = elem_spec {
                    if prev != (et, len) {
                        all_match = false;
                        break;
                    }
                } else {
                    elem_spec = Some((et, len));
                }
                inner_exprs.push(unref);
            } else {
                all_match = false;
                break;
            }
        }
        if all_match && let Some((elem_ty, inner_m)) = elem_spec {
            let mut lowered_elems = Vec::with_capacity(inner_exprs.len());
            for ue in inner_exprs {
                lowered_elems.push(lower_expr(ue, ctx, None)?);
            }
            let arr_len = lowered_elems.len();
            let id_name = id_pat.ident.to_string();
            let val_name = val_pat.ident.to_string();
            reject_reserved_ident(&id_name, ctx, "enumerate index")?;
            reject_reserved_ident(&val_name, ctx, "enumerate array ref")?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.take();
            ctx.record_local_rebind(&id_name);
            ctx.record_local_rebind(&val_name);
            ctx.var_types
                .insert(id_name.clone(), ValueType::Elem(ElemType::U64));
            ctx.var_types
                .insert(val_name.clone(), ValueType::Array(elem_ty, inner_m));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            return Ok(Some(format!(
                "{pad}let __enum_arr_{lid}: [[{}; {inner_m}]; {arr_len}] = [{}]\n\
                 {pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {arr_len}u64 {{\n\
                 {pad}    let {id_name}: u64 = __idx_{lid}\n\
                 {pad}    let {val_name}: [{}; {inner_m}] = __enum_arr_{lid}[__idx_{lid}]\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {inner}\
                 {pad}}}\n",
                elem_ty.blood_name(&ctx.helpers),
                lowered_elems.join(", "),
                elem_ty.blood_name(&ctx.helpers),
            )));
        }
    }

    // Pattern 1: `for (id, value) in arr.into_iter().enumerate()[.take(limit)]` / `iter().enumerate()[.take(limit)]` / `iter_mut().enumerate()[.take(limit)]`
    let (p1_enum_expr, p1_take_expr): (&Expr, Option<&Expr>) = match &*fl.expr {
        Expr::MethodCall(mc_take) if mc_take.method == "take" && mc_take.args.len() == 1 => {
            (&*mc_take.receiver, Some(&mc_take.args[0]))
        }
        other => (other, None),
    };
    // Pattern 1-t3: `for &(a, b, c) in &arr[..lim]` (or `&arr`) on non-heap `ArrayTuple3`
    if let Pat::Tuple(PatTuple { elems: tup_e, .. }) = (match &*fl.pat {
        Pat::Reference(PatReference { pat, .. }) => &**pat,
        other => other,
    }) && tup_e.len() == 3
    {
        let (arr_base_opt, lim_opt) = match &*fl.expr {
            Expr::Reference(ExprReference { expr: inner, .. }) => match &**inner {
                Expr::Index(ExprIndex { expr: b, index, .. }) => match &**index {
                    Expr::Range(ExprRange {
                        start: None,
                        limits: RangeLimits::HalfOpen(_),
                        end: Some(en_e),
                        ..
                    }) => (Some(&**b), Some(&**en_e)),
                    _ => (None, None),
                },
                other => (Some(other), None),
            },
            _ => (None, None),
        };
        if let Some(arr_base) = arr_base_opt
            && let Some(vt @ ValueType::ArrayTuple3(ta, tb, tc, arr_len)) =
                infer_expr_type(arr_base, ctx)
        {
            if vt.contains_heap(&ctx.helpers) {
                return Err(LowerError::UnsupportedConstruct(
                    "`for &(a, b, c)` over heap-owning `ArrayTuple3` is unsupported".into(),
                ));
            }
            let extract_opt = |p: &Pat| -> Result<Option<String>, LowerError> {
                match p {
                    Pat::Ident(pi) => Ok(Some(pi.ident.to_string())),
                    Pat::Wild(_) => Ok(None),
                    _ => Err(LowerError::UnsupportedConstruct(
                        "complex tuple pattern in `ArrayTuple3` loop".into(),
                    )),
                }
            };
            let a_opt = extract_opt(&tup_e[0])?;
            let b_opt = extract_opt(&tup_e[1])?;
            let c_opt = extract_opt(&tup_e[2])?;
            for name in a_opt.iter().chain(b_opt.iter()).chain(c_opt.iter()) {
                reject_reserved_ident(name, ctx, "ArrayTuple3 loop binding")?;
            }
            let arr_s = lower_expr(arr_base, ctx, None)?;
            let lim_s = match lim_opt {
                Some(le) => {
                    let ls = lower_expr(le, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    format!("min_u64({ls}, {arr_len}u64)")
                }
                None => format!("{arr_len}u64"),
            };
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.take();
            for (nopt, ty) in [(&a_opt, ta), (&b_opt, tb), (&c_opt, tc)] {
                if let Some(n) = nopt {
                    ctx.record_local_rebind(n);
                    ctx.var_types.insert(n.clone(), ValueType::Elem(ty));
                }
            }
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            let mut binds = format!("{pad}    let __t3v_{lid} = __t3a_{lid}[__t3c_{lid}]\n");
            if let Some(ref an) = a_opt {
                writeln!(
                    binds,
                    "{pad}    let {an}: {} = __t3v_{lid}.0",
                    ta.blood_name(&ctx.helpers)
                )
                .unwrap();
            }
            if let Some(ref bn) = b_opt {
                writeln!(
                    binds,
                    "{pad}    let {bn}: {} = __t3v_{lid}.1",
                    tb.blood_name(&ctx.helpers)
                )
                .unwrap();
            }
            if let Some(ref cn) = c_opt {
                writeln!(
                    binds,
                    "{pad}    let {cn}: {} = __t3v_{lid}.2",
                    tc.blood_name(&ctx.helpers)
                )
                .unwrap();
            }
            return Ok(Some(format!(
                "{pad}let __t3a_{lid} = {arr_s}\n\
                 {pad}let __t3lim_{lid}: u64 = {lim_s}\n\
                 {pad}let __t3i_{lid}: u64 = 0u64\n\
                 {pad}while __t3i_{lid} < __t3lim_{lid} {{\n\
                 {pad}    let __t3c_{lid}: u64 = __t3i_{lid}\n\
                 {pad}    __t3i_{lid} += 1u64\n\
                 {binds}\
                 {inner}\
                 {pad}}}\n"
            )));
        }
    }

    // Pattern 1-f32buf-mut: `for slot in out.iter_mut()` on `mut_f32buf_slice_aliases`
    if let Pat::Ident(slot_pat) = &*fl.pat
        && let Expr::MethodCall(mc_im) = &*fl.expr
        && mc_im.method == "iter_mut"
        && mc_im.args.is_empty()
        && let Some(aname) = expr_ident_name(&mc_im.receiver)
        && let Some((btmp, stmp, etmp)) = ctx.mut_f32buf_slice_aliases.get(&aname).cloned()
    {
        let sname = slot_pat.ident.to_string();
        reject_reserved_ident(&sname, ctx, "F32Buf iter_mut binding")?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&sname);
        ctx.var_types
            .insert(sname.clone(), ValueType::Elem(ElemType::F32));
        ctx.deref_f32buf_bindings
            .insert(sname.clone(), (btmp, format!("__mfc_{lid}")));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(Some(format!(
            "{pad}let __mfi_{lid}: u64 = {stmp}\n\
             {pad}while __mfi_{lid} < {etmp} {{\n\
             {pad}    let __mfc_{lid}: u64 = __mfi_{lid}\n\
             {pad}    __mfi_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n"
        )));
    }

    // Pattern 1b: `for (i, &(a, b)) in VSPEAKERS.iter().enumerate()` on `ArrayTuple2`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(id_pat) = &elems[0]
        && let Pat::Tuple(PatTuple { elems: pair_e, .. }) = (match &elems[1] {
            Pat::Reference(PatReference { pat, .. }) => &**pat,
            other => other,
        })
        && pair_e.len() == 2
        && let Expr::MethodCall(mc_enum) = p1_enum_expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_into) = &*mc_enum.receiver
        && matches!(mc_into.method.to_string().as_str(), "into_iter" | "iter")
        && let Some(ValueType::ArrayTuple2(ta, tb, arr_len)) =
            infer_expr_type(&mc_into.receiver, ctx)
    {
        let id_name = id_pat.ident.to_string();
        let a_opt = match &pair_e[0] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Wild(_) => None,
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex tuple pattern in `ArrayTuple2::iter().enumerate()`".into(),
                ));
            }
        };
        let b_opt = match &pair_e[1] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Wild(_) => None,
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex tuple pattern in `ArrayTuple2::iter().enumerate()`".into(),
                ));
            }
        };
        reject_reserved_ident(&id_name, ctx, "enumerate index")?;
        if let Some(ref an) = a_opt {
            reject_reserved_ident(an, ctx, "enumerate tuple a")?;
        }
        if let Some(ref bn) = b_opt {
            reject_reserved_ident(bn, ctx, "enumerate tuple b")?;
        }
        let arr_expr = lower_expr(&mc_into.receiver, ctx, None)?;
        let take_limit_expr = if let Some(te) = p1_take_expr {
            Some(lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?)
        } else {
            None
        };
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&id_name);
        ctx.var_types
            .insert(id_name.clone(), ValueType::Elem(ElemType::U64));
        if let Some(ref an) = a_opt {
            ctx.record_local_rebind(an);
            ctx.var_types.insert(an.clone(), ValueType::Elem(ta));
        }
        if let Some(ref bn) = b_opt {
            ctx.record_local_rebind(bn);
            ctx.var_types.insert(bn.clone(), ValueType::Elem(tb));
        }
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        let (lim_decl, bound_expr) = if let Some(tle) = take_limit_expr {
            (
                format!("{pad}let __lim_{lid}: u64 = min_u64({arr_len}u64, {tle})\n"),
                format!("__lim_{lid}"),
            )
        } else {
            (String::new(), format!("{arr_len}u64"))
        };
        let mut binds = format!("{pad}    let __et_{lid} = __enum_arr_{lid}[__cur_{lid}]\n");
        if let Some(ref an) = a_opt {
            writeln!(
                binds,
                "{pad}    let {an}: {} = __et_{lid}.0",
                ta.blood_name(&ctx.helpers)
            )
            .unwrap();
        }
        if let Some(ref bn) = b_opt {
            writeln!(
                binds,
                "{pad}    let {bn}: {} = __et_{lid}.1",
                tb.blood_name(&ctx.helpers)
            )
            .unwrap();
        }
        return Ok(Some(format!(
            "{lim_decl}\
             {pad}let __enum_arr_{lid} = {arr_expr}\n\
             {pad}let __idx_{lid}: u64 = 0u64\n\
             {pad}while __idx_{lid} < {bound_expr} {{\n\
             {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
             {pad}    __idx_{lid} += 1u64\n\
             {pad}    let {id_name}: u64 = __cur_{lid}\n\
             {binds}\
             {inner}\
             {pad}}}\n"
        )));
    }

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
        && let Expr::MethodCall(mc_enum) = p1_enum_expr
        && mc_enum.method == "enumerate"
        && let Expr::MethodCall(mc_into) = &*mc_enum.receiver
        && matches!(
            mc_into.method.to_string().as_str(),
            "into_iter" | "iter" | "iter_mut"
        )
        && let Some((item_ty, arr_len)) = match infer_expr_type(&mc_into.receiver, ctx) {
            Some(ValueType::Array(elem_ty, n)) => Some((ValueType::Elem(elem_ty), n)),
            Some(ValueType::Array2D(elem_ty, inner_m, n)) => {
                Some((ValueType::Array(elem_ty, inner_m), n))
            }
            _ => None,
        }
    {
        let is_mut_iter = mc_into.method == "iter_mut";
        let use_in_place_alias = is_mut_iter && item_ty.contains_heap(&ctx.helpers);
        let arr_expr = lower_expr(&mc_into.receiver, ctx, None)?;
        let take_limit_expr = if let Some(te) = p1_take_expr {
            Some(lower_expr(te, ctx, Some(ValueType::Elem(ElemType::U64)))?)
        } else {
            None
        };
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
        ctx.var_types.insert(val_name.clone(), item_ty);
        let saved_writeback = if use_in_place_alias {
            ctx.mut_ref_aliases.insert(
                val_name.clone(),
                (item_ty, format!("{arr_expr}[__cur_{lid}]")),
            );
            ctx.loop_writeback.take()
        } else if is_mut_iter {
            ctx.loop_writeback
                .replace((format!("{arr_expr}[__cur_{lid}]"), val_name.clone()))
        } else {
            ctx.loop_writeback.take()
        };
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        let (lim_decl, bound_expr) = if let Some(tle) = take_limit_expr {
            (
                format!("{pad}let __lim_{lid}: u64 = min_u64({arr_len}u64, {tle})\n"),
                format!("__lim_{lid}"),
            )
        } else {
            (String::new(), format!("{arr_len}u64"))
        };
        if use_in_place_alias {
            return Ok(Some(format!(
                "{lim_decl}\
                 {pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {bound_expr} {{\n\
                 {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {pad}    let {id_name}: u64 = __cur_{lid}\n\
                 {inner}\
                 {pad}}}\n"
            )));
        }
        if is_mut_iter {
            return Ok(Some(format!(
                "{lim_decl}\
                 {pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {bound_expr} {{\n\
                 {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {pad}    let {id_name}: u64 = __cur_{lid}\n\
                 {pad}    let {val_name}: {} = {arr_expr}[__cur_{lid}]\n\
                 {inner}\
                 {pad}    {arr_expr}[__cur_{lid}] = {val_name}\n\
                 {pad}}}\n",
                item_ty.blood_name(&ctx.helpers)
            )));
        }
        return Ok(Some(format!(
            "{lim_decl}\
             {pad}let __enum_arr_{lid} = {arr_expr}\n\
             {pad}let __idx_{lid}: u64 = 0u64\n\
             {pad}while __idx_{lid} < {bound_expr} {{\n\
             {pad}    let {id_name}: u64 = __idx_{lid}\n\
             {pad}    let {val_name}: {} = __enum_arr_{lid}[__idx_{lid}]\n\
             {pad}    __idx_{lid} += 1u64\n\
             {inner}\
             {pad}}}\n",
            item_ty.blood_name(&ctx.helpers)
        )));
    }

    // Pattern 0b-subslice-zip: `for (out, &dry) in output[start..end].iter_mut().zip(&input[start..end]) { ... }`
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(op) = &elems[0]
        && let Some(dp) = match &elems[1] {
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
        && let Expr::Index(ExprIndex {
            expr: out_base,
            index: out_rng,
            ..
        }) = &*mc_om.receiver
        && let Some(out_ptr) = map_output_buf(out_base, ctx)
        && let Expr::Range(ExprRange {
            start: Some(st_e),
            limits: RangeLimits::HalfOpen(_),
            end: Some(en_e),
            ..
        }) = &**out_rng
        && let Expr::Index(ExprIndex {
            expr: in_base,
            index: in_rng,
            ..
        }) = match &mc_zip.args[0] {
            Expr::Reference(r) => &*r.expr,
            other => other,
        }
        && let Some(in_ptr) = map_input_buf(in_base, ctx)
        && let Expr::Range(ExprRange {
            start: Some(in_st_e),
            limits: RangeLimits::HalfOpen(_),
            end: Some(_),
            ..
        }) = &**in_rng
    {
        let oname = op.ident.to_string();
        let dname = dp.ident.to_string();
        reject_reserved_ident(&oname, ctx, "subslice zip out")?;
        reject_reserved_ident(&dname, ctx, "subslice zip in")?;
        let st_s = lower_expr(st_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let en_s = lower_expr(en_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let in_st_s = lower_expr(in_st_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let lid = ctx.alloc_loop_id();
        let idx_v = format!("__sz_{lid}");
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&oname);
        ctx.record_local_rebind(&dname);
        ctx.var_types
            .insert(oname.clone(), ValueType::Elem(ElemType::F32));
        ctx.var_types
            .insert(dname.clone(), ValueType::Elem(ElemType::F32));
        ctx.deref_out_bindings
            .insert(oname.clone(), (out_ptr.clone(), format!("__szo_{lid}")));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(Some(format!(
            "{pad}let __szs_{lid}: u64 = {st_s}\n\
             {pad}let __sze_{lid}: u64 = {en_s}\n\
             {pad}let __szi_{lid}: u64 = {in_st_s}\n\
             {pad}let {idx_v}: u64 = 0u64\n\
             {pad}while __szs_{lid} + {idx_v} < __sze_{lid} {{\n\
             {pad}    let __szo_{lid}: u64 = __szs_{lid} + {idx_v}\n\
             {pad}    let {dname}: f32 = {in_ptr}.read_at(__szi_{lid} + {idx_v})\n\
             {pad}    let {oname}: f32 = {out_ptr}.read_at(__szo_{lid})\n\
             {pad}    {idx_v} += 1u64\n\
             {inner}\
             {pad}}}\n"
        )));
    }

    // Pattern 2-zip3: `for ((a, b), c) in arr_a.iter().zip(arr_b.iter_mut()).zip(arr_c) { ... }`
    if let Pat::Tuple(PatTuple { elems: outer_p, .. }) = &*fl.pat
        && outer_p.len() == 2
        && let Pat::Tuple(PatTuple { elems: inner_p, .. }) = &outer_p[0]
        && inner_p.len() == 2
        && let (Pat::Ident(pa), Pat::Ident(pb), Pat::Ident(pc)) =
            (&inner_p[0], &inner_p[1], &outer_p[1])
        && let Expr::MethodCall(mc_z2) = &*fl.expr
        && mc_z2.method == "zip"
        && mc_z2.args.len() == 1
        && let Expr::MethodCall(mc_z1) = &*mc_z2.receiver
        && mc_z1.method == "zip"
        && mc_z1.args.len() == 1
        && let Expr::MethodCall(mc_ia) = &*mc_z1.receiver
        && mc_ia.method == "iter"
        && let Expr::MethodCall(mc_ib) = &mc_z1.args[0]
        && mc_ib.method == "iter_mut"
        && let Some(ValueType::Array(ea, na)) = infer_expr_type(&mc_ia.receiver, ctx)
        && let Some((tb_elem, nb)) = match infer_expr_type(&mc_ib.receiver, ctx) {
            Some(ValueType::Array(e, n)) => Some((ValueType::Elem(e), n)),
            Some(ValueType::Array2D(e, m, n)) => Some((ValueType::Array(e, m), n)),
            _ => None,
        }
        && let Some(ValueType::Array(ec, nc)) = infer_expr_type(&mc_z2.args[0], ctx)
    {
        let aname = pa.ident.to_string();
        let bname = pb.ident.to_string();
        let cname = pc.ident.to_string();
        reject_reserved_ident(&aname, ctx, "zip3 a")?;
        reject_reserved_ident(&bname, ctx, "zip3 b")?;
        reject_reserved_ident(&cname, ctx, "zip3 c")?;
        let n = na.min(nb).min(nc);
        let arr_a = lower_expr(&mc_ia.receiver, ctx, None)?;
        let arr_b = lower_expr(&mc_ib.receiver, ctx, None)?;
        let arr_c = lower_expr(&mc_z2.args[0], ctx, None)?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        ctx.record_local_rebind(&aname);
        ctx.record_local_rebind(&bname);
        ctx.record_local_rebind(&cname);
        ctx.var_types.insert(aname.clone(), ValueType::Elem(ea));
        ctx.var_types.insert(bname.clone(), tb_elem);
        ctx.var_types.insert(cname.clone(), ValueType::Elem(ec));
        ctx.mut_ref_aliases
            .insert(bname.clone(), (tb_elem, format!("{arr_b}[__z3c_{lid}]")));
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        return Ok(Some(format!(
            "{pad}let __z3i_{lid}: u64 = 0u64\n\
             {pad}while __z3i_{lid} < {n}u64 {{\n\
             {pad}    let __z3c_{lid}: u64 = __z3i_{lid}\n\
             {pad}    __z3i_{lid} += 1u64\n\
             {pad}    let {aname}: {} = {arr_a}[__z3c_{lid}]\n\
             {pad}    let {cname}: {} = {arr_c}[__z3c_{lid}]\n\
             {inner}\
             {pad}}}\n",
            ea.blood_name(&ctx.helpers),
            ec.blood_name(&ctx.helpers),
        )));
    }

    // Pattern 2-flat-zip: `for (a, b) in arr2d_a.iter_mut().flatten().zip(arr2d_b.iter().flatten())`
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let (Pat::Ident(lp), Pat::Ident(rp)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_lflat) = &*mc_zip.receiver
        && mc_lflat.method == "flatten"
        && mc_lflat.args.is_empty()
        && let Expr::MethodCall(mc_lim) = &*mc_lflat.receiver
        && mc_lim.method == "iter_mut"
        && mc_lim.args.is_empty()
        && let Some(ValueType::Array2D(le, lm, ln)) = infer_expr_type(&mc_lim.receiver, ctx)
        && let Expr::MethodCall(mc_rflat) = &mc_zip.args[0]
        && mc_rflat.method == "flatten"
        && mc_rflat.args.is_empty()
        && let Expr::MethodCall(mc_ri) = &*mc_rflat.receiver
        && matches!(mc_ri.method.to_string().as_str(), "iter" | "into_iter")
        && mc_ri.args.is_empty()
        && let Some(ValueType::Array2D(re, rm, rn)) = infer_expr_type(&mc_ri.receiver, ctx)
        && lm == rm
        && ln == rn
    {
        if block_contains_loop_ctrl(&fl.body, true, true) {
            return Err(LowerError::UnsupportedConstruct(
                "`break`/`continue` inside flattened 2D zip loop is not supported".into(),
            ));
        }
        let lname = lp.ident.to_string();
        let rname = rp.ident.to_string();
        reject_reserved_ident(&lname, ctx, "2d zip lhs")?;
        reject_reserved_ident(&rname, ctx, "2d zip rhs")?;
        let l_s = lower_expr(&mc_lim.receiver, ctx, None)?;
        let r_s = lower_expr(&mc_ri.receiver, ctx, None)?;
        let lid = ctx.alloc_loop_id();
        // If loop var `lname` shadows the local array name `l_s` (e.g. `for (wet, early) in wet.iter_mut()...`),
        // hoist into `__fzl_{lid}` and write back after the loop so inner indexing isn't shadowed by the scalar `wet`.
        let shadows_lhs = l_s == lname || l_s == rname;
        let shadows_rhs = r_s == rname || r_s == lname;
        let l_target = if shadows_lhs {
            format!("__fzl_{lid}")
        } else {
            l_s.clone()
        };
        let r_target = if shadows_rhs {
            format!("__fzr_{lid}")
        } else {
            r_s.clone()
        };
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.replace((
            format!("{l_target}[__fz0_{lid}][__fz1_{lid}]"),
            lname.clone(),
        ));
        ctx.record_local_rebind(&lname);
        ctx.record_local_rebind(&rname);
        ctx.var_types.insert(lname.clone(), ValueType::Elem(le));
        ctx.var_types.insert(rname.clone(), ValueType::Elem(re));
        let inner_res = lower_block(&fl.body, ctx, indent + 2, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner_body = inner_res?;
        let mut s = String::new();
        if shadows_lhs {
            writeln!(s, "{pad}let {l_target} = {l_s}").unwrap();
        }
        if shadows_rhs {
            writeln!(s, "{pad}let {r_target} = {r_s}").unwrap();
        }
        writeln!(
            s,
            "{pad}let __fz0_{lid}: u64 = 0u64\n\
             {pad}while __fz0_{lid} < {ln}u64 {{\n\
             {pad}    let __fz1_{lid}: u64 = 0u64\n\
             {pad}    while __fz1_{lid} < {lm}u64 {{\n\
             {pad}        let {lname}: {} = {l_target}[__fz0_{lid}][__fz1_{lid}]\n\
             {pad}        let {rname}: {} = {r_target}[__fz0_{lid}][__fz1_{lid}]\n\
             {inner_body}\
             {pad}        {l_target}[__fz0_{lid}][__fz1_{lid}] = {lname}\n\
             {pad}        __fz1_{lid} += 1u64\n\
             {pad}    }}\n\
             {pad}    __fz0_{lid} += 1u64\n\
             {pad}}}",
            le.blood_name(&ctx.helpers),
            re.blood_name(&ctx.helpers)
        )
        .unwrap();
        if shadows_lhs {
            writeln!(s, "{pad}{l_s} = {l_target}").unwrap();
        }
        return Ok(Some(s));
    }

    // Pattern 2-row-zip-stereo:
    // `for (sample, (&near, &far)) in row.iter_mut().zip(dry[side].iter().zip(dry[1 - side]))`
    if ctx.current_fn_is_process_planar
        && let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Pat::Ident(sp) = &elems[0]
        && let Pat::Tuple(PatTuple { elems: nfe, .. }) = &elems[1]
        && nfe.len() == 2
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_rim) = &*mc_zip.receiver
        && mc_rim.method == "iter_mut"
        && mc_rim.args.is_empty()
        && let Some(row_name) = expr_ident_name(&mc_rim.receiver)
        && let Some((row_arr_s, row_len_s)) = ctx.mut_row_slice_aliases.get(&row_name).cloned()
        && let Expr::MethodCall(mc_rzip) = &mc_zip.args[0]
        && mc_rzip.method == "zip"
        && mc_rzip.args.len() == 1
        && let Expr::MethodCall(mc_riter) = &*mc_rzip.receiver
        && mc_riter.method == "iter"
        && mc_riter.args.is_empty()
        && let Expr::Index(ExprIndex {
            expr: p0_base,
            index: p0_idx,
            ..
        }) = &*mc_riter.receiver
        && let Expr::Index(ExprIndex {
            expr: p1_base,
            index: p1_idx,
            ..
        }) = &mc_rzip.args[0]
        && let Some(p0_name) = expr_ident_name(p0_base)
        && let Some(p1_name) = expr_ident_name(p1_base)
        && p0_name == p1_name
        && !ctx.shadowed_planar_args.contains(&p0_name)
        && let Some(slot) = ctx.port_plan.find_input_by_param(&p0_name).cloned()
        && slot.chan_count == 2
    {
        let strip_ref_ident = |p: &Pat| -> Option<String> {
            match p {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                Pat::Reference(PatReference { pat, .. }) => match &**pat {
                    Pat::Ident(pi) => Some(pi.ident.to_string()),
                    _ => None,
                },
                _ => None,
            }
        };
        if let (Some(near_name), Some(far_name)) =
            (strip_ref_ident(&nfe[0]), strip_ref_ident(&nfe[1]))
        {
            let sname = sp.ident.to_string();
            reject_reserved_ident(&sname, ctx, "row zip sample")?;
            reject_reserved_ident(&near_name, ctx, "row zip near")?;
            reject_reserved_ident(&far_name, ctx, "row zip far")?;
            let idx0_s = lower_expr(p0_idx, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let idx1_s = lower_expr(p1_idx, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let p_l = slot.blood_ptrs[0].clone();
            let p_r = slot.blood_ptrs[1].clone();
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx
                .loop_writeback
                .replace((format!("{row_arr_s}[__rcur_{lid}]"), sname.clone()));
            ctx.record_local_rebind(&sname);
            ctx.record_local_rebind(&near_name);
            ctx.record_local_rebind(&far_name);
            ctx.var_types
                .insert(sname.clone(), ValueType::Elem(ElemType::F32));
            ctx.var_types
                .insert(near_name.clone(), ValueType::Elem(ElemType::F32));
            ctx.var_types
                .insert(far_name.clone(), ValueType::Elem(ElemType::F32));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner_body = inner_res?;
            return Ok(Some(format!(
                "{pad}let __rn_{lid}: std.ffi.Ptr<f32> = if ({idx0_s}) == 0u64 {{ {p_l} }} else {{ {p_r} }}\n\
                 {pad}let __rf_{lid}: std.ffi.Ptr<f32> = if ({idx1_s}) == 0u64 {{ {p_l} }} else {{ {p_r} }}\n\
                 {pad}let __rlim_{lid}: u64 = min_u64({row_len_s}, frames)\n\
                 {pad}let __ri_{lid}: u64 = 0u64\n\
                 {pad}while __ri_{lid} < __rlim_{lid} {{\n\
                 {pad}    let __rcur_{lid}: u64 = __ri_{lid}\n\
                 {pad}    __ri_{lid} += 1u64\n\
                 {pad}    let {sname}: f32 = {row_arr_s}[__rcur_{lid}]\n\
                 {pad}    let {near_name}: f32 = __rn_{lid}.read_at(__rcur_{lid})\n\
                 {pad}    let {far_name}: f32 = __rf_{lid}.read_at(__rcur_{lid})\n\
                 {inner_body}\
                 {pad}    {row_arr_s}[__rcur_{lid}] = {sname}\n\
                 {pad}}}\n"
            )));
        }
    }

    // Pattern 2b: `for (item, &c) in self.a[..n].iter_mut().zip(&COEFF_A) { ... }`
    // (general lexical-scoped mutable-alias zip over any fixed arrays or prefix slices, including `[f32; N]`)
    if let Pat::Tuple(PatTuple { elems, .. }) = &*fl.pat
        && elems.len() == 2
        && let Some(cur_opt) = match &elems[0] {
            Pat::Ident(pi) => Some(Some(pi.ident.to_string())),
            Pat::Wild(_) => Some(None),
            _ => None,
        }
        && let Some(tgt_opt) = match &elems[1] {
            Pat::Ident(pi) => Some(Some(pi.ident.to_string())),
            Pat::Wild(_) => Some(None),
            Pat::Reference(PatReference { pat, .. }) => match &**pat {
                Pat::Ident(pi) => Some(Some(pi.ident.to_string())),
                Pat::Wild(_) => Some(None),
                _ => None,
            },
            _ => None,
        }
        && let Expr::MethodCall(mc_zip) = &*fl.expr
        && mc_zip.method == "zip"
        && mc_zip.args.len() == 1
        && let Expr::MethodCall(mc_im) = &*mc_zip.receiver
        && mc_im.method == "iter_mut"
        && let (lhs_base, lhs_dyn_len) = match &*mc_im.receiver {
            Expr::Index(ExprIndex { expr, index, .. })
                if matches!(
                    &**index,
                    Expr::Range(ExprRange {
                        start: None,
                        limits: RangeLimits::HalfOpen(_),
                        end: Some(_),
                        ..
                    })
                ) =>
            {
                let Expr::Range(ExprRange { end: Some(en), .. }) = &**index else {
                    unreachable!()
                };
                (&**expr, Some(&**en))
            }
            other => (other, None),
        }
        && let Some((lhs_item_ty, lhs_len)) = match infer_expr_type(lhs_base, ctx) {
            Some(ValueType::Array(e, n)) => Some((ValueType::Elem(e), n)),
            Some(ValueType::Array2D(e, m, n)) => Some((ValueType::Array(e, m), n)),
            _ => None,
        }
        && let (rhs_raw, rhs_is_mut) = match &mc_zip.args[0] {
            Expr::Reference(r) => (&*r.expr, r.mutability.is_some()),
            Expr::MethodCall(mc)
                if matches!(
                    mc.method.to_string().as_str(),
                    "iter" | "into_iter" | "iter_mut"
                ) && mc.args.is_empty() =>
            {
                (&*mc.receiver, mc.method == "iter_mut")
            }
            other => (other, false),
        }
        && let (rhs_inner, rhs_dyn_len) = match rhs_raw {
            Expr::Index(ExprIndex { expr, index, .. })
                if matches!(
                    &**index,
                    Expr::Range(ExprRange {
                        start: None,
                        limits: RangeLimits::HalfOpen(_),
                        end: Some(_),
                        ..
                    })
                ) =>
            {
                let Expr::Range(ExprRange { end: Some(en), .. }) = &**index else {
                    unreachable!()
                };
                (&**expr, Some(&**en))
            }
            other => (other, None),
        }
        && let Some((rhs_item_ty, rhs_len)) = match infer_expr_type(rhs_inner, ctx) {
            Some(ValueType::Array(e, n)) => Some((ValueType::Elem(e), n)),
            Some(ValueType::Array2D(e, m, n)) => Some((ValueType::Array(e, m), n)),
            _ => None,
        }
    {
        let zip_len = lhs_len.min(rhs_len);
        let lhs_arr = lower_expr(lhs_base, ctx, None)?;
        let rhs_arr = lower_expr(rhs_inner, ctx, None)?;
        let mut bound_expr = format!("{zip_len}u64");
        if let Some(en) = lhs_dyn_len {
            let en_s = lower_expr(en, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            bound_expr = format!("min_u64({bound_expr}, {en_s})");
        }
        if let Some(en) = rhs_dyn_len {
            let en_s = lower_expr(en, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            bound_expr = format!("min_u64({bound_expr}, {en_s})");
        }
        if let Some(ref cur_name) = cur_opt {
            reject_reserved_ident(cur_name, ctx, "zip lhs")?;
        }
        if let Some(ref tgt_name) = tgt_opt {
            reject_reserved_ident(tgt_name, ctx, "zip rhs")?;
        }
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_writeback = ctx.loop_writeback.take();
        if let Some(ref cur_name) = cur_opt {
            ctx.record_local_rebind(cur_name);
            ctx.var_types.insert(cur_name.clone(), lhs_item_ty);
            ctx.mut_ref_aliases.insert(
                cur_name.clone(),
                (lhs_item_ty, format!("{lhs_arr}[__zc_{lid}]")),
            );
        }
        let tgt_bind = if let Some(ref tgt_name) = tgt_opt {
            ctx.record_local_rebind(tgt_name);
            ctx.var_types.insert(tgt_name.clone(), rhs_item_ty);
            if rhs_is_mut || rhs_item_ty.contains_heap(&ctx.helpers) {
                ctx.mut_ref_aliases.insert(
                    tgt_name.clone(),
                    (rhs_item_ty, format!("{rhs_arr}[__zc_{lid}]")),
                );
                String::new()
            } else {
                format!(
                    "{pad}    let {tgt_name}: {} = {rhs_arr}[__zc_{lid}]\n",
                    rhs_item_ty.blood_name(&ctx.helpers)
                )
            }
        } else {
            String::new()
        };
        let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
        ctx.loop_writeback = saved_writeback;
        ctx.restore_scope(snap);
        let inner = inner_res?;
        if lhs_dyn_len.is_some() || rhs_dyn_len.is_some() {
            return Ok(Some(format!(
                "{pad}let __zl_{lid}: u64 = {bound_expr}\n\
                 {pad}let __zi_{lid}: u64 = 0u64\n\
                 {pad}while __zi_{lid} < __zl_{lid} {{\n\
                 {pad}    let __zc_{lid}: u64 = __zi_{lid}\n\
                 {pad}    __zi_{lid} += 1u64\n\
                 {tgt_bind}\
                 {inner}\
                 {pad}}}\n"
            )));
        }
        return Ok(Some(format!(
            "{pad}let __zi_{lid}: u64 = 0u64\n\
             {pad}while __zi_{lid} < {zip_len}u64 {{\n\
             {pad}    let __zc_{lid}: u64 = __zi_{lid}\n\
             {pad}    __zi_{lid} += 1u64\n\
             {tgt_bind}\
             {inner}\
             {pad}}}\n"
        )));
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
                if block_contains_loop_ctrl(&fl.body, true, false) {
                    return Err(LowerError::UnsupportedConstruct(
                        "`break` inside chained `.iter().chain(...)` loop is not supported".into(),
                    ));
                }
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
                return Ok(Some(out));
            }
        }
    }

    Ok(None)
}

#[inline(never)]
fn lower_for_loop_tail(
    fl: &ExprForLoop,
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<String, LowerError> {
    let pad = "    ".repeat(indent);
    // Pattern 3: `for <var> in &mut self.lines { <var>.seal(<clock>); }`
    //         or `for <var> in &mut self.grains { ... }` (same-file Copy helper struct array with writeback)
    //         or `for <var> in self.a.iter_mut().chain(self.b.iter_mut()) { <var>.seal(<clock>); }`
    if let Pat::Ident(PatIdent { ident, .. }) = &*fl.pat {
        let loop_var = ident.to_string();
        // `for x in arr[..end].iter_mut().skip(k) { ... }` or `for x in arr.iter_mut() { ... }`
        // Lowered with zero-copy in-place `mut_ref_aliases` (safe for both POD and heap-owning elements).
        {
            let (im_expr, skip_expr): (&Expr, Option<&Expr>) = match &*fl.expr {
                Expr::MethodCall(mc_skip)
                    if mc_skip.method == "skip" && mc_skip.args.len() == 1 =>
                {
                    (&*mc_skip.receiver, Some(&mc_skip.args[0]))
                }
                other => (other, None),
            };
            if let Expr::MethodCall(mc_im) = im_expr
                && mc_im.method == "iter_mut"
                && mc_im.args.is_empty()
                && let Some((arr_base, elem_ty, n, dyn_end)) =
                    extract_array_or_prefix_slice(&mc_im.receiver, ctx)
                && !matches!(elem_ty, ElemType::Ring)
            {
                reject_reserved_ident(&loop_var, ctx, "iter_mut loop variable")?;
                let arr = lower_expr(arr_base, ctx, None)?;
                let lim_s = match dyn_end {
                    Some(end_e) => {
                        let end_s = lower_expr(end_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        format!("min_u64({end_s}, {n}u64)")
                    }
                    None => format!("{n}u64"),
                };
                let start_s = match skip_expr {
                    Some(se) => lower_expr(se, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                    None => "0u64".to_string(),
                };
                let lid = ctx.alloc_loop_id();
                let snap = ctx.snapshot_scope();
                let saved_writeback = ctx.loop_writeback.take();
                ctx.record_local_rebind(&loop_var);
                ctx.var_types
                    .insert(loop_var.clone(), ValueType::Elem(elem_ty));
                ctx.mut_ref_aliases.insert(
                    loop_var.clone(),
                    (ValueType::Elem(elem_ty), format!("{arr}[__cur_{lid}]")),
                );
                let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.loop_writeback = saved_writeback;
                ctx.restore_scope(snap);
                let inner_body = inner_res?;
                return Ok(format!(
                    "{pad}let __lim_{lid}: u64 = {lim_s}\n\
                     {pad}let __idx_{lid}: u64 = {start_s}\n\
                     {pad}while __idx_{lid} < __lim_{lid} {{\n\
                     {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                     {pad}    __idx_{lid} += 1u64\n\
                     {inner_body}\
                     {pad}}}\n"
                ));
            }
        }
        // `for sample in &mut row[..frames] { ... }` (mutable prefix slice over fixed `[T; N]`)
        if let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: inner,
            ..
        }) = &*fl.expr
            && let Expr::Index(ExprIndex {
                expr: arr_base,
                index,
                ..
            }) = &**inner
            && let Expr::Range(ExprRange {
                start: None,
                limits: RangeLimits::HalfOpen(_),
                end: Some(end_e),
                ..
            }) = &**index
            && let Some(ValueType::Array(elem_ty, n)) = infer_expr_type(arr_base, ctx)
            && !matches!(elem_ty, ElemType::Ring)
        {
            reject_reserved_ident(&loop_var, ctx, "mut-slice loop variable")?;
            let arr = lower_expr(arr_base, ctx, None)?;
            let end_s = lower_expr(end_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let use_in_place_alias = ValueType::Elem(elem_ty).contains_heap(&ctx.helpers);
            let saved_writeback = if use_in_place_alias {
                ctx.loop_writeback.take()
            } else {
                ctx.loop_writeback
                    .replace((format!("{arr}[__cur_{lid}]"), loop_var.clone()))
            };
            ctx.record_local_rebind(&loop_var);
            ctx.var_types
                .insert(loop_var.clone(), ValueType::Elem(elem_ty));
            if use_in_place_alias {
                ctx.mut_ref_aliases.insert(
                    loop_var.clone(),
                    (ValueType::Elem(elem_ty), format!("{arr}[__cur_{lid}]")),
                );
            }
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner_body = inner_res?;
            if use_in_place_alias {
                return Ok(format!(
                    "{pad}let __lim_{lid}: u64 = min_u64({end_s}, {n}u64)\n\
                     {pad}let __idx_{lid}: u64 = 0u64\n\
                     {pad}while __idx_{lid} < __lim_{lid} {{\n\
                     {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                     {pad}    __idx_{lid} += 1u64\n\
                     {inner_body}\
                     {pad}}}\n"
                ));
            }
            let ety_name = elem_ty.blood_name(&ctx.helpers);
            return Ok(format!(
                "{pad}let __lim_{lid}: u64 = min_u64({end_s}, {n}u64)\n\
                 {pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < __lim_{lid} {{\n\
                 {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {pad}    let {loop_var}: {ety_name} = {arr}[__cur_{lid}]\n\
                 {inner_body}\
                 {pad}    {arr}[__cur_{lid}] = {loop_var}\n\
                 {pad}}}\n"
            ));
        }
        if let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: inner,
            ..
        }) = &*fl.expr
            && let Some(ValueType::ArrayTupleArr2D(e, a_n, b_n, c_n, outer_n)) =
                infer_expr_type(inner, ctx)
        {
            reject_reserved_ident(&loop_var, ctx, "mut-iter tuple-arr2d var")?;
            let arr = lower_expr(inner, ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            let stage_ty = ValueType::TupleArrArr2D(e, a_n, b_n, c_n);
            ctx.record_local_rebind(&loop_var);
            ctx.var_types.insert(loop_var.clone(), stage_ty);
            ctx.mut_ref_aliases
                .insert(loop_var, (stage_ty, format!("{arr}[__cur_{lid}]")));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap);
            let inner_body = inner_res?;
            return Ok(format!(
                "{pad}let __idx_{lid}: u64 = 0u64\n\
                 {pad}while __idx_{lid} < {outer_n}u64 {{\n\
                 {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                 {pad}    __idx_{lid} += 1u64\n\
                 {inner_body}\
                 {pad}}}\n"
            ));
        }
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
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let use_in_place_alias = ValueType::Elem(elem_ty).contains_heap(&ctx.helpers);
            let saved_writeback = if use_in_place_alias {
                ctx.loop_writeback.take()
            } else {
                ctx.loop_writeback
                    .replace((format!("{arr}[__cur_{lid}]"), loop_var.clone()))
            };

            ctx.record_local_rebind(&loop_var);
            ctx.var_types
                .insert(loop_var.clone(), ValueType::Elem(elem_ty));
            if use_in_place_alias {
                ctx.mut_ref_aliases.insert(
                    loop_var.clone(),
                    (ValueType::Elem(elem_ty), format!("{arr}[__cur_{lid}]")),
                );
            }
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);

            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner_body = inner_res?;
            if use_in_place_alias {
                return Ok(format!(
                    "{pad}let __idx_{lid}: u64 = 0u64\n\
                     {pad}while __idx_{lid} < {n}u64 {{\n\
                     {pad}    let __cur_{lid}: u64 = __idx_{lid}\n\
                     {pad}    __idx_{lid} += 1u64\n\
                     {inner_body}\
                     {pad}}}\n"
                ));
            }
            let ety_name = elem_ty.blood_name(&ctx.helpers);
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
        // `for phase in self.phase.iter_mut().flatten() { ... }` (2D array flatten with writeback)
        if let Expr::MethodCall(mc_flat) = &*fl.expr
            && mc_flat.method == "flatten"
            && mc_flat.args.is_empty()
            && let Expr::MethodCall(mc_im) = &*mc_flat.receiver
            && mc_im.method == "iter_mut"
            && mc_im.args.is_empty()
            && let Some(ValueType::Array2D(elem_ty, m, n)) = infer_expr_type(&mc_im.receiver, ctx)
        {
            if ValueType::Elem(elem_ty).contains_heap(&ctx.helpers) {
                return Err(LowerError::UnsupportedConstruct(
                    "mutable value-copy `iter_mut().flatten()` loop over heap-owning array elements is unsupported"
                        .into(),
                ));
            }
            if block_contains_loop_ctrl(&fl.body, true, true) {
                return Err(LowerError::UnsupportedConstruct(
                    "`break`/`continue` inside `iter_mut().flatten()` writeback loop is not supported"
                        .into(),
                ));
            }
            reject_reserved_ident(&loop_var, ctx, "flattened loop variable")?;
            let arr = lower_expr(&mc_im.receiver, ctx, None)?;
            let ety_name = elem_ty.blood_name(&ctx.helpers);
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx
                .loop_writeback
                .replace((format!("{arr}[__fc0_{lid}][__fc1_{lid}]"), loop_var.clone()));
            ctx.record_local_rebind(&loop_var);
            ctx.var_types
                .insert(loop_var.clone(), ValueType::Elem(elem_ty));
            let inner_res = lower_block(&fl.body, ctx, indent + 2, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner_body = inner_res?;
            return Ok(format!(
                "{pad}let __fi0_{lid}: u64 = 0u64\n\
                 {pad}while __fi0_{lid} < {n}u64 {{\n\
                 {pad}    let __fc0_{lid}: u64 = __fi0_{lid}\n\
                 {pad}    __fi0_{lid} += 1u64\n\
                 {pad}    let __fi1_{lid}: u64 = 0u64\n\
                 {pad}    while __fi1_{lid} < {m}u64 {{\n\
                 {pad}        let __fc1_{lid}: u64 = __fi1_{lid}\n\
                 {pad}        __fi1_{lid} += 1u64\n\
                 {pad}        let {loop_var}: {ety_name} = {arr}[__fc0_{lid}][__fc1_{lid}]\n\
                 {inner_body}\
                 {pad}        {arr}[__fc0_{lid}][__fc1_{lid}] = {loop_var}\n\
                 {pad}    }}\n\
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
            if block_contains_loop_ctrl(&fl.body, true, true) {
                return Err(LowerError::UnsupportedConstruct(
                    "`break`/`continue` inside `as_flattened_mut().as_flattened_mut()` writeback loop is not supported"
                        .into(),
                ));
            }
            reject_reserved_ident(&loop_var, ctx, "flattened loop variable")?;
            let arr = lower_expr(&mc_inner.receiver, ctx, None)?;
            let ety_name = elem_ty.blood_name(&ctx.helpers);
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.replace((
                format!("{arr}[__fc0_{lid}][__fc1_{lid}][__fc2_{lid}]"),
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
                 {pad}    let __fc0_{lid}: u64 = __fi0_{lid}\n\
                 {pad}    __fi0_{lid} += 1u64\n\
                 {pad}    let __fi1_{lid}: u64 = 0u64\n\
                 {pad}    while __fi1_{lid} < {m}u64 {{\n\
                 {pad}        let __fc1_{lid}: u64 = __fi1_{lid}\n\
                 {pad}        __fi1_{lid} += 1u64\n\
                 {pad}        let __fi2_{lid}: u64 = 0u64\n\
                 {pad}        while __fi2_{lid} < {k}u64 {{\n\
                 {pad}            let __fc2_{lid}: u64 = __fi2_{lid}\n\
                 {pad}            __fi2_{lid} += 1u64\n\
                 {pad}            let {loop_var}: {ety_name} = {arr}[__fc0_{lid}][__fc1_{lid}][__fc2_{lid}]\n\
                 {inner_body}\
                 {pad}            {arr}[__fc0_{lid}][__fc1_{lid}][__fc2_{lid}] = {loop_var}\n\
                 {pad}        }}\n\
                 {pad}    }}\n\
                 {pad}}}\n"
            ));
        }
        if let Expr::Reference(ExprReference {
            mutability,
            expr: inner,
            ..
        }) = &*fl.expr
            && let Some(ValueType::Array2D(elem_ty, inner_m, outer_n)) = infer_expr_type(inner, ctx)
        {
            let row_ty = ValueType::Array(elem_ty, inner_m);
            let use_in_place_alias = mutability.is_some() && row_ty.contains_heap(&ctx.helpers);
            if mutability.is_some()
                && !use_in_place_alias
                && block_contains_loop_ctrl(&fl.body, true, true)
            {
                return Err(LowerError::UnsupportedConstruct(
                    "`break`/`continue` inside mutable 2D array writeback loop is not supported"
                        .into(),
                ));
            }
            reject_reserved_ident(&loop_var, ctx, "2d-row loop variable")?;
            let arr = lower_expr(inner, ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_writeback = if use_in_place_alias {
                ctx.loop_writeback.take()
            } else if mutability.is_some() {
                ctx.loop_writeback
                    .replace((format!("{arr}[__rc_{lid}]"), loop_var.clone()))
            } else {
                ctx.loop_writeback.take()
            };
            ctx.record_local_rebind(&loop_var);
            ctx.var_types.insert(loop_var.clone(), row_ty);
            if use_in_place_alias {
                ctx.mut_ref_aliases
                    .insert(loop_var.clone(), (row_ty, format!("{arr}[__rc_{lid}]")));
            }
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner_body = inner_res?;
            if use_in_place_alias {
                return Ok(format!(
                    "{pad}let __ri_{lid}: u64 = 0u64\n\
                     {pad}while __ri_{lid} < {outer_n}u64 {{\n\
                     {pad}    let __rc_{lid}: u64 = __ri_{lid}\n\
                     {pad}    __ri_{lid} += 1u64\n\
                     {inner_body}\
                     {pad}}}\n"
                ));
            }
            let row_ty_s = row_ty.blood_name(&ctx.helpers);
            let writeback_line = if mutability.is_some() {
                format!("{pad}    {arr}[__rc_{lid}] = {loop_var}\n")
            } else {
                String::new()
            };
            return Ok(format!(
                "{pad}let __ri_{lid}: u64 = 0u64\n\
                 {pad}while __ri_{lid} < {outer_n}u64 {{\n\
                 {pad}    let __rc_{lid}: u64 = __ri_{lid}\n\
                 {pad}    __ri_{lid} += 1u64\n\
                 {pad}    let {loop_var}: {row_ty_s} = {arr}[__rc_{lid}]\n\
                 {inner_body}{writeback_line}\
                 {pad}}}\n"
            ));
        }
        if let Expr::Reference(ExprReference {
            mutability,
            expr: inner,
            ..
        }) = &*fl.expr
            && let Some(ValueType::Array(ElemType::Ring, n)) = infer_expr_type(inner, ctx)
        {
            if mutability.is_none() {
                // Immutable iteration over `[Ring; N]` (e.g., `for line in &self.lines { line.read_glide(...); }`)
                reject_reserved_ident(&loop_var, ctx, "ring-iter loop variable")?;
                let arr = lower_expr(inner, ctx, None)?;
                let lid = ctx.alloc_loop_id();
                let snap = ctx.snapshot_scope();
                ctx.record_local_rebind(&loop_var);
                ctx.var_types
                    .insert(loop_var.clone(), ValueType::Elem(ElemType::Ring));
                let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
                ctx.restore_scope(snap);
                let inner_body = inner_res?;
                return Ok(format!(
                    "{pad}let __ri_{lid}: u64 = 0u64\n\
                     {pad}while __ri_{lid} < {n}u64 {{\n\
                     {pad}    let __rc_{lid}: u64 = __ri_{lid}\n\
                     {pad}    __ri_{lid} += 1u64\n\
                     {pad}    let {loop_var}: Ring = {arr}[__rc_{lid}]\n\
                     {inner_body}\
                     {pad}}}\n"
                ));
            }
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
        // By-value iteration over fixed-size non-heap array: `for weight in weights { ... }`
        if let Some(ValueType::Array(elem_ty, n)) = infer_expr_type(&fl.expr, ctx) {
            if ValueType::Elem(elem_ty).contains_heap(&ctx.helpers) {
                return Err(LowerError::UnsupportedConstruct(
                    "by-value `for` loop over fixed array of heap-owning elements is unsupported"
                        .into(),
                ));
            }
            reject_reserved_ident(&loop_var, ctx, "array-value loop variable")?;
            let arr_s = lower_expr(&fl.expr, ctx, Some(ValueType::Array(elem_ty, n)))?;
            let ety_name = elem_ty.blood_name(&ctx.helpers);
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.take();
            ctx.record_local_rebind(&loop_var);
            ctx.var_types
                .insert(loop_var.clone(), ValueType::Elem(elem_ty));
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner_body = inner_res?;
            return Ok(format!(
                "{pad}let __va_{lid} = {arr_s}\n\
                 {pad}let __vi_{lid}: u64 = 0u64\n\
                 {pad}while __vi_{lid} < {n}u64 {{\n\
                 {pad}    let __vc_{lid}: u64 = __vi_{lid}\n\
                 {pad}    __vi_{lid} += 1u64\n\
                 {pad}    let {loop_var}: {ety_name} = __va_{lid}[__vc_{lid}]\n\
                 {inner_body}\
                 {pad}}}\n"
            ));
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
            let snap = ctx.snapshot_scope();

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
            ctx.restore_scope(snap);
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
        if block_contains_loop_ctrl(&fl.body, true, true) {
            return Err(LowerError::UnsupportedConstruct(
                "`break`/`continue` inside unrolled 2-tuple array loop is not supported".into(),
            ));
        }
        let a_name = a_pat.ident.to_string();
        let b_name = b_pat.ident.to_string();
        reject_reserved_ident(&a_name, ctx, "tuple loop binding")?;
        reject_reserved_ident(&b_name, ctx, "tuple loop binding")?;
        let mut s = String::new();
        for el in &arr.elems {
            let Expr::Tuple(tup) = el else { unreachable!() };
            let ta = infer_expr_type(&tup.elems[0], ctx).unwrap_or(ValueType::Elem(ElemType::U64));
            let tb = infer_expr_type(&tup.elems[1], ctx).unwrap_or_else(|| {
                if matches!(
                    &tup.elems[1],
                    Expr::Lit(ExprLit {
                        lit: Lit::Int(_),
                        ..
                    })
                ) {
                    ValueType::Elem(ElemType::U64)
                } else {
                    ValueType::Elem(ElemType::F32)
                }
            });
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

    // `for id in [1, 2, 5, 6] { ... }` — fixed array literal loop (unrolled with lexical scope)
    if let Expr::Array(arr) = &*fl.expr {
        let var_opt: Option<String> = match &*fl.pat {
            Pat::Ident(PatIdent { ident, .. }) => Some(ident.to_string()),
            Pat::Wild(_) => None,
            _ => {
                return Err(LowerError::UnsupportedConstruct(
                    "complex array-literal `for` pattern".into(),
                ));
            }
        };
        if let Some(var) = &var_opt {
            reject_reserved_ident(var, ctx, "array-literal loop variable")?;
        }
        let elem_ty = arr
            .elems
            .first()
            .and_then(|e| infer_expr_type(e, ctx))
            .unwrap_or(ValueType::Elem(ElemType::U64));
        let elem_blood = elem_ty.blood_name(&ctx.helpers);
        let mut out = String::new();
        for el in &arr.elems {
            let el_s = lower_expr(el, ctx, Some(elem_ty))?;
            let snap = ctx.snapshot_scope();
            let saved_writeback = ctx.loop_writeback.take();
            if let Some(var) = &var_opt {
                ctx.record_local_rebind(var);
                ctx.var_types.insert(var.clone(), elem_ty);
            }
            let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
            ctx.loop_writeback = saved_writeback;
            ctx.restore_scope(snap);
            let inner = inner_res?;
            writeln!(out, "{pad}{{").unwrap();
            if let Some(var) = &var_opt {
                writeln!(out, "{pad}    let {var}: {elem_blood} = {el_s}").unwrap();
            }
            out.push_str(&inner);
            writeln!(out, "{pad}}}").unwrap();
        }
        return Ok(out);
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
    let is_i64_range = infer_expr_type(start, ctx) == Some(ValueType::Elem(ElemType::I64))
        || infer_expr_type(end, ctx) == Some(ValueType::Elem(ElemType::I64));
    let is_i32_range = !is_i64_range
        && (matches!(
            start.as_ref(),
            Expr::Unary(ExprUnary {
                op: UnOp::Neg(_),
                ..
            })
        ) || matches!(
            end.as_ref(),
            Expr::Unary(ExprUnary {
                op: UnOp::Neg(_),
                ..
            })
        ) || infer_expr_type(start, ctx) == Some(ValueType::Elem(ElemType::I32))
            || infer_expr_type(end, ctx) == Some(ValueType::Elem(ElemType::I32)));
    let is_signed_range = is_i64_range || is_i32_range;
    let (idx_elem, idx_blood, one_lit) = if is_i64_range {
        (ElemType::I64, "i64", "1i64")
    } else if is_i32_range {
        (ElemType::I32, "i32", "1i32")
    } else {
        (ElemType::U64, "u64", "1u64")
    };
    let start_s = lower_expr(start, ctx, Some(ValueType::Elem(idx_elem)))?;
    let end_s =
        if !is_signed_range && ctx.current_fn_is_process_planar && is_frames_len_init(end, ctx) {
            "frames".to_string()
        } else {
            lower_expr(end, ctx, Some(ValueType::Elem(idx_elem)))?
        };
    if let Some(var) = &var_opt {
        reject_reserved_ident(var, ctx, "loop variable")?;
    }
    let lid = ctx.alloc_loop_id();
    let snap = ctx.snapshot_scope();
    let saved_writeback = ctx.loop_writeback.take();
    if let Some(var) = &var_opt {
        ctx.record_local_rebind(var);
        ctx.var_types.insert(var.clone(), ValueType::Elem(idx_elem));
    }
    let inner_res = lower_block(&fl.body, ctx, indent + 1, None);
    ctx.loop_writeback = saved_writeback;
    ctx.restore_scope(snap);
    let inner = inner_res?;
    let bind_line = match &var_opt {
        Some(var) => format!("{pad}    let {var}: {idx_blood} = __idx_{lid}\n"),
        None => String::new(),
    };
    // Evaluate `start` BEFORE `end` in the ENCLOSING environment into collision-free
    // temporaries (`__start_<id>`, `__end_<id>`), advance a private counter `__idx_<id>`
    // BEFORE running the body (so body-local shadowing of `{var}` cannot corrupt it),
    // and scope `{var}` strictly to the loop body.
    match limits {
        RangeLimits::HalfOpen(_) => Ok(format!(
            "{pad}let __start_{lid}: {idx_blood} = {start_s}\n\
             {pad}let __end_{lid}: {idx_blood} = {end_s}\n\
             {pad}let __idx_{lid}: {idx_blood} = __start_{lid}\n\
             {pad}while __idx_{lid} < __end_{lid} {{\n\
             {bind_line}\
             {pad}    __idx_{lid} += {one_lit}\n\
             {inner}\
             {pad}}}\n"
        )),
        RangeLimits::Closed(_) => Ok(format!(
            "{pad}let __start_{lid}: {idx_blood} = {start_s}\n\
             {pad}let __end_{lid}: {idx_blood} = {end_s}\n\
             {pad}let __idx_{lid}: {idx_blood} = __start_{lid}\n\
             {pad}let __more_{lid}: bool = __start_{lid} <= __end_{lid}\n\
             {pad}while __more_{lid} {{\n\
             {bind_line}\
             {pad}    if __idx_{lid} == __end_{lid} {{ __more_{lid} = false }} else {{ __idx_{lid} += {one_lit} }}\n\
             {inner}\
             {pad}}}\n"
        )),
    }
}
