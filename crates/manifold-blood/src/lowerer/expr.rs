use std::collections::HashSet;

use syn::{
    BinOp, Expr, ExprBinary, ExprBlock, ExprCall, ExprCast, ExprClosure, ExprField, ExprIndex,
    ExprLit, ExprMacro, ExprParen, ExprPath, ExprReference, ExprRepeat, ExprReturn, ExprStruct,
    ExprTuple, ExprUnary, Lit, Member, Pat, Stmt, UnOp,
};

use super::*;

pub(super) fn lower_expr(
    expr: &Expr,
    ctx: &mut EmitCtx,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    let is_direct_fn_tail = std::mem::replace(&mut ctx.in_fn_tail_expr, false);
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
                    } else if let Some(ValueType::OptArray(elem, n)) = expected {
                        let z = elem.default_zero_blood(&ctx.helpers).ok_or_else(|| {
                            LowerError::UnsupportedConstruct(
                                "Option<[T; N]> cannot synthesize zero placeholder".into(),
                            )
                        })?;
                        Ok(format!("(false, [{z}; {n}])"))
                    } else if expected == Some(ValueType::OptU8) {
                        Ok("(false, 0u8)".to_string())
                    } else if expected == Some(ValueType::OptU64) {
                        Ok("(false, 0u64)".to_string())
                    } else if expected == Some(ValueType::OptF64) {
                        Ok("(false, 0.0)".to_string())
                    } else {
                        Ok("(false, 0.0f32)".to_string())
                    }
                }
                "EventKind::AllNotesOff" => {
                    Ok("EventKind { kind: 2u32, a: 0u32, b: 0u32, c: 0u32, value: 0.0f32 }".into())
                }
                "EventKind::Panic" => Ok(
                    "EventKind { kind: 11u32, a: 0u32, b: 0u32, c: 0u32, value: 0.0f32 }".into(),
                ),
                "std::f32::consts::FRAC_1_SQRT_2" | "FRAC_1_SQRT_2" => Ok("FRAC_1_SQRT_2".into()),
                "std::f32::consts::FRAC_1_PI" | "FRAC_1_PI" => Ok("FRAC_1_PI_F32".into()),
                "std::f32::consts::FRAC_2_PI" | "FRAC_2_PI" => Ok("FRAC_2_PI_F32".into()),
                "std::f32::consts::FRAC_PI_2" | "FRAC_PI_2" => Ok("FRAC_PI_2_F32".into()),
                "std::f32::consts::FRAC_PI_4" | "FRAC_PI_4" => Ok("FRAC_PI_4_F32".into()),
                "f32::NAN" => Ok("(0.0f32 / 0.0f32)".into()),
                "f64::NAN" => Ok("(0.0 / 0.0)".into()),
                "f32::INFINITY" => Ok("(1.0f32 / 0.0f32)".into()),
                "f32::NEG_INFINITY" => Ok("(-1.0f32 / 0.0f32)".into()),
                "f64::INFINITY" => Ok("(1.0 / 0.0)".into()),
                "f64::NEG_INFINITY" => Ok("(-1.0 / 0.0)".into()),
                "f32::EPSILON" => Ok("1.1920929e-7f32".into()),
                "f64::EPSILON" => Ok("2.220446049250313e-16".into()),
                "f32::MAX" => Ok("3.4028235e38f32".into()),
                "f32::MIN" => Ok("(-3.4028235e38f32)".into()),
                "f64::MAX" => Ok("1.7976931348623157e308".into()),
                "f64::MIN" => Ok("(-1.7976931348623157e308)".into()),
                "i32::MIN" => Ok("(-2147483647i32 - 1i32)".into()),
                "i32::MAX" => Ok("2147483647i32".into()),
                "i64::MIN" | "isize::MIN" => Ok("(-9223372036854775807i64 - 1i64)".into()),
                "i64::MAX" | "isize::MAX" => Ok("9223372036854775807i64".into()),
                "u32::MIN" => Ok("0u32".into()),
                "u32::MAX" => Ok("0xffff_ffffu32".into()),
                "u32::BITS" => Ok("32u32".into()),
                "usize::MIN" => Ok("0u64".into()),
                "usize::MAX" => Ok("0xffff_ffff_ffff_ffffu64".into()),
                "usize::BITS" | "u64::BITS" => Ok("64u32".into()),
                "u8::MIN" => Ok("0u8".into()),
                "u8::MAX" => Ok("255u8".into()),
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
                "std::f64::consts::FRAC_PI_2" => Ok("FRAC_PI_2_F64".into()),
                "std::f64::consts::FRAC_2_PI" => Ok("FRAC_2_PI_F64".into()),
                "Curve::Tanh" => Ok("CURVE_TANH".into()),
                "Curve::Tube" => Ok("CURVE_TUBE".into()),
                "Curve::Arctangent" => Ok("CURVE_ARCTANGENT".into()),
                "Curve::HardClip" => Ok("CURVE_HARD_CLIP".into()),
                "Curve::Fold" => Ok("CURVE_FOLD".into()),
                "Curve::Algebraic" => Ok("CURVE_ALGEBRAIC".into()),
                "Curve::SoftKnee" => Ok("CURVE_SOFT_KNEE".into()),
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
                        if let Some(&disc) =
                            ctx.enum_variants.get(&(segs[0].clone(), segs[1].clone()))
                        {
                            return Ok(format!("{disc}u8"));
                        }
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
                        && ctx.current_fn_is_process_planar
                        && let Some((buf, idx_s)) = ctx.deref_out_bindings.get(&segs[0])
                    {
                        return Ok(format!("{buf}.read_at({idx_s})"));
                    }
                    if segs.len() == 1
                        && let Some((buf, idx_s)) = ctx.deref_f32buf_bindings.get(&segs[0])
                    {
                        return Ok(format!("f32_buf_get({buf}, {idx_s})"));
                    }
                    if segs.len() == 1
                        && let Some((_, place_expr)) = ctx.mut_ref_aliases.get(&segs[0])
                    {
                        return Ok(place_expr.clone());
                    }
                    if segs.len() == 1
                        && let Some(renamed) = ctx.local_renames.get(&segs[0])
                    {
                        return Ok(renamed.clone());
                    }
                    if segs.len() == 1
                        && !ctx.var_types.contains_key(&segs[0])
                        && !ctx.const_types.contains_key(&segs[0])
                        && let Some(&cval) = ctx.int_consts.get(&segs[0])
                    {
                        return Ok(format!("{cval}u64"));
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
            ctx.in_fn_tail_expr = is_direct_fn_tail;
            let res = lower_expr(inner, ctx, expected);
            ctx.in_fn_tail_expr = false;
            Ok(format!("({})", res?))
        }
        Expr::Reference(ExprReference { expr: inner, .. }) => {
            if let Some(ValueType::StaticSlice(elem, cap)) = expected
                && let Expr::Array(arr) = &**inner
            {
                if arr.elems.len() > cap {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "static slice literal len {} exceeds capacity {cap}",
                        arr.elems.len()
                    )));
                }
                let zero = elem.default_zero_blood(&ctx.helpers).ok_or_else(|| {
                    LowerError::UnsupportedConstruct(
                        "static slice element has no zero placeholder".into(),
                    )
                })?;
                let mut items = Vec::with_capacity(cap);
                for el in &arr.elems {
                    items.push(lower_expr(el, ctx, Some(ValueType::Elem(elem)))?);
                }
                while items.len() < cap {
                    items.push(zero.clone());
                }
                return Ok(format!("([{}], {}u64)", items.join(", "), arr.elems.len()));
            }
            lower_expr(inner, ctx, expected)
        }
        Expr::Unary(ExprUnary {
            op, expr: inner, ..
        }) => match op {
            UnOp::Deref(_) => {
                if let Some(ident) = expr_ident_name(inner) {
                    if ctx.current_fn_is_process_planar
                        && let Some((buf, idx_s)) = ctx.deref_out_bindings.get(&ident).cloned()
                    {
                        return Ok(format!("{buf}.read_at({idx_s})"));
                    }
                    if let Some((row_s, idx_s, _)) = ctx.deref_row_bindings.get(&ident).cloned() {
                        return Ok(format!("{row_s}[{idx_s}]"));
                    }
                    if let Some((buf, idx_s)) = ctx.deref_f32buf_bindings.get(&ident).cloned() {
                        return Ok(format!("f32_buf_get({buf}, {idx_s})"));
                    }
                }
                lower_expr(inner, ctx, expected)
            }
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
                    Some(ElemType::U16) => Ok(format!(
                        "(({}) ^ 65535u16)",
                        lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::U16)))?
                    )),
                    Some(ElemType::I32) => Ok(format!(
                        "(({}) ^ (-1i32))",
                        lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::I32)))?
                    )),
                    Some(ElemType::I64) => Ok(format!(
                        "(({}) ^ (-1i64))",
                        lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::I64)))?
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
            // Same-file helper struct equality / inequality (`before == *goal`)
            if matches!(op, BinOp::Eq(_) | BinOp::Ne(_))
                && let Some(ValueType::Elem(ElemType::Helper(hidx))) = infer_expr_type(left, ctx)
                && infer_expr_type(right, ctx) == Some(ValueType::Elem(ElemType::Helper(hidx)))
            {
                fn emit_value_eq(
                    lhs: &str,
                    rhs: &str,
                    vt: ValueType,
                    helpers: &[HelperStructInfo],
                    checks: &mut Vec<String>,
                ) -> Result<(), LowerError> {
                    match vt {
                        ValueType::Elem(
                            ElemType::F32
                            | ElemType::F64
                            | ElemType::I32
                            | ElemType::U32
                            | ElemType::U64
                            | ElemType::U8
                            | ElemType::U16
                            | ElemType::Bool,
                        ) => {
                            checks.push(format!("({lhs} == {rhs})"));
                            Ok(())
                        }
                        ValueType::Elem(ElemType::Helper(sub_idx)) => {
                            for (fname, fvt) in &helpers[sub_idx].fields {
                                emit_value_eq(
                                    &format!("{lhs}.{fname}"),
                                    &format!("{rhs}.{fname}"),
                                    *fvt,
                                    helpers,
                                    checks,
                                )?;
                            }
                            Ok(())
                        }
                        ValueType::Array(e, n) => {
                            for k in 0..n {
                                emit_value_eq(
                                    &format!("{lhs}[{k}u64]"),
                                    &format!("{rhs}[{k}u64]"),
                                    ValueType::Elem(e),
                                    helpers,
                                    checks,
                                )?;
                            }
                            Ok(())
                        }
                        _ => Err(LowerError::UnsupportedConstruct(format!(
                            "struct equality on non-scalar field type `{}`",
                            vt.blood_name(helpers)
                        ))),
                    }
                }
                let l_s = lower_expr(left, ctx, Some(ValueType::Elem(ElemType::Helper(hidx))))?;
                let r_s = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::Helper(hidx))))?;
                let lid = ctx.alloc_loop_id();
                let hname = ctx.helpers[hidx].name.clone();
                let mut checks = Vec::new();
                emit_value_eq(
                    &format!("__heql_{lid}"),
                    &format!("__heqr_{lid}"),
                    ValueType::Elem(ElemType::Helper(hidx)),
                    &ctx.helpers,
                    &mut checks,
                )?;
                let cmp = if checks.is_empty() {
                    "true".to_string()
                } else {
                    format!("({})", checks.join(" && "))
                };
                let final_cmp = if matches!(op, BinOp::Ne(_)) {
                    format!("!{cmp}")
                } else {
                    cmp
                };
                return Ok(format!(
                    "{{ let __heql_{lid}: {hname} = {l_s}\n\
                     let __heqr_{lid}: {hname} = {r_s}\n\
                     {final_cmp} }}"
                ));
            }
            // Option<u8> / Option<u64> / Option<f32> / Option<f64> equality / inequality
            if matches!(op, BinOp::Eq(_) | BinOp::Ne(_))
                && let Some(
                    opt_ty @ (ValueType::OptU8
                    | ValueType::OptU64
                    | ValueType::OptF32
                    | ValueType::OptF64),
                ) = infer_expr_type(left, ctx).or_else(|| infer_expr_type(right, ctx))
            {
                let l_s = lower_expr(left, ctx, Some(opt_ty))?;
                let r_s = lower_expr(right, ctx, Some(opt_ty))?;
                let lid = ctx.alloc_loop_id();
                let ty_name = opt_ty.blood_name(&ctx.helpers);
                let eq = format!(
                    "((__ol_{lid}.0 == __or_{lid}.0) && (!__ol_{lid}.0 || (__ol_{lid}.1 == __or_{lid}.1)))"
                );
                let res = if matches!(op, BinOp::Ne(_)) {
                    format!("!{eq}")
                } else {
                    eq
                };
                return Ok(format!(
                    "{{ let __ol_{lid}: {ty_name} = {l_s}\n\
                     let __or_{lid}: {ty_name} = {r_s}\n\
                     {res} }}"
                ));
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
            } else if matches!(op, BinOp::Shl(_) | BinOp::Shr(_)) {
                expected.or_else(|| infer_expr_type(left, ctx))
            } else if is_cmp_or_logic {
                infer_expr_type(left, ctx).or_else(|| infer_expr_type(right, ctx))
            } else {
                expected
                    .or_else(|| infer_expr_type(left, ctx))
                    .or_else(|| infer_expr_type(right, ctx))
            };
            let l = lower_expr(left, ctx, operand_ty)?;
            let rhs_expected = if matches!(op, BinOp::Shl(_) | BinOp::Shr(_)) {
                infer_expr_type(right, ctx).or(operand_ty)
            } else {
                operand_ty
            };
            let r_raw = lower_expr(right, ctx, rhs_expected)?;
            let r = if matches!(op, BinOp::Shl(_) | BinOp::Shr(_))
                && let Some(ValueType::Elem(lhs_e)) = operand_ty
                && let Some(rhs_vt) = infer_expr_type(right, ctx)
                && rhs_vt != ValueType::Elem(lhs_e)
            {
                match lhs_e {
                    ElemType::U8 => format!("({r_raw}).to_u8()"),
                    ElemType::U16 => format!("({r_raw}).to_u16()"),
                    ElemType::U32 => format!("({r_raw}).to_u32()"),
                    ElemType::I32 => format!("({r_raw}).to_i32()"),
                    ElemType::U64 => format!("({r_raw}).to_u64()"),
                    _ => r_raw,
                }
            } else {
                r_raw
            };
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
            match (src_ty, dst) {
                (Some(ValueType::Elem(ElemType::F32)), ElemType::U64) => {
                    return Ok(format!("f32_to_u64_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F64)), ElemType::U64) => {
                    return Ok(format!("f64_to_u64_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F32)), ElemType::U32) => {
                    return Ok(format!("f32_to_u32_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F64)), ElemType::U32) => {
                    return Ok(format!("f64_to_u32_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F32)), ElemType::U8) => {
                    return Ok(format!("f32_to_u8_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F64)), ElemType::U8) => {
                    return Ok(format!("f64_to_u8_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F32)), ElemType::U16) => {
                    return Ok(format!("f32_to_u16_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F64)), ElemType::U16) => {
                    return Ok(format!("f64_to_u16_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F32)), ElemType::I32) => {
                    return Ok(format!("f32_to_i32_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F64)), ElemType::I32) => {
                    return Ok(format!("f64_to_i32_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F32)), ElemType::I64) => {
                    return Ok(format!("f32_to_i64_sat({e})"));
                }
                (Some(ValueType::Elem(ElemType::F64)), ElemType::I64) => {
                    return Ok(format!("f64_to_i64_sat({e})"));
                }
                _ => {}
            }
            let conv = match dst {
                ElemType::F32 => "to_f32",
                ElemType::F64 => "to_f64",
                ElemType::U8 => "to_u8",
                ElemType::U16 => "to_u16",
                ElemType::U32 => "to_u32",
                ElemType::I32 => "to_i32",
                ElemType::I64 => "to_i64",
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
        Expr::If(if_expr) => {
            ctx.in_fn_tail_expr = is_direct_fn_tail;
            let res = lower_if(if_expr, ctx, 1, expected);
            ctx.in_fn_tail_expr = false;
            res
        }
        Expr::Match(m) => {
            ctx.in_fn_tail_expr = is_direct_fn_tail;
            let res = lower_match_stmt(m, ctx, 2, expected);
            ctx.in_fn_tail_expr = false;
            Ok(format!("{{\n{}    }}", res?))
        }
        Expr::Struct(ExprStruct {
            path, fields, rest, ..
        }) => {
            let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
            if segs.len() == 2 && segs[0] == "EventKind" {
                let mut f_map: HashMap<String, &Expr> = HashMap::new();
                for fv in fields {
                    if let Member::Named(id) = &fv.member {
                        f_map.insert(id.to_string(), &fv.expr);
                    }
                }
                let lower_u32 =
                    |name: &str, ty: ElemType, ctx: &mut EmitCtx| -> Result<String, LowerError> {
                        let e = f_map.get(name).ok_or_else(|| {
                            LowerError::UnsupportedConstruct(format!(
                                "EventKind::{} missing field `{name}`",
                                segs[1]
                            ))
                        })?;
                        let s = lower_expr(e, ctx, Some(ValueType::Elem(ty)))?;
                        if ty == ElemType::U32 {
                            Ok(s)
                        } else {
                            Ok(format!("({s}).to_u32()"))
                        }
                    };
                return match segs[1].as_str() {
                    "NoteOn" => {
                        let ch = lower_u32("channel", ElemType::U8, ctx)?;
                        let note = lower_u32("note", ElemType::U8, ctx)?;
                        let vel = lower_u32("velocity", ElemType::U8, ctx)?;
                        Ok(format!(
                            "EventKind {{ kind: 0u32, a: {ch}, b: {note}, c: {vel}, value: 0.0f32 }}"
                        ))
                    }
                    "NoteOff" => {
                        let ch = lower_u32("channel", ElemType::U8, ctx)?;
                        let note = lower_u32("note", ElemType::U8, ctx)?;
                        Ok(format!(
                            "EventKind {{ kind: 1u32, a: {ch}, b: {note}, c: 0u32, value: 0.0f32 }}"
                        ))
                    }
                    "PitchBend" => {
                        let ch = lower_u32("channel", ElemType::U8, ctx)?;
                        let val = lower_u32("value", ElemType::U16, ctx)?;
                        Ok(format!(
                            "EventKind {{ kind: 3u32, a: {ch}, b: {val}, c: 0u32, value: 0.0f32 }}"
                        ))
                    }
                    "ControlChange" => {
                        let ch = lower_u32("channel", ElemType::U8, ctx)?;
                        let cc = lower_u32("controller", ElemType::U8, ctx)?;
                        let val = lower_u32("value", ElemType::U8, ctx)?;
                        Ok(format!(
                            "EventKind {{ kind: 4u32, a: {ch}, b: {cc}, c: {val}, value: 0.0f32 }}"
                        ))
                    }
                    "ChannelPressure" => {
                        let ch = lower_u32("channel", ElemType::U8, ctx)?;
                        let p = lower_u32("pressure", ElemType::U8, ctx)?;
                        Ok(format!(
                            "EventKind {{ kind: 6u32, a: {ch}, b: {p}, c: 0u32, value: 0.0f32 }}"
                        ))
                    }
                    "PolyPressure" => {
                        let ch = lower_u32("channel", ElemType::U8, ctx)?;
                        let note = lower_u32("note", ElemType::U8, ctx)?;
                        let p = lower_u32("pressure", ElemType::U8, ctx)?;
                        Ok(format!(
                            "EventKind {{ kind: 7u32, a: {ch}, b: {note}, c: {p}, value: 0.0f32 }}"
                        ))
                    }
                    other => Err(LowerError::UnsupportedConstruct(format!(
                        "EventKind::{other} struct literal"
                    ))),
                };
            }
            let target_seg = path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default();
            let builtin_fields: Option<(&str, Vec<(&str, ValueType)>)> = match target_seg.as_str() {
                "Partial" => Some((
                    "Partial",
                    vec![
                        ("frequency", ValueType::Elem(ElemType::F32)),
                        ("amplitude", ValueType::Elem(ElemType::F32)),
                        ("phase", ValueType::Elem(ElemType::F32)),
                        ("decay_rate", ValueType::Elem(ElemType::F32)),
                    ],
                )),
                "PartialSet" => Some((
                    "PartialSet",
                    vec![
                        ("fundamental", ValueType::Elem(ElemType::F32)),
                        ("count", ValueType::Elem(ElemType::U64)),
                        ("partials", ValueType::Array(ElemType::Partial, 32)),
                    ],
                )),
                "TemporalFrame" => Some((
                    "TemporalFrame",
                    vec![
                        ("position", ValueType::Elem(ElemType::F32)),
                        ("source_start", ValueType::Elem(ElemType::U64)),
                        ("rms", ValueType::Elem(ElemType::F32)),
                        ("brightness", ValueType::Elem(ElemType::F32)),
                        ("partials", ValueType::Elem(ElemType::PartialSet)),
                    ],
                )),
                "SpectralShape" => Some((
                    "SpectralShape",
                    vec![
                        ("stretch", ValueType::Elem(ElemType::F32)),
                        ("tilt_mode", ValueType::Elem(ElemType::U8)),
                    ],
                )),
                "MorphRecipe" => Some((
                    "MorphRecipe",
                    vec![
                        ("position", ValueType::Elem(ElemType::F32)),
                        ("depth", ValueType::Elem(ElemType::F32)),
                        ("curve", ValueType::Elem(ElemType::U8)),
                    ],
                )),
                _ => None,
            };
            let (target_name, target_fields, ordered_field_names): (
                String,
                HashMap<String, ValueType>,
                Vec<String>,
            ) = if let Some((bname, bfields)) = builtin_fields {
                let ord = bfields.iter().map(|(n, _)| (*n).to_string()).collect();
                let map = bfields
                    .into_iter()
                    .map(|(n, t)| (n.to_string(), t))
                    .collect();
                (bname.to_string(), map, ord)
            } else if target_seg == "Self" {
                let ord = if let Some(hidx) = ctx.active_helper_struct {
                    ctx.helpers[hidx]
                        .fields
                        .iter()
                        .map(|(n, _)| n.clone())
                        .collect()
                } else {
                    ctx.field_names.clone()
                };
                (
                    ctx.current_self_struct_name().to_string(),
                    ctx.current_self_field_types().clone(),
                    ord,
                )
            } else if target_seg == ctx.struct_name {
                (
                    ctx.struct_name.clone(),
                    ctx.field_types.clone(),
                    ctx.field_names.clone(),
                )
            } else if let Some(&hidx) = ctx.helper_map.get(&target_seg) {
                (
                    ctx.helpers[hidx].name.clone(),
                    ctx.helpers[hidx].field_types.clone(),
                    ctx.helpers[hidx]
                        .fields
                        .iter()
                        .map(|(n, _)| n.clone())
                        .collect(),
                )
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "struct literal `{target_seg}`"
                )));
            };
            let is_ctor_self_struct = target_name == ctx.current_self_struct_name();
            let target_owns_heap = if is_ctor_self_struct {
                ctx.current_self_owns_heap()
            } else {
                ctx.helper_map
                    .get(&target_name)
                    .is_some_and(|&hidx| ctx.helpers[hidx].owns_heap)
            };
            if rest.is_some() && target_owns_heap {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "struct update `..base` on heap-owning `{target_name}` is unsupported"
                )));
            }
            if is_ctor_self_struct && target_owns_heap && (!ctx.in_ctor || !ctx.in_ctor_return_expr)
            {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "discarded or non-returned heap-owning `{target_name}` construction would leak `RtMem`"
                )));
            }
            if !is_ctor_self_struct
                && target_owns_heap
                && (!ctx.in_ctor || !ctx.in_primary_struct_field_init)
            {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "heap-owning helper literal `{target_name}` is only allowed inside a constructor field initializer"
                )));
            }
            let saved_ctor_ret = std::mem::replace(&mut ctx.in_ctor_return_expr, false);
            let saved_outer_field_init = ctx.in_primary_struct_field_init;
            let mut explicit_fields: HashMap<String, String> = HashMap::new();
            let mut parts = Vec::new();
            for fv in fields {
                let Member::Named(id) = &fv.member else {
                    ctx.in_ctor_return_expr = saved_ctor_ret;
                    return Err(LowerError::UnsupportedConstruct(
                        "unnamed struct field init".into(),
                    ));
                };
                let fname = id.to_string();
                let fty = target_fields.get(&fname).copied();
                let field_allows_heap_init = ctx.in_ctor
                    && fty.is_some_and(|vt| vt.contains_heap(&ctx.helpers))
                    && ((is_ctor_self_struct && saved_ctor_ret)
                        || (!is_ctor_self_struct && saved_outer_field_init));
                let saved_init = std::mem::replace(
                    &mut ctx.in_primary_struct_field_init,
                    field_allows_heap_init,
                );
                let box_tf_len = if is_ctor_self_struct && ctx.active_helper_struct.is_none() {
                    ctx.fixed_box_tf_fields.get(&fname).copied()
                } else {
                    None
                };
                let saved_btf = std::mem::replace(&mut ctx.active_box_tf_len, box_tf_len);
                let val_res = lower_expr(&fv.expr, ctx, fty);
                ctx.active_box_tf_len = saved_btf;
                ctx.in_primary_struct_field_init = saved_init;
                let val = match val_res {
                    Ok(v) => v,
                    Err(e) => {
                        ctx.in_ctor_return_expr = saved_ctor_ret;
                        return Err(e);
                    }
                };
                if rest.is_some() {
                    explicit_fields.insert(fname, val);
                } else {
                    parts.push(format!("{fname}: {val}"));
                }
            }
            ctx.in_ctor_return_expr = saved_ctor_ret;
            if let Some(rest_expr) = rest {
                let rest_s = lower_expr(rest_expr, ctx, None)?;
                let lid = ctx.alloc_loop_id();
                let rtmp = format!("__sr_{lid}");
                let mut rest_parts = Vec::with_capacity(ordered_field_names.len());
                for fname in &ordered_field_names {
                    if let Some(v) = explicit_fields.remove(fname) {
                        rest_parts.push(format!("{fname}: {v}"));
                    } else {
                        rest_parts.push(format!("{fname}: {rtmp}.{fname}"));
                    }
                }
                if let Some(unknown) = explicit_fields.keys().next() {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unknown field `{unknown}` in struct update `{target_name} {{ ..base }}`"
                    )));
                }
                Ok(format!(
                    "{{ let {rtmp}: {target_name} = {rest_s}\n {target_name} {{ {} }} }}",
                    rest_parts.join(", ")
                ))
            } else {
                Ok(format!("{target_name} {{ {} }}", parts.join(", ")))
            }
        }
        Expr::Array(arr) => {
            let elem_ty = match expected {
                Some(ValueType::Array(e, _)) => Some(ValueType::Elem(e)),
                Some(ValueType::Array2D(e, inner_n, _)) => Some(ValueType::Array(e, inner_n)),
                Some(ValueType::ArrayTuple2(a, b, _)) => Some(ValueType::Tuple2(a, b)),
                Some(ValueType::ArrayTuple3(a, b, c, _)) => Some(ValueType::Tuple3(a, b, c)),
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
                Some(ValueType::ArrayTuple3(a, b, c, _)) => Some(ValueType::Tuple3(a, b, c)),
                Some(ValueType::ArrayTupleArr2D(e, a, b, c, _)) => {
                    Some(ValueType::TupleArrArr2D(e, a, b, c))
                }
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
                    (Some(ValueType::TupleArrElem(a, na, _)), 0) => Some(ValueType::Array(a, na)),
                    (Some(ValueType::TupleArrElem(_, _, b)), 1) => Some(ValueType::Elem(b)),
                    (Some(ValueType::TupleArrElem2(a, na, _, _)), 0) => {
                        Some(ValueType::Array(a, na))
                    }
                    (Some(ValueType::TupleArrElem2(_, _, b, _)), 1) => Some(ValueType::Elem(b)),
                    (Some(ValueType::TupleArrElem2(_, _, _, c)), 2) => Some(ValueType::Elem(c)),
                    (Some(ValueType::TupleArrArr2D(e, a, _, _)), 0) => Some(ValueType::Array(e, a)),
                    (Some(ValueType::TupleArrArr2D(e, _, b, c)), 1) => {
                        Some(ValueType::Array2D(e, b, c))
                    }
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
            if let Some(aname) = expr_ident_name(base)
                && let Some((arr_s, row_idx, _, _)) = ctx.disjoint_row_aliases.get(&aname).cloned()
            {
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!("{arr_s}[{row_idx}][{idx}]"));
            }
            if infer_expr_type(base, ctx) == Some(ValueType::Elem(ElemType::F32Buf)) {
                let b = lower_expr(base, ctx, None)?;
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!("f32_buf_get({b}, {idx})"));
            }
            if infer_expr_type(base, ctx) == Some(ValueType::Elem(ElemType::TemporalFrameBuf)) {
                let b = lower_expr(base, ctx, None)?;
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                if let Some(sname) = expr_ident_name(base)
                    && let Some(len_var) = ctx.slice_tf_params.get(&sname)
                {
                    return Ok(format!(
                        "temporal_frame_buf_get_bounded({b}, {idx}, {len_var})"
                    ));
                }
                return Ok(format!("temporal_frame_buf_get({b}, {idx})"));
            }
            if infer_expr_type(base, ctx) == Some(ValueType::Elem(ElemType::U64Buf)) {
                let b = lower_expr(base, ctx, None)?;
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!("u64_buf_get({b}, {idx})"));
            }
            if let Some(sname) = expr_ident_name(base)
                && let Some(len_var) = ctx.slice_f32_params.get(&sname).cloned()
            {
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let lid = ctx.alloc_loop_id();
                return Ok(format!(
                    "{{ let __si_{lid}: u64 = {idx}\n if __si_{lid} < {len_var} {{ {sname}.read_at(__si_{lid}) }} else {{ 0.0f32 }} }}"
                ));
            }
            if let Some(sname) = expr_ident_name(base)
                && let Some((arr_s, off_s, len_s, _)) = ctx
                    .slice_f32_views
                    .get(&sname)
                    .or_else(|| ctx.mut_slice_f32_views.get(&sname))
                    .cloned()
            {
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let lid = ctx.alloc_loop_id();
                return Ok(format!(
                    "{{ let __si_{lid}: u64 = {idx}\n if __si_{lid} < {len_s} {{ {arr_s}[{off_s} + __si_{lid}] }} else {{ 0.0f32 }} }}"
                ));
            }
            if let Some(ValueType::StaticSlice(elem, _)) = infer_expr_type(base, ctx) {
                let b = lower_expr(base, ctx, None)?;
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let zero = elem
                    .default_zero_blood(&ctx.helpers)
                    .unwrap_or_else(|| "0u8".to_string());
                let lid = ctx.alloc_loop_id();
                return Ok(format!(
                    "{{ let __ss_{lid} = {b}\n let __si_{lid}: u64 = {idx}\n if __si_{lid} < __ss_{lid}.1 {{ __ss_{lid}.0[__si_{lid}] }} else {{ {zero} }} }}"
                ));
            }
            let b = lower_expr(base, ctx, None)?;
            let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            Ok(format!("{b}[{idx}]"))
        }
        Expr::Call(ExprCall { func, args, .. }) => lower_call(func, args, ctx, expected),
        Expr::MethodCall(mc) => {
            ctx.in_fn_tail_expr = is_direct_fn_tail;
            let res = lower_method_call(mc, ctx, expected);
            ctx.in_fn_tail_expr = false;
            res
        }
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
            } else if mname == "vec" {
                if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                    return Err(LowerError::UnsupportedConstruct(
                        "`vec![fill; len]` is only allowed directly in a primary struct `F32Buf` field initializer inside `new()`".into(),
                    ));
                }
                // Support `vec![fill; len]` for preallocated fixed-capacity `F32Buf` fields.
                struct VecRepeatArgs {
                    val: Expr,
                    len: Expr,
                }
                impl syn::parse::Parse for VecRepeatArgs {
                    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
                        let val: Expr = input.parse()?;
                        let _semi: syn::Token![;] = input.parse()?;
                        let len: Expr = input.parse()?;
                        if !input.is_empty() {
                            return Err(input.error("unexpected trailing tokens in vec![val; len]"));
                        }
                        Ok(Self { val, len })
                    }
                }
                if let Ok(VecRepeatArgs { val, len }) =
                    syn::parse2::<VecRepeatArgs>(mac.tokens.clone())
                {
                    let is_u64_buf = expected == Some(ValueType::Elem(ElemType::U64Buf))
                        || (expected.is_none()
                            && infer_expr_type(&val, ctx) == Some(ValueType::Elem(ElemType::U64)));
                    let fill_ty = if is_u64_buf {
                        ElemType::U64
                    } else {
                        ElemType::F32
                    };
                    let saved_init =
                        std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
                    let fill_res = lower_expr(&val, ctx, Some(ValueType::Elem(fill_ty)));
                    let len_res = lower_expr(&len, ctx, Some(ValueType::Elem(ElemType::U64)));
                    ctx.in_primary_struct_field_init = saved_init;
                    let fill_s = fill_res?;
                    let len_s = len_res?;
                    if is_u64_buf {
                        Ok(format!("u64_buf_new({len_s}, {fill_s})"))
                    } else {
                        Ok(format!("f32_buf_new({len_s}, {fill_s})"))
                    }
                } else {
                    Err(LowerError::UnsupportedConstruct(
                        "`vec!` macro is only supported in `vec![fill; len]` form".into(),
                    ))
                }
            } else {
                Err(LowerError::UnsupportedConstruct(format!(
                    "expression macro `{mname}!`"
                )))
            }
        }
        Expr::Return(ExprReturn { expr: val, .. }) => {
            let ret_s = if let Some(v) = val {
                let prev_cr = std::mem::replace(&mut ctx.in_ctor_return_expr, ctx.in_ctor);
                let e_res = lower_expr(v, ctx, ctx.current_fn_ret_ty);
                ctx.in_ctor_return_expr = prev_cr;
                let e = e_res?;
                format!("return {e}")
            } else {
                "return".to_string()
            };
            if let Some((dst, src)) = &ctx.loop_writeback {
                Ok(format!("{{ {dst} = {src}\n {ret_s} }}"))
            } else {
                Ok(ret_s)
            }
        }
        Expr::Block(ExprBlock { block, .. }) => {
            ctx.in_fn_tail_expr = is_direct_fn_tail;
            let res = lower_block(block, ctx, 2, expected);
            ctx.in_fn_tail_expr = false;
            let body = res?;
            Ok(format!("{{\n{body}    }}"))
        }
        other => Err(LowerError::UnsupportedConstruct(format!(
            "expression variant `{}` not in lowered DSP subset",
            match other {
                Expr::Closure(_) => "Closure",
                Expr::While(_) => "While",
                Expr::ForLoop(_) => "ForLoop",
                Expr::Loop(_) => "Loop",
                Expr::Try(_) => "Try",
                Expr::Range(_) => "Range",
                Expr::Match(_) => "Match",
                Expr::Let(_) => "Let",
                Expr::Unsafe(_) => "Unsafe",
                Expr::Async(_) => "Async",
                Expr::Await(_) => "Await",
                _ => "other",
            }
        ))),
    }
}

pub(super) fn lower_call(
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
        for (pname, _, _, _) in &cl.params {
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
        let mut mut_binds: Vec<(String, ValueType, String)> = Vec::new();
        let mut mut_slice_binds: Vec<(String, String, String, String, usize)> = Vec::new();
        let mut mut_place_roots: Vec<String> = Vec::new();
        for ((pname, pty_opt, is_mut_ref, is_mut_slice), arg) in cl.params.iter().zip(args.iter()) {
            if *is_mut_slice {
                let inner = match arg {
                    Expr::Reference(ExprReference {
                        mutability: Some(_),
                        expr,
                        ..
                    }) => &**expr,
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "closure `{}` `&mut [f32]` arg must be `&mut <fixed_f32_array>`",
                            segs[0]
                        )));
                    }
                };
                if let Some(ValueType::Array(ElemType::F32, cap)) = infer_expr_type(inner, ctx)
                    && let Some(root_name) = expr_ident_name(inner)
                {
                    let place_s =
                        lower_expr(inner, ctx, Some(ValueType::Array(ElemType::F32, cap)))?;
                    mut_place_roots.push(root_name);
                    mut_slice_binds.push((
                        pname.clone(),
                        place_s,
                        "0u64".to_string(),
                        format!("{cap}u64"),
                        cap,
                    ));
                } else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "closure `{}` `&mut [f32]` arg must be a local `[f32; N]` place",
                        segs[0]
                    )));
                }
            } else if let Some(pty) = pty_opt {
                if *is_mut_ref {
                    let inner = match arg {
                        Expr::Reference(r) => &*r.expr,
                        other => other,
                    };
                    if let Some(root_name) = expr_place_root_ident(inner) {
                        mut_place_roots.push(root_name);
                    }
                    let place_s = lower_expr(inner, ctx, Some(*pty))?;
                    mut_binds.push((pname.clone(), *pty, place_s));
                } else {
                    let arg_val = lower_expr(arg, ctx, Some(*pty))?;
                    writeln!(
                        scalar_lets,
                        "let {pname}: {} = {arg_val}",
                        pty.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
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
        if !mut_place_roots.is_empty() {
            let mut closure_bound: HashSet<String> = cl
                .params
                .iter()
                .filter(|(_, pty_opt, is_mut_ref, is_mut_slice)| {
                    pty_opt.is_some() && !*is_mut_ref && !*is_mut_slice
                })
                .map(|(pname, _, _, _)| pname.clone())
                .collect();
            collect_bound_idents_expr(&cl.body, &mut closure_bound);
            for root in &mut_place_roots {
                if root != "self" && closure_bound.contains(root) {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "closure `{}` shadows caller mutable place `{root}`",
                        segs[0]
                    )));
                }
            }
        }

        let snap = ctx.snapshot_scope();
        let saved_in_closure = std::mem::replace(&mut ctx.in_closure_expansion, true);
        // Replace entire lexical scope with ONLY the closure's definition-site captures so
        // no call-site alias map can ever leak into the closure body.
        ctx.scope = FnScope {
            var_types: cl.captured_vars,
            local_renames: cl.captured_local_renames,
            input_buf_bindings: cl.captured_in_bufs,
            output_buf_bindings: cl.captured_out_bufs,
            shadowed_planar_args: cl.captured_shadowed_planar_args,
            key_planar_active: cl.captured_key_planar_active,
            ..FnScope::default()
        };
        for (pname, pty_opt, _, _) in &cl.params {
            ctx.record_local_rebind(pname);
            if let Some(pty) = pty_opt {
                ctx.var_types.insert(pname.clone(), *pty);
            } else {
                ctx.var_types.remove(pname);
            }
        }
        for (pname, pty, place_s) in mut_binds {
            ctx.mut_ref_aliases.insert(pname, (pty, place_s));
        }
        for (pname, ptr) in buf_binds {
            ctx.input_buf_bindings.insert(pname, ptr);
        }
        for (pname, place_s, off_s, len_s, cap) in mut_slice_binds {
            ctx.mut_slice_f32_views
                .insert(pname, (place_s, off_s, len_s, cap));
        }
        let body_res = lower_expr(&cl.body, ctx, expected.or(cl.ret_ty));
        ctx.restore_scope(snap);
        ctx.in_closure_expansion = saved_in_closure;
        let body_s = body_res?;
        if scalar_lets.is_empty() {
            return Ok(format!("{{ {body_s} }}"));
        }
        return Ok(format!("{{ {scalar_lets} {body_s} }}"));
    }

    // Check top-level slice free functions (on-demand monomorphization by slice storage + optional `const FLAG: bool`)
    if segs.len() == 1
        && let Some(slice_fn) = ctx.slice_free_fns.get(&segs[0]).cloned()
        && slice_fn.sig.inputs.len() == args.len()
    {
        let fname = &segs[0];
        let mut const_bool_bind: Option<(String, bool)> = None;
        if !slice_fn.sig.generics.params.is_empty() {
            if slice_fn.sig.generics.params.len() == 1
                && let syn::GenericParam::Const(cp) = &slice_fn.sig.generics.params[0]
                && type_summary(&cp.ty) == "bool"
                && let Some(last_seg) = path.segments.last()
                && let syn::PathArguments::AngleBracketed(ab) = &last_seg.arguments
                && ab.args.len() == 1
                && let syn::GenericArgument::Const(Expr::Lit(ExprLit {
                    lit: Lit::Bool(lb), ..
                })) = &ab.args[0]
            {
                let cname = cp.ident.to_string();
                if cname.starts_with("__") {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "slice free fn const bool generic param `{cname}` uses reserved `__` compiler temporary prefix"
                    )));
                }
                const_bool_bind = Some((cname, lb.value));
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "generic slice free function `{fname}` is unsupported"
                )));
            }
        }
        enum SliceParamKind {
            FixedArray(usize),
            F32Buf,
            MutF32Buf,
            U64Buf,
            TemporalFrameBuf,
            F32PairArray(usize),
            Value(ValueType),
        }
        let mut preamble = String::new();
        let mut call_args: Vec<String> = Vec::new();
        let mut spec_tags: Vec<String> = Vec::new();
        if let Some((_, bval)) = &const_bool_bind {
            spec_tags.push(if *bval {
                "t".to_string()
            } else {
                "f".to_string()
            });
        }
        let mut spec_params: Vec<(String, SliceParamKind)> = Vec::new();
        let mut uses_unsafe_ptr = false;

        for (p_arg, a_expr) in slice_fn.sig.inputs.iter().zip(args.iter()) {
            let FnArg::Typed(pt) = p_arg else {
                return Err(LowerError::UnsupportedConstruct(
                    "unexpected receiver in slice free function".into(),
                ));
            };
            let Pat::Ident(pi) = &*pt.pat else {
                return Err(LowerError::UnsupportedConstruct(
                    "complex param pattern in slice free function".into(),
                ));
            };
            let pname = pi.ident.to_string();
            if pname.starts_with("__") {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "slice free fn param `{pname}` uses reserved `__` compiler temporary prefix"
                )));
            }
            if let Some(elem_ty) = typed_slice_ref_elem(&pt.ty, true) {
                if type_summary(elem_ty) != "f32" {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported `&mut [{}]` param `{pname}` in slice free fn `{fname}`",
                        type_summary(elem_ty)
                    )));
                }
                let inner = match a_expr {
                    Expr::Reference(r) if r.mutability.is_some() => &*r.expr,
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "`&mut [f32]` arg to `{fname}` must be `&mut <F32Buf>`"
                        )));
                    }
                };
                if infer_expr_type(inner, ctx) != Some(ValueType::Elem(ElemType::F32Buf)) {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "`&mut [f32]` arg to `{fname}` must be an `F32Buf`"
                    )));
                }
                let buf_s = lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::F32Buf)))?;
                spec_tags.push("mbuf".to_string());
                spec_params.push((pname, SliceParamKind::MutF32Buf));
                call_args.push(buf_s);
                uses_unsafe_ptr = true;
            } else if let Some(elem_ty) = typed_slice_ref_elem(&pt.ty, false) {
                let inner = match a_expr {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                if matches!(type_summary(elem_ty).as_str(), "usize" | "u64") {
                    if infer_expr_type(inner, ctx) != Some(ValueType::Elem(ElemType::U64Buf)) {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "`&[usize]` arg to `{fname}` must be a `U64Buf`"
                        )));
                    }
                    let buf_s = lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::U64Buf)))?;
                    spec_tags.push("ubuf".to_string());
                    spec_params.push((pname, SliceParamKind::U64Buf));
                    call_args.push(buf_s);
                    uses_unsafe_ptr = true;
                    continue;
                }
                if is_f32_pair_type(elem_ty) {
                    let Some(ValueType::ArrayTuple2(ElemType::F32, ElemType::F32, cap)) =
                        infer_expr_type(inner, ctx)
                    else {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "`&[(f32, f32)]` arg to `{fname}` must be a fixed `[(f32, f32); N]` array"
                        )));
                    };
                    let arr_s = lower_expr(
                        inner,
                        ctx,
                        Some(ValueType::ArrayTuple2(ElemType::F32, ElemType::F32, cap)),
                    )?;
                    spec_tags.push(format!("p{cap}"));
                    spec_params.push((pname, SliceParamKind::F32PairArray(cap)));
                    call_args.push(arr_s);
                    continue;
                }
                if type_summary(elem_ty) == "TemporalFrame" {
                    let (base_e, len_opt) = match inner {
                        Expr::Index(ExprIndex { expr: b, index, .. }) => match &**index {
                            Expr::Range(syn::ExprRange {
                                start: None,
                                limits: syn::RangeLimits::HalfOpen(_),
                                end: Some(en_e),
                                ..
                            }) => (&**b, Some(&**en_e)),
                            _ => {
                                return Err(LowerError::UnsupportedConstruct(format!(
                                    "unsupported `&[TemporalFrame]` slice range arg to `{fname}`"
                                )));
                            }
                        },
                        other => (other, None),
                    };
                    if infer_expr_type(base_e, ctx)
                        != Some(ValueType::Elem(ElemType::TemporalFrameBuf))
                    {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "`&[TemporalFrame]` arg to `{fname}` must be a `TemporalFrameBuf` or prefix slice"
                        )));
                    }
                    let lid = ctx.alloc_loop_id();
                    let buf_s = lower_expr(
                        base_e,
                        ctx,
                        Some(ValueType::Elem(ElemType::TemporalFrameBuf)),
                    )?;
                    let btmp = format!("__stf_{lid}");
                    writeln!(preamble, "let {btmp}: TemporalFrameBuf = {buf_s}").unwrap();
                    let base_len_s = expr_ident_name(base_e)
                        .and_then(|n| ctx.slice_tf_params.get(&n).cloned())
                        .unwrap_or_else(|| format!("{btmp}.len"));
                    let len_s = match len_opt {
                        Some(le) => {
                            let ls = lower_expr(le, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                            format!("min_u64({ls}, {base_len_s})")
                        }
                        None => base_len_s,
                    };
                    spec_tags.push("tfbuf".to_string());
                    spec_params.push((pname, SliceParamKind::TemporalFrameBuf));
                    call_args.push(btmp);
                    call_args.push(len_s);
                    uses_unsafe_ptr = true;
                    continue;
                }
                if type_summary(elem_ty) != "f32" {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported `&[{}]` param `{pname}` in slice free fn `{fname}`",
                        type_summary(elem_ty)
                    )));
                }
                if infer_expr_type(inner, ctx) == Some(ValueType::Elem(ElemType::F32Buf)) {
                    let lid = ctx.alloc_loop_id();
                    let buf_s = lower_expr(inner, ctx, Some(ValueType::Elem(ElemType::F32Buf)))?;
                    let btmp = format!("__sfb_{lid}");
                    writeln!(preamble, "let {btmp}: F32Buf = {buf_s}").unwrap();
                    spec_tags.push("buf".to_string());
                    spec_params.push((pname, SliceParamKind::F32Buf));
                    call_args.push(format!("std.ffi.Ptr.as_const<f32>({btmp}.ptr)"));
                    call_args.push(format!("{btmp}.len"));
                    uses_unsafe_ptr = true;
                    continue;
                }
                if let Some(aname) = expr_ident_name(inner)
                    && let Some(len_var) = ctx.slice_f32_params.get(&aname).cloned()
                {
                    spec_tags.push("buf".to_string());
                    spec_params.push((pname, SliceParamKind::F32Buf));
                    call_args.push(aname);
                    call_args.push(len_var);
                    uses_unsafe_ptr = true;
                    continue;
                }
                let (arr_s, off_s, len_s, cap) = if let Some(vname) = expr_ident_name(inner)
                    && let Some(view) = ctx
                        .slice_f32_views
                        .get(&vname)
                        .or_else(|| ctx.mut_slice_f32_views.get(&vname))
                        .cloned()
                {
                    view
                } else {
                    let (base_e, st_opt, en_opt) = match inner {
                        Expr::Index(ExprIndex { expr: b, index, .. }) => match &**index {
                            Expr::Range(syn::ExprRange {
                                start,
                                limits: syn::RangeLimits::HalfOpen(_),
                                end,
                                ..
                            }) => (&**b, start.as_deref(), end.as_deref()),
                            _ => {
                                return Err(LowerError::UnsupportedConstruct(format!(
                                    "unsupported slice range arg to `{fname}`"
                                )));
                            }
                        },
                        other => (other, None, None),
                    };
                    let Some(ValueType::Array(ElemType::F32, cap)) = infer_expr_type(base_e, ctx)
                    else {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "slice arg to `{fname}` must be a fixed `[f32; N]` array, `F32Buf`, or subslice"
                        )));
                    };
                    let arr_s =
                        lower_expr(base_e, ctx, Some(ValueType::Array(ElemType::F32, cap)))?;
                    let (off_s, len_s) = if st_opt.is_none() && en_opt.is_none() {
                        ("0u64".to_string(), format!("{cap}u64"))
                    } else {
                        let lid = ctx.alloc_loop_id();
                        let st_raw = match st_opt {
                            Some(se) => lower_expr(se, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                            None => "0u64".to_string(),
                        };
                        let en_raw = match en_opt {
                            Some(ee) => lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                            None => format!("{cap}u64"),
                        };
                        let o_tmp = format!("__svo_{lid}");
                        let l_tmp = format!("__svl_{lid}");
                        writeln!(preamble, "let {o_tmp}: u64 = min_u64({st_raw}, {cap}u64)")
                            .unwrap();
                        writeln!(
                            preamble,
                            "let {l_tmp}: u64 = sat_sub_u64(min_u64({en_raw}, {cap}u64), {o_tmp})"
                        )
                        .unwrap();
                        (o_tmp, l_tmp)
                    };
                    (arr_s, off_s, len_s, cap)
                };
                spec_tags.push(cap.to_string());
                spec_params.push((pname, SliceParamKind::FixedArray(cap)));
                call_args.push(arr_s);
                call_args.push(off_s);
                call_args.push(len_s);
            } else {
                if matches!(&*pt.ty, Type::Reference(r) if r.mutability.is_some()) {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "`&mut` param `{pname}` in slice free fn `{fname}` is unsupported"
                    )));
                }
                let Some(vt) = ValueType::from_syn(
                    &pt.ty,
                    &ctx.int_consts,
                    &ctx.helper_map,
                    &ctx.type_aliases,
                ) else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported param type `{}` in slice free fn `{fname}`",
                        type_summary(&pt.ty)
                    )));
                };
                if vt.contains_heap(&ctx.helpers) {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "heap-owning param `{pname}` in slice free fn `{fname}` is unsupported"
                    )));
                }
                let a_s = lower_expr(a_expr, ctx, Some(vt))?;
                spec_params.push((pname, SliceParamKind::Value(vt)));
                call_args.push(a_s);
            }
        }

        let spec_name = format!("fn_{fname}_{}", spec_tags.join("_"));
        if !ctx.emitted_slice_fn_names.contains(&spec_name) {
            if !ctx.active_slice_fn_specs.insert(spec_name.clone()) {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "recursive slice free function `{fname}` is unsupported"
                )));
            }
            let ret_ty = match &slice_fn.sig.output {
                ReturnType::Default => None,
                ReturnType::Type(_, ty) => {
                    let Some(vt) = ValueType::from_syn(
                        ty,
                        &ctx.int_consts,
                        &ctx.helper_map,
                        &ctx.type_aliases,
                    ) else {
                        ctx.active_slice_fn_specs.remove(&spec_name);
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "unsupported return type in slice free fn `{fname}`"
                        )));
                    };
                    if vt.contains_heap(&ctx.helpers) {
                        ctx.active_slice_fn_specs.remove(&spec_name);
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "heap-owning return in slice free fn `{fname}` is unsupported"
                        )));
                    }
                    Some(vt)
                }
            };
            let saved_scope = ctx.snapshot_scope();
            let saved_helper = ctx.active_helper_struct;
            let saved_planar = ctx.current_fn_is_process_planar;
            let saved_ret = ctx.current_fn_ret_ty;
            let saved_in_ctor = ctx.in_ctor;
            let saved_cr = ctx.in_ctor_return_expr;
            let saved_fi = ctx.in_primary_struct_field_init;
            let saved_wb = ctx.loop_writeback.take();
            let saved_cl = ctx.in_closure_expansion;

            ctx.reset_fn_scope(None);
            ctx.current_fn_ret_ty = ret_ty;
            let mut const_prefix = String::new();
            if let Some((cname, bval)) = &const_bool_bind {
                ctx.var_types
                    .insert(cname.clone(), ValueType::Elem(ElemType::Bool));
                writeln!(
                    const_prefix,
                    "    let {cname}: bool = {}",
                    if *bval { "true" } else { "false" }
                )
                .unwrap();
            }
            let mut blood_params: Vec<String> = Vec::new();
            for (pname, kind) in &spec_params {
                match kind {
                    SliceParamKind::FixedArray(cap) => {
                        let p_arr = format!("__sarr_{pname}");
                        let p_off = format!("__soff_{pname}");
                        let p_len = format!("__slen_{pname}");
                        blood_params.push(format!("{p_arr}: [f32; {cap}]"));
                        blood_params.push(format!("{p_off}: u64"));
                        blood_params.push(format!("{p_len}: u64"));
                        ctx.slice_f32_views
                            .insert(pname.clone(), (p_arr, p_off, p_len, *cap));
                    }
                    SliceParamKind::F32Buf => {
                        let p_len = format!("__len_{pname}");
                        blood_params.push(format!("{pname}: std.ffi.Ptr<f32>"));
                        blood_params.push(format!("{p_len}: u64"));
                        ctx.slice_f32_params.insert(pname.clone(), p_len);
                    }
                    SliceParamKind::MutF32Buf => {
                        blood_params.push(format!("{pname}: F32Buf"));
                        ctx.var_types
                            .insert(pname.clone(), ValueType::Elem(ElemType::F32Buf));
                    }
                    SliceParamKind::U64Buf => {
                        blood_params.push(format!("{pname}: U64Buf"));
                        ctx.var_types
                            .insert(pname.clone(), ValueType::Elem(ElemType::U64Buf));
                    }
                    SliceParamKind::TemporalFrameBuf => {
                        let p_len = format!("__len_{pname}");
                        blood_params.push(format!("{pname}: TemporalFrameBuf"));
                        blood_params.push(format!("{p_len}: u64"));
                        ctx.slice_tf_params.insert(pname.clone(), p_len);
                        ctx.var_types
                            .insert(pname.clone(), ValueType::Elem(ElemType::TemporalFrameBuf));
                    }
                    SliceParamKind::F32PairArray(cap) => {
                        blood_params.push(format!("{pname}: [(f32, f32); {cap}]"));
                        ctx.var_types.insert(
                            pname.clone(),
                            ValueType::ArrayTuple2(ElemType::F32, ElemType::F32, *cap),
                        );
                    }
                    SliceParamKind::Value(vt) => {
                        blood_params.push(format!("{pname}: {}", vt.blood_name(&ctx.helpers)));
                        ctx.var_types.insert(pname.clone(), *vt);
                    }
                }
            }
            let body_res = lower_block(&slice_fn.block, ctx, 1, ret_ty);

            ctx.restore_scope(saved_scope);
            ctx.active_helper_struct = saved_helper;
            ctx.current_fn_is_process_planar = saved_planar;
            ctx.current_fn_ret_ty = saved_ret;
            ctx.in_ctor = saved_in_ctor;
            ctx.in_ctor_return_expr = saved_cr;
            ctx.in_primary_struct_field_init = saved_fi;
            ctx.loop_writeback = saved_wb;
            ctx.in_closure_expansion = saved_cl;
            ctx.active_slice_fn_specs.remove(&spec_name);

            let body_s = body_res?;
            let ret_sig = match ret_ty {
                Some(vt) => format!(" -> {}", vt.blood_name(&ctx.helpers)),
                None => String::new(),
            };
            let needs_sig = if uses_unsafe_ptr {
                " needs { std.Unsafe }"
            } else {
                ""
            };
            let fn_code = format!(
                "@inline @overflow(wrap)\nfn {spec_name}({}){ret_sig}{needs_sig} {{\n{const_prefix}{body_s}}}\n\n",
                blood_params.join(", ")
            );
            ctx.emitted_slice_fn_names.insert(spec_name.clone());
            ctx.emitted_slice_fn_specs
                .push((spec_name.clone(), fn_code));
        }

        let call_expr = format!("{spec_name}({})", call_args.join(", "));
        if preamble.is_empty() {
            return Ok(call_expr);
        }
        return Ok(format!("{{ {preamble}{call_expr} }}"));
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

    // `std::array::from_fn::<_, N, _>(|id| body)` or `|_| body` -> unrolled array literal `[...]`
    if segs.ends_with(&["array".to_string(), "from_fn".to_string()])
        && args.len() == 1
        && let Expr::Closure(ExprClosure { inputs, body, .. }) = &args[0]
        && inputs.len() == 1
    {
        let pname_opt: Option<String> = match &inputs[0] {
            Pat::Ident(pi) => Some(pi.ident.to_string()),
            Pat::Wild(_) => None,
            Pat::Type(pt) => match &*pt.pat {
                Pat::Ident(pi) => Some(pi.ident.to_string()),
                Pat::Wild(_) => None,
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
        if let Some(ref pname) = pname_opt {
            reject_reserved_ident(pname, ctx, "from_fn closure param")?;
        }
        let n = extract_from_fn_len(path, &ctx.int_consts)
            .or(match expected {
                Some(ValueType::Array(_, n) | ValueType::Array2D(_, _, n)) => Some(n),
                _ => None,
            })
            .ok_or_else(|| {
                LowerError::UnsupportedConstruct(
                    "`std::array::from_fn` requires constant array length".into(),
                )
            })?;
        if n > 4096 {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`std::array::from_fn` length {n} exceeds limit 4096"
            )));
        }
        if matches!(
            expected,
            Some(ValueType::Array(_, arr_n) | ValueType::Array2D(_, _, arr_n)) if arr_n != n
        ) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "`std::array::from_fn` length {n} does not match expected array length"
            )));
        }
        let elem_exp = match expected {
            Some(ValueType::Array(e, _)) => Some(ValueType::Elem(e)),
            Some(ValueType::Array2D(e, m, _)) => Some(ValueType::Array(e, m)),
            _ => None,
        };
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
                    "`std::array::from_fn` producing heap-owning elements is only allowed inside a constructor field initializer"
                        .into(),
                ));
            }
            if n > 32 {
                ctx.restore_scope(snap);
                return Err(LowerError::UnsupportedConstruct(format!(
                    "heap-owning `std::array::from_fn` length {n} exceeds unroll limit 32"
                )));
            }
            if expr_contains_return(body) {
                ctx.restore_scope(snap);
                return Err(LowerError::UnsupportedConstruct(
                    "`return` inside heap-owning `std::array::from_fn` would leak partially allocated elements"
                        .into(),
                ));
            }
        }
        let prev_fi = if !elem_owns_heap && elem_ty_eff.is_some() {
            std::mem::replace(&mut ctx.in_primary_struct_field_init, false)
        } else {
            ctx.in_primary_struct_field_init
        };
        // Handle a single leading early-return guard `if cond { return val; } <rest>` inside a
        // `from_fn` closure without emitting `return` into the enclosing function; reject any
        // other `return` inside `from_fn`.
        let body_res: Result<String, LowerError> = if expr_contains_return(body) {
            if let Expr::Block(eb) = &**body
                && eb.block.stmts.len() >= 2
                && let Stmt::Expr(Expr::If(guard_if), _) = &eb.block.stmts[0]
                && guard_if.else_branch.is_none()
                && guard_if.then_branch.stmts.len() == 1
                && let Stmt::Expr(
                    Expr::Return(syn::ExprReturn {
                        expr: Some(ret_val),
                        ..
                    }),
                    _,
                ) = &guard_if.then_branch.stmts[0]
                && !expr_contains_return(&guard_if.cond)
                && !expr_contains_return(ret_val)
                && !eb.block.stmts[1..].iter().any(stmt_contains_return)
            {
                let rest_block = syn::Block {
                    brace_token: eb.block.brace_token,
                    stmts: eb.block.stmts[1..].to_vec(),
                };
                lower_expr(&guard_if.cond, ctx, Some(ValueType::Elem(ElemType::Bool))).and_then(
                    |c_s| {
                        let v_s = lower_expr(ret_val, ctx, elem_exp)?;
                        let rest_s = lower_block(&rest_block, ctx, 2, elem_exp)?;
                        Ok(format!("if {c_s} {{ {v_s} }} else {{\n{rest_s}    }}"))
                    },
                )
            } else {
                Err(LowerError::UnsupportedConstruct(
                    "`return` inside `std::array::from_fn` closure (other than a single leading `if cond { return val; }`) is unsupported"
                        .into(),
                ))
            }
        } else {
            lower_expr(body, ctx, elem_exp)
        };
        ctx.in_primary_struct_field_init = prev_fi;
        ctx.restore_scope(snap);
        let body_s = body_res?;
        if n > 32 {
            let Some(arr_vt) = expected
                .filter(|v| matches!(v, ValueType::Array(_, _) | ValueType::Array2D(_, _, _)))
            else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "`std::array::from_fn` length {n} > 32 requires known array type"
                )));
            };
            let Some(zero_arr) = arr_vt.default_zero_blood(&ctx.helpers) else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "`std::array::from_fn` length {n} > 32 requires zero-initializable element type"
                )));
            };
            let lid = ctx.alloc_loop_id();
            let arr_ty_s = arr_vt.blood_name(&ctx.helpers);
            let bind_line = if let Some(ref pname) = pname_opt {
                format!("let {pname}: u64 = __fi_{lid}\n")
            } else {
                String::new()
            };
            return Ok(format!(
                "{{ let __fa_{lid}: {arr_ty_s} = {zero_arr}\n\
                 let __fi_{lid}: u64 = 0u64\n\
                 while __fi_{lid} < {n}u64 {{\n\
                 {bind_line}__fa_{lid}[__fi_{lid}] = {body_s}\n\
                 __fi_{lid} += 1u64\n\
                 }}\n\
                 __fa_{lid} }}"
            ));
        }
        let items: Vec<String> = if let Some(ref pname) = pname_opt {
            (0..n)
                .map(|i| format!("{{ let {pname}: u64 = {i}u64\n {body_s} }}"))
                .collect()
        } else {
            (0..n).map(|_| body_s.clone()).collect()
        };
        return Ok(format!("[{}]", items.join(", ")));
    }

    match segs.as_slice() {
        [single] if single == "Some" && args.len() == 1 => {
            if let Some(ValueType::OptHelper(hidx)) = expected {
                let inner =
                    lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::Helper(hidx))))?;
                return Ok(format!("(true, {inner})"));
            }
            if let Some(ValueType::OptArray(elem, n)) = expected {
                let inner = lower_expr(&args[0], ctx, Some(ValueType::Array(elem, n)))?;
                return Ok(format!("(true, {inner})"));
            }
            if expected == Some(ValueType::OptU8)
                || (expected.is_none()
                    && infer_expr_type(&args[0], ctx) == Some(ValueType::Elem(ElemType::U8)))
            {
                let inner = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::U8)))?;
                return Ok(format!("(true, {inner})"));
            }
            if expected == Some(ValueType::OptU64)
                || (expected.is_none()
                    && infer_expr_type(&args[0], ctx) == Some(ValueType::Elem(ElemType::U64)))
            {
                let inner = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                return Ok(format!("(true, {inner})"));
            }
            if expected == Some(ValueType::OptF32)
                || (expected.is_none()
                    && infer_expr_type(&args[0], ctx) == Some(ValueType::Elem(ElemType::F32)))
            {
                let inner = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(format!("(true, {inner})"));
            }
            if expected == Some(ValueType::OptF64)
                || (expected.is_none()
                    && infer_expr_type(&args[0], ctx) == Some(ValueType::Elem(ElemType::F64)))
            {
                let inner = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F64)))?;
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
            if let Some((name, slot)) = &ctx.active_opt_input_port
                && slot.chan_count == 2
                && args.len() == 1
                && is_full_stereo_pair(&args[0], name)
            {
                return Ok(format!(
                    "block_peak_buf({}, {}, frames)",
                    slot.blood_ptrs[0], slot.blood_ptrs[1]
                ));
            }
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
        [.., last] if last == "cubic_weights" && args.len() == 1 => {
            let t = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            Ok(format!("cubic_weights({t})"))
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
        [ty, method] if ty == "FixedTap" && method == "new" && args.len() == 1 => {
            let d = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            Ok(format!("fixed_tap_new({d})"))
        }
        [ty, method] if ty == "BlockAllpass" && method == "new" && args.len() == 1 => {
            if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                return Err(LowerError::UnsupportedConstruct(
                    "`BlockAllpass::new(...)` is only allowed directly in a struct field initializer inside a constructor"
                        .into(),
                ));
            }
            let prev_fi = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
            let len = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::U64)));
            ctx.in_primary_struct_field_init = prev_fi;
            Ok(format!("block_allpass_new({})", len?))
        }
        [ty, method] if ty == "DelayBank" && method == "new" && args.len() == 1 => {
            if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                return Err(LowerError::UnsupportedConstruct(
                    "`DelayBank::new(...)` is only allowed directly in a struct field initializer inside a constructor"
                        .into(),
                ));
            }
            let prev_fi = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
            let longest = lower_expr(&args[0], ctx, Some(ValueType::Array(ElemType::F32, 8)));
            ctx.in_primary_struct_field_init = prev_fi;
            Ok(format!("delay_bank_new({})", longest?))
        }
        [ty, method] if ty == "Wander" && method == "new" && args.len() == 1 => {
            let seed = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::U32)))?;
            Ok(format!("wander_new({seed})"))
        }
        [single] if single == "scatter_hadamard" && args.len() == 1 => {
            let inner = match &args[0] {
                Expr::Reference(r) => &*r.expr,
                other => other,
            };
            let rows = lower_expr(inner, ctx, Some(ValueType::Array2D(ElemType::F32, 32, 8)))?;
            Ok(format!("tank_scatter_hadamard(mut {rows})"))
        }
        [single] if single == "scatter_householder" && args.len() == 1 => {
            let inner = match &args[0] {
                Expr::Reference(r) => &*r.expr,
                other => other,
            };
            let rows = lower_expr(inner, ctx, Some(ValueType::Array2D(ElemType::F32, 32, 8)))?;
            Ok(format!("tank_scatter_householder(mut {rows})"))
        }
        [single] if single == "scatter_plate" && args.len() == 1 => {
            let inner = match &args[0] {
                Expr::Reference(r) => &*r.expr,
                other => other,
            };
            let rows = lower_expr(inner, ctx, Some(ValueType::Array2D(ElemType::F32, 32, 8)))?;
            Ok(format!("tank_scatter_plate(mut {rows})"))
        }
        [single] if single == "collect" && args.len() == 1 => {
            let inner = match &args[0] {
                Expr::Reference(r) => &*r.expr,
                other => other,
            };
            let rows = lower_expr(inner, ctx, Some(ValueType::Array2D(ElemType::F32, 32, 8)))?;
            Ok(format!("tank_collect({rows})"))
        }
        [.., ty, method] if ty == "QuadraturePhasor" && method == "new" && args.len() == 2 => {
            let p = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F64)))?;
            let inc = lower_expr(&args[1], ctx, Some(ValueType::Elem(ElemType::F64)))?;
            Ok(format!("quad_phasor_new({p}, {inc})"))
        }
        [ty, method] if ty == "Curve" && method == "from_index" && args.len() == 1 => {
            let idx = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            Ok(format!("adaa_curve_from_index({idx})"))
        }
        [ty, method] if ty == "Emphasis" && method == "default" && args.is_empty() => {
            Ok("emphasis_default()".to_string())
        }
        [ty, method]
            if ty == "Shaper"
                && matches!(method.as_str(), "new" | "default")
                && args.is_empty() =>
        {
            Ok("shaper_new()".to_string())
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
                    && let Some(cur) = ctx.chunk4_cursor.get(&cname).cloned()
                    && cur.chunk_size == 4
                {
                    let tgt = cur.target;
                    let off = cur.off;
                    if cur.is_row {
                        return Ok(format!(
                            "simd4_new({tgt}[{off}], {tgt}[{off} + 1u64], {tgt}[{off} + 2u64], {tgt}[{off} + 3u64])"
                        ));
                    }
                    return Ok(format!(
                        "simd4_new({tgt}.read_at({off}), {tgt}.read_at({off} + 1u64), {tgt}.read_at({off} + 2u64), {tgt}.read_at({off} + 3u64))"
                    ));
                }
                let src = lower_expr(inner, ctx, Some(ValueType::Array(ElemType::F32, 4)))?;
                Ok(format!("simd4_load({src})"))
            }
            ("load_slice", 1) => {
                let inner = match &args[0] {
                    Expr::Reference(r) => &*r.expr,
                    other => other,
                };
                // Support `&x[..4]` and `&x[4..]` on a `Chunk4Cursor` (`chunk_size == 4 | 8`)
                if let Expr::Index(ExprIndex { expr: b, index, .. }) = inner
                    && let Some(cname) = expr_ident_name(b)
                    && let Some(cur) = ctx.chunk4_cursor.get(&cname).cloned()
                {
                    let sub_off_opt: Option<usize> = match &**index {
                        Expr::Range(syn::ExprRange {
                            start: None,
                            limits: syn::RangeLimits::HalfOpen(_),
                            end: Some(en),
                            ..
                        }) if eval_const_usize(en, &ctx.int_consts)
                            .is_some_and(|e| e >= 4 && e <= cur.chunk_size) =>
                        {
                            Some(0)
                        }
                        Expr::Range(syn::ExprRange {
                            start: Some(st),
                            limits: syn::RangeLimits::HalfOpen(_),
                            end: None,
                            ..
                        }) => eval_const_usize(st, &ctx.int_consts)
                            .filter(|&s| s + 4 <= cur.chunk_size),
                        Expr::Range(syn::ExprRange {
                            start: Some(st),
                            limits: syn::RangeLimits::HalfOpen(_),
                            end: Some(en),
                            ..
                        }) => {
                            let s = eval_const_usize(st, &ctx.int_consts);
                            let e = eval_const_usize(en, &ctx.int_consts);
                            match (s, e) {
                                (Some(s), Some(e)) if s + 4 <= e && e <= cur.chunk_size => Some(s),
                                _ => None,
                            }
                        }
                        _ => None,
                    };
                    if let Some(sub_off) = sub_off_opt {
                        let tgt = cur.target;
                        let off = if sub_off == 0 {
                            cur.off
                        } else {
                            format!("({} + {sub_off}u64)", cur.off)
                        };
                        if cur.is_row {
                            return Ok(format!(
                                "simd4_new({tgt}[{off}], {tgt}[{off} + 1u64], {tgt}[{off} + 2u64], {tgt}[{off} + 3u64])"
                            ));
                        }
                        return Ok(format!(
                            "simd4_new({tgt}.read_at({off}), {tgt}.read_at({off} + 1u64), {tgt}.read_at({off} + 2u64), {tgt}.read_at({off} + 3u64))"
                        ));
                    }
                }
                let (base_e, off_e) = match inner {
                    Expr::Index(ExprIndex { expr: b, index, .. })
                        if matches!(
                            &**index,
                            Expr::Range(syn::ExprRange {
                                start: Some(_),
                                end: None,
                                ..
                            })
                        ) =>
                    {
                        let Expr::Range(syn::ExprRange {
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
                    && let Some(ptr) = map_input_buf(base_e, ctx)
                {
                    return Ok(format!(
                        "{{ let __so_{lid}: u64 = {off_s}\n\
                         if frames >= 4u64 && __so_{lid} <= frames - 4u64 {{ simd4_new({ptr}.read_at(__so_{lid}), {ptr}.read_at(__so_{lid} + 1u64), {ptr}.read_at(__so_{lid} + 2u64), {ptr}.read_at(__so_{lid} + 3u64)) }} else {{ simd4_zero() }} }}"
                    ));
                }
                if let Some(ValueType::Array(ElemType::F32, n)) = infer_expr_type(base_e, ctx)
                    && n >= 4
                {
                    let arr_s = lower_expr(base_e, ctx, None)?;
                    let max_off = n - 4;
                    return Ok(format!(
                        "{{ let __so_{lid}: u64 = {off_s}\n\
                         if __so_{lid} <= {max_off}u64 {{ simd4_new({arr_s}[__so_{lid}], {arr_s}[__so_{lid} + 1u64], {arr_s}[__so_{lid} + 2u64], {arr_s}[__so_{lid} + 3u64]) }} else {{ simd4_zero() }} }}"
                    ));
                }
                Err(LowerError::UnsupportedConstruct(
                    "Simd4::load_slice expects a planar input buffer or `[f32; N]` slice".into(),
                ))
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
        [.., last] if last == "fast_powf_unit" && args.len() == 2 => {
            let u = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            let e = lower_expr(&args[1], ctx, Some(ValueType::Elem(ElemType::F32)))?;
            Ok(format!("fast_powf_unit({u}, {e})"))
        }
        [.., last] if last == "fade_gain" && args.len() == 4 => {
            let pos = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let length = lower_expr(&args[1], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let curve_name = match &args[2] {
                Expr::Path(ExprPath { path, .. }) => path
                    .segments
                    .last()
                    .map(|s| s.ident.to_string())
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let fade_in = lower_expr(&args[3], ctx, Some(ValueType::Elem(ElemType::Bool)))?;
            let lid = ctx.alloc_loop_id();
            let curve_expr = match curve_name.as_str() {
                "Linear" => format!("__fg_t_{lid}"),
                "EqualPower" => {
                    format!("std.f64.sin(__fg_t_{lid} * 1.5707963267948966)")
                }
                "Exponential" => format!("(__fg_t_{lid} * __fg_t_{lid})"),
                "SCurve" => {
                    format!("(__fg_t_{lid} * __fg_t_{lid} * (3.0 - 2.0 * __fg_t_{lid}))")
                }
                _ => {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unsupported `FadeCurve` argument `{curve_name}` in `fade_gain`"
                    )));
                }
            };
            Ok(format!(
                "{{ let __fg_pos_{lid}: u64 = {pos}\n\
                 let __fg_len_{lid}: u64 = {length}\n\
                 let __fg_in_{lid}: bool = {fade_in}\n\
                 if __fg_len_{lid} == 0u64 {{ 1.0f32 }} else {{ \
                 let __fg_raw_{lid}: f64 = if __fg_pos_{lid} >= __fg_len_{lid} {{ 1.0 }} else {{ __fg_pos_{lid}.to_f64() / __fg_len_{lid}.to_f64() }}\n\
                 let __fg_t_{lid}: f64 = if __fg_in_{lid} {{ __fg_raw_{lid} }} else {{ 1.0 - __fg_raw_{lid} }}\n\
                 let __fg_g_{lid}: f64 = {curve_expr}\n\
                 clamp(__fg_g_{lid}.to_f32(), 0.0f32, 1.0f32) }} }}"
            ))
        }
        [ty, method] if ty == "u8" && method == "from" && args.len() == 1 => {
            let cond = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::Bool)))?;
            Ok(format!("(if {cond} {{ 1u8 }} else {{ 0u8 }})"))
        }
        [ty, method] if ty == "f32" && method == "from" && args.len() == 1 => {
            let a_ty = infer_expr_type(&args[0], ctx);
            let a = lower_expr(&args[0], ctx, a_ty)?;
            if a_ty == Some(ValueType::Elem(ElemType::Bool)) {
                Ok(format!("(if {a} {{ 1.0f32 }} else {{ 0.0f32 }})"))
            } else if a_ty == Some(ValueType::Elem(ElemType::F32)) {
                Ok(a)
            } else {
                Ok(format!("({a}).to_f32()"))
            }
        }
        [ty, method] if ty == "f64" && method == "from" && args.len() == 1 => {
            let a_ty = infer_expr_type(&args[0], ctx);
            let a = lower_expr(&args[0], ctx, a_ty)?;
            if a_ty == Some(ValueType::Elem(ElemType::Bool)) {
                Ok(format!("(if {a} {{ 1.0 }} else {{ 0.0 }})"))
            } else if a_ty == Some(ValueType::Elem(ElemType::F64)) {
                Ok(a)
            } else {
                Ok(format!("({a}).to_f64()"))
            }
        }
        [ty, method] if ty == "Vec" && method == "new" && args.is_empty() => {
            if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                return Err(LowerError::UnsupportedConstruct(
                    "`Vec::new()` is only allowed directly in an `F32Buf`/`U64Buf` struct field initializer inside a constructor".into(),
                ));
            }
            if expected == Some(ValueType::Elem(ElemType::U64Buf)) {
                Ok("u64_buf_empty()".to_string())
            } else {
                Ok("f32_buf_empty()".to_string())
            }
        }
        [ty, method] if ty == "Ring" && method == "new" && args.len() == 1 => {
            if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                return Err(LowerError::UnsupportedConstruct(
                    "`Ring::new(...)` is only allowed directly in a struct field initializer inside a constructor"
                        .into(),
                ));
            }
            let prev_fi = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
            let n = lower_expr(&args[0], ctx, Some(ValueType::Elem(ElemType::U64)));
            ctx.in_primary_struct_field_init = prev_fi;
            Ok(format!("ring_new({})", n?))
        }
        [ty, method] if ty == "Box" && method == "new" && args.len() == 1 => {
            if !ctx.in_ctor || !ctx.in_primary_struct_field_init {
                return Err(LowerError::UnsupportedConstruct(
                    "`Box::new(...)` is only allowed directly in a fixed `Box<[T; N]>` struct field initializer inside a constructor"
                        .into(),
                ));
            }
            if expected == Some(ValueType::Elem(ElemType::TemporalFrameBuf)) {
                if let Some(n) = ctx.active_box_tf_len
                    && let Expr::Call(ec_fn) = &args[0]
                    && let Expr::Path(ep_fn) = &*ec_fn.func
                    && ep_fn
                        .path
                        .segments
                        .iter()
                        .map(|s| s.ident.to_string())
                        .collect::<Vec<_>>()
                        .ends_with(&["array".to_string(), "from_fn".to_string()])
                    && ec_fn.args.len() == 1
                    && let Expr::Closure(ExprClosure { inputs, body, .. }) = &ec_fn.args[0]
                    && inputs.len() == 1
                    && matches!(inputs[0], Pat::Wild(_))
                    && let Expr::Call(ec_def) = &**body
                    && let Expr::Path(ep_def) = &*ec_def.func
                    && ec_def.args.is_empty()
                    && ep_def
                        .path
                        .segments
                        .iter()
                        .map(|s| s.ident.to_string())
                        .collect::<Vec<_>>()
                        .as_slice()
                        == ["TemporalFrame", "default"]
                {
                    return Ok(format!("temporal_frame_buf_new({n}u64)"));
                }
                return Err(LowerError::UnsupportedConstruct(
                    "`Box::new(...)` for `TemporalFrameBuf` only supports `std::array::from_fn(|_| TemporalFrame::default())`"
                        .into(),
                ));
            }
            if expected != Some(ValueType::Elem(ElemType::F32Buf)) {
                return Err(LowerError::UnsupportedConstruct(
                    "`Box::new([val; N])` is only allowed directly in a fixed `Box<[f32; N]>` struct field initializer inside a constructor"
                        .into(),
                ));
            }
            if let Expr::Repeat(ExprRepeat { expr: val, len, .. }) = &args[0] {
                let saved_init = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
                let len_res = lower_expr(len, ctx, Some(ValueType::Elem(ElemType::U64)));
                let pair_res = len_res.and_then(|ls| {
                    let vs = lower_expr(val, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    Ok((ls, vs))
                });
                ctx.in_primary_struct_field_init = saved_init;
                let (ls, vs) = pair_res?;
                return Ok(format!("f32_buf_new({ls}, {vs})"));
            }
            Err(LowerError::UnsupportedConstruct(
                "`Box::new(...)` only supports `[f32; N]` repeat initializers".into(),
            ))
        }
        [ty, method] if ty == "Partial" && method == "default" && args.is_empty() => {
            Ok("partial_default()".to_string())
        }
        [ty, method] if ty == "PartialSet" && method == "default" && args.is_empty() => {
            Ok("partial_set_default()".to_string())
        }
        [ty, method] if ty == "TemporalFrame" && method == "default" && args.is_empty() => {
            Ok("temporal_frame_default()".to_string())
        }
        [ty, method] if ty == "SpectralShape" && method == "default" && args.is_empty() => {
            Ok("spectral_shape_default()".to_string())
        }
        [ty, method] if ty == "MorphRecipe" && method == "default" && args.is_empty() => {
            Ok("morph_recipe_default()".to_string())
        }
        [ty, method] if ty == "f32" && method == "from" && args.len() == 1 => {
            let a = lower_expr(&args[0], ctx, infer_expr_type(&args[0], ctx))?;
            Ok(format!("({a}).to_f32()"))
        }
        [ty, method] if ty == "Clock" && method == "default" => Ok("clock_default()".to_string()),
        [ty, method] if ty == "SleepGate" && method == "new" => Ok("sleep_gate_new()".to_string()),
        [ty, method] if ty == "TailFlusher" && (method == "new" || method == "default") => {
            Ok("tail_flusher_new()".to_string())
        }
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
                if ctx.helpers[hidx].owns_heap
                    && ctx.helpers[hidx].method_return_types.get(method)
                        == Some(&ValueType::Elem(ElemType::Helper(hidx)))
                    && (!ctx.in_ctor || !ctx.in_primary_struct_field_init)
                {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "heap-owning helper constructor `{ty}::{method}` is only allowed directly in a struct field initializer inside a constructor"
                    )));
                }
                let saved_init = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
                let res = lower_helper_assoc_call(hidx, method, args, ctx);
                ctx.in_primary_struct_field_init = saved_init;
                return res;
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
                if ctx.helpers[hidx].owns_heap
                    && ctx.helpers[hidx].method_return_types.get(method)
                        == Some(&ValueType::Elem(ElemType::Helper(hidx)))
                    && (!ctx.in_ctor || !ctx.in_ctor_return_expr)
                {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "discarded or non-returned heap-owning `{hname}::{method}` call would leak `RtMem`"
                    )));
                }
                let saved_cr = std::mem::replace(&mut ctx.in_ctor_return_expr, false);
                let res = lower_helper_assoc_call(hidx, method, args, ctx);
                ctx.in_ctor_return_expr = saved_cr;
                return res;
            }
            if ctx.uses_ring
                && ctx.ctor_methods.contains(method)
                && (!ctx.in_ctor || !ctx.in_ctor_return_expr)
            {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "discarded or non-returned heap-owning `{}::{method}` call would leak `RtMem`",
                    ctx.struct_name
                )));
            }
            let saved_cr = std::mem::replace(&mut ctx.in_ctor_return_expr, false);
            let mut_flags = ctx
                .method_mut_params
                .get(method)
                .cloned()
                .unwrap_or_default();
            let slice_flags = ctx
                .method_slice_f32_params
                .get(method)
                .cloned()
                .unwrap_or_default();
            let has_mut = mut_flags.iter().any(|&m| m);
            let lid = if has_mut { ctx.alloc_loop_id() } else { 0 };
            let mut lets = String::new();
            let mut lowered = Vec::with_capacity(args.len() + 2);
            for (idx, a) in args.iter().enumerate() {
                if slice_flags.get(idx).copied().unwrap_or(false)
                    && infer_expr_type(a, ctx) == Some(ValueType::Elem(ElemType::F32Buf))
                {
                    let e = match lower_expr(a, ctx, None) {
                        Ok(s) => s,
                        Err(e) => {
                            ctx.in_ctor_return_expr = saved_cr;
                            return Err(e);
                        }
                    };
                    lowered.push(format!("std.ffi.Ptr.as_const<f32>({e}.ptr)"));
                    lowered.push(format!("{e}.len"));
                    continue;
                }
                let ty = infer_expr_type(a, ctx).or(Some(ValueType::Elem(ElemType::F32)));
                let e = match lower_expr(a, ctx, ty) {
                    Ok(s) => s,
                    Err(e) => {
                        ctx.in_ctor_return_expr = saved_cr;
                        return Err(e);
                    }
                };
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
            ctx.in_ctor_return_expr = saved_cr;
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

pub(super) fn lower_lit(lit: &Lit, expected: Option<ElemType>) -> Result<String, LowerError> {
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
                "u16" => ElemType::U16,
                "u32" => ElemType::U32,
                "i32" => ElemType::I32,
                "isize" | "i64" => ElemType::I64,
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
                ElemType::U16 => Ok(format!("{digits}u16")),
                ElemType::U32 => Ok(format!("{digits}u32")),
                ElemType::I32 => Ok(format!("{digits}i32")),
                ElemType::I64 => Ok(format!("{digits}i64")),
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

pub(super) fn infer_expr_type(expr: &Expr, ctx: &EmitCtx) -> Option<ValueType> {
    match expr {
        Expr::Lit(ExprLit { lit, .. }) => match lit {
            Lit::Float(lf) => match lf.suffix() {
                "f64" => Some(ValueType::Elem(ElemType::F64)),
                "f32" => Some(ValueType::Elem(ElemType::F32)),
                _ => None,
            },
            Lit::Int(li) => match li.suffix() {
                "u8" => Some(ValueType::Elem(ElemType::U8)),
                "u16" => Some(ValueType::Elem(ElemType::U16)),
                "u32" => Some(ValueType::Elem(ElemType::U32)),
                "i32" => Some(ValueType::Elem(ElemType::I32)),
                "isize" | "i64" => Some(ValueType::Elem(ElemType::I64)),
                "usize" | "u64" => Some(ValueType::Elem(ElemType::U64)),
                "f32" => Some(ValueType::Elem(ElemType::F32)),
                "f64" => Some(ValueType::Elem(ElemType::F64)),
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
                | "std::f64::consts::FRAC_PI_2"
                | "std::f64::consts::FRAC_2_PI"
                | "f64::NAN" => {
                    return Some(ValueType::Elem(ElemType::F64));
                }
                "Curve::Tanh" | "Curve::Tube" | "Curve::Arctangent" | "Curve::HardClip"
                | "Curve::Fold" | "Curve::Algebraic" | "Curve::SoftKnee" => {
                    return Some(ValueType::Elem(ElemType::Curve));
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
                | "f32::INFINITY"
                | "f32::NEG_INFINITY"
                | "f32::MAX"
                | "f32::MIN"
                | "SILENCE" => return Some(ValueType::Elem(ElemType::F32)),
                "f64::INFINITY" | "f64::NEG_INFINITY" | "f64::MAX" | "f64::MIN" => {
                    return Some(ValueType::Elem(ElemType::F64));
                }
                "i32::MIN" | "i32::MAX" => return Some(ValueType::Elem(ElemType::I32)),
                "i64::MIN" | "i64::MAX" | "isize::MIN" | "isize::MAX" => {
                    return Some(ValueType::Elem(ElemType::I64));
                }
                "EventKind::AllNotesOff" | "EventKind::Panic" => {
                    return Some(ValueType::Elem(ElemType::EventKind));
                }
                "u32::MIN" | "u32::MAX" | "u32::BITS" | "usize::BITS" | "u64::BITS" => {
                    return Some(ValueType::Elem(ElemType::U32));
                }
                "usize::MIN" | "usize::MAX" => return Some(ValueType::Elem(ElemType::U64)),
                "u8::MIN" | "u8::MAX" => return Some(ValueType::Elem(ElemType::U8)),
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
            if segs.len() == 2
                && ctx
                    .enum_variants
                    .contains_key(&(segs[0].clone(), segs[1].clone()))
            {
                return Some(ValueType::Elem(ElemType::U8));
            }
            let id = segs.last()?;
            ctx.mut_ref_aliases
                .get(id)
                .map(|(vt, _)| *vt)
                .or_else(|| {
                    ctx.disjoint_row_aliases
                        .get(id)
                        .map(|(_, _, elem_ty, inner_m)| ValueType::Array(*elem_ty, *inner_m))
                })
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
            if let Member::Named(id) = member
                && infer_expr_type(base, ctx) == Some(ValueType::Elem(ElemType::TransportState))
            {
                return match id.to_string().as_str() {
                    "playing" | "valid" => Some(ValueType::Elem(ElemType::Bool)),
                    "tempo_bpm" | "ppq_position" | "bar_start_ppq" => {
                        Some(ValueType::Elem(ElemType::F64))
                    }
                    "time_sig_num" | "time_sig_den" => Some(ValueType::Elem(ElemType::U16)),
                    _ => None,
                };
            }
            if let Member::Named(id) = member {
                match infer_expr_type(base, ctx) {
                    Some(ValueType::Elem(ElemType::Partial)) => {
                        return match id.to_string().as_str() {
                            "frequency" | "amplitude" | "phase" | "decay_rate" => {
                                Some(ValueType::Elem(ElemType::F32))
                            }
                            _ => None,
                        };
                    }
                    Some(ValueType::Elem(ElemType::PartialSet)) => {
                        return match id.to_string().as_str() {
                            "fundamental" => Some(ValueType::Elem(ElemType::F32)),
                            "count" => Some(ValueType::Elem(ElemType::U64)),
                            "partials" => Some(ValueType::Array(ElemType::Partial, 32)),
                            _ => None,
                        };
                    }
                    Some(ValueType::Elem(ElemType::TemporalFrame)) => {
                        return match id.to_string().as_str() {
                            "position" | "rms" | "brightness" => {
                                Some(ValueType::Elem(ElemType::F32))
                            }
                            "source_start" => Some(ValueType::Elem(ElemType::U64)),
                            "partials" => Some(ValueType::Elem(ElemType::PartialSet)),
                            _ => None,
                        };
                    }
                    Some(ValueType::Elem(ElemType::SpectralShape)) => {
                        return match id.to_string().as_str() {
                            "stretch" => Some(ValueType::Elem(ElemType::F32)),
                            "tilt_mode" => Some(ValueType::Elem(ElemType::U8)),
                            _ => None,
                        };
                    }
                    Some(ValueType::Elem(ElemType::MorphRecipe)) => {
                        return match id.to_string().as_str() {
                            "position" | "depth" => Some(ValueType::Elem(ElemType::F32)),
                            "curve" => Some(ValueType::Elem(ElemType::U8)),
                            _ => None,
                        };
                    }
                    _ => {}
                }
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
                    Some(ValueType::TupleArrElem(a, na, b)) => {
                        return match idx.index {
                            0 => Some(ValueType::Array(a, na)),
                            1 => Some(ValueType::Elem(b)),
                            _ => None,
                        };
                    }
                    Some(ValueType::TupleArrArr2D(e, a, b, c)) => {
                        return match idx.index {
                            0 => Some(ValueType::Array(e, a)),
                            1 => Some(ValueType::Array2D(e, b, c)),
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
            if let (Some(ValueType::Array(a, na)), Some(ValueType::Array2D(b, nb, nc))) = (
                infer_expr_type(&elems[0], ctx),
                infer_expr_type(&elems[1], ctx),
            ) && a == b
            {
                return Some(ValueType::TupleArrArr2D(a, na, nb, nc));
            }
            if let (Some(ValueType::Array(a, na)), Some(ValueType::Array(b, nb))) = (
                infer_expr_type(&elems[0], ctx),
                infer_expr_type(&elems[1], ctx),
            ) {
                return Some(ValueType::Tuple2Arr(a, na, b, nb));
            }
            if let (Some(ValueType::Array(a, na)), Some(ValueType::Elem(b))) = (
                infer_expr_type(&elems[0], ctx),
                infer_expr_type(&elems[1], ctx),
            ) {
                return Some(ValueType::TupleArrElem(a, na, b));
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
            let e0_ty = infer_expr_type(&elems[0], ctx)?;
            if let ValueType::Array(a, na) = e0_ty {
                let b = infer_expr_type(&elems[1], ctx)
                    .and_then(ValueType::scalar)
                    .unwrap_or(ElemType::F32);
                let c = infer_expr_type(&elems[2], ctx)
                    .and_then(ValueType::scalar)
                    .unwrap_or(ElemType::F32);
                return Some(ValueType::TupleArrElem2(a, na, b, c));
            }
            let a = e0_ty.scalar()?;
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
            let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
            if segs.len() == 2 && segs[0] == "EventKind" {
                return Some(ValueType::Elem(ElemType::EventKind));
            }
            let target_seg = path.segments.last()?.ident.to_string();
            match target_seg.as_str() {
                "Self" => ctx
                    .active_helper_struct
                    .map(|hidx| ValueType::Elem(ElemType::Helper(hidx))),
                "Partial" => Some(ValueType::Elem(ElemType::Partial)),
                "PartialSet" => Some(ValueType::Elem(ElemType::PartialSet)),
                "TemporalFrame" => Some(ValueType::Elem(ElemType::TemporalFrame)),
                "SpectralShape" => Some(ValueType::Elem(ElemType::SpectralShape)),
                "MorphRecipe" => Some(ValueType::Elem(ElemType::MorphRecipe)),
                other => ctx
                    .helper_map
                    .get(other)
                    .copied()
                    .map(|hidx| ValueType::Elem(ElemType::Helper(hidx))),
            }
        }
        Expr::Array(arr) if !arr.elems.is_empty() => {
            if let Some(ValueType::Tuple2(a, b)) = infer_expr_type(&arr.elems[0], ctx) {
                return Some(ValueType::ArrayTuple2(a, b, arr.elems.len()));
            }
            if let Some(ValueType::Tuple3(a, b, c)) = infer_expr_type(&arr.elems[0], ctx) {
                return Some(ValueType::ArrayTuple3(a, b, c, arr.elems.len()));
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
            ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
        }
        Expr::Unary(ExprUnary {
            op, expr: inner, ..
        }) => {
            if matches!(op, UnOp::Deref(_))
                && let Some(ident) = expr_ident_name(inner)
                && let Some((_, _, el)) = ctx.deref_row_bindings.get(&ident)
            {
                return Some(ValueType::Elem(*el));
            }
            infer_expr_type(inner, ctx)
        }
        Expr::Paren(ExprParen { expr: inner, .. })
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
            BinOp::Shl(_) | BinOp::Shr(_) => infer_expr_type(left, ctx),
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
                | "is_some_and" | "is_none_or" | "all" | "any" | "is_empty" | "is_multiple_of"
                | "same_shape" | "is_active" => Some(ValueType::Elem(ElemType::Bool)),
                "len" | "saturating_add" | "saturating_sub" | "next_power_of_two" => {
                    Some(ValueType::Elem(ElemType::U64))
                }
                "trailing_zeros" => Some(ValueType::Elem(ElemType::U32)),
                "wrapping_mul" | "wrapping_sub" | "wrapping_add" | "reverse_bits" | "hypot" => {
                    infer_expr_type(&mc.receiver, ctx)
                }
                "map" => {
                    if let Some(ValueType::Array(in_e, n)) = infer_expr_type(&mc.receiver, ctx) {
                        let out_e = mc
                            .args
                            .first()
                            .and_then(|arg| match arg {
                                Expr::Closure(ExprClosure { inputs, body, .. }) => {
                                    let param_name = inputs.first().and_then(|p| match p {
                                        Pat::Ident(pi) => Some(pi.ident.to_string()),
                                        Pat::Type(pt) => match &*pt.pat {
                                            Pat::Ident(pi) => Some(pi.ident.to_string()),
                                            _ => None,
                                        },
                                        _ => None,
                                    });
                                    if let Some(pname) = param_name {
                                        if expr_ident_name(body).as_deref() == Some(pname.as_str())
                                        {
                                            return Some(in_e);
                                        }
                                        if ctx
                                            .var_types
                                            .get(&pname)
                                            .is_some_and(|&vt| vt != ValueType::Elem(in_e))
                                        {
                                            let mut free = HashSet::new();
                                            collect_free_idents_expr(
                                                body,
                                                &HashSet::new(),
                                                &mut free,
                                            );
                                            if free.contains(&pname) {
                                                return None;
                                            }
                                        }
                                    }
                                    infer_expr_type(body, ctx).and_then(ValueType::scalar)
                                }
                                Expr::Path(ExprPath { path, .. }) => {
                                    let segs: Vec<String> =
                                        path.segments.iter().map(|s| s.ident.to_string()).collect();
                                    match segs.as_slice() {
                                        [ty, m] if ty == "FixedTap" && m == "new" => {
                                            Some(ElemType::FixedTap)
                                        }
                                        [ty, m] if ty == "f64" && m == "from" => {
                                            Some(ElemType::F64)
                                        }
                                        [ty, m] if ty == "f32" && m == "from" => {
                                            Some(ElemType::F32)
                                        }
                                        _ => None,
                                    }
                                }
                                _ => None,
                            })
                            .unwrap_or(in_e);
                        Some(ValueType::Array(out_e, n))
                    } else if let Some(ValueType::Array2D(in_e, inner_m, n)) =
                        infer_expr_type(&mc.receiver, ctx)
                    {
                        if let Some(Expr::Closure(ExprClosure { body, .. })) = mc.args.first() {
                            if let Expr::Array(arr) = &**body {
                                return Some(ValueType::Array2D(in_e, arr.elems.len(), n));
                            }
                            if let Expr::MethodCall(inner_mc) = &**body
                                && inner_mc.method == "map"
                                && let Some(Expr::Closure(ExprClosure {
                                    body: inner_body, ..
                                })) = inner_mc.args.first()
                                && let Some(out_e) =
                                    infer_expr_type(inner_body, ctx).and_then(ValueType::scalar)
                            {
                                return Some(ValueType::Array2D(out_e, inner_m, n));
                            }
                        }
                        Some(ValueType::Array(in_e, n))
                    } else {
                        None
                    }
                }
                "copied" => {
                    if let Expr::MethodCall(inner_get) = &*mc.receiver
                        && matches!(inner_get.method.to_string().as_str(), "get" | "first")
                    {
                        if let Some(sname) = expr_ident_name(&inner_get.receiver)
                            && ctx.slice_f32_params.contains_key(&sname)
                        {
                            return Some(ValueType::OptF32);
                        }
                        if matches!(
                            infer_expr_type(&inner_get.receiver, ctx),
                            Some(ValueType::Array(ElemType::F32, _))
                        ) {
                            return Some(ValueType::OptF32);
                        }
                    }
                    Some(ValueType::Elem(ElemType::F32))
                }
                "filter" => {
                    if infer_expr_type(&mc.receiver, ctx) == Some(ValueType::OptF32) {
                        return Some(ValueType::OptF32);
                    }
                    None
                }
                "read" | "read_int" | "max_delay" | "level" | "hsum" | "advance" => {
                    Some(ValueType::Elem(ElemType::F32))
                }
                "process" => match infer_expr_type(&mc.receiver, ctx) {
                    Some(ValueType::Elem(ElemType::Decimator2x | ElemType::Decimator4x)) => {
                        Some(ValueType::Array(ElemType::F32, 2))
                    }
                    _ => Some(ValueType::Elem(ElemType::F32)),
                },
                "state" => {
                    if infer_expr_type(&mc.receiver, ctx)
                        == Some(ValueType::Elem(ElemType::DcBlocker))
                    {
                        return Some(ValueType::Tuple3(
                            ElemType::F32,
                            ElemType::F32,
                            ElemType::F32,
                        ));
                    }
                    None
                }
                "to_array" => {
                    if infer_expr_type(&mc.receiver, ctx) == Some(ValueType::Elem(ElemType::Simd4))
                    {
                        return Some(ValueType::Array(ElemType::F32, 4));
                    }
                    None
                }
                "latency_samples" | "wake_offset" | "remaining" => {
                    Some(ValueType::Elem(ElemType::U64))
                }
                "is_none" | "validate" => Some(ValueType::Elem(ElemType::Bool)),
                "div_euclid" => infer_expr_type(&mc.receiver, ctx),
                "step" => {
                    if infer_expr_type(&mc.receiver, ctx)
                        == Some(ValueType::Elem(ElemType::QuadraturePhasor))
                    {
                        return Some(ValueType::Tuple2(ElemType::F64, ElemType::F64));
                    }
                    if infer_expr_type(&mc.receiver, ctx)
                        == Some(ValueType::Elem(ElemType::TailFlusher))
                    {
                        return Some(ValueType::Tuple2(ElemType::F32, ElemType::Bool));
                    }
                    None
                }
                "rem_euclid" => {
                    infer_expr_type(&mc.receiver, ctx).or(Some(ValueType::Elem(ElemType::F64)))
                }
                "map_or" => mc
                    .args
                    .first()
                    .and_then(|a| infer_expr_type(a, ctx))
                    .or_else(|| {
                        if let Some(Expr::Closure(ec)) = mc.args.get(1) {
                            infer_expr_type(&ec.body, ctx)
                        } else {
                            None
                        }
                    })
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
                    if let Expr::MethodCall(lst) = &*mc.receiver
                        && matches!(lst.method.to_string().as_str(), "last" | "first")
                        && let Some(sname) = expr_ident_name(&lst.receiver)
                        && ctx.slice_f32_params.contains_key(&sname)
                    {
                        return Some(ValueType::Elem(ElemType::F32));
                    }
                    None
                }
                _ => infer_expr_type(&mc.receiver, ctx),
            }
        }
        Expr::Index(ExprIndex { expr: base, .. }) => match infer_expr_type(base, ctx) {
            Some(ValueType::Elem(ElemType::U64Buf)) => Some(ValueType::Elem(ElemType::U64)),
            Some(ValueType::Elem(ElemType::F32Buf)) => Some(ValueType::Elem(ElemType::F32)),
            Some(ValueType::Elem(ElemType::TemporalFrameBuf)) => {
                Some(ValueType::Elem(ElemType::TemporalFrame))
            }
            Some(ValueType::Array(elem, _)) => Some(ValueType::Elem(elem)),
            Some(ValueType::StaticSlice(elem, _)) => Some(ValueType::Elem(elem)),
            Some(ValueType::Array2D(elem, inner_n, _)) => Some(ValueType::Array(elem, inner_n)),
            Some(ValueType::Array3D(elem, k, m, _)) => Some(ValueType::Array2D(elem, k, m)),
            Some(ValueType::ArrayTuple2(a, b, _)) => Some(ValueType::Tuple2(a, b)),
            Some(ValueType::ArrayTuple3(a, b, c, _)) => Some(ValueType::Tuple3(a, b, c)),
            Some(ValueType::ArrayTupleArr2D(e, a, b, c, _)) => {
                Some(ValueType::TupleArrArr2D(e, a, b, c))
            }
            _ => Some(ValueType::Elem(ElemType::F32)),
        },
        Expr::Call(ExprCall { func, args, .. }) => {
            if let Expr::Path(ExprPath { path, .. }) = &**func {
                let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
                if segs.as_slice() == ["Some"] && args.len() == 1 {
                    match infer_expr_type(&args[0], ctx) {
                        Some(ValueType::Elem(ElemType::Helper(hidx))) => {
                            return Some(ValueType::OptHelper(hidx));
                        }
                        Some(ValueType::Elem(ElemType::F32)) => {
                            return Some(ValueType::OptF32);
                        }
                        Some(ValueType::Elem(ElemType::F64)) => {
                            return Some(ValueType::OptF64);
                        }
                        Some(ValueType::Elem(ElemType::U8)) => {
                            return Some(ValueType::OptU8);
                        }
                        Some(ValueType::Elem(ElemType::U64)) => {
                            return Some(ValueType::OptU64);
                        }
                        _ => {}
                    }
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
                if segs.last().map(String::as_str) == Some("fast_powf_unit")
                    || segs.last().map(String::as_str) == Some("fade_gain")
                {
                    return Some(ValueType::Elem(ElemType::F32));
                }
                if segs.len() == 1
                    && let Some(cl) = ctx.local_closures.get(&segs[0])
                {
                    if let Some(rt) = cl.ret_ty {
                        return Some(rt);
                    }
                    return match &cl.body {
                        Expr::Block(ExprBlock { block, .. }) => {
                            block.stmts.last().and_then(|st| match st {
                                Stmt::Expr(e, None) => infer_expr_type(e, ctx),
                                _ => None,
                            })
                        }
                        other => infer_expr_type(other, ctx),
                    };
                }
                if segs.as_slice() == ["FixedTap", "new"] {
                    return Some(ValueType::Elem(ElemType::FixedTap));
                }
                if segs.as_slice() == ["BlockAllpass", "new"] {
                    return Some(ValueType::Elem(ElemType::BlockAllpass));
                }
                if segs.as_slice() == ["DelayBank", "new"] {
                    return Some(ValueType::Elem(ElemType::DelayBank));
                }
                if segs.as_slice() == ["Wander", "new"] {
                    return Some(ValueType::Elem(ElemType::Wander));
                }
                if segs.as_slice() == ["collect"] {
                    return Some(ValueType::Array2D(ElemType::F32, 32, 2));
                }
                if segs.ends_with(&["QuadraturePhasor".to_string(), "new".to_string()]) {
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
                if segs.as_slice() == ["Curve", "from_index"] {
                    return Some(ValueType::Elem(ElemType::Curve));
                }
                if segs.as_slice() == ["Emphasis", "default"] {
                    return Some(ValueType::Elem(ElemType::Emphasis));
                }
                if segs.first().map(String::as_str) == Some("Shaper") {
                    return Some(ValueType::Elem(ElemType::Shaper));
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
                    && last == "cubic_weights"
                {
                    return Some(ValueType::Array(ElemType::F32, 4));
                }
                if let Some(last) = segs.last()
                    && matches!(last.as_str(), "wrap_unit_f64" | "wrap_tau_f64")
                {
                    return Some(ValueType::Elem(ElemType::F64));
                }
                if segs.len() == 2 && segs[0] == "f64" && segs[1] == "from" {
                    return Some(ValueType::Elem(ElemType::F64));
                }
                if segs.len() == 2 && segs[0] == "f32" && segs[1] == "from" {
                    return Some(ValueType::Elem(ElemType::F32));
                }
                if segs.as_slice() == ["Partial", "default"] {
                    return Some(ValueType::Elem(ElemType::Partial));
                }
                if segs.as_slice() == ["PartialSet", "default"] {
                    return Some(ValueType::Elem(ElemType::PartialSet));
                }
                if segs.as_slice() == ["TemporalFrame", "default"] {
                    return Some(ValueType::Elem(ElemType::TemporalFrame));
                }
                if segs.as_slice() == ["SpectralShape", "default"] {
                    return Some(ValueType::Elem(ElemType::SpectralShape));
                }
                if segs.as_slice() == ["MorphRecipe", "default"] {
                    return Some(ValueType::Elem(ElemType::MorphRecipe));
                }
                if segs.len() == 1
                    && let Some(sf) = ctx.slice_free_fns.get(&segs[0])
                    && let ReturnType::Type(_, rty) = &sf.sig.output
                {
                    return ValueType::from_syn(
                        rty,
                        &ctx.int_consts,
                        &ctx.helper_map,
                        &ctx.type_aliases,
                    );
                }
                if segs.len() == 2 && segs[0] == "f32" && segs[1] == "from" {
                    return Some(ValueType::Elem(ElemType::F32));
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
        Expr::If(if_expr) => {
            fn infer_with_locals(
                e: &Expr,
                locals: &std::collections::HashMap<String, Option<ValueType>>,
                ctx: &EmitCtx,
            ) -> Option<ValueType> {
                match e {
                    Expr::Path(ExprPath {
                        path, qself: None, ..
                    }) if path.segments.len() == 1 => {
                        let id = path.segments[0].ident.to_string();
                        if let Some(&lvt) = locals.get(&id) {
                            return lvt;
                        }
                        infer_expr_type(e, ctx)
                    }
                    Expr::Paren(ExprParen { expr: inner, .. })
                    | Expr::Unary(ExprUnary { expr: inner, .. })
                    | Expr::Reference(ExprReference { expr: inner, .. }) => {
                        infer_with_locals(inner, locals, ctx)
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
                        | BinOp::Or(_) => Some(ValueType::Elem(ElemType::Bool)),
                        BinOp::Shl(_) | BinOp::Shr(_) => infer_with_locals(left, locals, ctx),
                        _ => infer_with_locals(left, locals, ctx)
                            .or_else(|| infer_with_locals(right, locals, ctx)),
                    },
                    Expr::MethodCall(mc)
                        if matches!(
                            mc.method.to_string().as_str(),
                            "abs"
                                | "sin"
                                | "cos"
                                | "tan"
                                | "atan"
                                | "atan2"
                                | "exp"
                                | "exp2"
                                | "ln"
                                | "ln_1p"
                                | "log10"
                                | "log2"
                                | "sqrt"
                                | "powf"
                                | "powi"
                                | "min"
                                | "max"
                                | "clamp"
                                | "floor"
                                | "ceil"
                                | "round"
                                | "fract"
                                | "tanh"
                                | "cosh"
                                | "recip"
                                | "hypot"
                                | "reverse_bits"
                                | "to_radians"
                                | "mul_add"
                        ) =>
                    {
                        infer_with_locals(&mc.receiver, locals, ctx)
                    }
                    Expr::MethodCall(mc) if mc.method == "trailing_zeros" => {
                        Some(ValueType::Elem(ElemType::U32))
                    }
                    Expr::Tuple(ExprTuple { elems, .. }) if elems.len() == 2 => {
                        let a = infer_with_locals(&elems[0], locals, ctx)
                            .and_then(ValueType::scalar)?;
                        let b = infer_with_locals(&elems[1], locals, ctx)
                            .and_then(ValueType::scalar)?;
                        Some(ValueType::Tuple2(a, b))
                    }
                    other => infer_expr_type(other, ctx),
                }
            }
            let infer_block_tail = |block: &syn::Block| -> Option<ValueType> {
                let tail = block.stmts.last().and_then(|st| match st {
                    Stmt::Expr(e, None) => Some(e),
                    _ => None,
                })?;
                if block.stmts.len() == 1 {
                    return infer_expr_type(tail, ctx);
                }
                let mut locals: std::collections::HashMap<String, Option<ValueType>> =
                    std::collections::HashMap::new();
                for st in &block.stmts[..block.stmts.len() - 1] {
                    if let Stmt::Local(loc) = st {
                        match &loc.pat {
                            Pat::Type(pt) => {
                                if let Pat::Ident(pi) = &*pt.pat {
                                    let vt = ValueType::from_syn(
                                        &pt.ty,
                                        &ctx.int_consts,
                                        &ctx.helper_map,
                                        &ctx.type_aliases,
                                    );
                                    locals.insert(pi.ident.to_string(), vt);
                                }
                            }
                            Pat::Ident(pi) => {
                                let vt = loc
                                    .init
                                    .as_ref()
                                    .and_then(|init| infer_with_locals(&init.expr, &locals, ctx));
                                locals.insert(pi.ident.to_string(), vt);
                            }
                            other => {
                                let mut bound = HashSet::new();
                                collect_pat_idents(other, &mut bound);
                                for name in bound {
                                    locals.insert(name, None);
                                }
                            }
                        }
                    }
                }
                infer_with_locals(tail, &locals, ctx)
            };
            let then_tail = if_expr.then_branch.stmts.last().and_then(|st| match st {
                Stmt::Expr(e, None) => Some(e),
                _ => None,
            });
            let then_is_unsuffixed_lit = matches!(
                then_tail,
                Some(Expr::Lit(ExprLit {
                    lit: Lit::Float(lf),
                    ..
                })) if lf.suffix().is_empty()
            ) || matches!(
                then_tail,
                Some(Expr::Lit(ExprLit {
                    lit: Lit::Int(li),
                    ..
                })) if li.suffix().is_empty()
            );
            let else_ty = || {
                if_expr
                    .else_branch
                    .as_ref()
                    .and_then(|(_, eb)| match &**eb {
                        Expr::Block(ExprBlock { block, .. }) => infer_block_tail(block),
                        other => infer_expr_type(other, ctx),
                    })
            };
            if then_is_unsuffixed_lit {
                else_ty().or_else(|| infer_block_tail(&if_expr.then_branch))
            } else {
                infer_block_tail(&if_expr.then_branch).or_else(else_ty)
            }
        }
        _ => None,
    }
}

/// Extract the root variable identifier of a mutable place expression (`buf`, `buf[i]`, `s.field`, `*p`).
pub(super) fn expr_place_root_ident(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Path(_) => expr_ident_name(expr),
        Expr::Field(ExprField { base, .. })
        | Expr::Index(ExprIndex { expr: base, .. })
        | Expr::Paren(ExprParen { expr: base, .. })
        | Expr::Reference(ExprReference { expr: base, .. })
        | Expr::Unary(ExprUnary { expr: base, .. }) => expr_place_root_ident(base),
        _ => None,
    }
}

/// Collect every pattern-bound local identifier introduced anywhere inside `expr`
/// (including `let`, `for`, `if let`, `while let`, `match` arms, and inner closures).
pub(super) fn collect_bound_idents_expr(expr: &Expr, out: &mut HashSet<String>) {
    match expr {
        Expr::Block(ExprBlock { block, .. }) => collect_bound_idents_block(block, out),
        Expr::If(ei) => {
            collect_bound_idents_expr(&ei.cond, out);
            collect_bound_idents_block(&ei.then_branch, out);
            if let Some((_, eb)) = &ei.else_branch {
                collect_bound_idents_expr(eb, out);
            }
        }
        Expr::Let(el) => {
            collect_pat_idents(&el.pat, out);
            collect_bound_idents_expr(&el.expr, out);
        }
        Expr::While(ew) => {
            collect_bound_idents_expr(&ew.cond, out);
            collect_bound_idents_block(&ew.body, out);
        }
        Expr::ForLoop(fl) => {
            collect_pat_idents(&fl.pat, out);
            collect_bound_idents_expr(&fl.expr, out);
            collect_bound_idents_block(&fl.body, out);
        }
        Expr::Loop(el) => collect_bound_idents_block(&el.body, out),
        Expr::Match(em) => {
            collect_bound_idents_expr(&em.expr, out);
            for arm in &em.arms {
                collect_pat_idents(&arm.pat, out);
                if let Some((_, g)) = &arm.guard {
                    collect_bound_idents_expr(g, out);
                }
                collect_bound_idents_expr(&arm.body, out);
            }
        }
        Expr::Closure(ec) => {
            for p in &ec.inputs {
                collect_pat_idents(p, out);
            }
            collect_bound_idents_expr(&ec.body, out);
        }
        Expr::Binary(eb) => {
            collect_bound_idents_expr(&eb.left, out);
            collect_bound_idents_expr(&eb.right, out);
        }
        Expr::Assign(ea) => {
            collect_bound_idents_expr(&ea.left, out);
            collect_bound_idents_expr(&ea.right, out);
        }
        Expr::Call(ec) => {
            collect_bound_idents_expr(&ec.func, out);
            for a in &ec.args {
                collect_bound_idents_expr(a, out);
            }
        }
        Expr::MethodCall(mc) => {
            collect_bound_idents_expr(&mc.receiver, out);
            for a in &mc.args {
                collect_bound_idents_expr(a, out);
            }
        }
        Expr::Field(ef) => collect_bound_idents_expr(&ef.base, out),
        Expr::Index(ei) => {
            collect_bound_idents_expr(&ei.expr, out);
            collect_bound_idents_expr(&ei.index, out);
        }
        Expr::Tuple(et) => {
            for e in &et.elems {
                collect_bound_idents_expr(e, out);
            }
        }
        Expr::Array(ea) => {
            for e in &ea.elems {
                collect_bound_idents_expr(e, out);
            }
        }
        Expr::Repeat(er) => {
            collect_bound_idents_expr(&er.expr, out);
            collect_bound_idents_expr(&er.len, out);
        }
        Expr::Struct(es) => {
            for fv in &es.fields {
                collect_bound_idents_expr(&fv.expr, out);
            }
            if let Some(rest) = &es.rest {
                collect_bound_idents_expr(rest, out);
            }
        }
        Expr::Paren(ep) => collect_bound_idents_expr(&ep.expr, out),
        Expr::Unary(eu) => collect_bound_idents_expr(&eu.expr, out),
        Expr::Reference(er) => collect_bound_idents_expr(&er.expr, out),
        Expr::Cast(ec) => collect_bound_idents_expr(&ec.expr, out),
        Expr::Return(er) => {
            if let Some(e) = &er.expr {
                collect_bound_idents_expr(e, out);
            }
        }
        Expr::Range(er) => {
            if let Some(s) = &er.start {
                collect_bound_idents_expr(s, out);
            }
            if let Some(e) = &er.end {
                collect_bound_idents_expr(e, out);
            }
        }
        _ => {}
    }
}

pub(super) fn collect_bound_idents_block(block: &syn::Block, out: &mut HashSet<String>) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Local(loc) => {
                collect_pat_idents(&loc.pat, out);
                if let Some(init) = &loc.init {
                    collect_bound_idents_expr(&init.expr, out);
                    if let Some((_, div)) = &init.diverge {
                        collect_bound_idents_expr(div, out);
                    }
                }
            }
            Stmt::Expr(e, _) => collect_bound_idents_expr(e, out),
            _ => {}
        }
    }
}

/// Shared argument lowering for associated calls on helper structs (`Helper::method(...)`
/// and `Self::method(...)` inside a helper impl), supporting paired `(&[f32]) -> (Ptr, len)`
/// slice parameters with single-evaluated `F32Buf` hoisting and `&mut` scalar parameters.
#[inline(never)]
fn lower_helper_assoc_call(
    hidx: usize,
    method: &str,
    args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
    ctx: &mut EmitCtx,
) -> Result<String, LowerError> {
    let hname = ctx.helpers[hidx].name.clone();
    let ptypes = ctx.helpers[hidx]
        .method_param_types
        .get(method)
        .cloned()
        .unwrap_or_default();
    let pmut = ctx.helpers[hidx]
        .method_param_mut
        .get(method)
        .cloned()
        .unwrap_or_default();
    let slice_flags = ctx.helpers[hidx]
        .method_slice_f32_params
        .get(method)
        .cloned()
        .unwrap_or_default();
    let lid = ctx.alloc_loop_id();
    let mut lets = String::new();
    let mut lowered = Vec::with_capacity(args.len() + 2);
    let mut scalar_idx = 0usize;
    for (idx, a) in args.iter().enumerate() {
        if slice_flags.get(idx).copied().unwrap_or(false) {
            if infer_expr_type(a, ctx) == Some(ValueType::Elem(ElemType::F32Buf)) {
                let e = lower_expr(a, ctx, None)?;
                let btmp = format!("__hsb_{lid}_{idx}");
                writeln!(lets, "let {btmp}: F32Buf = {e}").unwrap();
                lowered.push(format!("std.ffi.Ptr.as_const<f32>({btmp}.ptr)"));
                lowered.push(format!("{btmp}.len"));
            } else if let Some(aname) = expr_ident_name(a)
                && let Some(len_var) = ctx.slice_f32_params.get(&aname).cloned()
            {
                lowered.push(aname);
                lowered.push(len_var);
            } else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "unsupported `&[f32]` argument to `{hname}::{method}`"
                )));
            }
            continue;
        }
        let ty_hint = ptypes
            .get(scalar_idx)
            .copied()
            .or_else(|| infer_expr_type(a, ctx))
            .or(Some(ValueType::Elem(ElemType::F32)));
        let s = lower_expr(a, ctx, ty_hint)?;
        if pmut.get(scalar_idx).copied().unwrap_or(false) {
            lowered.push(format!("mut {s}"));
        } else {
            lowered.push(s);
        }
        scalar_idx += 1;
    }
    if lets.is_empty() {
        Ok(format!("h_{hname}_{method}({})", lowered.join(", ")))
    } else {
        Ok(format!(
            "{{ {lets} h_{hname}_{method}({}) }}",
            lowered.join(", ")
        ))
    }
}
