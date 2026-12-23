use std::collections::HashSet;

use syn::{
    BinOp, Block, Expr, ExprAssign, ExprBinary, ExprBlock, ExprBreak, ExprCall, ExprClosure,
    ExprContinue, ExprIf, ExprIndex, ExprLet, ExprLit, ExprMatch, ExprPath, ExprRange,
    ExprReference, ExprReturn, ExprStruct, ExprTuple, ExprUnary, Item, Lit, Local, Member, Pat,
    PatIdent, PatLit, PatOr, PatReference, PatSlice, PatTuple, PatTupleStruct, PatWild,
    RangeLimits, Stmt, Type, UnOp,
};

use super::*;

pub(super) fn lower_block(
    block: &Block,
    ctx: &mut EmitCtx,
    indent: usize,
    expected_tail: Option<ValueType>,
) -> Result<String, LowerError> {
    // Snapshot lexical scopes so inner declarations and shadowing never leak out
    // of blocks (`if`, `else`, `match`, `for`, nested `{ ... }`).
    let snap = ctx.snapshot_scope();
    let saved_field_init = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
    let saved_ctor_ret = std::mem::replace(&mut ctx.in_ctor_return_expr, false);
    let saved_fn_tail = std::mem::replace(&mut ctx.in_fn_tail_expr, false);
    let res = lower_block_inner(
        block,
        ctx,
        indent,
        expected_tail,
        saved_field_init,
        saved_ctor_ret,
        saved_fn_tail,
    );
    ctx.in_fn_tail_expr = saved_fn_tail;
    ctx.in_primary_struct_field_init = saved_field_init;
    ctx.in_ctor_return_expr = saved_ctor_ret;
    ctx.restore_scope(snap);
    res
}

pub(super) fn infer_unsuffixed_local_from_stmts(
    vname: &str,
    is_float: bool,
    stmts: &[Stmt],
    ctx: &EmitCtx,
) -> Option<ValueType> {
    pub(super) fn accepts(vt: ValueType, is_float: bool) -> bool {
        matches!(
            (is_float, vt),
            (true, ValueType::Elem(ElemType::F32 | ElemType::F64))
                | (
                    false,
                    ValueType::Elem(ElemType::U64 | ElemType::U32 | ElemType::I32 | ElemType::U8,)
                )
        )
    }
    pub(super) fn scan_expr(
        vname: &str,
        is_float: bool,
        expr: &Expr,
        ctx: &EmitCtx,
    ) -> Option<ValueType> {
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
            }) => {
                if expr_ident_name(left).as_deref() == Some(vname)
                    && let Some(vt) = infer_expr_type(right, ctx)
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
            Expr::Binary(ExprBinary {
                left,
                op: BinOp::And(_) | BinOp::Or(_),
                right,
                ..
            }) => {
                if let Some(vt) = scan_expr(vname, is_float, left, ctx) {
                    return Some(vt);
                }
                if let Some(vt) = scan_expr(vname, is_float, right, ctx) {
                    return Some(vt);
                }
            }
            Expr::Array(ea) => {
                for el in &ea.elems {
                    if let Some(vt) = scan_expr(vname, is_float, el, ctx) {
                        return Some(vt);
                    }
                }
            }
            Expr::Tuple(et) => {
                for el in &et.elems {
                    if let Some(vt) = scan_expr(vname, is_float, el, ctx) {
                        return Some(vt);
                    }
                }
            }
            Expr::Range(er) => {
                if let Some(st) = &er.start
                    && let Some(vt) = scan_expr(vname, is_float, st, ctx)
                {
                    return Some(vt);
                }
                if let Some(en) = &er.end
                    && let Some(vt) = scan_expr(vname, is_float, en, ctx)
                {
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
            Expr::Field(ef) => {
                return scan_expr(vname, is_float, &ef.base, ctx);
            }
            Expr::Return(er) => {
                if let Some(e) = &er.expr {
                    return scan_expr(vname, is_float, e, ctx);
                }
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
                let mut bound = HashSet::new();
                collect_pat_idents(&fl.pat, &mut bound);
                if bound.contains(vname) {
                    return None;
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
                let mut bound = HashSet::new();
                collect_pat_idents(&loc.pat, &mut bound);
                if bound.contains(vname) {
                    // Shadowed by a new local declaration: stop scanning remaining statements.
                    return None;
                }
            }
            _ => {}
        }
    }
    None
}

/// Infer the `Option<T>` type of an untyped `let mut x = None;` local by scanning subsequent
/// statements for `x = Some(inner)` assignments (including inside `for` loops whose `.enumerate()`
/// or range index binds a `u64` variable), stopping if `x` is shadowed.
fn infer_none_local_opt_type(vname: &str, stmts: &[Stmt], ctx: &EmitCtx) -> Option<ValueType> {
    fn scan_expr(
        vname: &str,
        expr: &Expr,
        u64_loop_vars: &HashSet<String>,
        ctx: &EmitCtx,
    ) -> Option<ValueType> {
        match expr {
            Expr::Assign(ea) if expr_ident_name(&ea.left).as_deref() == Some(vname) => {
                if let Expr::Call(ExprCall { func, args, .. }) = &*ea.right
                    && expr_ident_name(func).as_deref() == Some("Some")
                    && args.len() == 1
                {
                    if let Some(arg_name) = expr_ident_name(&args[0])
                        && u64_loop_vars.contains(&arg_name)
                    {
                        return Some(ValueType::OptU64);
                    }
                    match infer_expr_type(&args[0], ctx) {
                        Some(ValueType::Elem(ElemType::U64)) => return Some(ValueType::OptU64),
                        Some(ValueType::Elem(ElemType::U8)) => return Some(ValueType::OptU8),
                        Some(ValueType::Elem(ElemType::F32)) => return Some(ValueType::OptF32),
                        Some(ValueType::Elem(ElemType::F64)) => return Some(ValueType::OptF64),
                        Some(ValueType::Elem(ElemType::PartialSet)) => {
                            return Some(ValueType::OptPartialSet);
                        }
                        Some(ValueType::Elem(ElemType::Helper(hidx))) => {
                            return Some(ValueType::OptHelper(hidx));
                        }
                        _ => {}
                    }
                }
                None
            }
            Expr::Block(b) => scan_stmts(vname, &b.block.stmts, u64_loop_vars, ctx),
            Expr::If(ei) => {
                scan_stmts(vname, &ei.then_branch.stmts, u64_loop_vars, ctx).or_else(|| {
                    ei.else_branch
                        .as_ref()
                        .and_then(|(_, e)| scan_expr(vname, e, u64_loop_vars, ctx))
                })
            }
            Expr::While(ew) => scan_stmts(vname, &ew.body.stmts, u64_loop_vars, ctx),
            Expr::ForLoop(fl) => {
                let mut pat_bound = HashSet::new();
                collect_pat_idents(&fl.pat, &mut pat_bound);
                if pat_bound.contains(vname) {
                    return None;
                }
                let mut next_u64 = u64_loop_vars.clone();
                for b in &pat_bound {
                    next_u64.remove(b);
                }
                if let Expr::Range(er) = &*fl.expr
                    && let Pat::Ident(pi) = &*fl.pat
                {
                    let is_signed = er
                        .start
                        .as_deref()
                        .and_then(|e| infer_expr_type(e, ctx))
                        .is_some_and(|t| !matches!(t, ValueType::Elem(ElemType::U64)))
                        || er
                            .end
                            .as_deref()
                            .and_then(|e| infer_expr_type(e, ctx))
                            .is_some_and(|t| !matches!(t, ValueType::Elem(ElemType::U64)));
                    if !is_signed {
                        next_u64.insert(pi.ident.to_string());
                    }
                } else if let Expr::MethodCall(mc) = &*fl.expr
                    && mc.method == "enumerate"
                    && let Pat::Tuple(pt) = &*fl.pat
                    && let Some(Pat::Ident(pi)) = pt.elems.first()
                {
                    next_u64.insert(pi.ident.to_string());
                }
                scan_stmts(vname, &fl.body.stmts, &next_u64, ctx)
            }
            Expr::Match(em) => em.arms.iter().find_map(|a| {
                let mut pat_bound = HashSet::new();
                collect_pat_idents(&a.pat, &mut pat_bound);
                if pat_bound.contains(vname) {
                    return None;
                }
                let mut next_u64 = u64_loop_vars.clone();
                for b in &pat_bound {
                    next_u64.remove(b);
                }
                scan_expr(vname, &a.body, &next_u64, ctx)
            }),
            _ => None,
        }
    }
    fn scan_stmts(
        vname: &str,
        stmts: &[Stmt],
        u64_loop_vars: &HashSet<String>,
        ctx: &EmitCtx,
    ) -> Option<ValueType> {
        let mut active_u64 = u64_loop_vars.clone();
        for st in stmts {
            match st {
                Stmt::Expr(e, _) => {
                    if let Some(vt) = scan_expr(vname, e, &active_u64, ctx) {
                        return Some(vt);
                    }
                }
                Stmt::Local(loc) => {
                    if let Some(init) = &loc.init
                        && let Some(vt) = scan_expr(vname, &init.expr, &active_u64, ctx)
                    {
                        return Some(vt);
                    }
                    let mut bound = HashSet::new();
                    collect_pat_idents(&loc.pat, &mut bound);
                    if bound.contains(vname) {
                        return None;
                    }
                    for b in &bound {
                        active_u64.remove(b);
                    }
                }
                _ => {}
            }
        }
        None
    }
    scan_stmts(vname, stmts, &HashSet::new(), ctx)
}

pub(super) fn expr_contains_return(e: &Expr) -> bool {
    match e {
        Expr::Return(_) => true,
        Expr::Block(b) => b.block.stmts.iter().any(stmt_contains_return),
        Expr::If(ei) => {
            expr_contains_return(&ei.cond)
                || ei.then_branch.stmts.iter().any(stmt_contains_return)
                || ei
                    .else_branch
                    .as_ref()
                    .is_some_and(|(_, eb)| expr_contains_return(eb))
        }
        Expr::Match(m) => {
            expr_contains_return(&m.expr)
                || m.arms.iter().any(|a| {
                    a.guard
                        .as_ref()
                        .is_some_and(|(_, g)| expr_contains_return(g))
                        || expr_contains_return(&a.body)
                })
        }
        Expr::ForLoop(fl) => {
            expr_contains_return(&fl.expr) || fl.body.stmts.iter().any(stmt_contains_return)
        }
        Expr::While(ew) => {
            expr_contains_return(&ew.cond) || ew.body.stmts.iter().any(stmt_contains_return)
        }
        Expr::Loop(el) => el.body.stmts.iter().any(stmt_contains_return),
        Expr::Binary(b) => expr_contains_return(&b.left) || expr_contains_return(&b.right),
        Expr::Unary(u) => expr_contains_return(&u.expr),
        Expr::Assign(a) => expr_contains_return(&a.left) || expr_contains_return(&a.right),
        Expr::Call(c) => expr_contains_return(&c.func) || c.args.iter().any(expr_contains_return),
        Expr::MethodCall(m) => {
            expr_contains_return(&m.receiver) || m.args.iter().any(expr_contains_return)
        }
        Expr::Paren(p) => expr_contains_return(&p.expr),
        Expr::Reference(r) => expr_contains_return(&r.expr),
        Expr::Index(i) => expr_contains_return(&i.expr) || expr_contains_return(&i.index),
        Expr::Field(f) => expr_contains_return(&f.base),
        Expr::Cast(c) => expr_contains_return(&c.expr),
        Expr::Array(a) => a.elems.iter().any(expr_contains_return),
        Expr::Repeat(r) => expr_contains_return(&r.expr) || expr_contains_return(&r.len),
        Expr::Tuple(t) => t.elems.iter().any(expr_contains_return),
        Expr::Struct(s) => s.fields.iter().any(|f| expr_contains_return(&f.expr)),
        Expr::Let(el) => expr_contains_return(&el.expr),
        _ => false,
    }
}

pub(super) fn stmt_contains_return(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Local(l) => l.init.as_ref().is_some_and(|i| {
            expr_contains_return(&i.expr)
                || i.diverge
                    .as_ref()
                    .is_some_and(|(_, d)| expr_contains_return(d))
        }),
        Stmt::Expr(e, _) => expr_contains_return(e),
        _ => false,
    }
}

fn local_is_sole_returned_self(local: &Local, remaining_stmts: &[Stmt]) -> bool {
    let vname = match &local.pat {
        Pat::Ident(pi) => pi.ident.to_string(),
        Pat::Type(pt) => match &*pt.pat {
            Pat::Ident(pi) => pi.ident.to_string(),
            _ => return false,
        },
        _ => return false,
    };
    let Some(Stmt::Expr(tail_expr, None)) = remaining_stmts.last() else {
        return false;
    };
    if expr_ident_name(tail_expr).as_deref() != Some(vname.as_str()) {
        return false;
    }
    for st in &remaining_stmts[..remaining_stmts.len() - 1] {
        if stmt_contains_return(st) {
            return false;
        }
        if let Stmt::Local(loc) = st {
            let mut bound = HashSet::new();
            collect_pat_idents(&loc.pat, &mut bound);
            if bound.contains(&vname) {
                return false;
            }
        }
    }
    true
}

fn local_is_moved_into_returned_self_heap_field(
    local: &Local,
    remaining_stmts: &[Stmt],
    tail_ctor_ret: bool,
    ctx: &EmitCtx,
) -> Option<String> {
    if !tail_ctor_ret {
        return None;
    }
    let vname = match &local.pat {
        Pat::Ident(pi) => pi.ident.to_string(),
        Pat::Type(pt) => match &*pt.pat {
            Pat::Ident(pi) => pi.ident.to_string(),
            _ => return None,
        },
        _ => return None,
    };
    let check_struct = |es: &ExprStruct| -> Option<String> {
        let target_seg = es
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        if target_seg != "Self" && target_seg != ctx.current_self_struct_name() {
            return None;
        }
        let empty_bound = HashSet::new();
        let mut matched_field: Option<String> = None;
        for fv in &es.fields {
            let mut free = HashSet::new();
            collect_free_idents_expr(&fv.expr, &empty_bound, &mut free);
            if !free.contains(&vname) {
                continue;
            }
            // Reject duplicate moves (`Self { a: v, b: v }`) or non-direct uses (`Self { a: foo(v) }`).
            if matched_field.is_some()
                || expr_ident_name(&fv.expr).as_deref() != Some(vname.as_str())
            {
                return None;
            }
            let Member::Named(id) = &fv.member else {
                return None;
            };
            let fname = id.to_string();
            let is_valid_moved = ctx
                .current_self_field_types()
                .get(&fname)
                .is_some_and(|vt| vt.contains_heap(&ctx.helpers))
                || (ctx.active_helper_struct.is_none()
                    && ctx.fixed_vec_pair_fields.contains_key(&fname));
            if !is_valid_moved {
                return None;
            }
            matched_field = Some(fname);
        }
        matched_field
    };
    let mut moved_field: Option<String> = None;
    let empty_bound = HashSet::new();
    for (i, st) in remaining_stmts.iter().enumerate() {
        let is_last = i + 1 == remaining_stmts.len();
        if stmt_contains_return(st) {
            return None;
        }
        match st {
            Stmt::Local(loc) => {
                let mut bound = HashSet::new();
                collect_pat_idents(&loc.pat, &mut bound);
                if bound.contains(&vname) {
                    return None;
                }
                if let Some(init) = &loc.init {
                    if let Expr::Struct(es) = &*init.expr
                        && local_is_sole_returned_self(loc, &remaining_stmts[i + 1..])
                    {
                        if moved_field.is_some() {
                            return None;
                        }
                        moved_field = check_struct(es);
                    } else {
                        let mut free = HashSet::new();
                        collect_free_idents_expr(&init.expr, &empty_bound, &mut free);
                        if free.contains(&vname) {
                            // Allow read-only inspection into a provably non-heap local
                            // (e.g. `let chunk = diffusers.iter().flatten().map(BlockAllpass::len).fold(CHUNK, usize::min)`),
                            // but reject any alias/copy (`let b = a;`, `let b = [a];`, etc.).
                            let safe_scalar_read = expr_ident_name(&init.expr).as_deref()
                                != Some(vname.as_str())
                                && matches!(
                                    infer_expr_type(&init.expr, ctx),
                                    Some(ValueType::Elem(e)) if !ValueType::Elem(e).contains_heap(&ctx.helpers)
                                );
                            if !safe_scalar_read {
                                return None;
                            }
                        }
                    }
                }
            }
            Stmt::Expr(Expr::Struct(es), None) if is_last => {
                if moved_field.is_some() {
                    return None;
                }
                moved_field = check_struct(es);
            }
            _ => {}
        }
    }
    moved_field
}

/// Try to lower Pattern B fixed-capacity `Vec<Helper>` constructor initialization:
/// `let mut v = Vec::with_capacity(N); for pat in &CONST_ARR { ... v.push(expr); }`
/// directly into an unrolled `[Helper; N]` Blood array literal.
fn try_lower_ctor_vec_with_capacity_pair(
    local: &Local,
    next_stmt: &Stmt,
    remaining_after_pair: &[Stmt],
    tail_ctor_ret: bool,
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<Option<String>, LowerError> {
    if !ctx.in_ctor || !tail_ctor_ret {
        return Ok(None);
    }
    let Some(init) = &local.init else {
        return Ok(None);
    };
    let vname = match &local.pat {
        Pat::Ident(pi) => pi.ident.to_string(),
        Pat::Type(pt) => match &*pt.pat {
            Pat::Ident(pi) => pi.ident.to_string(),
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    let Some(target_field) = local_is_moved_into_returned_self_heap_field(
        local,
        remaining_after_pair,
        tail_ctor_ret,
        ctx,
    ) else {
        return Ok(None);
    };
    let (pair_fixed_len, helper_fixed) = if let Some(pair_len) =
        (ctx.active_helper_struct.is_none())
            .then(|| ctx.fixed_vec_pair_fields.get(&target_field).copied())
            .flatten()
    {
        (Some(pair_len), None)
    } else if let Some(hf) = ctx.active_fixed_vec_field(&target_field) {
        (None, Some(hf))
    } else {
        return Ok(None);
    };
    let fixed_len = pair_fixed_len.unwrap_or_else(|| helper_fixed.unwrap().1);
    let Expr::Call(ec) = &*init.expr else {
        return Ok(None);
    };
    if ec.args.len() != 1 {
        return Ok(None);
    }
    let Expr::Path(ep) = &*ec.func else {
        return Ok(None);
    };
    let segs: Vec<String> = ep
        .path
        .segments
        .iter()
        .map(|s| s.ident.to_string())
        .collect();
    if segs.as_slice() != ["Vec", "with_capacity"]
        || eval_const_usize(&ec.args[0], &ctx.int_consts) != Some(fixed_len)
    {
        return Ok(None);
    }
    let Stmt::Expr(Expr::ForLoop(fl), _) = next_stmt else {
        return Ok(None);
    };
    if block_contains_loop_ctrl(&fl.body, true, true)
        || fl.body.stmts.iter().any(stmt_contains_return)
    {
        return Ok(None);
    }
    let Some(Stmt::Expr(Expr::MethodCall(mc_push), _)) = fl.body.stmts.last() else {
        return Ok(None);
    };
    if mc_push.method != "push"
        || mc_push.args.len() != 1
        || expr_ident_name(&mc_push.receiver).as_deref() != Some(vname.as_str())
    {
        return Ok(None);
    }
    // Fail closed if `vname` is referenced anywhere in the prefix statements or inside `push(...)`'s arg.
    let mut loop_free = HashSet::new();
    let empty_bound = HashSet::new();
    for pst in &fl.body.stmts[..fl.body.stmts.len() - 1] {
        match pst {
            Stmt::Local(loc) => {
                if let Some(li) = &loc.init {
                    collect_free_idents_expr(&li.expr, &empty_bound, &mut loop_free);
                }
            }
            Stmt::Expr(e, _) => collect_free_idents_expr(e, &empty_bound, &mut loop_free),
            _ => {}
        }
    }
    collect_free_idents_expr(&mc_push.args[0], &empty_bound, &mut loop_free);
    if loop_free.contains(&vname) {
        return Ok(None);
    }
    let arr_expr = match &*fl.expr {
        Expr::Reference(r) => &*r.expr,
        other => other,
    };
    if let Some(pair_len) = pair_fixed_len {
        let pad = "    ".repeat(indent);
        let Expr::Range(ExprRange {
            start: Some(st_e),
            limits: RangeLimits::HalfOpen(_),
            end: Some(en_e),
            ..
        }) = arr_expr
        else {
            return Ok(None);
        };
        if eval_const_usize(st_e, &ctx.int_consts) != Some(0)
            || eval_const_usize(en_e, &ctx.int_consts) != Some(pair_len)
        {
            return Ok(None);
        }
        let Pat::Ident(k_pat) = &*fl.pat else {
            return Ok(None);
        };
        let kname = k_pat.ident.to_string();
        reject_reserved_ident(&kname, ctx, "vec pair init loop var")?;
        reject_reserved_ident(&vname, ctx, "vec pair local")?;
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_fi = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
        ctx.record_local_rebind(&kname);
        ctx.var_types
            .insert(kname.clone(), ValueType::Elem(ElemType::U64));
        let prefix_stmts = &fl.body.stmts[..fl.body.stmts.len() - 1];
        let mut body_lines = String::new();
        let mut step_res = Ok(());
        for (pi, pst) in prefix_stmts.iter().enumerate() {
            match pst {
                Stmt::Local(loc) => {
                    match lower_local(loc, &prefix_stmts[pi + 1..], None, ctx, indent + 1) {
                        Ok(Some(line)) => body_lines.push_str(&line),
                        Ok(None) => {}
                        Err(e) => {
                            step_res = Err(e);
                            break;
                        }
                    }
                }
                Stmt::Expr(e, _) => match lower_stmt_expr(e, ctx, indent + 1, None) {
                    Ok(Some(code)) => body_lines.push_str(&code),
                    Ok(None) => match lower_expr(e, ctx, None) {
                        Ok(es) => writeln!(body_lines, "{pad}    {es}").unwrap(),
                        Err(err) => {
                            step_res = Err(err);
                            break;
                        }
                    },
                    Err(err) => {
                        step_res = Err(err);
                        break;
                    }
                },
                _ => {
                    step_res = Err(LowerError::UnsupportedConstruct(
                        "unsupported statement inside `Vec::with_capacity` pair init loop".into(),
                    ));
                    break;
                }
            }
        }
        let push_res = step_res.and_then(|()| {
            lower_expr(
                &mc_push.args[0],
                ctx,
                Some(ValueType::Tuple2(ElemType::F32, ElemType::F32)),
            )
        });
        ctx.in_primary_struct_field_init = saved_fi;
        ctx.restore_scope(snap);
        let push_s = push_res?;
        ctx.record_local_rebind(&vname);
        let blood_vname = bind_blood_local_name(&vname, ctx, "vec pair local")?;
        ctx.var_types.insert(
            vname,
            ValueType::ArrayTuple2(ElemType::F32, ElemType::F32, pair_len),
        );
        return Ok(Some(format!(
            "{pad}let {blood_vname}: [(f32, f32); {pair_len}] = [(0.0f32, 0.0f32); {pair_len}]\n\
             {pad}let __vpi_{lid}: u64 = 0u64\n\
             {pad}while __vpi_{lid} < {pair_len}u64 {{\n\
             {pad}    let {kname}: u64 = __vpi_{lid}\n\
             {body_lines}\
             {pad}    {blood_vname}[__vpi_{lid}] = {push_s}\n\
             {pad}    __vpi_{lid} += 1u64\n\
             {pad}}}\n"
        )));
    }
    let hidx = helper_fixed.unwrap().0;
    let arr_ty = infer_expr_type(arr_expr, ctx);
    let arr_len = match arr_ty {
        Some(ValueType::Array(_, n)) | Some(ValueType::ArrayTuple2(_, _, n)) => n,
        _ => return Ok(None),
    };
    if arr_len != fixed_len {
        return Ok(None);
    }
    let arr_s = lower_expr(arr_expr, ctx, arr_ty)?;
    let inner_pat = match &*fl.pat {
        Pat::Reference(PatReference { pat, .. }) => &**pat,
        other => other,
    };
    let push_expr = &mc_push.args[0];
    let prefix_stmts = &fl.body.stmts[..fl.body.stmts.len() - 1];
    let elem_ty = ValueType::Elem(ElemType::Helper(hidx));
    let mut items = Vec::with_capacity(fixed_len);
    for idx in 0..fixed_len {
        let lid = ctx.alloc_loop_id();
        let snap = ctx.snapshot_scope();
        let saved_fi = std::mem::replace(&mut ctx.in_primary_struct_field_init, false);
        let mut elem_code = String::new();
        let bind_res: Result<(), LowerError> = match (inner_pat, arr_ty) {
            (Pat::Tuple(PatTuple { elems, .. }), Some(ValueType::ArrayTuple2(ta, tb, _)))
                if elems.len() == 2 =>
            {
                let a_opt = match &elems[0] {
                    Pat::Ident(pi) => Some(pi.ident.to_string()),
                    Pat::Wild(_) => None,
                    _ => {
                        ctx.in_primary_struct_field_init = saved_fi;
                        ctx.restore_scope(snap);
                        return Err(LowerError::UnsupportedConstruct(
                            "complex tuple pattern in `Vec::with_capacity` loop".into(),
                        ));
                    }
                };
                let b_opt = match &elems[1] {
                    Pat::Ident(pi) => Some(pi.ident.to_string()),
                    Pat::Wild(_) => None,
                    _ => {
                        ctx.in_primary_struct_field_init = saved_fi;
                        ctx.restore_scope(snap);
                        return Err(LowerError::UnsupportedConstruct(
                            "complex tuple pattern in `Vec::with_capacity` loop".into(),
                        ));
                    }
                };
                writeln!(elem_code, "let __vp_{lid} = {arr_s}[{idx}u64]").unwrap();
                if let Some(an) = a_opt {
                    reject_reserved_ident(&an, ctx, "vec-init tuple binding")?;
                    ctx.record_local_rebind(&an);
                    ctx.var_types.insert(an.clone(), ValueType::Elem(ta));
                    writeln!(
                        elem_code,
                        "let {an}: {} = __vp_{lid}.0",
                        ta.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
                if let Some(bn) = b_opt {
                    reject_reserved_ident(&bn, ctx, "vec-init tuple binding")?;
                    ctx.record_local_rebind(&bn);
                    ctx.var_types.insert(bn.clone(), ValueType::Elem(tb));
                    writeln!(
                        elem_code,
                        "let {bn}: {} = __vp_{lid}.1",
                        tb.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
                Ok(())
            }
            (Pat::Ident(pi), Some(ValueType::Array(et, _))) => {
                let bn = pi.ident.to_string();
                reject_reserved_ident(&bn, ctx, "vec-init loop binding")?;
                ctx.record_local_rebind(&bn);
                ctx.var_types.insert(bn.clone(), ValueType::Elem(et));
                writeln!(
                    elem_code,
                    "let {bn}: {} = {arr_s}[{idx}u64]",
                    et.blood_name(&ctx.helpers)
                )
                .unwrap();
                Ok(())
            }
            _ => Err(LowerError::UnsupportedConstruct(
                "unsupported pattern in `Vec::with_capacity` constructor loop".into(),
            )),
        };
        if let Err(e) = bind_res {
            ctx.in_primary_struct_field_init = saved_fi;
            ctx.restore_scope(snap);
            return Err(e);
        }
        let mut prefix_res = Ok(());
        for (pi, pst) in prefix_stmts.iter().enumerate() {
            match pst {
                Stmt::Local(loc) => {
                    match lower_local(loc, &prefix_stmts[pi + 1..], None, ctx, indent + 2) {
                        Ok(Some(line)) => elem_code.push_str(&line),
                        Ok(None) => {}
                        Err(e) => {
                            prefix_res = Err(e);
                            break;
                        }
                    }
                }
                Stmt::Expr(e, _) => match lower_stmt_expr(e, ctx, indent + 2, None) {
                    Ok(Some(code)) => elem_code.push_str(&code),
                    Ok(None) => match lower_expr(e, ctx, None) {
                        Ok(es) => writeln!(elem_code, "{es}").unwrap(),
                        Err(err) => {
                            prefix_res = Err(err);
                            break;
                        }
                    },
                    Err(err) => {
                        prefix_res = Err(err);
                        break;
                    }
                },
                _ => {
                    prefix_res = Err(LowerError::UnsupportedConstruct(
                        "unsupported statement inside `Vec::with_capacity` constructor loop".into(),
                    ));
                    break;
                }
            }
        }
        let val_res = prefix_res.and_then(|()| {
            ctx.in_primary_struct_field_init = true;
            lower_expr(push_expr, ctx, Some(elem_ty))
        });
        ctx.in_primary_struct_field_init = saved_fi;
        ctx.restore_scope(snap);
        let val_s = val_res?;
        items.push(format!("{{ {elem_code}{val_s} }}"));
    }
    let pad = "    ".repeat(indent);
    ctx.record_local_rebind(&vname);
    let blood_vname = bind_blood_local_name(&vname, ctx, "local")?;
    let vt = ValueType::Array(ElemType::Helper(hidx), fixed_len);
    ctx.var_types.insert(vname, vt);
    Ok(Some(format!(
        "{pad}let {blood_vname}: {} = [{}]\n",
        vt.blood_name(&ctx.helpers),
        items.join(", ")
    )))
}

pub(super) fn lower_block_inner(
    block: &Block,
    ctx: &mut EmitCtx,
    indent: usize,
    expected_tail: Option<ValueType>,
    tail_field_init: bool,
    tail_ctor_ret: bool,
    tail_fn_body: bool,
) -> Result<String, LowerError> {
    let mut s = String::new();
    let pad = "    ".repeat(indent);
    let len = block.stmts.len();
    let mut idx = 0;
    while idx < len {
        let stmt = &block.stmts[idx];
        let is_last = idx + 1 == len;
        match stmt {
            Stmt::Local(local) => {
                if idx + 1 < len
                    && let Some(vec_code) = try_lower_ctor_vec_with_capacity_pair(
                        local,
                        &block.stmts[idx + 1],
                        &block.stmts[idx + 2..],
                        tail_ctor_ret,
                        ctx,
                        indent,
                    )?
                {
                    s.push_str(&vec_code);
                    idx += 2;
                    continue;
                }
                let rem = &block.stmts[idx + 1..];
                let allow_ctor_ret = tail_ctor_ret && local_is_sole_returned_self(local, rem);
                let moved_heap_field = if ctx.in_ctor {
                    local_is_moved_into_returned_self_heap_field(local, rem, tail_ctor_ret, ctx)
                } else {
                    None
                };
                let allow_heap_local_init = moved_heap_field.is_some();
                let prev_cr = std::mem::replace(&mut ctx.in_ctor_return_expr, allow_ctor_ret);
                let prev_fi =
                    std::mem::replace(&mut ctx.in_primary_struct_field_init, allow_heap_local_init);
                let line_res = lower_local(local, rem, moved_heap_field.as_deref(), ctx, indent);
                ctx.in_primary_struct_field_init = prev_fi;
                ctx.in_ctor_return_expr = prev_cr;
                if let Some(line) = line_res? {
                    s.push_str(&line);
                }
            }
            Stmt::Expr(expr, semi) => {
                if ctx.in_rtmem_method
                    && idx + 4 < len
                    && let Some(deint_code) = try_lower_rtmem_stereo_deinterleave(
                        &block.stmts[idx..idx + 5],
                        ctx,
                        indent,
                    )?
                {
                    s.push_str(&deint_code);
                    idx += 5;
                    continue;
                }
                let is_tail = is_last && semi.is_none();
                let tail_ty = if is_tail { expected_tail } else { None };
                let prev_fi = std::mem::replace(
                    &mut ctx.in_primary_struct_field_init,
                    is_tail && tail_field_init,
                );
                let prev_cr =
                    std::mem::replace(&mut ctx.in_ctor_return_expr, is_tail && tail_ctor_ret);
                let prev_fn_tail =
                    std::mem::replace(&mut ctx.in_fn_tail_expr, is_tail && tail_fn_body);
                let stmt_res = lower_stmt_expr(expr, ctx, indent, tail_ty);
                let expr_res = match stmt_res {
                    Ok(Some(stmt_code)) => {
                        s.push_str(&stmt_code);
                        Ok(())
                    }
                    Ok(None) => match lower_expr(expr, ctx, tail_ty) {
                        Ok(e) => {
                            writeln!(s, "{pad}{e}").unwrap();
                            Ok(())
                        }
                        Err(e) => Err(e),
                    },
                    Err(e) => Err(e),
                };
                ctx.in_fn_tail_expr = prev_fn_tail;
                ctx.in_primary_struct_field_init = prev_fi;
                ctx.in_ctor_return_expr = prev_cr;
                expr_res?;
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
                let Some(vt) =
                    ValueType::from_syn(&c.ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
                else {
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
            Stmt::Item(Item::Use(iu)) => {
                fn is_safe_local_use(tree: &syn::UseTree, depth: usize) -> bool {
                    match tree {
                        syn::UseTree::Path(up) => {
                            if depth == 0 {
                                matches!(
                                    up.ident.to_string().as_str(),
                                    "manifold_node" | "crate" | "super"
                                ) && is_safe_local_use(&up.tree, depth + 1)
                            } else {
                                is_safe_local_use(&up.tree, depth + 1)
                            }
                        }
                        syn::UseTree::Name(un) => {
                            depth > 0
                                && !matches!(
                                    un.ident.to_string().as_str(),
                                    "PI" | "TAU" | "SQRT_2" | "FRAC_1_SQRT_2"
                                )
                        }
                        syn::UseTree::Group(ug) => {
                            depth > 0 && ug.items.iter().all(|t| is_safe_local_use(t, depth))
                        }
                        _ => false,
                    }
                }
                if !is_safe_local_use(&iu.tree, 0) {
                    return Err(LowerError::UnsupportedConstruct(
                        "unsupported local `use` inside function body".into(),
                    ));
                }
            }
            Stmt::Item(_) => {
                return Err(LowerError::UnsupportedConstruct(
                    "nested item inside function body".into(),
                ));
            }
        }
        idx += 1;
    }
    Ok(s)
}

pub(super) fn lower_local(
    local: &Local,
    remaining_stmts: &[Stmt],
    moved_heap_field: Option<&str>,
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<Option<String>, LowerError> {
    let pad = "    ".repeat(indent);
    let Some(init) = &local.init else {
        return Err(LowerError::UnsupportedConstruct(
            "uninitialized `let`".into(),
        ));
    };

    // Static variable-length tuple slice match (arity 2, 3, or 4, including empty `&[]` arms):
    // `let pts: &[(f32, f32, T)] = match idx { 1 => &[(...), ...], _ => &[] };`
    if let Pat::Type(pt) = &local.pat
        && let Pat::Ident(pi) = &*pt.pat
        && let Type::Reference(r) = &*pt.ty
        && r.mutability.is_none()
        && let Type::Slice(sl) = &*r.elem
        && let Type::Tuple(tup) = &*sl.elem
        && matches!(tup.elems.len(), 2..=4)
        && let Some(elem_tys) = tup
            .elems
            .iter()
            .map(|te| {
                match ValueType::from_syn(te, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases) {
                    Some(ValueType::Elem(e)) => Some(e),
                    _ => None,
                }
            })
            .collect::<Option<Vec<ElemType>>>()
        && let Some(tup_vt) = match elem_tys.as_slice() {
            [a, b] => Some(ValueType::Tuple2(*a, *b)),
            [a, b, c] => Some(ValueType::Tuple3(*a, *b, *c)),
            [a, b, c, d] => Some(ValueType::Tuple4(*a, *b, *c, *d)),
            _ => None,
        }
        && !tup_vt.contains_heap(&ctx.helpers)
        && let Expr::Match(em) = &*init.expr
        && !em.arms.is_empty()
    {
        let vname = pi.ident.to_string();
        reject_reserved_ident(&vname, ctx, "static tuple slice")?;
        let mut arm_arrays: Vec<(&syn::Pat, &syn::ExprArray)> = Vec::with_capacity(em.arms.len());
        let mut max_len = 0usize;
        let mut ok = true;
        for arm in &em.arms {
            if arm.guard.is_some() {
                ok = false;
                break;
            }
            if let Pat::Ident(api) = &arm.pat {
                let aname = api.ident.to_string();
                if api.subpat.is_some() || !ctx.const_types.contains_key(&aname) {
                    return Err(LowerError::UnsupportedConstruct(
                        "binding catch-all pattern in static tuple slice match is unsupported"
                            .into(),
                    ));
                }
            }
            let body_ref = match &*arm.body {
                Expr::Reference(er) if er.mutability.is_none() => &*er.expr,
                _ => {
                    ok = false;
                    break;
                }
            };
            let Expr::Array(arr) = body_ref else {
                ok = false;
                break;
            };
            max_len = max_len.max(arr.elems.len());
            arm_arrays.push((&arm.pat, arr));
        }
        if ok && max_len > 0 && max_len <= 64 {
            let Some(zero_tup) = tup_vt.default_zero_blood(&ctx.helpers) else {
                return Err(LowerError::UnsupportedConstruct(
                    "static tuple slice element type has no zero placeholder".into(),
                ));
            };
            let scr_ty = infer_expr_type(&em.expr, ctx);
            let scr_s = lower_expr(&em.expr, ctx, scr_ty)?;
            let lid = ctx.alloc_loop_id();
            let scr_v = format!("__tsm_{lid}");
            let arr_v = format!("__tsa_{lid}");
            let len_v = format!("__tsl_{lid}");
            let tup_ty_s = tup_vt.blood_name(&ctx.helpers);
            let mut out = String::new();
            writeln!(out, "{pad}let {scr_v} = {scr_s}").unwrap();
            writeln!(
                out,
                "{pad}let {arr_v}: [{tup_ty_s}; {max_len}] = [{zero_tup}; {max_len}]"
            )
            .unwrap();
            writeln!(out, "{pad}let {len_v}: u64 = 0u64").unwrap();
            let mut first = true;
            let mut saw_unconditional = false;
            for (pat, arr) in arm_arrays {
                if saw_unconditional {
                    return Err(LowerError::UnsupportedConstruct(
                        "match arm after unconditional wildcard in static tuple slice match".into(),
                    ));
                }
                let cond_opt = match_pat_condition(pat, &scr_v, scr_ty, ctx)?;
                if cond_opt.is_none() {
                    saw_unconditional = true;
                }
                let alen = arr.elems.len();
                match (first, cond_opt) {
                    (true, Some(cond)) => {
                        writeln!(out, "{pad}if {cond} {{").unwrap();
                        first = false;
                    }
                    (false, Some(cond)) => {
                        writeln!(out, "{pad}}} else if {cond} {{").unwrap();
                    }
                    (true, None) => {
                        writeln!(out, "{pad}{{").unwrap();
                        first = false;
                    }
                    (false, None) => {
                        writeln!(out, "{pad}}} else {{").unwrap();
                    }
                }
                if alen > 0 {
                    let mut items = Vec::with_capacity(max_len);
                    for el in &arr.elems {
                        items.push(lower_expr(el, ctx, Some(tup_vt))?);
                    }
                    while items.len() < max_len {
                        items.push(zero_tup.clone());
                    }
                    let arr_lit = format!("[{}]", items.join(", "));
                    writeln!(out, "{pad}    {arr_v} = {arr_lit}").unwrap();
                }
                writeln!(out, "{pad}    {len_v} = {alen}u64").unwrap();
            }
            writeln!(out, "{pad}}}").unwrap();
            ctx.record_local_rebind(&vname);
            ctx.static_tuple_slices
                .insert(vname, (arr_v, len_v, elem_tys, max_len));
            return Ok(Some(out));
        }
    }

    // Static variable-length scalar slice match:
    // `let notes: &[u8] = match preset { 1 => &[48, ...], ..., _ => return };`
    if let Pat::Type(pt) = &local.pat
        && let Pat::Ident(pi) = &*pt.pat
        && let Type::Reference(r) = &*pt.ty
        && r.mutability.is_none()
        && let Type::Slice(sl) = &*r.elem
        && let Some(ValueType::Elem(el_ty)) = ValueType::from_syn(
            &sl.elem,
            &ctx.int_consts,
            &ctx.helper_map,
            &ctx.type_aliases,
        )
        && !ValueType::Elem(el_ty).contains_heap(&ctx.helpers)
        && let Expr::Match(em) = &*init.expr
        && !em.arms.is_empty()
    {
        let vname = pi.ident.to_string();
        reject_reserved_ident(&vname, ctx, "static scalar slice")?;
        enum ScalarSliceArm<'a> {
            Array(&'a syn::ExprArray),
            Return(&'a syn::Expr),
        }
        let mut arms: Vec<(&syn::Pat, ScalarSliceArm<'_>)> = Vec::with_capacity(em.arms.len());
        let mut max_len = 0usize;
        let mut ok = true;
        for arm in &em.arms {
            if arm.guard.is_some() {
                ok = false;
                break;
            }
            if let Pat::Ident(api) = &arm.pat {
                let aname = api.ident.to_string();
                if api.subpat.is_some() || !ctx.const_types.contains_key(&aname) {
                    return Err(LowerError::UnsupportedConstruct(
                        "binding catch-all pattern in static slice match is unsupported".into(),
                    ));
                }
            }
            match &*arm.body {
                Expr::Reference(er) if er.mutability.is_none() => {
                    if let Expr::Array(arr) = &*er.expr {
                        max_len = max_len.max(arr.elems.len());
                        arms.push((&arm.pat, ScalarSliceArm::Array(arr)));
                    } else {
                        ok = false;
                        break;
                    }
                }
                Expr::Return(_) => {
                    arms.push((&arm.pat, ScalarSliceArm::Return(&arm.body)));
                }
                _ => {
                    ok = false;
                    break;
                }
            }
        }
        if ok && max_len > 0 && max_len <= 64 {
            let Some(zero_el) = el_ty.default_zero_blood(&ctx.helpers) else {
                return Err(LowerError::UnsupportedConstruct(
                    "static slice element type has no zero placeholder".into(),
                ));
            };
            let scr_ty = infer_expr_type(&em.expr, ctx);
            let scr_s = lower_expr(&em.expr, ctx, scr_ty)?;
            let lid = ctx.alloc_loop_id();
            let scr_v = format!("__ssm_{lid}");
            let el_ty_s = el_ty.blood_name(&ctx.helpers);
            let mut out = String::new();
            writeln!(out, "{pad}let {scr_v} = {scr_s}").unwrap();
            writeln!(
                out,
                "{pad}let {vname}: ([{el_ty_s}; {max_len}], u64) = ([{zero_el}; {max_len}], 0u64)"
            )
            .unwrap();
            let mut first = true;
            let mut saw_unconditional = false;
            for (pat, kind) in arms {
                if saw_unconditional {
                    return Err(LowerError::UnsupportedConstruct(
                        "match arm after unconditional wildcard in static slice match".into(),
                    ));
                }
                let cond_opt = match_pat_condition(pat, &scr_v, scr_ty, ctx)?;
                if cond_opt.is_none() {
                    saw_unconditional = true;
                }
                match (first, cond_opt) {
                    (true, Some(cond)) => {
                        writeln!(out, "{pad}if {cond} {{").unwrap();
                        first = false;
                    }
                    (false, Some(cond)) => {
                        writeln!(out, "{pad}}} else if {cond} {{").unwrap();
                    }
                    (true, None) => {
                        writeln!(out, "{pad}{{").unwrap();
                        first = false;
                    }
                    (false, None) => {
                        writeln!(out, "{pad}}} else {{").unwrap();
                    }
                }
                match kind {
                    ScalarSliceArm::Array(arr) => {
                        let mut items = Vec::with_capacity(max_len);
                        for el in &arr.elems {
                            items.push(lower_expr(el, ctx, Some(ValueType::Elem(el_ty)))?);
                        }
                        while items.len() < max_len {
                            items.push(zero_el.clone());
                        }
                        writeln!(
                            out,
                            "{pad}    {vname} = ([{}], {}u64)",
                            items.join(", "),
                            arr.elems.len()
                        )
                        .unwrap();
                    }
                    ScalarSliceArm::Return(ret_expr) => {
                        if let Some(st) = lower_stmt_expr(ret_expr, ctx, indent + 1, None)? {
                            out.push_str(&st);
                        } else {
                            return Err(LowerError::UnsupportedConstruct(
                                "unsupported return arm in static slice match".into(),
                            ));
                        }
                    }
                }
            }
            if !saw_unconditional {
                return Err(LowerError::UnsupportedConstruct(
                    "static slice match must end with an unconditional wildcard arm".into(),
                ));
            }
            writeln!(out, "{pad}}}").unwrap();
            ctx.record_local_rebind(&vname);
            ctx.var_types
                .insert(vname, ValueType::StaticSlice(el_ty, max_len));
            return Ok(Some(out));
        }
    }

    // Optional stereo output zeroing closure:
    // ONLY match when the closure body is proven to zero every channel with `fill(0.0)`
    // (`|band: &mut Option<&mut [&mut [f32]]>| { if let Some(out) = band.as_deref_mut() { for ch in out.iter_mut() { ... fill(0.0); } } }`).
    if ctx.current_fn_is_process_planar
        && let Pat::Ident(PatIdent { ident, .. }) = &local.pat
        && let Expr::Closure(ec) = &*init.expr
        && ec.inputs.len() == 1
        && let Pat::Type(pt) = &ec.inputs[0]
        && let Pat::Ident(param_id) = &*pt.pat
        && let Type::Reference(r) = &*pt.ty
        && r.mutability.is_some()
        && let Type::Path(tp) = &*r.elem
        && tp.path.segments.last().is_some_and(|s| s.ident == "Option")
    {
        if !is_verified_zero_band_closure_body(&ec.body, &param_id.ident.to_string()) {
            return Err(LowerError::UnsupportedConstruct(format!(
                "closure `{}` taking `&mut Option<...>` does not match a verified zero-fill body",
                ident
            )));
        }
        let vname = ident.to_string();
        reject_reserved_ident(&vname, ctx, "zero_band closure")?;
        ctx.record_local_rebind(&vname);
        ctx.zero_band_closures.insert(vname);
        return Ok(None);
    }

    // `let (recent, delayed) = arr.split_at(mid);` on fixed `[f32; N]` -> two `slice_f32_views`
    if let Pat::Tuple(PatTuple { elems, .. }) = &local.pat
        && elems.len() == 2
        && let (Pat::Ident(pa), Pat::Ident(pb)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc) = &*init.expr
        && mc.method == "split_at"
        && mc.args.len() == 1
        && let Some(ValueType::Array(ElemType::F32, arr_n)) = infer_expr_type(&mc.receiver, ctx)
    {
        let aname = pa.ident.to_string();
        let bname = pb.ident.to_string();
        reject_reserved_ident(&aname, ctx, "split_at left binding")?;
        reject_reserved_ident(&bname, ctx, "split_at right binding")?;
        let arr_s = lower_expr(
            &mc.receiver,
            ctx,
            Some(ValueType::Array(ElemType::F32, arr_n)),
        )?;
        let mid_s = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
        let lid = ctx.alloc_loop_id();
        let arr_tmp = format!("__spa_{lid}");
        let m_tmp = format!("__spm_{lid}");
        let r_tmp = format!("__spr_{lid}");
        ctx.record_local_rebind(&aname);
        ctx.record_local_rebind(&bname);
        ctx.slice_f32_views.insert(
            aname,
            (arr_tmp.clone(), "0u64".to_string(), m_tmp.clone(), arr_n),
        );
        ctx.slice_f32_views.insert(
            bname,
            (arr_tmp.clone(), m_tmp.clone(), r_tmp.clone(), arr_n),
        );
        return Ok(Some(format!(
            "{pad}let {arr_tmp}: [f32; {arr_n}] = {arr_s}\n\
             {pad}let {m_tmp}: u64 = min_u64({mid_s}, {arr_n}u64)\n\
             {pad}let {r_tmp}: u64 = sat_sub_u64({arr_n}u64, {m_tmp})\n"
        )));
    }

    // `let (o_chunks, o_rem) = out.as_chunks_mut::<4>();` / `let (i_chunks, i_rem) = inp.as_chunks::<4 | 8>();`
    // Supports planar audio/control pointers, `subslice_input_bindings`, `mut_row_slice_aliases`,
    // `slice_f32_views`, and fixed `[f32; N]` arrays/prefix slices.
    if let Pat::Tuple(PatTuple { elems, .. }) = &local.pat
        && elems.len() == 2
        && let (Pat::Ident(pc), Pat::Ident(pr)) = (&elems[0], &elems[1])
        && let Expr::MethodCall(mc) = &*init.expr
        && matches!(
            mc.method.to_string().as_str(),
            "as_chunks" | "as_chunks_mut"
        )
        && let Some(chunk_sz @ (4 | 8)) = extract_method_turbofish_usize(mc, &ctx.int_consts)
    {
        let is_mut = mc.method == "as_chunks_mut";
        let resolved: Option<(Chunk4Source, Option<String>)> = if !is_mut
            && let Some(sname) = expr_ident_name(&mc.receiver)
            && let Some((arr_s, off_s, len_s, _)) = ctx.slice_f32_views.get(&sname).cloned()
        {
            Some((
                Chunk4Source {
                    is_mut: false,
                    is_row: true,
                    target: arr_s,
                    base_off: off_s,
                    len: len_s,
                    chunk_size: chunk_sz,
                },
                None,
            ))
        } else if ctx.current_fn_is_process_planar
            && !is_mut
            && let Some(sname) = expr_ident_name(&mc.receiver)
            && let Some((ptr, _, len_var)) = ctx.subslice_input_bindings.get(&sname).cloned()
        {
            Some((
                Chunk4Source {
                    is_mut: false,
                    is_row: false,
                    target: ptr,
                    base_off: "0u64".to_string(),
                    len: len_var,
                    chunk_size: chunk_sz,
                },
                None,
            ))
        } else if ctx.current_fn_is_process_planar
            && is_mut
            && let Some(sname) = expr_ident_name(&mc.receiver)
            && let Some((ptr, _, len_var)) = ctx.subslice_output_bindings.get(&sname).cloned()
        {
            Some((
                Chunk4Source {
                    is_mut: true,
                    is_row: false,
                    target: ptr,
                    base_off: "0u64".to_string(),
                    len: len_var,
                    chunk_size: chunk_sz,
                },
                None,
            ))
        } else if is_mut
            && let Some(aname) = expr_ident_name(&mc.receiver)
            && let Some((arr_s, len_s)) = ctx.mut_row_slice_aliases.get(&aname).cloned()
        {
            Some((
                Chunk4Source {
                    is_mut: true,
                    is_row: true,
                    target: arr_s,
                    base_off: "0u64".to_string(),
                    len: len_s,
                    chunk_size: chunk_sz,
                },
                None,
            ))
        } else if let Some((arr_e, ElemType::F32, arr_n, end_opt)) =
            extract_array_or_prefix_slice(&mc.receiver, ctx)
        {
            let arr_s = lower_expr(arr_e, ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let len_var = format!("__c4l_{lid}");
            let len_init = match end_opt {
                Some(ee) => {
                    let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    format!("{pad}let {len_var}: u64 = min_u64({es}, {arr_n}u64)\n")
                }
                None => format!("{pad}let {len_var}: u64 = {arr_n}u64\n"),
            };
            Some((
                Chunk4Source {
                    is_mut,
                    is_row: true,
                    target: arr_s,
                    base_off: "0u64".to_string(),
                    len: len_var,
                    chunk_size: chunk_sz,
                },
                Some(len_init),
            ))
        } else if ctx.current_fn_is_process_planar {
            let buf_opt = if is_mut {
                map_output_buf(&mc.receiver, ctx)
            } else {
                map_input_buf(&mc.receiver, ctx)
            };
            buf_opt.map(|ptr| {
                (
                    Chunk4Source {
                        is_mut,
                        is_row: false,
                        target: ptr,
                        base_off: "0u64".to_string(),
                        len: "frames".to_string(),
                        chunk_size: chunk_sz,
                    },
                    None,
                )
            })
        } else {
            None
        };
        if let Some((src, preamble)) = resolved {
            let cname = pc.ident.to_string();
            let rname = pr.ident.to_string();
            reject_reserved_ident(&cname, ctx, "as_chunks binding")?;
            reject_reserved_ident(&rname, ctx, "as_chunks remainder binding")?;
            ctx.record_local_rebind(&cname);
            ctx.record_local_rebind(&rname);
            ctx.chunk4_bufs.insert(cname, src.clone());
            ctx.rem4_bufs.insert(rname, src);
            return Ok(preamble);
        }
    }

    // `let [r0, r1, ...] = rows.get_disjoint_mut([i0, i1, ...]).unwrap();` on `Array2D`
    if let Pat::Slice(PatSlice {
        elems: pat_elems, ..
    }) = &local.pat
        && !pat_elems.is_empty()
        && let Expr::MethodCall(mc_unw) = &*init.expr
        && mc_unw.method == "unwrap"
        && mc_unw.args.is_empty()
        && let Expr::MethodCall(mc_gdm) = &*mc_unw.receiver
        && mc_gdm.method == "get_disjoint_mut"
        && mc_gdm.args.len() == 1
        && let Expr::Array(idx_arr) = &mc_gdm.args[0]
        && idx_arr.elems.len() == pat_elems.len()
        && let Some(ValueType::Array2D(elem_ty, inner_m, outer_n)) =
            infer_expr_type(&mc_gdm.receiver, ctx)
    {
        if outer_n == 0 {
            return Err(LowerError::UnsupportedConstruct(
                "`get_disjoint_mut` on an empty `Array2D` is unsupported".into(),
            ));
        }
        if ValueType::Elem(elem_ty).contains_heap(&ctx.helpers) {
            return Err(LowerError::UnsupportedConstruct(
                "`get_disjoint_mut` over heap-owning rows is unsupported".into(),
            ));
        }
        let mut names = Vec::with_capacity(pat_elems.len());
        let mut ok = true;
        for pe in pat_elems {
            if let Pat::Ident(pi) = pe {
                names.push(pi.ident.to_string());
            } else {
                ok = false;
                break;
            }
        }
        if ok {
            for n in &names {
                reject_reserved_ident(n, ctx, "get_disjoint_mut row binding")?;
            }
            let arr_s = lower_expr(&mc_gdm.receiver, ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let mut decls = String::new();
            let mut idx_vars = Vec::with_capacity(names.len());
            for (k, ie) in idx_arr.elems.iter().enumerate() {
                let is = lower_expr(ie, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let iv = format!("__gdm_{lid}_{k}");
                writeln!(
                    decls,
                    "{pad}let {iv}: u64 = min_u64({is}, {}u64)",
                    outer_n - 1
                )
                .unwrap();
                idx_vars.push(iv);
            }
            for (bname, iv) in names.into_iter().zip(idx_vars) {
                ctx.record_local_rebind(&bname);
                ctx.var_types.remove(&bname);
                ctx.disjoint_row_aliases
                    .insert(bname, (arr_s.clone(), iv, elem_ty, inner_m));
            }
            return Ok(Some(decls));
        }
    }

    // Record simple local closures (1+ scalar or planar `&[f32]` args) and inline-expand calls.
    if let Pat::Ident(PatIdent { ident, .. }) = &local.pat
        && let Expr::Closure(ExprClosure {
            inputs,
            output,
            body,
            ..
        }) = &*init.expr
        && !inputs.is_empty()
    {
        let closure_ret_ty = match output {
            syn::ReturnType::Type(_, ty) => {
                ValueType::from_syn(ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
            }
            syn::ReturnType::Default => None,
        };
        let mut parsed_params: Vec<(String, Option<ValueType>, bool, bool)> =
            Vec::with_capacity(inputs.len());
        let mut ok = true;
        for inp in inputs {
            match inp {
                Pat::Ident(pi) => {
                    parsed_params.push((
                        pi.ident.to_string(),
                        Some(ValueType::Elem(ElemType::F32)),
                        false,
                        false,
                    ));
                }
                Pat::Type(pt) => {
                    let is_imm_slice = is_f32_slice_ref(&pt.ty, false);
                    let is_mut_slice = is_f32_slice_ref(&pt.ty, true);
                    if is_mut_slice && expr_contains_return(body) {
                        return Err(LowerError::UnsupportedConstruct(
                            "local closure with `&mut [f32]` slice parameter and `return` is not supported"
                                .into(),
                        ));
                    }
                    let is_mut_scalar_ref = matches!(
                        &*pt.ty,
                        Type::Reference(r) if r.mutability.is_some() && !matches!(&*r.elem, Type::Slice(_))
                    );
                    let pty = if is_imm_slice || is_mut_slice {
                        None
                    } else {
                        let Some(vt) = ValueType::from_syn(
                            &pt.ty,
                            &ctx.int_consts,
                            &ctx.helper_map,
                            &ctx.type_aliases,
                        ) else {
                            return Err(LowerError::UnsupportedConstruct(format!(
                                "local closure param has unsupported type `{}`",
                                type_summary(&pt.ty)
                            )));
                        };
                        Some(vt)
                    };
                    match &*pt.pat {
                        Pat::Ident(pi) => {
                            parsed_params.push((
                                pi.ident.to_string(),
                                pty,
                                is_mut_scalar_ref,
                                is_mut_slice,
                            ));
                        }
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
        for (pname, _, _, _) in &parsed_params {
            reject_reserved_ident(pname, ctx, "closure parameter")?;
        }
        let captured_vars = ctx.var_types.clone();
        let captured_in_bufs = ctx.input_buf_bindings.clone();
        let captured_out_bufs = ctx.output_buf_bindings.clone();
        let captured_shadowed_planar_args = ctx.shadowed_planar_args.clone();
        let captured_key_planar_active = ctx.key_planar_active;
        let captured_local_renames = ctx.local_renames.clone();
        let captured_epochs = ctx.binding_epochs.clone();
        ctx.record_local_rebind(&cname);
        ctx.var_types.remove(&cname);
        ctx.local_closures.insert(
            cname,
            LocalClosure {
                params: parsed_params,
                ret_ty: closure_ret_ty,
                body: (**body).clone(),
                captured_vars,
                captured_in_bufs,
                captured_out_bufs,
                captured_shadowed_planar_args,
                captured_key_planar_active,
                captured_local_renames,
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
        // `let (out_l, mut out_r) = if cond { let (first, rest) = output.split_at_mut(1); (&mut first[0][..frames], Some(&mut rest[0][..frames])) } else { (&mut output[0][..frames], None) };`
        if let Pat::Tuple(PatTuple { elems, .. }) = &local.pat
            && elems.len() == 2
            && let (Pat::Ident(pl), Pat::Ident(pr)) = (&elems[0], &elems[1])
            && let Expr::If(ei) = &*init.expr
            && ei.then_branch.stmts.len() == 2
            && let Stmt::Local(split_loc) = &ei.then_branch.stmts[0]
            && let Some(split_init) = &split_loc.init
            && let Expr::MethodCall(mc_split) = &*split_init.expr
            && mc_split.method == "split_at_mut"
            && mc_split.args.len() == 1
            && eval_const_usize(&mc_split.args[0], &ctx.int_consts) == Some(1)
            && let Some(port_name) = expr_ident_name(&mc_split.receiver)
            && !ctx.shadowed_planar_args.contains(&port_name)
            && let Some(slot) = ctx.port_plan.find_output_by_param(&port_name).cloned()
            && slot.chan_count == 2
            && is_verified_split_at_mut_stereo_if(ei, split_loc, &port_name)
        {
            let lname = pl.ident.to_string();
            let rname = pr.ident.to_string();
            let cond_s = lower_expr(&ei.cond, ctx, Some(ValueType::Elem(ElemType::Bool)))?;
            let lid = ctx.alloc_loop_id();
            let rptr = format!("__sr_{lid}");
            let out_r = slot.blood_ptrs[1].clone();
            ctx.record_local_rebind(&lname);
            ctx.record_local_rebind(&rname);
            ctx.var_types.remove(&lname);
            ctx.var_types.remove(&rname);
            ctx.output_buf_bindings
                .insert(lname, slot.blood_ptrs[0].clone());
            ctx.opt_single_output_buf.insert(rname, rptr.clone());
            return Ok(Some(format!(
                "{pad}let {rptr}: std.ffi.MutPtr<f32> = if {cond_s} {{ {out_r} }} else {{ std.ffi.MutPtr.null<f32>() }}\n"
            )));
        }
        // Full-frames planar stereo tuple re-slice:
        // `let (in_l, in_r) = (&in_l[..frames], &in_r[..frames]);`
        if let Pat::Tuple(PatTuple { elems, .. }) = &local.pat
            && elems.len() == 2
            && let (Pat::Ident(pl), Pat::Ident(pr)) = (&elems[0], &elems[1])
            && let Expr::Tuple(et) = &*init.expr
            && et.elems.len() == 2
            && let (Some(p0), Some(p1)) = (
                map_full_input_buf_or_slice(&et.elems[0], ctx),
                map_full_input_buf_or_slice(&et.elems[1], ctx),
            )
        {
            let lname = pl.ident.to_string();
            let rname = pr.ident.to_string();
            ctx.record_local_rebind(&lname);
            ctx.record_local_rebind(&rname);
            ctx.var_types.remove(&lname);
            ctx.var_types.remove(&rname);
            ctx.input_buf_bindings.insert(lname, p0);
            ctx.input_buf_bindings.insert(rname, p1);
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
            // Conditional input buffer alias: `let in_r = if cond { buf_a } else { buf_b };`
            // Always evaluates `cond` at runtime into a fresh `__ib_*` temp so it never
            // shadows reserved ABI parameters (`in_l`, `in_r`, etc.) and never drops `cond`.
            if let Expr::If(ei) = &*init.expr
                && ei.then_branch.stmts.len() == 1
                && let Stmt::Expr(then_e, None) = &ei.then_branch.stmts[0]
                && let Some(p1) = map_input_buf(then_e, ctx)
                && let Some((_, else_e)) = &ei.else_branch
                && let Expr::Block(eb) = &**else_e
                && eb.block.stmts.len() == 1
                && let Stmt::Expr(el_e, None) = &eb.block.stmts[0]
                && let Some(p2) = map_input_buf(el_e, ctx)
            {
                let cond_s = lower_expr(&ei.cond, ctx, Some(ValueType::Elem(ElemType::Bool)))?;
                let lid = ctx.alloc_loop_id();
                let ptr_tmp = format!("__ib_{lid}");
                ctx.record_local_rebind(&vname);
                ctx.var_types.remove(&vname);
                ctx.input_buf_bindings.insert(vname, ptr_tmp.clone());
                return Ok(Some(format!(
                    "{pad}let {ptr_tmp}: std.ffi.Ptr<f32> = if {cond_s} {{ {p1} }} else {{ {p2} }}\n"
                )));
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
            // Sub-block stereo planar pair:
            // `let dry = [&in_l[start..end], &in_r[start..end]];`
            // `let wet = [&mut out_l[start..end], &mut out_r[start..end]];`
            if let Expr::Array(arr) = &*init.expr
                && arr.elems.len() == 2
                && let (
                    Expr::Reference(ExprReference {
                        mutability: mut0,
                        expr: inner0,
                        ..
                    }),
                    Expr::Reference(ExprReference {
                        mutability: mut1,
                        expr: inner1,
                        ..
                    }),
                ) = (&arr.elems[0], &arr.elems[1])
                && mut0.is_some() == mut1.is_some()
                && let (
                    Expr::Index(ExprIndex {
                        expr: base0,
                        index: idx0,
                        ..
                    }),
                    Expr::Index(ExprIndex {
                        expr: base1,
                        index: idx1,
                        ..
                    }),
                ) = (&**inner0, &**inner1)
                && let (
                    Expr::Range(ExprRange {
                        start: Some(st0_e),
                        limits: RangeLimits::HalfOpen(_),
                        end: Some(en0_e),
                        ..
                    }),
                    Expr::Range(ExprRange {
                        start: Some(st1_e),
                        limits: RangeLimits::HalfOpen(_),
                        end: Some(en1_e),
                        ..
                    }),
                ) = (&**idx0, &**idx1)
            {
                let is_out = mut0.is_some();
                let resolved_pair = if is_out {
                    match (map_output_buf(base0, ctx), map_output_buf(base1, ctx)) {
                        (Some(p0), Some(p1)) => Some((p0, p1)),
                        _ => None,
                    }
                } else {
                    match (map_input_buf(base0, ctx), map_input_buf(base1, ctx)) {
                        (Some(p0), Some(p1)) => Some((p0, p1)),
                        _ => None,
                    }
                };
                if let Some((p0, p1)) = resolved_pair {
                    reject_reserved_ident(&vname, ctx, "planar subblock")?;
                    let st0_s = lower_expr(st0_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let en0_s = lower_expr(en0_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let st1_s = lower_expr(st1_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let en1_s = lower_expr(en1_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let lid = ctx.alloc_loop_id();
                    let ptr_l = format!("__sbl_{lid}");
                    let ptr_r = format!("__sbr_{lid}");
                    let len_var = format!("__sbn_{lid}");
                    ctx.record_local_rebind(&vname);
                    ctx.var_types.remove(&vname);
                    ctx.planar_subblock_pairs.insert(
                        vname,
                        PlanarSubblockPair {
                            is_out,
                            ptr_l: ptr_l.clone(),
                            ptr_r: ptr_r.clone(),
                            len_var: len_var.clone(),
                        },
                    );
                    let (ptr_ty, ctor, null_ctor) = if is_out {
                        (
                            "std.ffi.MutPtr<f32>",
                            "std.ffi.MutPtr.from_raw<f32>",
                            "std.ffi.MutPtr.null<f32>()",
                        )
                    } else {
                        (
                            "std.ffi.Ptr<f32>",
                            "std.ffi.Ptr.from_raw<f32>",
                            "std.ffi.Ptr.null<f32>()",
                        )
                    };
                    return Ok(Some(format!(
                        "{pad}let __sbst0_{lid}: u64 = min_u64({st0_s}, frames)\n\
                         {pad}let __sben0_{lid}: u64 = min_u64({en0_s}, frames)\n\
                         {pad}let __sbst1_{lid}: u64 = min_u64({st1_s}, frames)\n\
                         {pad}let __sben1_{lid}: u64 = min_u64({en1_s}, frames)\n\
                         {pad}let {ptr_l}: {ptr_ty} = if {p0}.is_null() {{ {null_ctor} }} else {{ {ctor}({p0}.raw() + __sbst0_{lid} * 4u64) }}\n\
                         {pad}let {ptr_r}: {ptr_ty} = if {p1}.is_null() {{ {null_ctor} }} else {{ {ctor}({p1}.raw() + __sbst1_{lid} * 4u64) }}\n\
                         {pad}let {len_var}: u64 = min_u64(sat_sub_u64(__sben0_{lid}, __sbst0_{lid}), sat_sub_u64(__sben1_{lid}, __sbst1_{lid}))\n"
                    )));
                }
            }
            // Optional stereo input `.filter(|p| p.iter().all(|s| s.len() >= frames))` -> verified no-op rebind
            // (every connected `manifold-node-v1` input port provides `frames` valid samples).
            if ctx.current_fn_is_process_planar
                && let Expr::MethodCall(mc_flt) = &*init.expr
                && mc_flt.method == "filter"
                && mc_flt.args.len() == 1
                && let Some(src_name) = expr_ident_name(&mc_flt.receiver)
                && !ctx.shadowed_planar_args.contains(&src_name)
                && let Some(slot) = ctx.port_plan.find_input_by_param(&src_name).cloned()
                && slot.chan_count == 2
                && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc_flt.args[0]
                && inputs.len() == 1
                && let Pat::Ident(p_in) = &inputs[0]
                && let Expr::MethodCall(mc_all) = &**body
                && mc_all.method == "all"
                && mc_all.args.len() == 1
                && let Expr::MethodCall(mc_it) = &*mc_all.receiver
                && mc_it.method == "iter"
                && expr_ident_name(&mc_it.receiver).as_deref()
                    == Some(p_in.ident.to_string().as_str())
                && let Expr::Closure(ExprClosure {
                    inputs: inner_in,
                    body: inner_body,
                    ..
                }) = &mc_all.args[0]
                && inner_in.len() == 1
                && let Pat::Ident(s_in) = &inner_in[0]
                && let Expr::Binary(ExprBinary {
                    left,
                    op: BinOp::Ge(_),
                    right,
                    ..
                }) = &**inner_body
                && let Expr::MethodCall(mc_len) = &**left
                && mc_len.method == "len"
                && mc_len.args.is_empty()
                && expr_ident_name(&mc_len.receiver).as_deref()
                    == Some(s_in.ident.to_string().as_str())
                && expr_ident_name(right).as_deref() == Some("frames")
            {
                if vname != src_name {
                    reject_reserved_ident(&vname, ctx, "filtered optional input port")?;
                    ctx.record_local_rebind(&vname);
                    ctx.active_opt_input_port = Some((vname, slot));
                }
                return Ok(None);
            }
            // Optional stereo input sub-block slice:
            // `let insert = insert.map(|p| [&p[0][start..end], &p[1][start..end]]);`
            if ctx.current_fn_is_process_planar
                && let Expr::MethodCall(mc_map) = &*init.expr
                && mc_map.method == "map"
                && mc_map.args.len() == 1
                && let Some(src_name) = expr_ident_name(&mc_map.receiver)
                && !ctx.shadowed_planar_args.contains(&src_name)
                && let Some(slot) = ctx
                    .active_opt_input_port
                    .as_ref()
                    .filter(|(n, _)| n == &src_name)
                    .map(|(_, s)| s.clone())
                    .or_else(|| ctx.port_plan.find_input_by_param(&src_name).cloned())
                && slot.chan_count == 2
                && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc_map.args[0]
                && inputs.len() == 1
                && let Pat::Ident(p_in) = &inputs[0]
                && let Expr::Array(arr) = &**body
                && arr.elems.len() == 2
                && let (
                    Expr::Reference(ExprReference {
                        mutability: None,
                        expr: e0,
                        ..
                    }),
                    Expr::Reference(ExprReference {
                        mutability: None,
                        expr: e1,
                        ..
                    }),
                ) = (&arr.elems[0], &arr.elems[1])
                && let (
                    Expr::Index(ExprIndex {
                        expr: base0,
                        index: idx0,
                        ..
                    }),
                    Expr::Index(ExprIndex {
                        expr: base1,
                        index: idx1,
                        ..
                    }),
                ) = (&**e0, &**e1)
                && let (
                    Expr::Range(ExprRange {
                        start: Some(st0_e),
                        limits: RangeLimits::HalfOpen(_),
                        end: Some(en0_e),
                        ..
                    }),
                    Expr::Range(ExprRange {
                        start: Some(st1_e),
                        limits: RangeLimits::HalfOpen(_),
                        end: Some(en1_e),
                        ..
                    }),
                ) = (&**idx0, &**idx1)
            {
                let p_name = p_in.ident.to_string();
                let ch_idx_of = |b: &Expr| -> Option<usize> {
                    if let Expr::Index(ExprIndex { expr, index, .. }) = b
                        && expr_ident_name(expr).as_deref() == Some(p_name.as_str())
                        && let Expr::Lit(ExprLit {
                            lit: Lit::Int(li), ..
                        }) = &**index
                    {
                        li.base10_parse::<usize>().ok().filter(|&c| c < 2)
                    } else {
                        None
                    }
                };
                if let (Some(c0), Some(c1)) = (ch_idx_of(base0), ch_idx_of(base1)) {
                    reject_reserved_ident(&vname, ctx, "optional planar subblock")?;
                    let p0 = slot.blood_ptrs[c0].clone();
                    let p1 = slot.blood_ptrs[c1].clone();
                    let st0_s = lower_expr(st0_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let en0_s = lower_expr(en0_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let st1_s = lower_expr(st1_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let en1_s = lower_expr(en1_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let lid = ctx.alloc_loop_id();
                    let ptr_l = format!("__sbl_{lid}");
                    let ptr_r = format!("__sbr_{lid}");
                    let len_var = format!("__sbn_{lid}");
                    ctx.record_local_rebind(&vname);
                    ctx.var_types.remove(&vname);
                    ctx.planar_subblock_pairs.insert(
                        vname,
                        PlanarSubblockPair {
                            is_out: false,
                            ptr_l: ptr_l.clone(),
                            ptr_r: ptr_r.clone(),
                            len_var: len_var.clone(),
                        },
                    );
                    return Ok(Some(format!(
                        "{pad}let __sbst0_{lid}: u64 = min_u64({st0_s}, frames)\n\
                         {pad}let __sben0_{lid}: u64 = min_u64({en0_s}, frames)\n\
                         {pad}let __sbst1_{lid}: u64 = min_u64({st1_s}, frames)\n\
                         {pad}let __sben1_{lid}: u64 = min_u64({en1_s}, frames)\n\
                         {pad}let {ptr_l}: std.ffi.Ptr<f32> = if {p0}.is_null() {{ std.ffi.Ptr.null<f32>() }} else {{ std.ffi.Ptr.from_raw<f32>({p0}.raw() + __sbst0_{lid} * 4u64) }}\n\
                         {pad}let {ptr_r}: std.ffi.Ptr<f32> = if {p1}.is_null() {{ std.ffi.Ptr.null<f32>() }} else {{ std.ffi.Ptr.from_raw<f32>({p1}.raw() + __sbst1_{lid} * 4u64) }}\n\
                         {pad}let {len_var}: u64 = min_u64(sat_sub_u64(__sben0_{lid}, __sbst0_{lid}), sat_sub_u64(__sben1_{lid}, __sbst1_{lid}))\n"
                    )));
                }
            }
            // Sub-block slice of a planar audio buffer:
            // `let input = &input[channel][start..end];` or `let ins = &insert[side][..frames];`
            // or `let output = &mut output[start..end];`
            if let Expr::Reference(ExprReference {
                mutability,
                expr: inner,
                ..
            }) = &*init.expr
                && let Expr::Index(ExprIndex {
                    expr: base, index, ..
                }) = &**inner
                && let Expr::Range(ExprRange {
                    start: st_opt,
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
                    && let Some(slot) = ctx
                        .active_opt_input_port
                        .as_ref()
                        .filter(|(n, _)| n == &pname)
                        .map(|(_, s)| s.clone())
                        .or_else(|| {
                            (!ctx.shadowed_planar_args.contains(&pname))
                                .then(|| ctx.port_plan.find_input_by_param(&pname).cloned())
                                .flatten()
                        })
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
                    let st_s = match st_opt {
                        Some(st_e) => lower_expr(st_e, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                        None => "0u64".to_string(),
                    };
                    let en_s = lower_expr(en_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let lid = ctx.alloc_loop_id();
                    let ptr_tmp = format!("__sp_{lid}");
                    let st_tmp = format!("__ss_{lid}");
                    let en_tmp = format!("__se_{lid}");
                    let len_tmp = format!("__sl_{lid}");
                    ctx.record_local_rebind(&vname);
                    ctx.var_types.remove(&vname);
                    if is_in {
                        ctx.subslice_input_bindings
                            .insert(vname, (ptr_tmp.clone(), st_tmp.clone(), len_tmp.clone()));
                        return Ok(Some(format!(
                            "{pad}let {st_tmp}: u64 = min_u64({st_s}, frames)\n\
                             {pad}let {en_tmp}: u64 = min_u64({en_s}, frames)\n\
                             {pad}let {len_tmp}: u64 = if {en_tmp} > {st_tmp} {{ {en_tmp} - {st_tmp} }} else {{ 0u64 }}\n\
                             {pad}let {ptr_tmp}: std.ffi.Ptr<f32> = std.ffi.Ptr.from_raw<f32>(({ptr_expr}).raw() + {st_tmp} * 4u64)\n"
                        )));
                    } else {
                        ctx.subslice_output_bindings
                            .insert(vname, (ptr_tmp.clone(), st_tmp.clone(), len_tmp.clone()));
                        return Ok(Some(format!(
                            "{pad}let {st_tmp}: u64 = min_u64({st_s}, frames)\n\
                             {pad}let {en_tmp}: u64 = min_u64({en_s}, frames)\n\
                             {pad}let {len_tmp}: u64 = if {en_tmp} > {st_tmp} {{ {en_tmp} - {st_tmp} }} else {{ 0u64 }}\n\
                             {pad}let {ptr_tmp}: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>(({ptr_expr}).raw() + {st_tmp} * 4u64)\n"
                        )));
                    }
                }
            }
            // Mutable prefix slice of a local `[f32; 32]` array or `Array2D` row:
            // `let row = &mut diffused[side][..frames];`
            if let Expr::Reference(ExprReference {
                mutability: Some(_),
                expr: inner,
                ..
            }) = &*init.expr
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
                && matches!(
                    infer_expr_type(arr_base, ctx),
                    Some(ValueType::Array(ElemType::F32, 32))
                )
            {
                reject_reserved_ident(&vname, ctx, "row slice alias")?;
                let arr_s = lower_expr(arr_base, ctx, None)?;
                let len_s = lower_expr(end_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let lid = ctx.alloc_loop_id();
                let len_tmp = format!("__rlen_{lid}");
                ctx.record_local_rebind(&vname);
                ctx.var_types.remove(&vname);
                ctx.mut_row_slice_aliases
                    .insert(vname, (arr_s, len_tmp.clone()));
                return Ok(Some(format!(
                    "{pad}let {len_tmp}: u64 = min_u64({len_s}, 32u64)\n"
                )));
            }
            // `let out = &mut self.out_bufs[start..end];` on an `F32Buf` field/local:
            // freeze the `F32Buf` descriptor and clamped `[start, end]` range once.
            if let Expr::Reference(ExprReference {
                mutability: Some(_),
                expr: inner,
                ..
            }) = &*init.expr
                && let Expr::Index(ExprIndex {
                    expr: buf_base,
                    index,
                    ..
                }) = &**inner
                && let Expr::Range(ExprRange {
                    start: start_opt,
                    limits: RangeLimits::HalfOpen(_),
                    end: end_opt,
                    ..
                }) = &**index
                && infer_expr_type(buf_base, ctx) == Some(ValueType::Elem(ElemType::F32Buf))
            {
                reject_reserved_ident(&vname, ctx, "F32Buf slice alias")?;
                let buf_s = lower_expr(buf_base, ctx, Some(ValueType::Elem(ElemType::F32Buf)))?;
                let start_s = match start_opt {
                    Some(se) => lower_expr(se, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                    None => "0u64".to_string(),
                };
                let lid = ctx.alloc_loop_id();
                let btmp = format!("__fb_{lid}");
                let stmp = format!("__fbs_{lid}");
                let etmp = format!("__fbe_{lid}");
                let end_s = match end_opt {
                    Some(ee) => lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                    None => format!("{btmp}.len"),
                };
                ctx.record_local_rebind(&vname);
                ctx.var_types.remove(&vname);
                ctx.mut_f32buf_slice_aliases
                    .insert(vname, (btmp.clone(), stmp.clone(), etmp.clone()));
                return Ok(Some(format!(
                    "{pad}let {btmp}: F32Buf = {buf_s}\n\
                     {pad}let {stmp}: u64 = min_u64({start_s}, {btmp}.len)\n\
                     {pad}let {etmp}: u64 = min_u64(max_u64({end_s}, {stmp}), {btmp}.len)\n"
                )));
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
        // Handle `let Some(target) = arr.get_mut(idx) else { ... };` on fixed-size `[T; N]`.
        if let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &local.pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Pat::Ident(bpat) = &elems[0]
            && let Expr::MethodCall(mc_gm) = &*init.expr
            && mc_gm.method == "get_mut"
            && mc_gm.args.len() == 1
            && let Some(ValueType::Array(elem_ty, arr_len)) = infer_expr_type(&mc_gm.receiver, ctx)
        {
            let bname = bpat.ident.to_string();
            reject_reserved_ident(&bname, ctx, "let-else get_mut binding")?;
            let arr_s = lower_expr(&mc_gm.receiver, ctx, None)?;
            let idx_s = lower_expr(&mc_gm.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let snap = ctx.snapshot_scope();
            let diverge_res = match &**diverge_expr {
                Expr::Block(ExprBlock { block, .. }) => lower_block(block, ctx, indent + 1, None),
                other => {
                    if let Some(st) = lower_stmt_expr(other, ctx, indent + 1, None)? {
                        Ok(st)
                    } else {
                        let e = lower_expr(other, ctx, None)?;
                        Ok(format!("{pad}    {e}\n"))
                    }
                }
            };
            ctx.restore_scope(snap);
            let diverge_body = diverge_res?;
            let lid = ctx.alloc_loop_id();
            ctx.record_local_rebind(&bname);
            ctx.var_types
                .insert(bname.clone(), ValueType::Elem(elem_ty));
            ctx.mut_ref_aliases.insert(
                bname,
                (ValueType::Elem(elem_ty), format!("{arr_s}[__gm_{lid}]")),
            );
            return Ok(Some(format!(
                "{pad}let __gm_{lid}: u64 = {idx_s}\n\
                 {pad}if __gm_{lid} >= {arr_len}u64 {{\n\
                 {diverge_body}\
                 {pad}}}\n"
            )));
        }
        // Handle `let Some(inp) = input else { ... };` for optional 1-ch input port (e.g. Control).
        if ctx.current_fn_is_process_planar
            && let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &local.pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Pat::Ident(bpat) = &elems[0]
            && let Some(port_name) = expr_ident_name(&init.expr)
            && !ctx.shadowed_planar_args.contains(&port_name)
            && let Some(slot) = ctx.port_plan.find_input_by_param(&port_name).cloned()
            && slot.is_optional
            && slot.chan_count == 1
        {
            let bname = bpat.ident.to_string();
            reject_reserved_ident(&bname, ctx, "let-else optional input binding")?;
            let ptr_name = slot.blood_ptrs[0].clone();
            let snap = ctx.snapshot_scope();
            let diverge_res = match &**diverge_expr {
                Expr::Block(ExprBlock { block, .. }) => lower_block(block, ctx, indent + 1, None),
                other => {
                    if let Some(st) = lower_stmt_expr(other, ctx, indent + 1, None)? {
                        Ok(st)
                    } else {
                        let e = lower_expr(other, ctx, None)?;
                        Ok(format!("{pad}    {e}\n"))
                    }
                }
            };
            ctx.restore_scope(snap);
            let diverge_body = diverge_res?;
            ctx.record_local_rebind(&bname);
            ctx.var_types.remove(&bname);
            ctx.input_buf_bindings.insert(bname, ptr_name.clone());
            return Ok(Some(format!(
                "{pad}if {ptr_name}.is_null() {{\n\
                 {diverge_body}\
                 {pad}}}\n"
            )));
        }
        // Handle `let Some(x) = opt_val else { ... };` for `OptPartialSet` / `OptF32` / `OptF64` / `OptU8` / `OptU64` / `OptHelper`.
        if let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &local.pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Pat::Ident(bpat) = &elems[0]
            && let Some(
                opt_ty @ (ValueType::OptPartialSet
                | ValueType::OptF32
                | ValueType::OptF64
                | ValueType::OptU8
                | ValueType::OptU64
                | ValueType::OptHelper(_)),
            ) = infer_expr_type(&init.expr, ctx)
        {
            let inner_vt = match opt_ty {
                ValueType::OptPartialSet => ValueType::Elem(ElemType::PartialSet),
                ValueType::OptF32 => ValueType::Elem(ElemType::F32),
                ValueType::OptF64 => ValueType::Elem(ElemType::F64),
                ValueType::OptU8 => ValueType::Elem(ElemType::U8),
                ValueType::OptU64 => ValueType::Elem(ElemType::U64),
                ValueType::OptHelper(h) => ValueType::Elem(ElemType::Helper(h)),
                _ => unreachable!(),
            };
            if inner_vt.contains_heap(&ctx.helpers) {
                return Err(LowerError::UnsupportedConstruct(
                    "`let Some(...) = ... else` over heap-owning Option is unsupported".into(),
                ));
            }
            let bname = bpat.ident.to_string();
            reject_reserved_ident(&bname, ctx, "let-else option binding")?;
            let opt_s = lower_expr(&init.expr, ctx, Some(opt_ty))?;
            let snap = ctx.snapshot_scope();
            let diverge_res = match &**diverge_expr {
                Expr::Block(ExprBlock { block, .. }) => lower_block(block, ctx, indent + 1, None),
                other => {
                    if let Some(st) = lower_stmt_expr(other, ctx, indent + 1, None)? {
                        Ok(st)
                    } else {
                        let e = lower_expr(other, ctx, None)?;
                        Ok(format!("{pad}    {e}\n"))
                    }
                }
            };
            ctx.restore_scope(snap);
            let diverge_body = diverge_res?;
            let lid = ctx.alloc_loop_id();
            let opt_ty_s = opt_ty.blood_name(&ctx.helpers);
            let inner_ty_s = inner_vt.blood_name(&ctx.helpers);
            ctx.record_local_rebind(&bname);
            let blood_bname = bind_blood_local_name(&bname, ctx, "let-else option binding")?;
            ctx.var_types.insert(bname, inner_vt);
            return Ok(Some(format!(
                "{pad}let __leo_{lid}: {opt_ty_s} = {opt_s}\n\
                 {pad}if !__leo_{lid}.0 {{\n\
                 {diverge_body}\
                 {pad}}}\n\
                 {pad}let {blood_bname}: {inner_ty_s} = __leo_{lid}.1\n"
            )));
        }
        // Handle `let Some(first) = frames.first() else { ... };` for `&[TemporalFrame]` slice param.
        if let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &local.pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Pat::Ident(bpat) = &elems[0]
            && let Expr::MethodCall(mc_f) = &*init.expr
            && mc_f.method == "first"
            && mc_f.args.is_empty()
            && let Some(sname) = expr_ident_name(&mc_f.receiver)
            && let Some(len_var) = ctx.slice_tf_params.get(&sname).cloned()
        {
            let bname = bpat.ident.to_string();
            reject_reserved_ident(&bname, ctx, "let-else temporal first binding")?;
            let snap = ctx.snapshot_scope();
            let diverge_res = match &**diverge_expr {
                Expr::Block(ExprBlock { block, .. }) => lower_block(block, ctx, indent + 1, None),
                other => {
                    if let Some(st) = lower_stmt_expr(other, ctx, indent + 1, None)? {
                        Ok(st)
                    } else {
                        let e = lower_expr(other, ctx, None)?;
                        Ok(format!("{pad}    {e}\n"))
                    }
                }
            };
            ctx.restore_scope(snap);
            let diverge_body = diverge_res?;
            ctx.record_local_rebind(&bname);
            let blood_bname =
                bind_blood_local_name(&bname, ctx, "let-else temporal first binding")?;
            ctx.var_types
                .insert(bname, ValueType::Elem(ElemType::TemporalFrame));
            return Ok(Some(format!(
                "{pad}if {len_var} == 0u64 {{\n\
                 {diverge_body}\
                 {pad}}}\n\
                 {pad}let {blood_bname}: TemporalFrame = temporal_frame_buf_get({sname}, 0u64)\n"
            )));
        }
        return Err(LowerError::UnsupportedConstruct(
            "unsupported `let ... else` pattern".into(),
        ));
    }

    match &local.pat {
        Pat::Ident(PatIdent { ident, .. }) => {
            let vname = ident.to_string();
            if vname.starts_with("__") {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "local `{vname}` uses reserved `__` compiler temporary prefix"
                )));
            }
            // Immutable prefix slice alias of a fixed array: `let stages = &self.stages[..count];`
            if let Expr::Reference(ExprReference {
                mutability: None,
                expr: inner,
                ..
            }) = &*init.expr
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
                && let Some(ValueType::Array(elem, n)) = infer_expr_type(arr_base, ctx)
            {
                reject_reserved_ident(&vname, ctx, "array slice alias")?;
                let arr_s = lower_expr(arr_base, ctx, None)?;
                let len_s = lower_expr(end_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let lid = ctx.alloc_loop_id();
                let len_tmp = format!("__aslen_{lid}");
                ctx.record_local_rebind(&vname);
                ctx.var_types.remove(&vname);
                ctx.arr_slice_aliases
                    .insert(vname, (arr_s, elem, n, len_tmp.clone()));
                return Ok(Some(format!(
                    "{pad}let {len_tmp}: u64 = min_u64({len_s}, {n}u64)\n"
                )));
            }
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
            let is_unsuffixed_float = |e: &Expr| -> bool {
                fn check(e: &Expr) -> bool {
                    match e {
                        Expr::Lit(ExprLit {
                            lit: Lit::Float(lf),
                            ..
                        }) => lf.suffix().is_empty(),
                        Expr::Unary(ExprUnary {
                            op: UnOp::Neg(_),
                            expr,
                            ..
                        }) => check(expr),
                        Expr::Paren(ep) => check(&ep.expr),
                        Expr::Block(eb) => eb
                            .block
                            .stmts
                            .last()
                            .is_some_and(|st| matches!(st, Stmt::Expr(te, None) if check(te))),
                        Expr::If(ei) => {
                            let then_ok =
                                ei.then_branch.stmts.last().is_some_and(
                                    |st| matches!(st, Stmt::Expr(te, None) if check(te)),
                                );
                            let else_ok = ei.else_branch.as_ref().is_some_and(|(_, eb)| check(eb));
                            then_ok && else_ok
                        }
                        _ => false,
                    }
                }
                check(e)
            };
            let inferred = infer_expr_type(&init.expr, ctx).or_else(|| match &*init.expr {
                e if is_unsuffixed_float(e) => {
                    infer_unsuffixed_local_from_stmts(&vname, true, remaining_stmts, ctx)
                }
                Expr::Lit(ExprLit {
                    lit: Lit::Int(li), ..
                }) if li.suffix().is_empty() => {
                    infer_unsuffixed_local_from_stmts(&vname, false, remaining_stmts, ctx)
                }
                _ => {
                    // Infer `let bands = std::array::from_fn(...);` from subsequent struct init
                    // (`Self { field: bands, .. }` or `DelayBank::new(longest)`).
                    if let Expr::Call(ExprCall { func, .. }) = &*init.expr
                        && let Expr::Path(ep) = &**func
                        && ep
                            .path
                            .segments
                            .last()
                            .is_some_and(|s| s.ident == "from_fn")
                    {
                        fn scan_struct_for_from_fn(
                            es: &ExprStruct,
                            vname: &str,
                            ctx: &EmitCtx,
                        ) -> Option<ValueType> {
                            for fv in &es.fields {
                                if expr_ident_name(&fv.expr).as_deref() == Some(vname)
                                    && let Member::Named(fid) = &fv.member
                                {
                                    return ctx
                                        .current_self_field_types()
                                        .get(&fid.to_string())
                                        .copied();
                                }
                                if let Expr::Call(ExprCall { func, args, .. }) = &fv.expr
                                    && args.len() == 1
                                    && expr_ident_name(&args[0]).as_deref() == Some(vname)
                                    && let Expr::Path(fp) = &**func
                                {
                                    let segs: Vec<String> = fp
                                        .path
                                        .segments
                                        .iter()
                                        .map(|s| s.ident.to_string())
                                        .collect();
                                    if segs.as_slice() == ["DelayBank", "new"] {
                                        return Some(ValueType::Array(ElemType::F32, 8));
                                    }
                                }
                            }
                            None
                        }
                        let mut found_ty = None;
                        for st in remaining_stmts {
                            match st {
                                Stmt::Local(loc) => {
                                    if let Some(li) = &loc.init
                                        && let Expr::Struct(es) = &*li.expr
                                    {
                                        found_ty = scan_struct_for_from_fn(es, &vname, ctx);
                                    }
                                }
                                Stmt::Expr(Expr::Struct(es), _) => {
                                    found_ty = scan_struct_for_from_fn(es, &vname, ctx);
                                }
                                _ => {}
                            }
                            if found_ty.is_some() {
                                break;
                            }
                        }
                        found_ty
                    } else if expr_ident_name(&init.expr).as_deref() == Some("None") {
                        infer_none_local_opt_type(&vname, remaining_stmts, ctx)
                    } else if let Some(target_field) = moved_heap_field
                        && matches!(&*init.expr, Expr::Macro(em) if em.mac.path.is_ident("vec"))
                    {
                        ctx.current_self_field_types().get(target_field).copied()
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
            let blood_vname = bind_blood_local_name(&vname, ctx, "local")?;
            if is_self_init && ctx.active_helper_struct.is_none() {
                ctx.local_self_vars.insert(vname.clone());
            }
            if let Some(vt) = inferred {
                ctx.var_types.insert(vname.clone(), vt);
                Ok(Some(format!(
                    "{pad}let {blood_vname}: {} = {rhs}\n",
                    vt.blood_name(&ctx.helpers)
                )))
            } else {
                ctx.var_types.remove(&vname);
                Ok(Some(format!("{pad}let {blood_vname} = {rhs}\n")))
            }
        }
        Pat::Type(pt) => {
            let Pat::Ident(PatIdent { ident, .. }) = &*pt.pat else {
                return Err(LowerError::UnsupportedConstruct(
                    "complex typed `let` pattern".into(),
                ));
            };
            let vname = ident.to_string();
            if vname.starts_with("__") {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "local `{vname}` uses reserved `__` compiler temporary prefix"
                )));
            }
            let vt = if let Some(vt) =
                ValueType::from_syn(&pt.ty, &ctx.int_consts, &ctx.helper_map, &ctx.type_aliases)
            {
                vt
            } else if ctx.in_ctor
                && let Some(target_field) = moved_heap_field
                && let Some((hidx, fixed_len)) = ctx.active_fixed_vec_field(target_field)
                && let Some(elem_hname) = extract_vec_helper_elem_name(&pt.ty)
                && ctx.helpers[hidx].name == elem_hname
            {
                ValueType::Array(ElemType::Helper(hidx), fixed_len)
            } else {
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
            let blood_vname = bind_blood_local_name(&vname, ctx, "local")?;
            if is_self_init && ctx.active_helper_struct.is_none() {
                ctx.local_self_vars.insert(vname.clone());
            }
            ctx.var_types.insert(vname.clone(), vt);
            Ok(Some(format!(
                "{pad}let {blood_vname}: {} = {rhs}\n",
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
                    ctx.record_local_rebind(n);
                    let blood_n = bind_blood_local_name(n, ctx, "slice binding")?;
                    ctx.var_types.insert(n.clone(), ValueType::Elem(elem_ty));
                    writeln!(
                        lines,
                        "{pad}let {blood_n}: {} = {tmp}[{idx}u64]",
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
                (2, Some(ValueType::TupleArrElem(a, na, b))) => {
                    vec![ValueType::Array(a, na), ValueType::Elem(b)]
                }
                (3, Some(ValueType::TupleArrElem2(a, na, b, c))) => {
                    vec![
                        ValueType::Array(a, na),
                        ValueType::Elem(b),
                        ValueType::Elem(c),
                    ]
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
                    ctx.record_local_rebind(n);
                    let blood_n = bind_blood_local_name(n, ctx, "tuple binding")?;
                    ctx.var_types.insert(n.clone(), elem_ty);
                    writeln!(
                        lines,
                        "{pad}let {blood_n}: {} = {tmp}.{idx}",
                        elem_ty.blood_name(&ctx.helpers)
                    )
                    .unwrap();
                }
            }
            Ok(Some(lines))
        }
        Pat::Struct(syn::PatStruct { path, fields, .. }) => {
            let sname = path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default();
            let Some(&hidx) = ctx.helper_map.get(&sname) else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "struct destructuring for unknown helper `{sname}`"
                )));
            };
            if ctx.helpers[hidx].owns_heap {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "struct destructuring on heap-owning helper `{sname}` would alias/leak buffers"
                )));
            }
            let hty = ValueType::Elem(ElemType::Helper(hidx));
            let rhs = lower_expr(&init.expr, ctx, Some(hty))?;
            let lid = ctx.alloc_loop_id();
            let tmp = format!("__st_{lid}");
            let mut lines = String::new();
            writeln!(lines, "{pad}let {tmp}: {sname} = {rhs}").unwrap();
            for fp in fields {
                let Member::Named(fid) = &fp.member else {
                    return Err(LowerError::UnsupportedConstruct(
                        "unnamed field in struct destructuring".into(),
                    ));
                };
                let fname = fid.to_string();
                let Some(&fty) = ctx.helpers[hidx].field_types.get(&fname) else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unknown field `{sname}.{fname}` in struct destructuring"
                    )));
                };
                match &*fp.pat {
                    Pat::Ident(pi) => {
                        let bname = pi.ident.to_string();
                        ctx.record_local_rebind(&bname);
                        let blood_n = bind_blood_local_name(&bname, ctx, "struct binding")?;
                        ctx.var_types.insert(bname, fty);
                        writeln!(
                            lines,
                            "{pad}let {blood_n}: {} = {tmp}.{fname}",
                            fty.blood_name(&ctx.helpers)
                        )
                        .unwrap();
                    }
                    Pat::Wild(_) => {}
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(
                            "nested pattern in struct destructuring".into(),
                        ));
                    }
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

pub(super) fn lower_stmt_expr(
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
                for (lhs_e, lhs_t) in elems.iter().zip(&lhs_tys) {
                    if matches!(lhs_e, Expr::Infer(_)) {
                        continue;
                    }
                    if lhs_t.is_some_and(|vt| vt.contains_heap(&ctx.helpers)) {
                        return Err(LowerError::UnsupportedConstruct(
                            "tuple destructuring assignment onto an owned heap buffer or heap-owning helper would leak/alias the buffer".into(),
                        ));
                    }
                    if let Expr::Index(ExprIndex { expr: arr, .. }) = lhs_e
                        && matches!(
                            infer_expr_type(arr, ctx),
                            Some(ValueType::Elem(ElemType::F32Buf | ElemType::U64Buf))
                        )
                    {
                        return Err(LowerError::UnsupportedConstruct(
                            "tuple destructuring assignment into an indexed `F32Buf`/`U64Buf` is unsupported".into(),
                        ));
                    }
                }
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
            if let Expr::Unary(ExprUnary {
                op: UnOp::Deref(_),
                expr: inner,
                ..
            }) = &**left
                && let Some(ident) = expr_ident_name(inner)
            {
                if ctx.current_fn_is_process_planar
                    && let Some((buf, idx_s)) = ctx.deref_out_bindings.get(&ident).cloned()
                {
                    let val = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    return Ok(Some(format!("{pad}{buf}.write_at({idx_s}, {val})\n")));
                }
                if let Some((row_s, idx_s, el_ty)) = ctx.deref_row_bindings.get(&ident).cloned() {
                    let val = lower_expr(right, ctx, Some(ValueType::Elem(el_ty)))?;
                    return Ok(Some(format!("{pad}{row_s}[{idx_s}] = {val}\n")));
                }
                if let Some((buf_tmp, idx_s)) = ctx.deref_f32buf_bindings.get(&ident).cloned() {
                    let val = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    return Ok(Some(format!(
                        "{pad}f32_buf_set({buf_tmp}, {idx_s}, {val})\n"
                    )));
                }
            }
            if let Expr::Index(ExprIndex {
                expr: arr, index, ..
            }) = &**left
                && let Some(aname) = expr_ident_name(arr)
                && let Some((arr_place, off_s, len_s, _)) =
                    ctx.mut_slice_f32_views.get(&aname).cloned()
            {
                let idx_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let val_s = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let lid = ctx.alloc_loop_id();
                return Ok(Some(format!(
                    "{pad}let __msi_{lid}: u64 = {idx_s}\n\
                     {pad}if __msi_{lid} < {len_s} {{ {arr_place}[{off_s} + __msi_{lid}] = {val_s} }}\n"
                )));
            }
            if let Expr::Index(ExprIndex {
                expr: arr, index, ..
            }) = &**left
                && let Some(aname) = expr_ident_name(arr)
                && let Some((arr_s, row_idx, elem_ty, _)) =
                    ctx.disjoint_row_aliases.get(&aname).cloned()
            {
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let val = lower_expr(right, ctx, Some(ValueType::Elem(elem_ty)))?;
                return Ok(Some(format!("{pad}{arr_s}[{row_idx}][{idx}] = {val}\n")));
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
            // Field assignment into a preallocated `TemporalFrameBuf` (`self.frames[idx].partials = set;`).
            if let Expr::Field(syn::ExprField {
                base,
                member: Member::Named(fid),
                ..
            }) = &**left
                && let Expr::Index(ExprIndex {
                    expr: arr, index, ..
                }) = &**base
                && infer_expr_type(arr, ctx) == Some(ValueType::Elem(ElemType::TemporalFrameBuf))
            {
                let buf_s = lower_expr(arr, ctx, None)?;
                let idx_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let target_ty = infer_expr_type(left, ctx);
                let val_s = lower_expr(right, ctx, target_ty)?;
                let lid = ctx.alloc_loop_id();
                return Ok(Some(format!(
                    "{pad}let __tfi_{lid}: u64 = {idx_s}\n\
                     {pad}let __tfv_{lid}: TemporalFrame = temporal_frame_buf_get({buf_s}, __tfi_{lid})\n\
                     {pad}__tfv_{lid}.{fid} = {val_s}\n\
                     {pad}temporal_frame_buf_set(mut {buf_s}, __tfi_{lid}, __tfv_{lid})\n"
                )));
            }
            // Whole-element assignment into a preallocated `TemporalFrameBuf` (`self.frames[idx] = frame;`).
            if let Expr::Index(ExprIndex {
                expr: arr, index, ..
            }) = &**left
                && infer_expr_type(arr, ctx) == Some(ValueType::Elem(ElemType::TemporalFrameBuf))
            {
                let buf_s = lower_expr(arr, ctx, None)?;
                let idx_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let val_s = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::TemporalFrame)))?;
                return Ok(Some(format!(
                    "{pad}temporal_frame_buf_set(mut {buf_s}, {idx_s}, {val_s})\n"
                )));
            }
            // Reject nested field/index writes through a `TemporalFrameBuf` (e.g. `self.frames[i].partials.count = 0;`)
            // rather than emitting an invalid assignment to a `temporal_frame_buf_get` rvalue.
            if expr_base_is_temporal_frame_buf(left, ctx) {
                return Err(LowerError::UnsupportedConstruct(
                    "nested assignment into `TemporalFrameBuf` element is unsupported".into(),
                ));
            }
            // Indexed write into a preallocated `F32Buf` / `U64Buf` (`self.delay_l[wp] = val;`).
            if let Expr::Index(ExprIndex {
                expr: arr, index, ..
            }) = &**left
                && let Some(buf_ty @ ValueType::Elem(ElemType::F32Buf | ElemType::U64Buf)) =
                    infer_expr_type(arr, ctx)
            {
                let buf_s = lower_expr(arr, ctx, None)?;
                let idx_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                if buf_ty == ValueType::Elem(ElemType::U64Buf) {
                    let val_s = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    return Ok(Some(format!(
                        "{pad}u64_buf_set({buf_s}, {idx_s}, {val_s})\n"
                    )));
                }
                let val_s = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                return Ok(Some(format!(
                    "{pad}f32_buf_set({buf_s}, {idx_s}, {val_s})\n"
                )));
            }
            let target_ty = infer_expr_type(left, ctx);
            if target_ty.is_some_and(|vt| vt.contains_heap(&ctx.helpers)) {
                return Err(LowerError::UnsupportedConstruct(
                    "reassigning an owned heap buffer or heap-owning helper would leak the previous buffer"
                        .into(),
                ));
            }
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
            // Compound assignment onto dereferenced remainder/zipped output binding: `*w += val;`
            if !matches!(op, BinOp::BitXorAssign(_))
                && let Expr::Unary(ExprUnary {
                    op: UnOp::Deref(_),
                    expr: inner,
                    ..
                }) = &**left
                && let Some(ident) = expr_ident_name(inner)
            {
                let bin_op = match op {
                    BinOp::AddAssign(_) => "+",
                    BinOp::SubAssign(_) => "-",
                    BinOp::MulAssign(_) => "*",
                    BinOp::DivAssign(_) => "/",
                    _ => unreachable!(),
                };
                if ctx.current_fn_is_process_planar
                    && let Some((buf, idx_s)) = ctx.deref_out_bindings.get(&ident).cloned()
                {
                    let val = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    return Ok(Some(format!(
                        "{pad}{buf}.write_at({idx_s}, {buf}.read_at({idx_s}) {bin_op} ({val}))\n"
                    )));
                }
                if let Some((row_s, idx_s, el_ty)) = ctx.deref_row_bindings.get(&ident).cloned() {
                    let val = lower_expr(right, ctx, Some(ValueType::Elem(el_ty)))?;
                    return Ok(Some(format!(
                        "{pad}{row_s}[{idx_s}] = {row_s}[{idx_s}] {bin_op} ({val})\n"
                    )));
                }
                if let Some((buf_tmp, idx_s)) = ctx.deref_f32buf_bindings.get(&ident).cloned() {
                    let val = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    return Ok(Some(format!(
                        "{pad}f32_buf_set({buf_tmp}, {idx_s}, f32_buf_get({buf_tmp}, {idx_s}) {bin_op} ({val}))\n"
                    )));
                }
            }
            if let Expr::Index(ExprIndex {
                expr: arr, index, ..
            }) = &**left
                && let Some(aname) = expr_ident_name(arr)
                && let Some((arr_place, off_s, len_s, _)) =
                    ctx.mut_slice_f32_views.get(&aname).cloned()
            {
                let bin_op = match op {
                    BinOp::AddAssign(_) => "+",
                    BinOp::SubAssign(_) => "-",
                    BinOp::MulAssign(_) => "*",
                    BinOp::DivAssign(_) => "/",
                    BinOp::BitXorAssign(_) => {
                        return Err(LowerError::UnsupportedConstruct(
                            "`^=` on `&mut [f32]` slice view is unsupported".into(),
                        ));
                    }
                    _ => unreachable!(),
                };
                let idx_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let val_s = lower_expr(right, ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let lid = ctx.alloc_loop_id();
                return Ok(Some(format!(
                    "{pad}let __msi_{lid}: u64 = {idx_s}\n\
                     {pad}if __msi_{lid} < {len_s} {{ {arr_place}[{off_s} + __msi_{lid}] = {arr_place}[{off_s} + __msi_{lid}] {bin_op} ({val_s}) }}\n"
                )));
            }
            if let Expr::Index(ExprIndex {
                expr: arr, index, ..
            }) = &**left
                && let Some(aname) = expr_ident_name(arr)
                && let Some((arr_s, row_idx, elem_ty, _)) =
                    ctx.disjoint_row_aliases.get(&aname).cloned()
            {
                let is_int = matches!(
                    elem_ty,
                    ElemType::U8 | ElemType::U16 | ElemType::U32 | ElemType::I32 | ElemType::U64
                );
                if matches!(op, BinOp::BitXorAssign(_)) && !is_int {
                    return Err(LowerError::UnsupportedConstruct(
                        "`^=` on non-integer `get_disjoint_mut` row is unsupported".into(),
                    ));
                }
                let idx = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let val = lower_expr(right, ctx, Some(ValueType::Elem(elem_ty)))?;
                if matches!(op, BinOp::BitXorAssign(_)) {
                    let lid = ctx.alloc_loop_id();
                    return Ok(Some(format!(
                        "{pad}let __di_{lid}: u64 = {idx}\n\
                         {pad}{arr_s}[{row_idx}][__di_{lid}] = ({arr_s}[{row_idx}][__di_{lid}] ^ {val})\n"
                    )));
                }
                let op_s = match op {
                    BinOp::AddAssign(_) => "+=",
                    BinOp::SubAssign(_) => "-=",
                    BinOp::MulAssign(_) => "*=",
                    BinOp::DivAssign(_) => "/=",
                    _ => unreachable!(),
                };
                return Ok(Some(format!(
                    "{pad}{arr_s}[{row_idx}][{idx}] {op_s} {val}\n"
                )));
            }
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
            // Compound-assignment write into a preallocated `F32Buf` / `U64Buf` (`self.buf[i] += val;`).
            // Indexed write into a preallocated `F32Buf` / `U64Buf` (`self.delay_l[wp] = val;`).
            if let Expr::Index(ExprIndex {
                expr: arr, index, ..
            }) = &**left
                && let Some(buf_ty @ ValueType::Elem(ElemType::F32Buf | ElemType::U64Buf)) =
                    infer_expr_type(arr, ctx)
            {
                let buf_s = lower_expr(arr, ctx, None)?;
                let idx_s = lower_expr(index, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let is_u64 = buf_ty == ValueType::Elem(ElemType::U64Buf);
                let val_ty = if is_u64 { ElemType::U64 } else { ElemType::F32 };
                let val_s = lower_expr(right, ctx, Some(ValueType::Elem(val_ty)))?;
                let bin_op = match op {
                    BinOp::AddAssign(_) => "+",
                    BinOp::SubAssign(_) => "-",
                    BinOp::MulAssign(_) => "*",
                    BinOp::DivAssign(_) => "/",
                    BinOp::BitXorAssign(_) if is_u64 => "^",
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(
                            "unsupported compound assignment on F32Buf/U64Buf".into(),
                        ));
                    }
                };
                let lid = ctx.alloc_loop_id();
                if is_u64 {
                    return Ok(Some(format!(
                        "{pad}let __bi_{lid}: u64 = {idx_s}\n\
                         {pad}u64_buf_set({buf_s}, __bi_{lid}, u64_buf_get({buf_s}, __bi_{lid}) {bin_op} ({val_s}))\n"
                    )));
                }
                return Ok(Some(format!(
                    "{pad}let __bi_{lid}: u64 = {idx_s}\n\
                     {pad}f32_buf_set({buf_s}, __bi_{lid}, f32_buf_get({buf_s}, __bi_{lid}) {bin_op} ({val_s}))\n"
                )));
            }
            if expr_base_is_temporal_frame_buf(left, ctx) {
                return Err(LowerError::UnsupportedConstruct(
                    "compound assignment into `TemporalFrameBuf` element is unsupported".into(),
                ));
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
            let wb = ctx
                .loop_writeback
                .as_ref()
                .map(|(dst, src)| format!("{pad}{dst} = {src}\n"))
                .unwrap_or_default();
            if let Some(v) = val {
                let prev_cr = std::mem::replace(&mut ctx.in_ctor_return_expr, ctx.in_ctor);
                let e_res = lower_expr(v, ctx, ctx.current_fn_ret_ty);
                ctx.in_ctor_return_expr = prev_cr;
                let e = e_res?;
                Ok(Some(format!("{wb}{pad}return {e}\n")))
            } else {
                Ok(Some(format!("{wb}{pad}return\n")))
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
                    let Some(a_ty) =
                        infer_expr_type(&args[0], ctx).or_else(|| infer_expr_type(&args[1], ctx))
                    else {
                        return Err(LowerError::UnsupportedConstruct(
                            "std::mem::swap operand type could not be inferred".into(),
                        ));
                    };
                    let a_s = lower_expr(&args[0], ctx, Some(a_ty))?;
                    let b_s = lower_expr(&args[1], ctx, Some(a_ty))?;
                    let ty_s = a_ty.blood_name(&ctx.helpers);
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

            // `self.diffusers.iter_mut().flatten().for_each(BlockAllpass::clear)`
            if mc.method == "for_each"
                && mc.args.len() == 1
                && let Expr::MethodCall(mc_flat) = &*mc.receiver
                && mc_flat.method == "flatten"
                && mc_flat.args.is_empty()
                && let Expr::MethodCall(mc_im) = &*mc_flat.receiver
                && mc_im.method == "iter_mut"
                && mc_im.args.is_empty()
                && let Some(ValueType::Array2D(elem_ty, m, n)) =
                    infer_expr_type(&mc_im.receiver, ctx)
                && let Expr::Path(ExprPath { path, .. }) = &mc.args[0]
            {
                let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
                if elem_ty == ElemType::BlockAllpass
                    && segs.ends_with(&["BlockAllpass".to_string(), "clear".to_string()])
                {
                    let arr = lower_expr(&mc_im.receiver, ctx, None)?;
                    let mut out = String::new();
                    for i in 0..n {
                        for j in 0..m {
                            writeln!(out, "{pad}block_allpass_clear(mut {arr}[{i}u64][{j}u64])")
                                .unwrap();
                        }
                    }
                    return Ok(Some(out));
                }
            }

            // `send.iter_mut().for_each(|side| side.fill(0.0))` on active optional stereo output port
            if ctx.current_fn_is_process_planar
                && mc.method == "for_each"
                && mc.args.len() == 1
                && let Expr::MethodCall(mc_im) = &*mc.receiver
                && mc_im.method == "iter_mut"
                && mc_im.args.is_empty()
                && let Some(oname) = expr_ident_name(&mc_im.receiver)
                && let Some(slot) = ctx.active_opt_output_ports.get(&oname).cloned()
                && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[0]
                && inputs.len() == 1
                && let Pat::Ident(s_pat) = &inputs[0]
                && let Expr::MethodCall(mc_fill) = &**body
                && mc_fill.method == "fill"
                && mc_fill.args.len() == 1
                && expr_ident_name(&mc_fill.receiver).as_deref()
                    == Some(s_pat.ident.to_string().as_str())
            {
                let v = lower_expr(&mc_fill.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                let mut out = String::new();
                for ptr in &slot.blood_ptrs {
                    writeln!(out, "{pad}fill_buf({ptr}, frames, {v})").unwrap();
                }
                return Ok(Some(out));
            }

            // `self.diffusers.iter_mut().flatten().for_each(BlockAllpass::clear)` on `Array2D`
            if mc.method == "for_each"
                && mc.args.len() == 1
                && let Expr::MethodCall(mc_flat) = &*mc.receiver
                && mc_flat.method == "flatten"
                && mc_flat.args.is_empty()
                && let Expr::MethodCall(mc_im) = &*mc_flat.receiver
                && mc_im.method == "iter_mut"
                && mc_im.args.is_empty()
                && let Some(ValueType::Array2D(elem_ty, inner_m, outer_n)) =
                    infer_expr_type(&mc_im.receiver, ctx)
                && let Expr::Path(ExprPath { path, .. }) = &mc.args[0]
            {
                let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
                let fn_call: Option<&str> = match elem_ty {
                    ElemType::BlockAllpass
                        if segs.ends_with(&["BlockAllpass".to_string(), "clear".to_string()]) =>
                    {
                        Some("block_allpass_clear")
                    }
                    ElemType::DcBlocker
                        if segs.ends_with(&["DcBlocker".to_string(), "reset".to_string()]) =>
                    {
                        Some("dc_blocker_reset")
                    }
                    ElemType::Wander
                        if segs.ends_with(&["Wander".to_string(), "reset".to_string()]) =>
                    {
                        Some("wander_reset")
                    }
                    ElemType::Shaper
                        if segs.ends_with(&["Shaper".to_string(), "reset".to_string()]) =>
                    {
                        Some("shaper_reset")
                    }
                    _ => None,
                };
                if let Some(callee) = fn_call {
                    let arr = lower_expr(&mc_im.receiver, ctx, None)?;
                    let mut out = String::new();
                    for i in 0..outer_n {
                        for j in 0..inner_m {
                            writeln!(out, "{pad}{callee}(mut {arr}[{i}u64][{j}u64])").unwrap();
                        }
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
                if elem_ty == ElemType::Shaper
                    && segs.ends_with(&["Shaper".to_string(), "reset".to_string()])
                {
                    let arr = lower_expr(&mc_im.receiver, ctx, None)?;
                    let mut out = String::new();
                    for i in 0..n {
                        writeln!(out, "{pad}shaper_reset(mut {arr}[{i}u64])").unwrap();
                    }
                    return Ok(Some(out));
                }
                if elem_ty == ElemType::Wander
                    && segs.ends_with(&["Wander".to_string(), "reset".to_string()])
                {
                    let arr = lower_expr(&mc_im.receiver, ctx, None)?;
                    let mut out = String::new();
                    for i in 0..n {
                        writeln!(out, "{pad}wander_reset(mut {arr}[{i}u64])").unwrap();
                    }
                    return Ok(Some(out));
                }
                if elem_ty == ElemType::BlockAllpass
                    && segs.ends_with(&["BlockAllpass".to_string(), "clear".to_string()])
                {
                    let arr = lower_expr(&mc_im.receiver, ctx, None)?;
                    let mut out = String::new();
                    for i in 0..n {
                        writeln!(out, "{pad}block_allpass_clear(mut {arr}[{i}u64])").unwrap();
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
            if mc.method == "fill" && mc.args.len() == 1 {
                if let Some(aname) = expr_ident_name(&mc.receiver)
                    && let Some((btmp, stmp, etmp)) =
                        ctx.mut_f32buf_slice_aliases.get(&aname).cloned()
                {
                    let v = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    let lid = ctx.alloc_loop_id();
                    return Ok(Some(format!(
                        "{pad}let __ffv_{lid}: f32 = {v}\n\
                         {pad}let __ffi_{lid}: u64 = {stmp}\n\
                         {pad}while __ffi_{lid} < {etmp} {{\n\
                         {pad}    f32_buf_set({btmp}, __ffi_{lid}, __ffv_{lid})\n\
                         {pad}    __ffi_{lid} += 1u64\n\
                         {pad}}}\n"
                    )));
                }
                if infer_expr_type(&mc.receiver, ctx) == Some(ValueType::Elem(ElemType::F32Buf)) {
                    let recv = lower_expr(&mc.receiver, ctx, None)?;
                    let v = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                    return Ok(Some(format!("{pad}f32_buf_fill({recv}, {v})\n")));
                }
                if infer_expr_type(&mc.receiver, ctx) == Some(ValueType::Elem(ElemType::U64Buf)) {
                    let recv = lower_expr(&mc.receiver, ctx, None)?;
                    let v = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    return Ok(Some(format!("{pad}u64_buf_fill({recv}, {v})\n")));
                }
                if let Some(ValueType::Array(elem_ty, n)) = infer_expr_type(&mc.receiver, ctx) {
                    if ValueType::Elem(elem_ty).contains_heap(&ctx.helpers) {
                        return Err(LowerError::UnsupportedConstruct(
                            "`.fill()` on an array of heap-owning buffers/helpers would leak and double-free".into(),
                        ));
                    }
                    let recv = lower_expr(&mc.receiver, ctx, None)?;
                    let v = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(elem_ty)))?;
                    return Ok(Some(format!("{pad}{recv} = [{v}; {n}]\n")));
                }
                if ctx.current_fn_is_process_planar {
                    if let Some(buf) = map_full_output_buf_or_slice(&mc.receiver, ctx) {
                        let v = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                        return Ok(Some(format!("{pad}fill_buf({buf}, frames, {v})\n")));
                    }
                    if let Expr::Index(ExprIndex {
                        expr: base, index, ..
                    }) = &*mc.receiver
                        && let Some(buf) = map_output_buf(base, ctx)
                        && let Expr::Range(ExprRange {
                            start: None,
                            limits: RangeLimits::HalfOpen(_),
                            end: Some(end_e),
                            ..
                        }) = &**index
                    {
                        let end_s = lower_expr(end_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        let v = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::F32)))?;
                        return Ok(Some(format!(
                            "{pad}fill_buf({buf}, min_u64({end_s}, frames), {v})\n"
                        )));
                    }
                    return Err(LowerError::UnsupportedConstruct(
                        "partial or non-output `.fill()` is not supported".into(),
                    ));
                }
            }
            if mc.method == "sort_unstable"
                && mc.args.is_empty()
                && let Some((arr_base, elem_ty, arr_n, end_opt)) =
                    extract_array_or_prefix_slice(&mc.receiver, ctx)
                && matches!(
                    elem_ty,
                    ElemType::I32
                        | ElemType::I64
                        | ElemType::U8
                        | ElemType::U16
                        | ElemType::U32
                        | ElemType::U64
                        | ElemType::F32
                        | ElemType::F64
                )
            {
                let arr_s = lower_expr(arr_base, ctx, None)?;
                let len_s = match end_opt {
                    Some(ee) => {
                        let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                        format!("min_u64({es}, {arr_n}u64)")
                    }
                    None => format!("{arr_n}u64"),
                };
                let bt = elem_ty.blood_name(&ctx.helpers);
                let lid = ctx.alloc_loop_id();
                return Ok(Some(format!(
                    "{pad}let __sn_{lid}: u64 = {len_s}\n\
                     {pad}let __si_{lid}: u64 = 1u64\n\
                     {pad}while __si_{lid} < __sn_{lid} {{\n\
                     {pad}    let __sk_{lid}: {bt} = {arr_s}[__si_{lid}]\n\
                     {pad}    let __sj_{lid}: u64 = __si_{lid}\n\
                     {pad}    while __sj_{lid} > 0u64 && {arr_s}[__sj_{lid} - 1u64] > __sk_{lid} {{\n\
                     {pad}        {arr_s}[__sj_{lid}] = {arr_s}[__sj_{lid} - 1u64]\n\
                     {pad}        __sj_{lid} -= 1u64\n\
                     {pad}    }}\n\
                     {pad}    {arr_s}[__sj_{lid}] = __sk_{lid}\n\
                     {pad}    __si_{lid} += 1u64\n\
                     {pad}}}\n"
                )));
            }
            if mc.method == "swap" && mc.args.len() == 2 {
                if let Some(ValueType::Array(elem_ty, arr_n)) = infer_expr_type(&mc.receiver, ctx) {
                    if ValueType::Elem(elem_ty).contains_heap(&ctx.helpers) {
                        return Err(LowerError::UnsupportedConstruct(
                            "`.swap()` on an array of heap-owning buffers/helpers is unsupported"
                                .into(),
                        ));
                    }
                    let arr_s = lower_expr(&mc.receiver, ctx, None)?;
                    let ia = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let ib = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let lid = ctx.alloc_loop_id();
                    let bt = elem_ty.blood_name(&ctx.helpers);
                    return Ok(Some(format!(
                        "{pad}let __swa_{lid}: u64 = {ia}\n\
                         {pad}let __swb_{lid}: u64 = {ib}\n\
                         {pad}if __swa_{lid} < {arr_n}u64 && __swb_{lid} < {arr_n}u64 {{\n\
                         {pad}    let __swt_{lid}: {bt} = {arr_s}[__swa_{lid}]\n\
                         {pad}    {arr_s}[__swa_{lid}] = {arr_s}[__swb_{lid}]\n\
                         {pad}    {arr_s}[__swb_{lid}] = __swt_{lid}\n\
                         {pad}}}\n"
                    )));
                }
                if infer_expr_type(&mc.receiver, ctx) == Some(ValueType::Elem(ElemType::F32Buf)) {
                    let buf_s =
                        lower_expr(&mc.receiver, ctx, Some(ValueType::Elem(ElemType::F32Buf)))?;
                    let ia = lower_expr(&mc.args[0], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let ib = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                    let lid = ctx.alloc_loop_id();
                    return Ok(Some(format!(
                        "{pad}let __swbuf_{lid}: F32Buf = {buf_s}\n\
                         {pad}let __swa_{lid}: u64 = {ia}\n\
                         {pad}let __swb_{lid}: u64 = {ib}\n\
                         {pad}if !__swbuf_{lid}.ptr.is_null() && __swa_{lid} < __swbuf_{lid}.len && __swb_{lid} < __swbuf_{lid}.len {{\n\
                         {pad}    let __swt_{lid}: f32 = f32_buf_get(__swbuf_{lid}, __swa_{lid})\n\
                         {pad}    f32_buf_set(__swbuf_{lid}, __swa_{lid}, f32_buf_get(__swbuf_{lid}, __swb_{lid}))\n\
                         {pad}    f32_buf_set(__swbuf_{lid}, __swb_{lid}, __swt_{lid})\n\
                         {pad}}}\n"
                    )));
                }
            }
            if mc.method == "copy_within"
                && mc.args.len() == 2
                && let Some(ValueType::Array(elem_ty, n)) = infer_expr_type(&mc.receiver, ctx)
                && let Expr::Range(ExprRange {
                    start: st_opt,
                    limits: RangeLimits::HalfOpen(_),
                    end: en_opt,
                    ..
                }) = &mc.args[0]
            {
                if ValueType::Elem(elem_ty).contains_heap(&ctx.helpers) {
                    return Err(LowerError::UnsupportedConstruct(
                        "`.copy_within()` on an array of heap-owning buffers/helpers would leak and double-free"
                            .into(),
                    ));
                }
                let arr_s = lower_expr(&mc.receiver, ctx, None)?;
                let st_s = match st_opt {
                    Some(se) => lower_expr(se, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                    None => "0u64".to_string(),
                };
                let en_s = match en_opt {
                    Some(ee) => lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                    None => format!("{n}u64"),
                };
                let dst_s = lower_expr(&mc.args[1], ctx, Some(ValueType::Elem(ElemType::U64)))?;
                let lid = ctx.alloc_loop_id();
                return Ok(Some(format!(
                    "{pad}let __cws_{lid}: u64 = min_u64({st_s}, {n}u64)\n\
                     {pad}let __cwe_{lid}: u64 = min_u64({en_s}, {n}u64)\n\
                     {pad}let __cwd_{lid}: u64 = min_u64({dst_s}, {n}u64)\n\
                     {pad}let __cwn_{lid}: u64 = min_u64(sat_sub_u64(__cwe_{lid}, __cws_{lid}), sat_sub_u64({n}u64, __cwd_{lid}))\n\
                     {pad}if __cwd_{lid} <= __cws_{lid} {{\n\
                     {pad}    let __cwi_{lid}: u64 = 0u64\n\
                     {pad}    while __cwi_{lid} < __cwn_{lid} {{\n\
                     {pad}        {arr_s}[__cwd_{lid} + __cwi_{lid}] = {arr_s}[__cws_{lid} + __cwi_{lid}]\n\
                     {pad}        __cwi_{lid} += 1u64\n\
                     {pad}    }}\n\
                     {pad}}} else {{\n\
                     {pad}    let __cwi_{lid}: u64 = __cwn_{lid}\n\
                     {pad}    while __cwi_{lid} > 0u64 {{\n\
                     {pad}        __cwi_{lid} -= 1u64\n\
                     {pad}        {arr_s}[__cwd_{lid} + __cwi_{lid}] = {arr_s}[__cws_{lid} + __cwi_{lid}]\n\
                     {pad}    }}\n\
                     {pad}}}\n"
                )));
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
                // Subrange output buffer <- fixed `[f32; N]` prefix slice:
                // `send_bus[0][offset..offset + copy_n].copy_from_slice(&wet_l[..copy_n]);`
                if ctx.current_fn_is_process_planar
                    && let Expr::Index(ExprIndex {
                        expr: dst_base,
                        index: dst_idx,
                        ..
                    }) = &*mc.receiver
                    && let Some(dst_ptr) = map_output_buf(dst_base, ctx)
                    && let Expr::Range(ExprRange {
                        start: dst_start_opt,
                        limits: RangeLimits::HalfOpen(_),
                        end: dst_end_opt,
                        ..
                    }) = &**dst_idx
                {
                    let src_inner = match &mc.args[0] {
                        Expr::Reference(r) => &*r.expr,
                        other => other,
                    };
                    if let Some((src_base, ElemType::F32, src_n, src_end_opt)) =
                        extract_array_or_prefix_slice(src_inner, ctx)
                    {
                        let st_s = match dst_start_opt {
                            Some(se) => lower_expr(se, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                            None => "0u64".to_string(),
                        };
                        let en_s = match dst_end_opt {
                            Some(ee) => lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?,
                            None => "frames".to_string(),
                        };
                        let src_s = lower_expr(src_base, ctx, None)?;
                        let src_len = match src_end_opt {
                            Some(ee) => {
                                let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                                format!("min_u64({es}, {src_n}u64)")
                            }
                            None => format!("{src_n}u64"),
                        };
                        let lid = ctx.alloc_loop_id();
                        return Ok(Some(format!(
                            "{pad}let __cs_{lid} = {src_s}\n\
                             {pad}let __cst_{lid}: u64 = min_u64({st_s}, frames)\n\
                             {pad}let __cen_{lid}: u64 = min_u64({en_s}, frames)\n\
                             {pad}let __cn_{lid}: u64 = min_u64(sat_sub_u64(__cen_{lid}, __cst_{lid}), {src_len})\n\
                             {pad}let __ci_{lid}: u64 = 0u64\n\
                             {pad}while __ci_{lid} < __cn_{lid} {{ {dst_ptr}.write_at(__cst_{lid} + __ci_{lid}, __cs_{lid}[__ci_{lid}]); __ci_{lid} += 1u64 }}\n"
                        )));
                    }
                }
                // Subslice output buffer <- fixed `[f32; N]` prefix slice:
                // `side.copy_from_slice(&wet[..end - start]);`
                if ctx.current_fn_is_process_planar
                    && let Some(sname) = expr_ident_name(&mc.receiver)
                    && let Some((dst_ptr, _, dst_len)) =
                        ctx.subslice_output_bindings.get(&sname).cloned()
                {
                    let src_inner = match &mc.args[0] {
                        Expr::Reference(r) => &*r.expr,
                        other => other,
                    };
                    if let Some((src_base, ElemType::F32, src_n, src_end_opt)) =
                        extract_array_or_prefix_slice(src_inner, ctx)
                    {
                        let src_s = lower_expr(src_base, ctx, None)?;
                        let src_len = match src_end_opt {
                            Some(ee) => {
                                let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                                format!("min_u64({es}, {src_n}u64)")
                            }
                            None => format!("{src_n}u64"),
                        };
                        let lid = ctx.alloc_loop_id();
                        return Ok(Some(format!(
                            "{pad}let __cn_{lid}: u64 = min_u64({dst_len}, {src_len})\n\
                             {pad}let __ci_{lid}: u64 = 0u64\n\
                             {pad}while __ci_{lid} < __cn_{lid} {{ {dst_ptr}.write_at(__ci_{lid}, {src_s}[__ci_{lid}]); __ci_{lid} += 1u64 }}\n"
                        )));
                    }
                }
                // Fixed `[f32; N]` prefix slice <- planar input buffer:
                // `row[..frames].copy_from_slice(dry);`
                if ctx.current_fn_is_process_planar
                    && let Some((dst_base, ElemType::F32, dst_n, dst_end_opt)) =
                        extract_array_or_prefix_slice(&mc.receiver, ctx)
                    && let Some(src_buf) = map_full_input_buf_or_slice(&mc.args[0], ctx)
                {
                    let dst_s = lower_expr(dst_base, ctx, None)?;
                    let dst_len = match dst_end_opt {
                        Some(ee) => {
                            let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                            format!("min_u64(min_u64({es}, {dst_n}u64), frames)")
                        }
                        None => format!("min_u64({dst_n}u64, frames)"),
                    };
                    let lid = ctx.alloc_loop_id();
                    return Ok(Some(format!(
                        "{pad}let __cn_{lid}: u64 = {dst_len}\n\
                         {pad}let __ci_{lid}: u64 = 0u64\n\
                         {pad}while __ci_{lid} < __cn_{lid} {{ {dst_s}[__ci_{lid}] = {src_buf}.read_at(__ci_{lid}); __ci_{lid} += 1u64 }}\n"
                    )));
                }
                // Generalized fixed-size array copy (full, prefix, suffix, or subrange on either side):
                // `dst[d_st..d_en].copy_from_slice(&src[s_st..s_en])`
                {
                    struct ArrRange<'a> {
                        base: &'a Expr,
                        elem: ElemType,
                        len: usize,
                        start: Option<&'a Expr>,
                        end: Option<&'a Expr>,
                    }
                    fn extract_arr_range<'a>(e: &'a Expr, ctx: &EmitCtx) -> Option<ArrRange<'a>> {
                        if let Expr::Index(ExprIndex { expr: b, index, .. }) = e
                            && let Expr::Range(ExprRange {
                                start,
                                limits: RangeLimits::HalfOpen(_),
                                end,
                                ..
                            }) = &**index
                            && let Some(ValueType::Array(elem, len)) = infer_expr_type(b, ctx)
                        {
                            Some(ArrRange {
                                base: b,
                                elem,
                                len,
                                start: start.as_deref(),
                                end: end.as_deref(),
                            })
                        } else if let Some(ValueType::Array(elem, len)) = infer_expr_type(e, ctx) {
                            Some(ArrRange {
                                base: e,
                                elem,
                                len,
                                start: None,
                                end: None,
                            })
                        } else {
                            None
                        }
                    }
                    if let Some(dst) = extract_arr_range(&mc.receiver, ctx) {
                        if ValueType::Elem(dst.elem).contains_heap(&ctx.helpers) {
                            return Err(LowerError::UnsupportedConstruct(
                                "`.copy_from_slice()` on an array of heap-owning buffers/helpers would leak and double-free"
                                    .into(),
                            ));
                        }
                        let src_inner = match &mc.args[0] {
                            Expr::Reference(r) => &*r.expr,
                            other => other,
                        };
                        if let Some(src) = extract_arr_range(src_inner, ctx)
                            && src.elem == dst.elem
                        {
                            let dst_s = lower_expr(dst.base, ctx, None)?;
                            let src_s = lower_expr(src.base, ctx, None)?;
                            let dst_st_s = match dst.start {
                                Some(se) => {
                                    lower_expr(se, ctx, Some(ValueType::Elem(ElemType::U64)))?
                                }
                                None => "0u64".to_string(),
                            };
                            let dst_en_s = match dst.end {
                                Some(ee) => {
                                    lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?
                                }
                                None => format!("{}u64", dst.len),
                            };
                            let src_st_s = match src.start {
                                Some(se) => {
                                    lower_expr(se, ctx, Some(ValueType::Elem(ElemType::U64)))?
                                }
                                None => "0u64".to_string(),
                            };
                            let src_en_s = match src.end {
                                Some(ee) => {
                                    lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?
                                }
                                None => format!("{}u64", src.len),
                            };
                            let lid = ctx.alloc_loop_id();
                            let dst_n = dst.len;
                            let src_n = src.len;
                            return Ok(Some(format!(
                                "{pad}let __cs_{lid} = {src_s}\n\
                                 {pad}let __cds_{lid}: u64 = min_u64({dst_st_s}, {dst_n}u64)\n\
                                 {pad}let __cde_{lid}: u64 = min_u64({dst_en_s}, {dst_n}u64)\n\
                                 {pad}let __css_{lid}: u64 = min_u64({src_st_s}, {src_n}u64)\n\
                                 {pad}let __cse_{lid}: u64 = min_u64({src_en_s}, {src_n}u64)\n\
                                 {pad}let __cn_{lid}: u64 = min_u64(sat_sub_u64(__cde_{lid}, __cds_{lid}), sat_sub_u64(__cse_{lid}, __css_{lid}))\n\
                                 {pad}let __ci_{lid}: u64 = 0u64\n\
                                 {pad}while __ci_{lid} < __cn_{lid} {{ {dst_s}[__cds_{lid} + __ci_{lid}] = __cs_{lid}[__css_{lid} + __ci_{lid}]; __ci_{lid} += 1u64 }}\n"
                            )));
                        }
                    }
                }
                // `F32Buf` prefix slice <- planar input buffer:
                // `self.occ_l[..frames].copy_from_slice(&in_l[..frames]);`
                if ctx.current_fn_is_process_planar
                    && let Expr::Index(ExprIndex {
                        expr: dst_base,
                        index: dst_idx,
                        ..
                    }) = &*mc.receiver
                    && infer_expr_type(dst_base, ctx) == Some(ValueType::Elem(ElemType::F32Buf))
                    && let Expr::Range(ExprRange {
                        start: None,
                        limits: RangeLimits::HalfOpen(_),
                        end: dst_end_opt,
                        ..
                    }) = &**dst_idx
                {
                    let src_inner = match &mc.args[0] {
                        Expr::Reference(r) => &*r.expr,
                        other => other,
                    };
                    let resolve_in_src = |e: &Expr| -> Option<(String, String)> {
                        if let Some(aname) = expr_ident_name(e)
                            && let Some((sp, _, slen)) =
                                ctx.subslice_input_bindings.get(&aname).cloned()
                        {
                            return Some((sp, slen));
                        }
                        map_input_buf(e, ctx).map(|sp| (sp, "frames".to_string()))
                    };
                    let src_buf_and_end: Option<(String, String, Option<&Expr>)> = match src_inner {
                        Expr::Index(ExprIndex {
                            expr: sb,
                            index: si,
                            ..
                        }) => {
                            if let Some((sp, base_len)) = resolve_in_src(sb)
                                && let Expr::Range(ExprRange {
                                    start: None,
                                    limits: RangeLimits::HalfOpen(_),
                                    end: se_opt,
                                    ..
                                }) = &**si
                            {
                                Some((sp, base_len, se_opt.as_deref()))
                            } else {
                                None
                            }
                        }
                        other => resolve_in_src(other).map(|(sp, base_len)| (sp, base_len, None)),
                    };
                    if let Some((src_ptr, src_base_len, src_end_opt)) = src_buf_and_end {
                        let dst_s =
                            lower_expr(dst_base, ctx, Some(ValueType::Elem(ElemType::F32Buf)))?;
                        let lid = ctx.alloc_loop_id();
                        let dst_len = match dst_end_opt {
                            Some(ee) => {
                                let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                                format!("min_u64({es}, __fcb_{lid}.len)")
                            }
                            None => format!("__fcb_{lid}.len"),
                        };
                        let src_len = match src_end_opt {
                            Some(ee) => {
                                let es = lower_expr(ee, ctx, Some(ValueType::Elem(ElemType::U64)))?;
                                format!("min_u64({es}, {src_base_len})")
                            }
                            None => src_base_len,
                        };
                        return Ok(Some(format!(
                            "{pad}let __fcb_{lid}: F32Buf = {dst_s}\n\
                             {pad}let __cn_{lid}: u64 = if __fcb_{lid}.ptr.is_null() || {src_ptr}.is_null() {{ 0u64 }} else {{ min_u64({dst_len}, {src_len}) }}\n\
                             {pad}let __ci_{lid}: u64 = 0u64\n\
                             {pad}while __ci_{lid} < __cn_{lid} {{ f32_buf_set(__fcb_{lid}, __ci_{lid}, {src_ptr}.read_at(__ci_{lid})); __ci_{lid} += 1u64 }}\n"
                        )));
                    }
                }
                if infer_expr_type(&mc.receiver, ctx) == Some(ValueType::Elem(ElemType::F32Buf)) {
                    let dst_s =
                        lower_expr(&mc.receiver, ctx, Some(ValueType::Elem(ElemType::F32Buf)))?;
                    let src_inner = match &mc.args[0] {
                        Expr::Reference(r) => &*r.expr,
                        other => other,
                    };
                    let src_buf = match src_inner {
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
                        return Ok(Some(format!("{pad}f32_buf_copy_from({dst_s}, {src_s})\n")));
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

fn emit_else_clause(
    else_branch: &Option<(syn::token::Else, Box<Expr>)>,
    ctx: &mut EmitCtx,
    indent: usize,
    expected: Option<ValueType>,
    pad: &str,
) -> Result<String, LowerError> {
    let Some((_, else_expr)) = else_branch else {
        return Ok(String::new());
    };
    match &**else_expr {
        Expr::Block(eb) => {
            let eb_s = lower_block(&eb.block, ctx, indent + 1, expected)?;
            Ok(format!(" else {{\n{eb_s}{pad}}}"))
        }
        Expr::If(ei) => Ok(format!(" else {}", lower_if(ei, ctx, indent, expected)?)),
        other => {
            let e = lower_expr(other, ctx, expected)?;
            Ok(format!(" else {{ {e} }}"))
        }
    }
}

#[allow(clippy::too_many_arguments)]
// Shared builder for optional-port `if let` chains (guards, null checks, scoped body, else clause).
fn finish_optional_port_if_let(
    if_expr: &ExprIf,
    pre_strs: &[String],
    null_checks: &[String],
    post_guards: &[&Expr],
    ctx: &mut EmitCtx,
    snap: Box<FnScope>,
    indent: usize,
    expected: Option<ValueType>,
    pad: &str,
) -> Result<String, LowerError> {
    let saved_pcr = std::mem::replace(&mut ctx.in_ctor_return_expr, false);
    let post_res: Result<Vec<String>, LowerError> = post_guards
        .iter()
        .map(|g| lower_expr(g, ctx, Some(ValueType::Elem(ElemType::Bool))))
        .collect();
    ctx.in_ctor_return_expr = saved_pcr;
    let then_res = match post_res {
        Ok(post_strs) => {
            lower_block(&if_expr.then_branch, ctx, indent + 1, expected).map(|tb| (post_strs, tb))
        }
        Err(e) => Err(e),
    };
    ctx.restore_scope(snap);
    let (post_strs, then_body) = then_res?;
    let mut cond_parts: Vec<String> = pre_strs.iter().map(|g| format!("({g})")).collect();
    cond_parts.extend(null_checks.iter().cloned());
    cond_parts.extend(post_strs.iter().map(|g| format!("({g})")));
    let cond_check = cond_parts.join(" && ");
    let else_str = emit_else_clause(&if_expr.else_branch, ctx, indent, expected, pad)?;
    Ok(format!("if {cond_check} {{\n{then_body}{pad}}}{else_str}"))
}

pub(super) fn lower_if(
    if_expr: &ExprIf,
    ctx: &mut EmitCtx,
    indent: usize,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    let saved_fn_tail = std::mem::replace(&mut ctx.in_fn_tail_expr, false);
    let pad = "    ".repeat(indent);

    // Peel Rust 2024 let-chains (`pre && let pat = expr && post`).
    // `syn` parses `a && b && c` left-associatively as `((a && b) && c)`.
    // Split the conjunction chain into `(pre_guards, Some(let_expr), post_guards)`
    // whenever there is exactly one `Expr::Let` in the chain.
    let (pre_guards, let_opt, post_guards): (Vec<&Expr>, Option<&ExprLet>, Vec<&Expr>) = {
        let mut chain = Vec::new();
        let mut cur: &Expr = &if_expr.cond;
        while let Expr::Binary(ExprBinary {
            left,
            op: BinOp::And(_),
            right,
            ..
        }) = cur
        {
            chain.push(&**right);
            cur = left;
        }
        chain.push(cur);
        chain.reverse();
        let let_positions: Vec<usize> = chain
            .iter()
            .enumerate()
            .filter_map(|(idx, e)| matches!(e, Expr::Let(_)).then_some(idx))
            .collect();
        if let_positions.len() == 1 {
            let pos = let_positions[0];
            let Expr::Let(el) = chain[pos] else {
                unreachable!()
            };
            (chain[..pos].to_vec(), Some(el), chain[pos + 1..].to_vec())
        } else {
            (Vec::new(), None, Vec::new())
        }
    };
    if let Some(el) = let_opt
        && pre_guards.is_empty()
        && infer_expr_type(&el.expr, ctx) == Some(ValueType::Elem(ElemType::EventKind))
    {
        let ev_guards = &post_guards;
        let saved_cr = std::mem::replace(&mut ctx.in_ctor_return_expr, false);
        let ev_res = lower_expr(&el.expr, ctx, Some(ValueType::Elem(ElemType::EventKind)));
        ctx.in_ctor_return_expr = saved_cr;
        let ev_s = ev_res?;
        let lid = ctx.alloc_loop_id();
        let ev_tmp = format!("__ev_{lid}");
        if let Some((kind_tag, bindings)) = extract_event_kind_pat(&el.pat, &ev_tmp, ctx)? {
            let snap = ctx.snapshot_scope();
            let mut bind_lines = String::new();
            for (bname, bty, bexpr) in &bindings {
                ctx.record_local_rebind(bname);
                ctx.var_types.insert(bname.clone(), ValueType::Elem(*bty));
                writeln!(
                    bind_lines,
                    "{pad}    let {bname}: {} = {bexpr}",
                    bty.blood_name(&ctx.helpers)
                )
                .unwrap();
            }
            let mut guard_strs = Vec::with_capacity(ev_guards.len());
            let mut guard_err: Option<LowerError> = None;
            let saved_gcr = std::mem::replace(&mut ctx.in_ctor_return_expr, false);
            for g in ev_guards {
                match lower_expr(g, ctx, Some(ValueType::Elem(ElemType::Bool))) {
                    Ok(gs) => guard_strs.push(gs),
                    Err(e) => {
                        guard_err = Some(e);
                        break;
                    }
                }
            }
            ctx.in_ctor_return_expr = saved_gcr;
            let then_res = if guard_err.is_some() {
                Ok(String::new())
            } else {
                lower_block(
                    &if_expr.then_branch,
                    ctx,
                    if !ev_guards.is_empty() {
                        indent + 2
                    } else {
                        indent + 1
                    },
                    expected,
                )
            };
            ctx.restore_scope(snap);
            if let Some(e) = guard_err {
                return Err(e);
            }
            let then_body = then_res?;
            let else_str = if let Some((_, else_expr)) = &if_expr.else_branch {
                match &**else_expr {
                    Expr::Block(eb) => {
                        let eb_s = lower_block(&eb.block, ctx, indent + 1, expected)?;
                        format!(" else {{\n{eb_s}{pad}}}")
                    }
                    Expr::If(ei) => format!(" else {}", lower_if(ei, ctx, indent, expected)?),
                    other => {
                        let e = lower_expr(other, ctx, expected)?;
                        format!(" else {{ {e} }}")
                    }
                }
            } else {
                String::new()
            };
            if !guard_strs.is_empty() {
                if !else_str.is_empty() {
                    return Err(LowerError::UnsupportedConstruct(
                        "`if let EventKind::... && guard` with `else` is unsupported".into(),
                    ));
                }
                let joined_guard = guard_strs
                    .iter()
                    .map(|g| format!("({g})"))
                    .collect::<Vec<_>>()
                    .join(" && ");
                return Ok(format!(
                    "{{ let {ev_tmp}: EventKind = {ev_s}\n\
                     {pad}if {ev_tmp}.kind == {kind_tag}u32 {{\n\
                     {bind_lines}\
                     {pad}    if {joined_guard} {{\n\
                     {then_body}{pad}    }}\n\
                     {pad}}} }}"
                ));
            }
            return Ok(format!(
                "{{ let {ev_tmp}: EventKind = {ev_s}\n\
                 {pad}if {ev_tmp}.kind == {kind_tag}u32 {{\n\
                 {bind_lines}\
                 {then_body}{pad}}}{else_str} }}"
            ));
        }
    }

    // Handle `if [pre &&] let Some(...) = port [&& post]` for optional ports, `OptF32`, `OptU8`,
    // and `OptHelper`. Optional-port chains support `else` via a single short-circuiting `if`.
    if let Some(ExprLet { pat, expr, .. }) = let_opt {
        let has_guards = !pre_guards.is_empty() || !post_guards.is_empty();
        let saved_cr = std::mem::replace(&mut ctx.in_ctor_return_expr, false);
        let pre_res: Result<Vec<String>, LowerError> = pre_guards
            .iter()
            .map(|g| lower_expr(g, ctx, Some(ValueType::Elem(ElemType::Bool))))
            .collect();
        ctx.in_ctor_return_expr = saved_cr;
        let pre_strs = pre_res?;
        // `if [pre &&] let Some(x) = opt { ... }` on `OptF32`, `OptF64`, `OptU8`, `OptU64`, or `OptArray`
        if post_guards.is_empty()
            && (pre_strs.is_empty() || if_expr.else_branch.is_none())
            && let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &**pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Pat::Ident(bpat) = &elems[0]
            && let Some(
                opt_ty @ (ValueType::OptF32
                | ValueType::OptF64
                | ValueType::OptU8
                | ValueType::OptU64
                | ValueType::OptArray(_, _)),
            ) = infer_expr_type(expr, ctx)
        {
            let bname = bpat.ident.to_string();
            reject_reserved_ident(&bname, ctx, "option value binding")?;
            let inner_vt = match opt_ty {
                ValueType::OptU8 => ValueType::Elem(ElemType::U8),
                ValueType::OptU64 => ValueType::Elem(ElemType::U64),
                ValueType::OptF32 => ValueType::Elem(ElemType::F32),
                ValueType::OptF64 => ValueType::Elem(ElemType::F64),
                ValueType::OptArray(el, n) => ValueType::Array(el, n),
                _ => unreachable!(),
            };
            if inner_vt.contains_heap(&ctx.helpers) {
                return Err(LowerError::UnsupportedConstruct(
                    "`if let Some(...)` over heap-owning Option array is unsupported".into(),
                ));
            }
            let opt_s = lower_expr(expr, ctx, Some(opt_ty))?;
            let inner_ty_s = inner_vt.blood_name(&ctx.helpers);
            let opt_ty_s = opt_ty.blood_name(&ctx.helpers);
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&bname);
            ctx.var_types.insert(bname.clone(), inner_vt);
            let inner_indent = if pre_strs.is_empty() {
                indent + 1
            } else {
                indent + 2
            };
            let then_res = lower_block(&if_expr.then_branch, ctx, inner_indent, expected);
            ctx.restore_scope(snap);
            let then_body = then_res?;
            if !pre_strs.is_empty() {
                let pre_cond = pre_strs.join(" && ");
                // Evaluate `opt_s` strictly inside `if pre_cond` so side-effecting expressions
                // like `self.sounding_note.take()` preserve Rust short-circuit semantics.
                return Ok(format!(
                    "if {pre_cond} {{\n\
                     {pad}    let __of_{lid}: {opt_ty_s} = {opt_s}\n\
                     {pad}    if __of_{lid}.0 {{\n\
                     {pad}        let {bname}: {inner_ty_s} = __of_{lid}.1\n\
                     {then_body}\
                     {pad}    }}\n\
                     {pad}}}"
                ));
            }
            let else_str = if let Some((_, else_expr)) = &if_expr.else_branch {
                match &**else_expr {
                    Expr::Block(eb) => {
                        let eb_s = lower_block(&eb.block, ctx, indent + 1, expected)?;
                        format!(" else {{\n{eb_s}{pad}}}")
                    }
                    Expr::If(ei) => format!(" else {}", lower_if(ei, ctx, indent, expected)?),
                    other => {
                        let e = lower_expr(other, ctx, expected)?;
                        format!(" else {{ {e} }}")
                    }
                }
            } else {
                String::new()
            };
            return Ok(format!(
                "{{ let __of_{lid}: {opt_ty_s} = {opt_s}\n\
                 {pad}if __of_{lid}.0 {{\n\
                 {pad}    let {bname}: {inner_ty_s} = __of_{lid}.1\n\
                 {then_body}{pad}}}{else_str} }}"
            ));
        }
        // `if let Some(room) = &self.settled { ... }` on `OptHelper(hidx)`
        if !has_guards
            && let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &**pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Pat::Ident(bpat) = &elems[0]
            && let Some(ValueType::OptHelper(hidx)) = infer_expr_type(expr, ctx)
        {
            let bname = bpat.ident.to_string();
            reject_reserved_ident(&bname, ctx, "option helper binding")?;
            let opt_s = lower_expr(expr, ctx, Some(ValueType::OptHelper(hidx)))?;
            let hname = ctx.helpers[hidx].name.clone();
            let lid = ctx.alloc_loop_id();
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&bname);
            ctx.var_types
                .insert(bname.clone(), ValueType::Elem(ElemType::Helper(hidx)));
            let then_res = lower_block(&if_expr.then_branch, ctx, indent + 1, expected);
            ctx.restore_scope(snap);
            let then_body = then_res?;
            let else_str = if let Some((_, else_expr)) = &if_expr.else_branch {
                match &**else_expr {
                    Expr::Block(eb) => {
                        let eb_s = lower_block(&eb.block, ctx, indent + 1, expected)?;
                        format!(" else {{\n{eb_s}{pad}}}")
                    }
                    Expr::If(ei) => format!(" else {}", lower_if(ei, ctx, indent, expected)?),
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(
                            "unsupported else branch in OptHelper `if let`".into(),
                        ));
                    }
                }
            } else {
                String::new()
            };
            return Ok(format!(
                "{{\n\
                 {pad}    let __opt_{lid}: (bool, {hname}) = {opt_s}\n\
                 {pad}    if __opt_{lid}.0 {{\n\
                 {pad}        let {bname}: {hname} = __opt_{lid}.1\n\
                 {then_body}\
                 {pad}    }}{else_str}\n\
                 {pad}}}"
            ));
        }
        // `if let Some(slot) = arr.iter_mut().find(|s| pred) { ... } [else { ... }]` on non-heap `[T; N]`
        if !has_guards
            && let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &**pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Pat::Ident(bpat) = &elems[0]
            && let Expr::MethodCall(mc_find) = &**expr
            && mc_find.method == "find"
            && mc_find.args.len() == 1
            && let Expr::MethodCall(mc_im) = &*mc_find.receiver
            && mc_im.method == "iter_mut"
            && mc_im.args.is_empty()
            && let Some(ValueType::Array(elem_ty, arr_n)) = infer_expr_type(&mc_im.receiver, ctx)
            && !ValueType::Elem(elem_ty).contains_heap(&ctx.helpers)
            && let Expr::Closure(ExprClosure {
                inputs: c_inputs,
                body: c_body,
                ..
            }) = &mc_find.args[0]
            && c_inputs.len() == 1
            && let Pat::Ident(c_pat) = &c_inputs[0]
        {
            let bname = bpat.ident.to_string();
            let cname = c_pat.ident.to_string();
            reject_reserved_ident(&bname, ctx, "find binding")?;
            reject_reserved_ident(&cname, ctx, "find closure param")?;
            let arr_s = lower_expr(&mc_im.receiver, ctx, None)?;
            let lid = ctx.alloc_loop_id();
            let idx_v = format!("__fmi_{lid}");
            let bt = elem_ty.blood_name(&ctx.helpers);
            let snap_pred = ctx.snapshot_scope();
            let saved_wb = ctx.loop_writeback.take();
            ctx.record_local_rebind(&cname);
            ctx.var_types
                .insert(cname.clone(), ValueType::Elem(elem_ty));
            let pred_res = lower_expr(c_body, ctx, Some(ValueType::Elem(ElemType::Bool)));
            ctx.loop_writeback = saved_wb;
            ctx.restore_scope(snap_pred);
            let pred_s = pred_res?;
            // 2-phase lowering: the search `while` loop finds the first matching index and exits,
            // then `if idx < N` runs `then_body` OUTSIDE the search loop so `break` / `continue`
            // / `ctx.loop_writeback` target any enclosing loop with exact Rust semantics.
            let snap_then = ctx.snapshot_scope();
            ctx.record_local_rebind(&bname);
            ctx.deref_row_bindings
                .insert(bname.clone(), (arr_s.clone(), idx_v.clone(), elem_ty));
            ctx.mut_ref_aliases.insert(
                bname.clone(),
                (ValueType::Elem(elem_ty), format!("{arr_s}[{idx_v}]")),
            );
            ctx.var_types
                .insert(bname.clone(), ValueType::Elem(elem_ty));
            let then_res = lower_block(&if_expr.then_branch, ctx, indent + 2, expected);
            ctx.restore_scope(snap_then);
            let then_body = then_res?;
            let else_pad = "    ".repeat(indent + 1);
            let else_str =
                emit_else_clause(&if_expr.else_branch, ctx, indent + 1, expected, &else_pad)?;
            return Ok(format!(
                "{{\n\
                 {pad}    let {idx_v}: u64 = 0u64\n\
                 {pad}    while {idx_v} < {arr_n}u64 {{\n\
                 {pad}        let {cname}: {bt} = {arr_s}[{idx_v}]\n\
                 {pad}        if {pred_s} {{ break }}\n\
                 {pad}        {idx_v} += 1u64\n\
                 {pad}    }}\n\
                 {pad}    if {idx_v} < {arr_n}u64 {{\n\
                 {then_body}\
                 {pad}    }}{else_str}\n\
                 {pad}}}"
            ));
        }
        // `if let Some(side) = side.get_mut(start..end) { side.copy_from_slice(&wet[..end - start]); }`
        if ctx.current_fn_is_process_planar
            && !has_guards
            && let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &**pat
            && path.segments.last().is_some_and(|s| s.ident == "Some")
            && elems.len() == 1
            && let Pat::Ident(bpat) = &elems[0]
            && let Expr::MethodCall(mc_gm) = &**expr
            && mc_gm.method == "get_mut"
            && mc_gm.args.len() == 1
            && let Some(out_ptr) = map_output_buf(&mc_gm.receiver, ctx)
            && let Expr::Range(ExprRange {
                start: Some(st_e),
                limits: RangeLimits::HalfOpen(_),
                end: Some(en_e),
                ..
            }) = &mc_gm.args[0]
        {
            let bname = bpat.ident.to_string();
            reject_reserved_ident(&bname, ctx, "get_mut output slice binding")?;
            let st_s = lower_expr(st_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let en_s = lower_expr(en_e, ctx, Some(ValueType::Elem(ElemType::U64)))?;
            let lid = ctx.alloc_loop_id();
            let ptr_tmp = format!("__gmp_{lid}");
            let st_tmp = format!("__gms_{lid}");
            let en_tmp = format!("__gme_{lid}");
            let len_tmp = format!("__gml_{lid}");
            let snap = ctx.snapshot_scope();
            ctx.record_local_rebind(&bname);
            ctx.var_types.remove(&bname);
            ctx.subslice_output_bindings
                .insert(bname, (ptr_tmp.clone(), st_tmp.clone(), len_tmp.clone()));
            let then_res = lower_block(&if_expr.then_branch, ctx, indent + 2, expected);
            ctx.restore_scope(snap);
            let then_body = then_res?;
            let else_pad = "    ".repeat(indent + 1);
            let else_str =
                emit_else_clause(&if_expr.else_branch, ctx, indent + 1, expected, &else_pad)?;
            return Ok(format!(
                "{{\n\
                 {pad}    let {st_tmp}: u64 = {st_s}\n\
                 {pad}    let {en_tmp}: u64 = {en_s}\n\
                 {pad}    if {st_tmp} <= {en_tmp} && {en_tmp} <= frames {{\n\
                 {pad}        let {len_tmp}: u64 = {en_tmp} - {st_tmp}\n\
                 {pad}        let {ptr_tmp}: std.ffi.MutPtr<f32> = std.ffi.MutPtr.from_raw<f32>({out_ptr}.raw() + {st_tmp} * 4u64)\n\
                 {then_body}\
                 {pad}    }}{else_str}\n\
                 {pad}}}"
            ));
        }
        let port_expr_unwrapped = match &**expr {
            Expr::Reference(r) => &*r.expr,
            other => other,
        };
        if ctx.current_fn_is_process_planar
            && let Some(port_name) = expr_ident_name(port_expr_unwrapped)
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
                return finish_optional_port_if_let(
                    if_expr,
                    &pre_strs,
                    &[format!("!{ptr}.is_null()")],
                    &post_guards,
                    ctx,
                    snap,
                    indent,
                    expected,
                    &pad,
                );
            }
            if let Some((is_input, slot)) = opt_slot {
                let null_checks: Vec<String> = slot
                    .blood_ptrs
                    .iter()
                    .map(|p| format!("!{p}.is_null()"))
                    .collect();
                // `if [pre &&] let Some(insert) = insert [&& post]` where `insert` is a 2-ch optional stereo input port
                if is_input
                    && slot.blood_ptrs.len() == 2
                    && let Pat::Ident(in_pat) = &elems[0]
                {
                    let iname = in_pat.ident.to_string();
                    reject_reserved_ident(&iname, ctx, "optional input port binding")?;
                    let snap = ctx.snapshot_scope();
                    ctx.record_local_rebind(&iname);
                    ctx.var_types.remove(&iname);
                    ctx.active_opt_input_port = Some((iname, slot.clone()));
                    return finish_optional_port_if_let(
                        if_expr,
                        &pre_strs,
                        &null_checks,
                        &post_guards,
                        ctx,
                        snap,
                        indent,
                        expected,
                        &pad,
                    );
                }
                // `if [pre &&] let Some(ref mut out) = low_out [&& post]` where `low_out` is a 2-ch stereo output port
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
                    return finish_optional_port_if_let(
                        if_expr,
                        &pre_strs,
                        &null_checks,
                        &post_guards,
                        ctx,
                        snap,
                        indent,
                        expected,
                        &pad,
                    );
                }
                let bindings: Option<Vec<(String, String)>> =
                    match (&elems[0], slot.blood_ptrs.len()) {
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
                    return finish_optional_port_if_let(
                        if_expr,
                        &pre_strs,
                        &null_checks,
                        &post_guards,
                        ctx,
                        snap,
                        indent,
                        expected,
                        &pad,
                    );
                }
            }
        }
        return Err(LowerError::UnsupportedConstruct(
            "unsupported `if let` pattern".into(),
        ));
    }

    let saved_cond_cr = std::mem::replace(&mut ctx.in_ctor_return_expr, false);
    let cond_res = lower_expr(&if_expr.cond, ctx, Some(ValueType::Elem(ElemType::Bool)));
    ctx.in_ctor_return_expr = saved_cond_cr;
    let cond = cond_res?;
    ctx.in_fn_tail_expr = saved_fn_tail;
    let then_res = lower_block(&if_expr.then_branch, ctx, indent + 1, expected);
    ctx.in_fn_tail_expr = false;
    let then_body = then_res?;
    let mut s = format!("if {cond} {{\n{then_body}{pad}}}");
    if let Some((_, else_branch)) = &if_expr.else_branch {
        ctx.in_fn_tail_expr = saved_fn_tail;
        let else_res: Result<(), LowerError> = match &**else_branch {
            Expr::If(nested) => {
                let nested_s = lower_if(nested, ctx, indent, expected)?;
                write!(s, " else {nested_s}").unwrap();
                Ok(())
            }
            Expr::Block(ExprBlock { block, .. }) => {
                let eb = lower_block(block, ctx, indent + 1, expected)?;
                write!(s, " else {{\n{eb}{pad}}}").unwrap();
                Ok(())
            }
            other => {
                let e = lower_expr(other, ctx, expected)?;
                write!(s, " else {{ {e} }}").unwrap();
                Ok(())
            }
        };
        ctx.in_fn_tail_expr = false;
        else_res?;
    }
    Ok(s)
}

pub(super) fn lower_match_stmt(
    m: &ExprMatch,
    ctx: &mut EmitCtx,
    indent: usize,
    expected: Option<ValueType>,
) -> Result<String, LowerError> {
    let saved_fn_tail = std::mem::replace(&mut ctx.in_fn_tail_expr, false);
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

    // Handle `match event { EventKind::NoteOn { .. } => ..., _ => {} }` cleanly.
    if infer_expr_type(&m.expr, ctx) == Some(ValueType::Elem(ElemType::EventKind)) {
        let ev_s = lower_expr(&m.expr, ctx, Some(ValueType::Elem(ElemType::EventKind)))?;
        let lid = ctx.alloc_loop_id();
        let ev_tmp = format!("__mev_{lid}");
        let mut s = format!("{pad}let {ev_tmp}: EventKind = {ev_s}\n");
        let mut is_first = true;
        let mut saw_wild = false;
        for arm in &m.arms {
            if arm.guard.is_some() {
                return Err(LowerError::UnsupportedConstruct(
                    "guarded `match` arm on `EventKind` is unsupported".into(),
                ));
            }
            if matches!(&arm.pat, Pat::Wild(_))
                || matches!(&arm.pat, Pat::Ident(pi) if pi.subpat.is_none())
            {
                saw_wild = true;
                if is_first {
                    writeln!(s, "{pad}{{").unwrap();
                } else {
                    writeln!(s, "{pad}}} else {{").unwrap();
                }
                let snap = ctx.snapshot_scope();
                if let Pat::Ident(pi) = &arm.pat {
                    let bname = pi.ident.to_string();
                    reject_reserved_ident(&bname, ctx, "EventKind catch-all binding")?;
                    ctx.record_local_rebind(&bname);
                    ctx.var_types
                        .insert(bname.clone(), ValueType::Elem(ElemType::EventKind));
                    writeln!(s, "{pad}    let {bname}: EventKind = {ev_tmp}").unwrap();
                }
                let body_res = match &*arm.body {
                    Expr::Block(eb) => lower_block(&eb.block, ctx, indent + 1, expected),
                    other => {
                        if let Some(st) = lower_stmt_expr(other, ctx, indent + 1, expected)? {
                            Ok(st)
                        } else {
                            lower_expr(other, ctx, expected).map(|e| format!("{pad}    {e}\n"))
                        }
                    }
                };
                ctx.restore_scope(snap);
                s.push_str(&body_res?);
                writeln!(s, "{pad}}}").unwrap();
                break;
            }
            let Some((kind_tag, bindings)) = extract_event_kind_pat(&arm.pat, &ev_tmp, ctx)? else {
                return Err(LowerError::UnsupportedConstruct(
                    "unsupported `EventKind` match pattern".into(),
                ));
            };
            if is_first {
                writeln!(s, "{pad}if {ev_tmp}.kind == {kind_tag}u32 {{").unwrap();
                is_first = false;
            } else {
                writeln!(s, "{pad}}} else if {ev_tmp}.kind == {kind_tag}u32 {{").unwrap();
            }
            let snap = ctx.snapshot_scope();
            for (bname, bty, bexpr) in &bindings {
                ctx.record_local_rebind(bname);
                ctx.var_types.insert(bname.clone(), ValueType::Elem(*bty));
                writeln!(
                    s,
                    "{pad}    let {bname}: {} = {bexpr}",
                    bty.blood_name(&ctx.helpers)
                )
                .unwrap();
            }
            let body_res = match &*arm.body {
                Expr::Block(eb) => lower_block(&eb.block, ctx, indent + 1, expected),
                other => {
                    if let Some(st) = lower_stmt_expr(other, ctx, indent + 1, expected)? {
                        Ok(st)
                    } else {
                        lower_expr(other, ctx, expected).map(|e| format!("{pad}    {e}\n"))
                    }
                }
            };
            ctx.restore_scope(snap);
            s.push_str(&body_res?);
        }
        if !saw_wild && !is_first {
            writeln!(s, "{pad}}}").unwrap();
        }
        return Ok(s);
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
    let mut extra_closing_braces = 0usize;
    let mut cur_indent = indent;
    let mut is_branch_start = true;
    let arm_count = m.arms.len();
    for (arm_idx, arm) in m.arms.iter().enumerate() {
        let is_last_arm = arm_idx + 1 == arm_count;
        let cur_pad = "    ".repeat(cur_indent);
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

        // When a catch-all `Pat::Ident` arm has a guard (`v if v > 0 => ...`), emit the
        // binding BEFORE evaluating the guard inside a dedicated block (`{ ... }` for the
        // first arm, `} else { ... }` for subsequent arms) so `bname` never leaks!
        if let (Some(bname), Some(gcond)) = (&catch_all_bind, &guard_cond) {
            if is_branch_start {
                writeln!(s, "{cur_pad}{{").unwrap();
            } else {
                writeln!(s, "{cur_pad}}} else {{").unwrap();
            }
            extra_closing_braces += 1;
            cur_indent += 1;
            let inner_pad = "    ".repeat(cur_indent);
            if let Some(st) = scr_ty {
                writeln!(
                    s,
                    "{inner_pad}let {bname}: {} = {scr}",
                    st.blood_name(&ctx.helpers)
                )
                .unwrap();
            } else {
                writeln!(s, "{inner_pad}let {bname} = {scr}").unwrap();
            }
            writeln!(s, "{inner_pad}if {gcond} {{").unwrap();
            is_branch_start = false;
            ctx.in_fn_tail_expr = saved_fn_tail;
            let body_res: Result<(), LowerError> = match &*arm.body {
                Expr::Block(ExprBlock { block, .. }) => {
                    s.push_str(&lower_block(block, ctx, cur_indent + 1, expected)?);
                    Ok(())
                }
                other => {
                    if let Some(stmt_code) = lower_stmt_expr(other, ctx, cur_indent + 1, expected)?
                    {
                        s.push_str(&stmt_code);
                    } else {
                        let e = lower_expr(other, ctx, expected)?;
                        writeln!(s, "{inner_pad}    {e}").unwrap();
                    }
                    Ok(())
                }
            };
            ctx.in_fn_tail_expr = false;
            ctx.restore_scope(snap);
            body_res?;
            continue;
        }

        let full_cond = match (pat_cond, guard_cond) {
            (Some(p), Some(g)) => Some(format!("({p}) && ({g})")),
            // Exhaustive value-producing Rust `match` (e.g. covering all fieldless enum
            // variants or `true`/`false` without `_ =>`): Blood requires a final `else`
            // branch to yield a non-unit expression type.
            (Some(_), None) if is_last_arm && !is_branch_start && expected.is_some() => None,
            (Some(p), None) => Some(p),
            (None, Some(g)) => Some(g),
            (None, None) => None,
        };

        if is_branch_start {
            if let Some(c) = full_cond {
                writeln!(s, "{cur_pad}if {c} {{").unwrap();
            } else {
                writeln!(s, "{cur_pad}{{").unwrap();
            }
            is_branch_start = false;
        } else if let Some(c) = full_cond {
            writeln!(s, "{cur_pad}}} else if {c} {{").unwrap();
        } else {
            writeln!(s, "{cur_pad}}} else {{").unwrap();
        }

        if let Some(bname) = &catch_all_bind {
            if let Some(st) = scr_ty {
                writeln!(
                    s,
                    "{cur_pad}    let {bname}: {} = {scr}",
                    st.blood_name(&ctx.helpers)
                )
                .unwrap();
            } else {
                writeln!(s, "{cur_pad}    let {bname} = {scr}").unwrap();
            }
        }
        ctx.in_fn_tail_expr = saved_fn_tail;
        let body_res: Result<(), LowerError> = match &*arm.body {
            Expr::Block(ExprBlock { block, .. }) => {
                s.push_str(&lower_block(block, ctx, cur_indent + 1, expected)?);
                Ok(())
            }
            other => {
                if let Some(stmt_code) = lower_stmt_expr(other, ctx, cur_indent + 1, expected)? {
                    s.push_str(&stmt_code);
                } else {
                    let e = lower_expr(other, ctx, expected)?;
                    writeln!(s, "{cur_pad}    {e}").unwrap();
                }
                Ok(())
            }
        };
        ctx.in_fn_tail_expr = false;
        ctx.restore_scope(snap);
        body_res?;
    }
    writeln!(s, "{}}}", "    ".repeat(cur_indent)).unwrap();
    for _ in 0..extra_closing_braces {
        cur_indent -= 1;
        writeln!(s, "{}}}", "    ".repeat(cur_indent)).unwrap();
    }
    Ok(s)
}

/// Verify that a `|band: &mut Option<&mut [&mut [f32]]>| { ... }` closure body strictly
/// matches `if let Some(out) = band.as_deref_mut() { for ch in out.iter_mut() { ... ch[..n].fill(0.0); } }`.
fn is_verified_zero_band_closure_body(body: &Expr, param_name: &str) -> bool {
    let Expr::Block(eb) = body else {
        return false;
    };
    if eb.block.stmts.len() != 1 {
        return false;
    }
    let Stmt::Expr(Expr::If(ei), _) = &eb.block.stmts[0] else {
        return false;
    };
    if ei.else_branch.is_some() {
        return false;
    }
    let Expr::Let(ExprLet { pat, expr, .. }) = &*ei.cond else {
        return false;
    };
    let Pat::TupleStruct(PatTupleStruct { path, elems, .. }) = &**pat else {
        return false;
    };
    if !path.segments.last().is_some_and(|s| s.ident == "Some") || elems.len() != 1 {
        return false;
    }
    let Pat::Ident(out_id) = &elems[0] else {
        return false;
    };
    let out_name = out_id.ident.to_string();
    let Expr::MethodCall(mc_adm) = &**expr else {
        return false;
    };
    if mc_adm.method != "as_deref_mut"
        || !mc_adm.args.is_empty()
        || expr_ident_name(&mc_adm.receiver).as_deref() != Some(param_name)
    {
        return false;
    }
    if ei.then_branch.stmts.len() != 1 {
        return false;
    }
    let Stmt::Expr(Expr::ForLoop(fl), _) = &ei.then_branch.stmts[0] else {
        return false;
    };
    let Pat::Ident(ch_id) = &*fl.pat else {
        return false;
    };
    let ch_name = ch_id.ident.to_string();
    let Expr::MethodCall(mc_im) = &*fl.expr else {
        return false;
    };
    if mc_im.method != "iter_mut"
        || !mc_im.args.is_empty()
        || expr_ident_name(&mc_im.receiver).as_deref() != Some(out_name.as_str())
    {
        return false;
    }
    // Body must be either `[ch[..n].fill(0.0)]` or `[let n = ...; ch[..n].fill(0.0)]`.
    let fill_stmt = match fl.body.stmts.as_slice() {
        [Stmt::Expr(e, _)] => e,
        [Stmt::Local(_), Stmt::Expr(e, _)] => e,
        _ => return false,
    };
    let Expr::MethodCall(mc_fill) = fill_stmt else {
        return false;
    };
    if mc_fill.method != "fill" || mc_fill.args.len() != 1 {
        return false;
    }
    let is_zero_lit = matches!(
        &mc_fill.args[0],
        Expr::Lit(ExprLit { lit: Lit::Float(lf), .. }) if lf.base10_parse::<f64>().ok() == Some(0.0)
    );
    if !is_zero_lit {
        return false;
    }
    match &*mc_fill.receiver {
        Expr::Index(ExprIndex { expr: base, .. }) => {
            expr_ident_name(base).as_deref() == Some(ch_name.as_str())
        }
        other => expr_ident_name(other).as_deref() == Some(ch_name.as_str()),
    }
}

/// Verify that `if cond { let (first, rest) = output.split_at_mut(1); (&mut first[0][..frames], Some(&mut rest[0][..frames])) } else { (&mut output[0][..frames], None) }`
/// has the exact expected tuple bindings and return structure before lowering.
fn is_verified_split_at_mut_stereo_if(ei: &ExprIf, split_loc: &Local, port_name: &str) -> bool {
    let Pat::Tuple(PatTuple {
        elems: sp_elems, ..
    }) = &split_loc.pat
    else {
        return false;
    };
    if sp_elems.len() != 2 {
        return false;
    }
    let (Pat::Ident(first_id), Pat::Ident(rest_id)) = (&sp_elems[0], &sp_elems[1]) else {
        return false;
    };
    let first_name = first_id.ident.to_string();
    let rest_name = rest_id.ident.to_string();

    let is_mut_ch0_slice = |e: &Expr, expected_base: &str| -> bool {
        let Expr::Reference(ExprReference {
            mutability: Some(_),
            expr: inner,
            ..
        }) = e
        else {
            return false;
        };
        let idx_expr = match &**inner {
            Expr::Index(ExprIndex {
                expr: sub, index, ..
            }) if is_full_frames_slice(index) => &**sub,
            other => other,
        };
        matches!(
            idx_expr,
            Expr::Index(ExprIndex { expr: base, index, .. })
                if expr_ident_name(base).as_deref() == Some(expected_base)
                    && matches!(index.as_ref(), Expr::Lit(ExprLit { lit: Lit::Int(li), .. }) if li.base10_parse::<usize>().ok() == Some(0))
        )
    };

    let Stmt::Expr(Expr::Tuple(then_tup), None) = &ei.then_branch.stmts[1] else {
        return false;
    };
    if then_tup.elems.len() != 2 || !is_mut_ch0_slice(&then_tup.elems[0], &first_name) {
        return false;
    }
    let Expr::Call(ExprCall { func, args, .. }) = &then_tup.elems[1] else {
        return false;
    };
    if expr_ident_name(func).as_deref() != Some("Some")
        || args.len() != 1
        || !is_mut_ch0_slice(&args[0], &rest_name)
    {
        return false;
    }
    let Some((_, else_e)) = &ei.else_branch else {
        return false;
    };
    let Expr::Block(eb) = &**else_e else {
        return false;
    };
    if eb.block.stmts.len() != 1 {
        return false;
    }
    let Stmt::Expr(Expr::Tuple(else_tup), None) = &eb.block.stmts[0] else {
        return false;
    };
    else_tup.elems.len() == 2
        && is_mut_ch0_slice(&else_tup.elems[0], port_name)
        && expr_ident_name(&else_tup.elems[1]).as_deref() == Some("None")
}

pub(super) fn match_pat_condition(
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
                && pp.path.segments.len() == 2
                && ctx.enum_variants.contains_key(&(
                    pp.path.segments[0].ident.to_string(),
                    pp.path.segments[1].ident.to_string(),
                )) =>
        {
            let disc = ctx.enum_variants[&(
                pp.path.segments[0].ident.to_string(),
                pp.path.segments[1].ident.to_string(),
            )];
            Ok(Some(format!("{scr} == {disc}u8")))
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

type EventPatBindings = Vec<(String, ElemType, String)>;

/// Extract an `EventKind::Variant { ... }` or unit `EventKind::AllNotesOff` / `EventKind::Panic`
/// pattern into `(kind_tag, [(binding_name, ElemType, blood_extract_expr)])` matching
/// `manifold_node::node_abi::encode_event` / `decode_event`.
pub(super) fn extract_event_kind_pat(
    pat: &Pat,
    ev_var: &str,
    ctx: &EmitCtx,
) -> Result<Option<(u32, EventPatBindings)>, LowerError> {
    let variant_field = |variant: &str, field: &str| -> Option<(ElemType, String)> {
        match (variant, field) {
            ("NoteOn", "channel") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("NoteOn", "note") => Some((ElemType::U8, format!("{ev_var}.b.to_u8()"))),
            ("NoteOn", "velocity") => Some((ElemType::U8, format!("{ev_var}.c.to_u8()"))),
            ("NoteOff", "channel") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("NoteOff", "note") => Some((ElemType::U8, format!("{ev_var}.b.to_u8()"))),
            ("PitchBend", "channel") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("PitchBend", "value") => Some((ElemType::U16, format!("{ev_var}.b.to_u16()"))),
            ("ControlChange", "channel") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("ControlChange", "controller") => Some((ElemType::U8, format!("{ev_var}.b.to_u8()"))),
            ("ControlChange", "value") => Some((ElemType::U8, format!("{ev_var}.c.to_u8()"))),
            ("Control", "index") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("Control", "value") => Some((ElemType::F32, format!("{ev_var}.value"))),
            ("ChannelPressure", "channel") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("ChannelPressure", "pressure") => Some((ElemType::U8, format!("{ev_var}.b.to_u8()"))),
            ("PolyPressure", "channel") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("PolyPressure", "note") => Some((ElemType::U8, format!("{ev_var}.b.to_u8()"))),
            ("PolyPressure", "pressure") => Some((ElemType::U8, format!("{ev_var}.c.to_u8()"))),
            ("NoteExpression", "channel") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("NoteExpression", "note") => Some((ElemType::U8, format!("{ev_var}.b.to_u8()"))),
            ("NoteExpression", "expression_id") => Some((ElemType::U32, format!("{ev_var}.c"))),
            ("NoteExpression", "value") => {
                Some((ElemType::F64, format!("{ev_var}.value.to_f64()")))
            }
            ("NoteOnId", "channel") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("NoteOnId", "note") => Some((ElemType::U8, format!("{ev_var}.b.to_u8()"))),
            ("NoteOnId", "note_id") => Some((ElemType::I32, format!("{ev_var}.c.to_i32()"))),
            ("NoteOnId", "velocity") => Some((ElemType::F32, format!("{ev_var}.value"))),
            ("NoteOffId", "channel") => Some((ElemType::U8, format!("{ev_var}.a.to_u8()"))),
            ("NoteOffId", "note") => Some((ElemType::U8, format!("{ev_var}.b.to_u8()"))),
            ("NoteOffId", "note_id") => Some((ElemType::I32, format!("{ev_var}.c.to_i32()"))),
            _ => None,
        }
    };
    let variant_tag = |variant: &str| -> Option<u32> {
        match variant {
            "NoteOn" => Some(0),
            "NoteOff" => Some(1),
            "AllNotesOff" => Some(2),
            "PitchBend" => Some(3),
            "ControlChange" => Some(4),
            "Control" => Some(5),
            "ChannelPressure" => Some(6),
            "PolyPressure" => Some(7),
            "NoteExpression" => Some(8),
            "NoteOnId" => Some(9),
            "NoteOffId" => Some(10),
            "Panic" => Some(11),
            _ => None,
        }
    };

    match pat {
        Pat::Struct(ps) => {
            let segs: Vec<String> = ps
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if segs.len() < 2 || segs[segs.len() - 2] != "EventKind" {
                return Ok(None);
            }
            let vname = &segs[segs.len() - 1];
            let Some(tag) = variant_tag(vname) else {
                return Err(LowerError::UnsupportedConstruct(format!(
                    "unknown EventKind variant `{vname}`"
                )));
            };
            let mut bindings = Vec::new();
            for fp in &ps.fields {
                let Member::Named(fname_id) = &fp.member else {
                    return Err(LowerError::UnsupportedConstruct(
                        "unnamed field in EventKind pattern".into(),
                    ));
                };
                let fname = fname_id.to_string();
                let Some((bty, bexpr)) = variant_field(vname, &fname) else {
                    return Err(LowerError::UnsupportedConstruct(format!(
                        "unknown field `{fname}` on `EventKind::{vname}`"
                    )));
                };
                match &*fp.pat {
                    Pat::Wild(_) => {}
                    Pat::Ident(pi) if pi.subpat.is_none() => {
                        let bname = pi.ident.to_string();
                        reject_reserved_ident(&bname, ctx, "EventKind field binding")?;
                        bindings.push((bname, bty, bexpr));
                    }
                    _ => {
                        return Err(LowerError::UnsupportedConstruct(format!(
                            "nested/literal pattern on `EventKind::{vname}::{fname}` is unsupported"
                        )));
                    }
                }
            }
            Ok(Some((tag, bindings)))
        }
        Pat::Path(pp) => {
            let segs: Vec<String> = pp
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect();
            if segs.len() < 2 || segs[segs.len() - 2] != "EventKind" {
                return Ok(None);
            }
            let vname = &segs[segs.len() - 1];
            match vname.as_str() {
                "AllNotesOff" => Ok(Some((2, Vec::new()))),
                "Panic" => Ok(Some((11, Vec::new()))),
                _ => Err(LowerError::UnsupportedConstruct(format!(
                    "unit EventKind pattern `{vname}` unsupported"
                ))),
            }
        }
        _ => Ok(None),
    }
}

/// Returns true if `expr` is a field/index projection rooted at a `TemporalFrameBuf` indexing
/// (e.g. `self.frames[i].partials.count` or `self.frames[i].rms`), used to fail closed on
/// unsupported nested/compound lvalue writes.
fn expr_base_is_temporal_frame_buf(expr: &Expr, ctx: &EmitCtx) -> bool {
    let mut cur = expr;
    loop {
        match cur {
            Expr::Field(ef) => cur = &ef.base,
            Expr::Index(ei) => {
                if infer_expr_type(&ei.expr, ctx)
                    == Some(ValueType::Elem(ElemType::TemporalFrameBuf))
                {
                    return true;
                }
                cur = &ei.expr;
            }
            Expr::Paren(ep) => cur = &ep.expr,
            _ => return false,
        }
    }
}

/// Strictly inside an off-thread `RtMem`-enabled resource loader (`ctx.in_rtmem_method`),
/// lowers the canonical stereo PCM deinterleave idiom:
/// ```ignore
/// self.pcm_l.clear();
/// self.pcm_r.clear();
/// self.pcm_l.reserve(frames);
/// self.pcm_r.reserve(frames);
/// for chunk in data.as_chunks::<2>().0 {
///     self.pcm_l.push(if chunk[0].is_finite() { chunk[0] } else { 0.0 });
///     self.pcm_r.push(if chunk[1].is_finite() { chunk[1] } else { 0.0 });
/// }
/// ```
/// into an atomic, OOM-safe `f32_buf_deinterleave_stereo(...)` call that leaves existing buffers
/// untouched on allocation failure and frees the previous buffers on success.
fn try_lower_rtmem_stereo_deinterleave(
    stmts: &[Stmt],
    ctx: &mut EmitCtx,
    indent: usize,
) -> Result<Option<String>, LowerError> {
    if stmts.len() != 5 {
        return Ok(None);
    }
    let self_f32buf_field = |e: &Expr| -> Option<String> {
        let Expr::Field(ef) = e else { return None };
        let Member::Named(fid) = &ef.member else {
            return None;
        };
        if expr_ident_name(&ef.base).as_deref() != Some("self") {
            return None;
        }
        let fname = fid.to_string();
        (ctx.field_types.get(&fname) == Some(&ValueType::Elem(ElemType::F32Buf))).then_some(fname)
    };
    let match_clear = |st: &Stmt| -> Option<String> {
        let Stmt::Expr(Expr::MethodCall(mc), _) = st else {
            return None;
        };
        if mc.method == "clear" && mc.args.is_empty() {
            self_f32buf_field(&mc.receiver)
        } else {
            None
        }
    };
    let match_reserve = |st: &Stmt| -> Option<(String, Expr)> {
        let Stmt::Expr(Expr::MethodCall(mc), _) = st else {
            return None;
        };
        if mc.method == "reserve" && mc.args.len() == 1 {
            Some((self_f32buf_field(&mc.receiver)?, mc.args[0].clone()))
        } else {
            None
        }
    };
    let (Some(cl_l), Some(cl_r)) = (match_clear(&stmts[0]), match_clear(&stmts[1])) else {
        return Ok(None);
    };
    if cl_l == cl_r {
        return Ok(None);
    }
    let (Some((res_l, frames_e0)), Some((res_r, frames_e1))) =
        (match_reserve(&stmts[2]), match_reserve(&stmts[3]))
    else {
        return Ok(None);
    };
    if res_l != cl_l || res_r != cl_r {
        return Ok(None);
    }
    let Some(frames_id0) = expr_ident_name(&frames_e0) else {
        return Ok(None);
    };
    if expr_ident_name(&frames_e1).as_deref() != Some(frames_id0.as_str()) {
        return Ok(None);
    }
    let Stmt::Expr(Expr::ForLoop(fl), _) = &stmts[4] else {
        return Ok(None);
    };
    let Pat::Ident(chunk_pat) = &*fl.pat else {
        return Ok(None);
    };
    let chunk_name = chunk_pat.ident.to_string();
    let Expr::Field(ef_chunks) = &*fl.expr else {
        return Ok(None);
    };
    let Member::Unnamed(u0) = &ef_chunks.member else {
        return Ok(None);
    };
    if u0.index != 0 {
        return Ok(None);
    }
    let Expr::MethodCall(mc_chunks) = &*ef_chunks.base else {
        return Ok(None);
    };
    if mc_chunks.method != "as_chunks"
        || !mc_chunks.args.is_empty()
        || extract_method_turbofish_usize(mc_chunks, &ctx.int_consts) != Some(2)
    {
        return Ok(None);
    }
    let Some(data_name) = expr_ident_name(&mc_chunks.receiver) else {
        return Ok(None);
    };
    let Some(len_var) = ctx.slice_f32_params.get(&data_name).cloned() else {
        return Ok(None);
    };
    if fl.body.stmts.len() != 2 {
        return Ok(None);
    }
    let is_chunk_elem = |e: &Expr, want_idx: usize| -> bool {
        let Expr::Index(ei) = e else { return false };
        expr_ident_name(&ei.expr).as_deref() == Some(chunk_name.as_str())
            && matches!(&*ei.index, Expr::Lit(ExprLit { lit: Lit::Int(li), .. }) if li.base10_parse::<usize>().ok() == Some(want_idx))
    };
    let is_zero_f32 = |e: &Expr| -> bool {
        matches!(e, Expr::Lit(ExprLit { lit: Lit::Float(lf), .. }) if lf.base10_parse::<f64>().ok() == Some(0.0))
    };
    let match_push_finite = |st: &Stmt, want_field: &str, want_idx: usize| -> bool {
        let Stmt::Expr(Expr::MethodCall(mc), _) = st else {
            return false;
        };
        if mc.method != "push"
            || mc.args.len() != 1
            || self_f32buf_field(&mc.receiver).as_deref() != Some(want_field)
        {
            return false;
        }
        let Expr::If(ei) = &mc.args[0] else {
            return false;
        };
        let Expr::MethodCall(mc_fin) = &*ei.cond else {
            return false;
        };
        if mc_fin.method != "is_finite"
            || !mc_fin.args.is_empty()
            || !is_chunk_elem(&mc_fin.receiver, want_idx)
        {
            return false;
        }
        let then_ok = ei.then_branch.stmts.len() == 1
            && matches!(&ei.then_branch.stmts[0], Stmt::Expr(te, None) if is_chunk_elem(te, want_idx));
        let else_ok = ei.else_branch.as_ref().is_some_and(|(_, eb)| match &**eb {
            Expr::Block(b) => {
                b.block.stmts.len() == 1
                    && matches!(&b.block.stmts[0], Stmt::Expr(ee, None) if is_zero_f32(ee))
            }
            other => is_zero_f32(other),
        });
        then_ok && else_ok
    };
    if !match_push_finite(&fl.body.stmts[0], &cl_l, 0)
        || !match_push_finite(&fl.body.stmts[1], &cl_r, 1)
    {
        return Ok(None);
    }
    let frames_s = lower_expr(&frames_e0, ctx, Some(ValueType::Elem(ElemType::U64)))?;
    let lid = ctx.alloc_loop_id();
    let pad = "    ".repeat(indent);
    Ok(Some(format!(
        "{pad}let __dfr_{lid}: u64 = {frames_s}\n\
         {pad}if __dfr_{lid} > ({len_var} / 2u64) || !f32_buf_deinterleave_stereo({data_name}, __dfr_{lid}, mut __self.{cl_l}, mut __self.{cl_r}) {{\n\
         {pad}    return false\n\
         {pad}}}\n"
    )))
}
