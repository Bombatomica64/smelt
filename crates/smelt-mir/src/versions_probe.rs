//! Measurement for #992, not for merging: one version of each function for every
//! direct call, `SMELT_VERSIONS` calls deep, with the constant arguments of that call.
#![allow(warnings, clippy::all, clippy::pedantic, clippy::nursery, clippy::restriction)]

use std::collections::{HashMap, HashSet};

use crate::{
    Callee, ClosureId, Constant, FuncId, HirOrigin, LocalId, Mir, Operand, Place, Rvalue,
    Statement, Terminator,
};
use smelt_hir::{BinOp, UnaryOp, UnknownKind};

const MOST: usize = 6000;

pub(crate) fn split(mir: &mut Mir) {
    let Some(depth) = std::env::var("SMELT_VERSIONS").ok().and_then(|it| it.parse::<usize>().ok()) else { return };
    let fold = std::env::var("SMELT_VERSIONS_FOLD").as_deref() != Ok("0");
    let first = mir.functions.len();
    // of each version: the function it is one of, and the calls it stands for
    let mut chain: HashMap<usize, Vec<(FuncId, FuncId)>> = HashMap::new();
    let plain: HashSet<_> = mir.classes.iter()
        .filter(|c| c.base.is_none() && c.implements.is_empty() && !mir.classes.iter().any(|o| o.base == Some(c.name)))
        .flat_map(|c| c.methods.iter().chain(&c.static_methods).copied().collect::<Vec<_>>()).collect();
    let mut todo: Vec<Owner> = (0..first).map(Owner::Function).chain((0..mir.closures.len()).map(Owner::Closure)).collect();
    for _ in 0..depth {
        let mut next = Vec::new();
        for owner in std::mem::take(&mut todo) {
            let above = match owner { Owner::Function(f) => chain.get(&f).cloned().unwrap_or_default(), Owner::Closure(c) => closure_chain(mir, c, &chain) };
            let count = blocks(mir, owner).len();
            for at in 0..count {
                let Some(Terminator::Call { callee: Callee::Static(id, _), .. }) = &blocks(mir, owner)[at].terminator else { continue };
                let id = *id;
                if id.index() >= first { continue }
                let new = if let Some((_, own)) = above.iter().find(|(old, _)| *old == id) { *own } else {
                    let f = &mir.functions[id.index()];
                    let fits = match f.origin { HirOrigin::Body(_) => true, HirOrigin::ClassMethod { .. } | HirOrigin::ClassStaticMethod { .. } => plain.contains(&id), HirOrigin::ClassConstructor { .. } => false };
                    if !fits || f.is_module_body || f.is_test || f.is_generator || mir.functions.len() > MOST { continue }
                    let new = version(mir, id);
                    let mut own = above.clone(); own.push((id, new));
                    chain.insert(new.index(), own);
                    next.push(Owner::Function(new.index()));
                    for c in closures_of(mir, Owner::Function(new.index())) { next.push(Owner::Closure(c)); }
                    new
                };
                if let Some(Terminator::Call { callee: Callee::Static(it, _), .. }) = &mut blocks_mut(mir, owner)[at].terminator { *it = new; }
            }
        }
        todo = next;
    }
    let folded = if fold { constants(mir, first) } else { 0 };
    crate::reachability::remove_unreachable_blocks(mir);
    mir.clear_index();
    if std::env::var_os("SMELT_VERSIONS_NAMES").is_some() { for (v, own) in &chain { if let Some((o, _)) = own.last() { eprintln!("VERSION {v} {}", o.index()); } } }
    eprintln!("VERSIONS functions {first} versions {} branches folded {folded}", mir.functions.len() - first);
}

#[derive(Clone, Copy)]
enum Owner { Function(usize), Closure(usize) }

fn blocks(mir: &Mir, o: Owner) -> &Vec<crate::BasicBlock> { match o { Owner::Function(f) => &mir.functions[f].blocks, Owner::Closure(c) => &mir.closures[c].blocks } }
fn blocks_mut(mir: &mut Mir, o: Owner) -> &mut Vec<crate::BasicBlock> { match o { Owner::Function(f) => &mut mir.functions[f].blocks, Owner::Closure(c) => &mut mir.closures[c].blocks } }

fn values_mut(block: &mut crate::BasicBlock, visit: &mut impl FnMut(&mut Rvalue)) {
    for s in &mut block.statements { if let Some(v) = s.value_mut() { visit(v) } }
    if let Some(Terminator::Call { callee: Callee::Op(v, _), .. }) = &mut block.terminator { visit(v) }
}
fn values(block: &crate::BasicBlock) -> Vec<&Rvalue> {
    let mut all: Vec<&Rvalue> = block.statements.iter().filter_map(|s| s.value()).collect();
    if let Some(Terminator::Call { callee: Callee::Op(v, _), .. }) = &block.terminator { all.push(v) }
    all
}

fn closures_of(mir: &Mir, o: Owner) -> Vec<usize> {
    let mut found = Vec::new();
    for b in blocks(mir, o) { for v in values(b) { if let Rvalue::Closure { id, .. } = v {
        { found.push(id.index()); found.extend(closures_of(mir, Owner::Closure(id.index()))); }
    } } }
    found
}

fn closure_chain(mir: &Mir, c: usize, chain: &HashMap<usize, Vec<(FuncId, FuncId)>>) -> Vec<(FuncId, FuncId)> {
    for (f, own) in chain { if closures_of(mir, Owner::Function(*f)).contains(&c) { return own.clone() } }
    Vec::new()
}

fn renew(mir: &mut Mir, o: Owner) {
    let count = blocks(mir, o).len();
    for at in 0..count {
        let mut block = blocks(mir, o)[at].clone();
        values_mut(&mut block, &mut |v| if let Rvalue::Closure { id, .. } = v {
            let old = &mir.closures[id.index()];
            if true {
                let mut copy = old.clone();
                let new = mir.closures.len();
                copy.id = ClosureId(new as u32);
                mir.closures.push(copy);
                *id = ClosureId(new as u32);
                renew(mir, Owner::Closure(new));
            }
        });
        blocks_mut(mir, o)[at] = block;
    }
}

fn version(mir: &mut Mir, id: FuncId) -> FuncId {
    let mut copy = mir.functions[id.index()].clone();
    let n = mir.functions.len();
    let text = |mir: &Mir, s| mir.symbols.get(s).unwrap_or("f").to_owned();
    let base = text(mir, copy.name);
    let name = mir.symbols.intern(&format!("{base}Vv{n}"));
    copy.name = name;
    let mut class_of = None;
    match &mut copy.origin {
        HirOrigin::ClassMethod { class, method, .. } => { *method = name; class_of = Some((*class, false)); }
        HirOrigin::ClassStaticMethod { class, method, .. } => { *method = name; class_of = Some((*class, true)); }
        _ => {}
    }
    let new = mir.push_function(copy);
    if let Some((class, is_static)) = class_of && let Some(c) = mir.classes.iter_mut().find(|c| c.name == class) {
        if is_static { c.static_methods.push(new) } else { c.methods.push(new) }
    }
    mir.private_functions.insert(new);
    if let Some(a) = mir.literal_answers.get(&id).cloned() { mir.literal_answers.insert(new, a); }
    renew(mir, Owner::Function(new.index()));
    new
}

#[derive(Clone, PartialEq, Debug)]
enum Known { Open, Is(Constant), Any }
fn join(a: &Known, b: &Known) -> Known { match (a, b) { (Known::Open, x) | (x, Known::Open) => x.clone(), (x, y) if x == y => x.clone(), _ => Known::Any } }

/// What the locals of a body are known to hold: parameters by `params`, temporaries
/// and variables assigned once by their value.
fn env(mir: &Mir, o: Owner, params: Option<&Vec<Known>>) -> HashMap<LocalId, Known> {
    let mut writes: HashMap<LocalId, usize> = HashMap::new();
    let mut once: HashMap<LocalId, &Rvalue> = HashMap::new();
    let mut held: HashSet<LocalId> = HashSet::new();
    for b in blocks(mir, o) {
        for s in &b.statements {
            if let Some(d) = s.defs() { *writes.entry(d).or_default() += 1; if let Statement::Assign { value, .. } = s { once.insert(d, value); } }
            if let Statement::AssignPlace { place, .. } = s && let Place::Local(l) = place { *writes.entry(*l).or_default() += 2; }
        }
        for v in values(b) { if let Rvalue::Closure { captures, .. } = v { held.extend(captures.iter().filter_map(|c| c.local())); } }
        if let Some(t) = &b.terminator { for e in t.edges() { if let Some(d) = e.defines { *writes.entry(d).or_default() += 2; } } }
    }
    let mut found = HashMap::new();
    if let (Owner::Function(f), Some(params)) = (o, params) {
        for (l, k) in mir.functions[f].params.iter().zip(params) {
            if !writes.contains_key(l) && !held.contains(l) { found.insert(*l, k.clone()); }
        }
    }
    for _ in 0..12 {
        let mut changed = false;
        for (l, v) in &once {
            if writes.get(l) == Some(&1) && !held.contains(l) && !found.contains_key(l) {
                if let k @ Known::Is(_) = value_of(v, &found) { found.insert(*l, k); changed = true; }
            }
        }
        if !changed { break }
    }
    found
}

fn operand(op: &Operand, env: &HashMap<LocalId, Known>) -> Known {
    match op { Operand::Const(c) => Known::Is(c.clone()), Operand::Copy(Place::Local(l)) | Operand::Move(Place::Local(l)) => env.get(l).cloned().unwrap_or(Known::Any), _ => Known::Any }
}
fn truth(k: &Known) -> Option<bool> {
    match k { Known::Is(Constant::Bool(b)) => Some(*b), Known::Is(Constant::Undefined | Constant::None) => Some(false), Known::Is(Constant::Int(n)) => Some(*n != 0),
        Known::Is(Constant::Float(n)) => Some(*n != 0.0 && !n.is_nan()), Known::Is(Constant::String(s) | Constant::Variant(_, s)) => Some(!s.is_empty()), _ => None }
}
fn value_of(v: &Rvalue, env: &HashMap<LocalId, Known>) -> Known {
    let yes = |b: Option<bool>| b.map_or(Known::Any, |b| Known::Is(Constant::Bool(b)));
    match v {
        Rvalue::Use(op) => operand(op, env),
        Rvalue::Unary { op: UnaryOp::Not, operand: o } => yes(truth(&operand(o, env)).map(|b| !b)),
        Rvalue::PrimitiveCast { op: smelt_hir::PrimitiveCastOp::ToBool, operand: o } => yes(truth(&operand(o, env))),
        Rvalue::Binary { op, lhs, rhs } => {
            let (Known::Is(a), Known::Is(b)) = (operand(lhs, env), operand(rhs, env)) else { return Known::Any };
            let nullish = |c: &Constant| matches!(c, Constant::Undefined | Constant::None);
            let text = |c: &Constant| match c { Constant::String(s) | Constant::Variant(_, s) => Some(s.clone()), _ => None };
            let number = |c: &Constant| match c { Constant::Int(n) => Some(*n as f64), Constant::Float(n) => Some(*n), _ => None };
            let strict = matches!(op, BinOp::StrictEq | BinOp::JsStrictEq | BinOp::StrictNotEq | BinOp::JsStrictNotEq);
            let same = if nullish(&a) && nullish(&b) { !strict || a == b } else if nullish(&a) || nullish(&b) { false }
                else if let (Some(x), Some(y)) = (text(&a), text(&b)) { x == y } else if let (Some(x), Some(y)) = (number(&a), number(&b)) { x == y }
                else if let (Constant::Bool(x), Constant::Bool(y)) = (&a, &b) { x == y } else { return Known::Any };
            if matches!(op, BinOp::Eq | BinOp::StrictEq | BinOp::JsStrictEq) { yes(Some(same)) }
            else if matches!(op, BinOp::NotEq | BinOp::StrictNotEq | BinOp::JsStrictNotEq) { yes(Some(!same)) }
            else if let (Some(x), Some(y)) = (number(&a), number(&b)) { match op { BinOp::Lt => yes(Some(x < y)), BinOp::Gt => yes(Some(x > y)), _ => Known::Any } }
            else { Known::Any }
        }
        Rvalue::OptionalCoalesce { optional, fallback } | Rvalue::OptionalDefault { optional, fallback, .. } => match operand(optional, env) {
            Known::Is(Constant::Undefined) => operand(fallback, env),
            Known::Is(Constant::None) if matches!(v, Rvalue::OptionalCoalesce { .. }) => operand(fallback, env),
            k @ Known::Is(_) => k, _ => Known::Any },
        Rvalue::UnknownIs { value, kind } => match (operand(value, env), kind) {
            (Known::Is(Constant::Undefined), UnknownKind::Undefined) | (Known::Is(Constant::None), UnknownKind::Null) => yes(Some(true)),
            (Known::Is(_), UnknownKind::Undefined | UnknownKind::Null) => yes(Some(false)), _ => Known::Any },
        _ => Known::Any,
    }
}

fn constants(mir: &mut Mir, first: usize) -> usize {
    let total = mir.functions.len();
    let owners: Vec<Owner> = (0..total).map(Owner::Function).chain((0..mir.closures.len()).map(Owner::Closure)).collect();
    let mut params: Vec<Vec<Known>> = mir.functions.iter().map(|f| vec![if f.id.index() >= first { Known::Open } else { Known::Any }; f.params.len()]).collect();
    // A version may also be reached through a value: none is, versions are only called.
    for _ in 0..10 {
        let mut now: Vec<Vec<Known>> = params.iter().enumerate().map(|(i, p)| if i >= first { vec![Known::Open; p.len()] } else { p.clone() }).collect();
        for o in &owners {
            let e = env(mir, *o, match o { Owner::Function(f) => params.get(*f), _ => None });
            for b in blocks(mir, *o) {
                if let Some(Terminator::Call { callee: Callee::Static(id, _), args, .. }) = &b.terminator && id.index() >= first {
                    let own = &mut now[id.index()];
                    // a method's receiver comes first in both
                    if own.len() >= args.len() { for (i, k) in own.iter_mut().enumerate() { let v = args.get(i).map_or(Known::Is(Constant::Undefined), |a| operand(a, &e)); *k = join(k, &v); } } else { own.fill(Known::Any) }
                }
            }
        }
        if now == params { break }
        params = now;
    }
    let mut folded = 0;
    for o in &owners {
        let e = env(mir, *o, match o { Owner::Function(f) => params.get(*f), _ => None });
        if e.is_empty() { continue }
        for b in blocks_mut(mir, *o) {
            if let Some(Terminator::Switch { cond, then_block, else_block }) = &b.terminator && let Some(yes) = truth(&operand(cond, &e)) {
                if !matches!(cond, Operand::Const(_)) { folded += 1; }
                b.terminator = Some(Terminator::Goto(if yes { *then_block } else { *else_block }));
            }
        }
    }
    folded
}
