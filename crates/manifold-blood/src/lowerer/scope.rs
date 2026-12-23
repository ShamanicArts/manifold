use std::collections::{HashMap, HashSet};

use syn::{
    Block, Expr, ExprBlock, ExprCall, ExprClosure, ExprIf, ExprIndex, ExprLit, ExprPath, ExprRange,
    Lit, Pat, RangeLimits, Stmt,
};

use super::*;

#[derive(Clone)]
pub(super) struct LocalClosure {
    pub(super) params: Vec<(String, Option<ValueType>, bool)>,
    pub(super) body: Expr,
    pub(super) captured_vars: HashMap<String, ValueType>,
    pub(super) captured_in_bufs: HashMap<String, String>,
    pub(super) captured_out_bufs: HashMap<String, String>,
    pub(super) captured_shadowed_planar_args: HashSet<String>,
    pub(super) captured_key_planar_active: bool,
    pub(super) captured_epochs: HashMap<String, u64>,
}

#[derive(Clone, Debug)]
pub(super) struct PlanarSubblockPair {
    pub(super) is_out: bool,
    pub(super) ptr_l: String,
    pub(super) ptr_r: String,
    pub(super) len_var: String,
}

pub(super) struct EmitCtx {
    pub(super) struct_name: String,
    pub(super) field_types: HashMap<String, ValueType>,
    pub(super) helpers: Vec<HelperStructInfo>,
    pub(super) helper_map: HashMap<String, usize>,
    pub(super) active_helper_struct: Option<usize>,
    pub(super) const_types: HashMap<String, ValueType>,
    pub(super) int_consts: HashMap<String, usize>,
    pub(super) method_mut_self: HashMap<String, bool>,
    pub(super) method_mut_params: HashMap<String, Vec<bool>>,
    pub(super) method_param_types: HashMap<String, Vec<Option<ValueType>>>,
    pub(super) method_return_types: HashMap<String, ValueType>,
    pub(super) known_methods: HashSet<String>,
    pub(super) planar_helpers: HashMap<String, PlanarHelperSig>,
    pub(super) free_fn_names: HashSet<String>,
    pub(super) free_fn_mut_params: HashMap<String, Vec<bool>>,
    pub(super) free_fn_param_types: HashMap<String, Vec<Option<ValueType>>>,
    pub(super) free_fn_return_types: HashMap<String, ValueType>,
    pub(super) var_types: HashMap<String, ValueType>,
    pub(super) local_closures: HashMap<String, LocalClosure>,
    pub(super) input_buf_bindings: HashMap<String, String>,
    pub(super) output_buf_bindings: HashMap<String, String>,
    pub(super) subslice_input_bindings: HashMap<String, (String, String, String)>,
    pub(super) subslice_output_bindings: HashMap<String, (String, String, String)>,
    pub(super) planar_subblock_pairs: HashMap<String, PlanarSubblockPair>,
    /// Mutable prefix slice alias of an `Array2D` row (e.g. `let row = &mut diffused[side][..frames];`):
    /// maps alias name -> `(array_row_blood_expr, len_blood_expr)`.
    pub(super) mut_row_slice_aliases: HashMap<String, (String, String)>,
    pub(super) deref_out_bindings: HashMap<String, (String, String)>,
    pub(super) mut_ref_aliases: HashMap<String, (ValueType, String)>,
    /// Immutable `&[f32]` slice parameters (e.g. `packed: &[f32]` in `receive_resource` methods):
    /// maps param name -> Blood length variable name (`__len_<param>`).
    pub(super) slice_f32_params: HashMap<String, String>,
    pub(super) active_opt_input_port: Option<(String, PortSlot)>,
    pub(super) active_opt_output_ports: HashMap<String, PortSlot>,
    pub(super) opt_single_output_buf: HashMap<String, String>,
    pub(super) zero_band_closures: HashSet<String>,
    pub(super) chunk4_bufs: HashMap<String, (bool, String)>,
    pub(super) rem4_bufs: HashMap<String, (bool, String)>,
    pub(super) chunk4_cursor: HashMap<String, (bool, String, String)>,
    pub(super) local_self_vars: HashSet<String>,
    pub(super) shadowed_planar_args: HashSet<String>,
    pub(super) key_planar_active: bool,
    pub(super) binding_epochs: HashMap<String, u64>,
    pub(super) next_binding_epoch: u64,
    pub(super) next_loop_id: usize,
    pub(super) in_closure_expansion: bool,
    pub(super) current_fn_is_process_planar: bool,
    pub(super) port_plan: PortPlan,
    pub(super) uses_ring: bool,
    pub(super) pi_is_f64: bool,
    pub(super) tau_is_f64: bool,
    pub(super) sqrt_2_is_f32: bool,
    pub(super) loop_writeback: Option<(String, String)>,
}

pub(super) fn reject_reserved_ident(
    name: &str,
    ctx: &EmitCtx,
    kind: &str,
) -> Result<(), LowerError> {
    if name.starts_with("__") {
        return Err(LowerError::UnsupportedConstruct(format!(
            "{kind} `{name}` uses reserved `__` compiler temporary prefix"
        )));
    }
    if ctx.current_fn_is_process_planar
        && (is_reserved_planar_param(name) || ctx.port_plan.is_reserved_blood_ptr(name))
    {
        return Err(LowerError::UnsupportedConstruct(format!(
            "{kind} `{name}` shadows reserved audio ABI parameter"
        )));
    }
    Ok(())
}

impl EmitCtx {
    pub(super) fn reset_fn_scope(&mut self, active_helper: Option<usize>) {
        self.active_helper_struct = active_helper;
        self.var_types.clear();
        self.local_closures.clear();
        self.input_buf_bindings.clear();
        self.output_buf_bindings.clear();
        self.subslice_input_bindings.clear();
        self.subslice_output_bindings.clear();
        self.planar_subblock_pairs.clear();
        self.mut_row_slice_aliases.clear();
        self.deref_out_bindings.clear();
        self.mut_ref_aliases.clear();
        self.slice_f32_params.clear();
        self.active_opt_input_port = None;
        self.active_opt_output_ports.clear();
        self.opt_single_output_buf.clear();
        self.zero_band_closures.clear();
        self.chunk4_bufs.clear();
        self.rem4_bufs.clear();
        self.chunk4_cursor.clear();
        self.local_self_vars.clear();
        self.shadowed_planar_args.clear();
        self.key_planar_active = false;
        self.binding_epochs.clear();
        self.in_closure_expansion = false;
        self.current_fn_is_process_planar = false;
        self.loop_writeback = None;
    }

    pub(super) fn bump_binding_epoch(&mut self, name: &str) {
        let ep = self.next_binding_epoch;
        self.next_binding_epoch += 1;
        self.binding_epochs.insert(name.to_string(), ep);
    }

    pub(super) fn alloc_loop_id(&mut self) -> usize {
        let id = self.next_loop_id;
        self.next_loop_id += 1;
        id
    }

    pub(super) fn record_local_rebind(&mut self, name: &str) {
        self.input_buf_bindings.remove(name);
        self.output_buf_bindings.remove(name);
        self.subslice_input_bindings.remove(name);
        self.subslice_output_bindings.remove(name);
        self.planar_subblock_pairs.remove(name);
        self.mut_row_slice_aliases.remove(name);
        self.deref_out_bindings.remove(name);
        self.mut_ref_aliases.remove(name);
        self.slice_f32_params.remove(name);
        self.active_opt_output_ports.remove(name);
        self.opt_single_output_buf.remove(name);
        self.zero_band_closures.remove(name);
        self.chunk4_bufs.remove(name);
        self.rem4_bufs.remove(name);
        self.chunk4_cursor.remove(name);
        self.local_self_vars.remove(name);
        if self
            .active_opt_input_port
            .as_ref()
            .is_some_and(|(n, _)| n == name)
        {
            self.active_opt_input_port = None;
        }
        self.local_closures.remove(name);
        let is_port_arg = self.port_plan.find_input_by_param(name).is_some()
            || self.port_plan.find_output_by_param(name).is_some()
            || self
                .port_plan
                .input_array_param
                .as_ref()
                .is_some_and(|(n, _, _)| n == name);
        if is_port_arg
            || matches!(
                name,
                "input" | "output" | "sidechain" | "bus_b" | "key" | "cv_out" | "fm"
            )
        {
            self.shadowed_planar_args.insert(name.to_string());
        }
        if name == "key" {
            self.key_planar_active = false;
        }
        self.bump_binding_epoch(name);
    }

    pub(super) fn snapshot_scope(&self) -> LexicalScopeSnapshot {
        LexicalScopeSnapshot {
            var_types: self.var_types.clone(),
            local_closures: self.local_closures.clone(),
            input_buf_bindings: self.input_buf_bindings.clone(),
            output_buf_bindings: self.output_buf_bindings.clone(),
            subslice_input_bindings: self.subslice_input_bindings.clone(),
            subslice_output_bindings: self.subslice_output_bindings.clone(),
            planar_subblock_pairs: self.planar_subblock_pairs.clone(),
            mut_row_slice_aliases: self.mut_row_slice_aliases.clone(),
            deref_out_bindings: self.deref_out_bindings.clone(),
            mut_ref_aliases: self.mut_ref_aliases.clone(),
            slice_f32_params: self.slice_f32_params.clone(),
            active_opt_input_port: self.active_opt_input_port.clone(),
            active_opt_output_ports: self.active_opt_output_ports.clone(),
            opt_single_output_buf: self.opt_single_output_buf.clone(),
            zero_band_closures: self.zero_band_closures.clone(),
            chunk4_bufs: self.chunk4_bufs.clone(),
            rem4_bufs: self.rem4_bufs.clone(),
            chunk4_cursor: self.chunk4_cursor.clone(),
            local_self_vars: self.local_self_vars.clone(),
            shadowed_planar_args: self.shadowed_planar_args.clone(),
            key_planar_active: self.key_planar_active,
            binding_epochs: self.binding_epochs.clone(),
        }
    }

    pub(super) fn restore_scope(&mut self, snap: LexicalScopeSnapshot) {
        self.var_types = snap.var_types;
        self.local_closures = snap.local_closures;
        self.input_buf_bindings = snap.input_buf_bindings;
        self.output_buf_bindings = snap.output_buf_bindings;
        self.subslice_input_bindings = snap.subslice_input_bindings;
        self.subslice_output_bindings = snap.subslice_output_bindings;
        self.planar_subblock_pairs = snap.planar_subblock_pairs;
        self.mut_row_slice_aliases = snap.mut_row_slice_aliases;
        self.deref_out_bindings = snap.deref_out_bindings;
        self.mut_ref_aliases = snap.mut_ref_aliases;
        self.slice_f32_params = snap.slice_f32_params;
        self.active_opt_input_port = snap.active_opt_input_port;
        self.active_opt_output_ports = snap.active_opt_output_ports;
        self.opt_single_output_buf = snap.opt_single_output_buf;
        self.zero_band_closures = snap.zero_band_closures;
        self.chunk4_bufs = snap.chunk4_bufs;
        self.rem4_bufs = snap.rem4_bufs;
        self.chunk4_cursor = snap.chunk4_cursor;
        self.local_self_vars = snap.local_self_vars;
        self.shadowed_planar_args = snap.shadowed_planar_args;
        self.key_planar_active = snap.key_planar_active;
        self.binding_epochs = snap.binding_epochs;
    }

    pub(super) fn current_self_field_types(&self) -> &HashMap<String, ValueType> {
        if let Some(hidx) = self.active_helper_struct {
            &self.helpers[hidx].field_types
        } else {
            &self.field_types
        }
    }

    pub(super) fn current_self_struct_name(&self) -> &str {
        if let Some(hidx) = self.active_helper_struct {
            &self.helpers[hidx].name
        } else {
            &self.struct_name
        }
    }
}

pub(super) struct LexicalScopeSnapshot {
    pub(super) var_types: HashMap<String, ValueType>,
    pub(super) local_closures: HashMap<String, LocalClosure>,
    pub(super) input_buf_bindings: HashMap<String, String>,
    pub(super) output_buf_bindings: HashMap<String, String>,
    pub(super) subslice_input_bindings: HashMap<String, (String, String, String)>,
    pub(super) subslice_output_bindings: HashMap<String, (String, String, String)>,
    pub(super) planar_subblock_pairs: HashMap<String, PlanarSubblockPair>,
    /// Mutable prefix slice alias of an `Array2D` row (e.g. `let row = &mut diffused[side][..frames];`):
    /// maps alias name -> `(array_row_blood_expr, len_blood_expr)`.
    pub(super) mut_row_slice_aliases: HashMap<String, (String, String)>,
    pub(super) deref_out_bindings: HashMap<String, (String, String)>,
    pub(super) mut_ref_aliases: HashMap<String, (ValueType, String)>,
    /// Immutable `&[f32]` slice parameters (e.g. `packed: &[f32]` in `receive_resource` methods):
    /// maps param name -> Blood length variable name (`__len_<param>`).
    pub(super) slice_f32_params: HashMap<String, String>,
    pub(super) active_opt_input_port: Option<(String, PortSlot)>,
    pub(super) active_opt_output_ports: HashMap<String, PortSlot>,
    pub(super) opt_single_output_buf: HashMap<String, String>,
    pub(super) zero_band_closures: HashSet<String>,
    pub(super) chunk4_bufs: HashMap<String, (bool, String)>,
    pub(super) rem4_bufs: HashMap<String, (bool, String)>,
    pub(super) chunk4_cursor: HashMap<String, (bool, String, String)>,
    pub(super) local_self_vars: HashSet<String>,
    pub(super) shadowed_planar_args: HashSet<String>,
    pub(super) key_planar_active: bool,
    pub(super) binding_epochs: HashMap<String, u64>,
}

pub(super) fn block_contains_loop_ctrl(
    block: &Block,
    check_break: bool,
    check_continue: bool,
) -> bool {
    fn walk_expr(e: &Expr, cb: bool, cc: bool) -> bool {
        match e {
            Expr::Break(_) => cb,
            Expr::Continue(_) => cc,
            // Nested loops catch their own `break`/`continue`!
            Expr::ForLoop(_) | Expr::While(_) | Expr::Loop(_) => false,
            Expr::Block(b) => walk_block(&b.block, cb, cc),
            Expr::If(ei) => {
                walk_expr(&ei.cond, cb, cc)
                    || walk_block(&ei.then_branch, cb, cc)
                    || ei
                        .else_branch
                        .as_ref()
                        .is_some_and(|(_, eb)| walk_expr(eb, cb, cc))
            }
            Expr::Match(em) => {
                walk_expr(&em.expr, cb, cc)
                    || em.arms.iter().any(|a| {
                        a.guard.as_ref().is_some_and(|(_, g)| walk_expr(g, cb, cc))
                            || walk_expr(&a.body, cb, cc)
                    })
            }
            Expr::Binary(b) => walk_expr(&b.left, cb, cc) || walk_expr(&b.right, cb, cc),
            Expr::Unary(u) => walk_expr(&u.expr, cb, cc),
            Expr::Paren(p) => walk_expr(&p.expr, cb, cc),
            Expr::Assign(a) => walk_expr(&a.left, cb, cc) || walk_expr(&a.right, cb, cc),
            Expr::Call(c) => {
                walk_expr(&c.func, cb, cc) || c.args.iter().any(|a| walk_expr(a, cb, cc))
            }
            Expr::MethodCall(mc) => {
                walk_expr(&mc.receiver, cb, cc) || mc.args.iter().any(|a| walk_expr(a, cb, cc))
            }
            Expr::Return(r) => r.expr.as_ref().is_some_and(|re| walk_expr(re, cb, cc)),
            _ => false,
        }
    }
    fn walk_block(b: &Block, cb: bool, cc: bool) -> bool {
        for stmt in &b.stmts {
            match stmt {
                Stmt::Local(l) => {
                    if let Some(init) = &l.init
                        && (walk_expr(&init.expr, cb, cc)
                            || init
                                .diverge
                                .as_ref()
                                .is_some_and(|(_, d)| walk_expr(d, cb, cc)))
                    {
                        return true;
                    }
                }
                Stmt::Expr(e, _) if walk_expr(e, cb, cc) => return true,
                _ => {}
            }
        }
        false
    }
    walk_block(block, check_break, check_continue)
}

pub(super) fn collect_free_idents_expr(
    expr: &Expr,
    bound: &HashSet<String>,
    out: &mut HashSet<String>,
) {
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

pub(super) fn collect_free_idents_block(
    block: &Block,
    bound: &HashSet<String>,
    out: &mut HashSet<String>,
) {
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

pub(super) fn collect_pat_idents(pat: &Pat, out: &mut HashSet<String>) {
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

pub(super) fn is_reserved_planar_param(name: &str) -> bool {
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

pub(super) fn map_output_buf(expr: &Expr, ctx: &EmitCtx) -> Option<String> {
    if let Some(name) = expr_ident_name(expr) {
        return ctx.output_buf_bindings.get(&name).cloned();
    }
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = expr
        && let Some(id) = expr_ident_name(base)
        && !ctx.shadowed_planar_args.contains(&id)
        && let Some(slot) = ctx
            .active_opt_output_ports
            .get(&id)
            .or_else(|| ctx.port_plan.find_output_by_param(&id))
        && let Expr::Lit(ExprLit {
            lit: Lit::Int(li), ..
        }) = &**index
        && let Ok(ch) = li.base10_parse::<usize>()
    {
        return slot.blood_ptrs.get(ch).cloned();
    }
    None
}

pub(super) fn is_full_frames_slice(index: &Expr) -> bool {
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

pub(super) fn map_full_output_buf_or_slice(expr: &Expr, ctx: &EmitCtx) -> Option<String> {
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

pub(super) fn map_input_buf(expr: &Expr, ctx: &EmitCtx) -> Option<String> {
    if let Some(id) = expr_ident_name(expr) {
        return ctx.input_buf_bindings.get(&id).cloned();
    }
    if let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = expr
        && let Some(id) = expr_ident_name(base)
        && !ctx.shadowed_planar_args.contains(&id)
        && let Expr::Lit(ExprLit {
            lit: Lit::Int(li), ..
        }) = &**index
        && let Ok(ch) = li.base10_parse::<usize>()
    {
        if id == "key" && ctx.key_planar_active {
            return match ch {
                0 => Some("key_l".to_string()),
                1 => Some("key_r".to_string()),
                _ => None,
            };
        }
        if let Some(slot) = ctx.port_plan.find_input_by_param(&id) {
            return slot.blood_ptrs.get(ch).cloned();
        }
    }
    None
}

pub(super) fn map_full_input_buf_or_slice(expr: &Expr, ctx: &EmitCtx) -> Option<String> {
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
pub(super) fn match_sidechain_select_if(expr: &Expr) -> Option<&Expr> {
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
pub(super) fn match_ring_seal_body<'a>(body: &'a Block, loop_var: &str) -> Option<&'a Expr> {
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
pub(super) fn is_frames_len_init(expr: &Expr, ctx: &EmitCtx) -> bool {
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
            if mc.method == "map_or"
                && mc.args.len() == 2
                && let Expr::MethodCall(mc_as_ref) = &*mc.receiver
                && matches!(mc_as_ref.method.to_string().as_str(), "as_ref" | "first")
                && mc_as_ref.args.is_empty()
                && let Some(pname) = expr_ident_name(&mc_as_ref.receiver)
                && !ctx.shadowed_planar_args.contains(&pname)
                && (ctx.port_plan.find_output_by_param(&pname).is_some()
                    || ctx.port_plan.find_input_by_param(&pname).is_some())
                && let Expr::Closure(ExprClosure { inputs, body, .. }) = &mc.args[1]
                && inputs.len() == 1
                && let Pat::Ident(cv_pat) = &inputs[0]
                && let Expr::MethodCall(mc_len) = &**body
                && mc_len.method == "len"
                && mc_len.args.is_empty()
                && (expr_ident_name(&mc_len.receiver).as_deref()
                    == Some(cv_pat.ident.to_string().as_str())
                    || matches!(
                        &*mc_len.receiver,
                        Expr::Index(ExprIndex { expr: b, .. })
                            if expr_ident_name(b).as_deref()
                                == Some(cv_pat.ident.to_string().as_str())
                    )) =>
        {
            true
        }
        _ => false,
    }
}

pub(super) fn expr_mentions_output(expr: &Expr, ctx: &EmitCtx) -> bool {
    match expr {
        Expr::Path(_) => map_output_buf(expr, ctx).is_some(),
        Expr::Array(a) => a.elems.iter().any(|e| expr_mentions_output(e, ctx)),
        Expr::Index(i) => expr_mentions_output(&i.expr, ctx),
        Expr::Reference(r) => expr_mentions_output(&r.expr, ctx),
        _ => false,
    }
}

pub(super) fn expr_ident_name(expr: &Expr) -> Option<String> {
    if let Expr::Path(ExprPath { path, .. }) = expr
        && path.segments.len() == 1
    {
        return Some(path.segments[0].ident.to_string());
    }
    None
}

pub(super) struct MatchesMacroArgs {
    pub(super) expr: Expr,
    pub(super) pat: Pat,
}

impl syn::parse::Parse for MatchesMacroArgs {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let expr: Expr = input.parse()?;
        let _comma: syn::Token![,] = input.parse()?;
        let pat: Pat = Pat::parse_multi(input)?;
        Ok(Self { expr, pat })
    }
}

pub(super) struct AssertEqArgs {
    pub(super) left: Expr,
    pub(super) right: Expr,
}

impl syn::parse::Parse for AssertEqArgs {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let left: Expr = input.parse()?;
        let _comma: syn::Token![,] = input.parse()?;
        let right: Expr = input.parse()?;
        let _ = input.parse::<Option<syn::Token![,]>>();
        Ok(Self { left, right })
    }
}

pub(super) fn extract_dynamic_array_prefix<'a>(
    expr: &'a Expr,
    ctx: &EmitCtx,
) -> Option<(&'a Expr, ElemType, &'a Expr)> {
    let inner = match expr {
        Expr::Reference(r) => &*r.expr,
        other => other,
    };
    let Expr::Index(ExprIndex {
        expr: base, index, ..
    }) = inner
    else {
        return None;
    };
    let ValueType::Array(elem, _) = infer_expr_type(base, ctx)? else {
        return None;
    };
    let Expr::Range(ExprRange {
        start,
        limits: RangeLimits::HalfOpen(_),
        end: Some(end),
        ..
    }) = &**index
    else {
        return None;
    };
    let start_zero = match start {
        None => true,
        Some(s) => eval_const_usize(s, &ctx.int_consts) == Some(0),
    };
    start_zero.then_some((base, elem, &**end))
}

pub(super) fn extract_fixed_array_slice_any<'a>(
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

pub(super) fn extract_fixed_array_prefix<'a>(
    expr: &'a Expr,
    expected_elem: ElemType,
    ctx: &EmitCtx,
) -> Option<(&'a Expr, usize)> {
    let (base, elem, len) = extract_fixed_array_slice_any(expr, ctx)?;
    (elem == expected_elem).then_some((base, len))
}

pub(super) fn is_sidechain_block_peak_call(expr: &Expr, bus_ident: &str) -> bool {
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
