//! Which type parameters are Rust generics, decided once for the program.
//!
//! A type parameter is a Rust generic when its function's signature and calls
//! let it be ([`crate::generic_lifting::signature_type_params`]) and no use of
//! it in the body needs more than an opaque value
//! ([`crate::type_param_uses`]). Nothing is rendered to find out.
//!
//! # How it is solved
//!
//! The first two questions read the MIR alone. The third, whether a container
//! of the parameter would be copied at an erased seam
//! ([`super::type_param_seams`]), depends on what the functions called
//! decided, and a function whose bounded parameter a caller forwards depends on
//! that caller. So the functions are decided by strongly connected groups of
//! that graph, each after everything it depends on.
//!
//! Inside a group every candidate starts as a generic. Each round judges every
//! function of the group under the same answer, then takes away every
//! parameter a use was found for. An answer only ever loses parameters, so the
//! rounds end, and the last one found nothing under the answer that is kept:
//! every definition and every call of the group agrees with it. A round reads
//! nothing it writes, so the order of the functions in the program does not
//! matter.
//!
//! There is no limit on the rounds, so none can leave a parameter erased: a
//! group with `n` candidates takes at most `n + 1` of them, and a round that
//! finds a use without taking anything away is an error of the compiler.
//!
//! A parameter taken away in an early round stays erased even if a later loss
//! would have allowed it back. An erased parameter is always right; the
//! alternative is an answer that depends on the order it was found in.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use smelt_hir::{Symbol, Type};
use smelt_mir::{
    BasicBlock, BodyOwner, Callee, FuncId, LocalDecl, LocalId, Mir, MirFunction, Terminator,
};

use super::{EmitContext, EmitError, FunctionEmitter, emit_role, type_param_seams};
use crate::claimed_params::{ClaimedResult, claimed_results};
use crate::growing_instances::growing_params;
use crate::param_scopes::{ParamOwner, declaration_in};
use crate::type_param_uses::{TypeParamUse, TypeParamUses, UseReason, closures_made, inspections};
use smelt_mir::strong_components::strong_components;

/// The answer for every function of a program.
#[derive(Clone, Default)]
pub(crate) struct GenericDecision {
    /// The type parameters each function declares as Rust generics. A function
    /// with none is absent.
    lifted: BTreeMap<FuncId, HashSet<Symbol>>,
    /// The uses that keep the others erased, of those the signature allows.
    uses: TypeParamUses,
}

impl GenericDecision {
    /// How many functions declare a Rust generic.
    pub(crate) fn function_count(&self) -> usize {
        self.lifted.len()
    }

    /// The uses that keep type parameters erased.
    pub(crate) const fn uses(&self) -> &TypeParamUses {
        &self.uses
    }

    /// The functions that declare a Rust generic, with what they declare.
    #[cfg(test)]
    pub(crate) const fn lifted(&self) -> &BTreeMap<FuncId, HashSet<Symbol>> {
        &self.lifted
    }

    /// With `SMELT_GENERIC_DECISION_TRACE` set, print one line per type
    /// parameter a use keeps erased: the function, the parameter, the first
    /// such use and where it is. Sorted by reason, the lines rank what keeps a
    /// program's generics erased.
    pub(super) fn trace_uses(&self, mir: &Mir) {
        if std::env::var_os("SMELT_GENERIC_DECISION_TRACE").is_none() {
            return;
        }
        for function in &mir.functions {
            for param in &function.type_params {
                let Some(used) = self.uses.first(function.id, param.name) else {
                    continue;
                };
                let name = |symbol| mir.symbols.get(symbol).unwrap_or("<anonymous>");
                #[expect(
                    clippy::print_stderr,
                    clippy::use_debug,
                    reason = "SMELT_GENERIC_DECISION_TRACE is an opt-in developer trace"
                )]
                {
                    eprintln!(
                        "erased type parameter: {} of {}#{}: {} ({:?})",
                        name(param.name),
                        name(function.name),
                        function.id.0,
                        used.reason.label(),
                        used.site
                    );
                }
            }
        }
    }

    /// Erase the parameters `found` names in `function`, and say whether one of
    /// them was a generic until now.
    fn erase(&mut self, function: FuncId, found: Vec<TypeParamUse>) -> bool {
        let mut has_changed = false;
        if let Some(lifted) = self.lifted.get_mut(&function) {
            let before = lifted.len();
            lifted.retain(|name| found.iter().all(|used| used.param != *name));
            has_changed = lifted.len() < before;
            if lifted.is_empty() {
                self.lifted.remove(&function);
            }
        }
        self.uses.record(function, found);
        has_changed
    }
}

/// What the MIR and the signatures say before any seam is judged.
pub(super) struct Candidates {
    /// The type parameters some signature allows as a Rust generic. A union
    /// with an arm of one is an enum generic over it, in every function that
    /// names the union: one that erases the parameter holds the enum of the
    /// erased value.
    allowed: HashSet<Symbol>,
    /// The type parameters no operation reads into, and the uses that keep the
    /// other allowed ones erased.
    decision: GenericDecision,
}

/// The candidates of one program, shared by every context that reads it.
pub(super) type GenericCandidates = Rc<OnceCell<Candidates>>;

impl EmitContext {
    /// The type parameters that the signatures allow and no operation reads
    /// into; the uses are those of the others.
    fn generic_candidates(&self, mir: &Mir) -> &Candidates {
        self.generic_candidates.get_or_init(|| {
            let mut decision = GenericDecision::default();
            let mut allowed_anywhere = HashSet::new();
            for function in &mir.functions {
                if !crate::generic_lifting::may_declare_own_generics(mir, function) {
                    continue;
                }
                let allowed = crate::generic_lifting::signature_type_params(
                    mir,
                    function,
                    &self.owned_callback_params,
                    &self.bound_traits,
                    &self.type_param_elision,
                    &self.lifting_facts,
                );
                if allowed.is_empty() {
                    continue;
                }
                let missing = || self.lifting_facts.missing(mir).held_by(function);
                let mut found = Vec::new();
                // In declaration order: the set has none.
                for param in &function.type_params {
                    if !allowed.contains(&param.name) {
                        continue;
                    }
                    found.extend(inspections(mir, function, param.name, &missing));
                    // One that carries the key equality compares as a key.
                    if !self.map_key_bounds.contains(&(function.id, param.name))
                        && self
                            .lifting_facts
                            .blocked_by_map_key(mir, function, param.name)
                    {
                        found.push(TypeParamUse {
                            param: param.name,
                            site: None,
                            reason: UseReason::MapKey,
                        });
                    }
                }
                allowed_anywhere.extend(allowed.iter().copied());
                decision.lifted.insert(function.id, allowed);
                decision.erase(function.id, found);
            }
            for (function, param) in growing_params(mir, &decision.lifted) {
                let reason = UseReason::GrowsInRecursion;
                decision.erase(
                    function,
                    vec![TypeParamUse {
                        param,
                        site: None,
                        reason,
                    }],
                );
            }
            Candidates {
                allowed: allowed_anywhere,
                decision,
            }
        })
    }

    /// Whether `name` may be a Rust generic: what a type that several functions
    /// share is stored as is decided before any of them is.
    pub(super) fn is_generic_candidate(&self, mir: &Mir, name: Symbol) -> bool {
        self.generic_candidates(mir).allowed.contains(&name)
    }

    /// Decide every function of `mir`; see the module docs.
    ///
    /// Private to the emitter: [`super::plan`] holds the answer, once per
    /// program.
    pub(super) fn decide_generics(&self, mir: &Mir) -> Result<(), EmitError> {
        let candidates = self.generic_candidates(mir).decision.clone();
        let graph = DecisionGraph::of(mir, &candidates);
        *self.generics.borrow_mut() = candidates;
        for group in graph.groups() {
            loop {
                let mut found = Vec::new();
                for id in &group {
                    let Some(function) = mir.function(*id) else {
                        continue;
                    };
                    let uses = self.uses_under_the_answer(mir, function, &graph)?;
                    if !uses.is_empty() {
                        found.push((*id, uses));
                    }
                }
                if found.is_empty() {
                    break;
                }
                let mut answer = self.generics.borrow_mut();
                let mut has_changed = false;
                for (id, uses) in found {
                    has_changed |= answer.erase(id, uses);
                }
                if !has_changed {
                    return Err(EmitError::new(
                        "internal: a round of the generic decision found a use and erased nothing",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Whether some read through a bound has an erased receiver under the
    /// decision: its member is looked up on the carrier.
    pub(super) fn a_bound_read_is_erased(&self, mir: &Mir) -> bool {
        let is_erased =
            |blocks: &[BasicBlock], locals: &[LocalDecl], owner: Option<&MirFunction>| {
                blocks
                    .iter()
                    .flat_map(BasicBlock::values)
                    .filter_map(crate::bound_traits::bound_receiver)
                    .filter_map(|receiver| {
                        crate::generic_inspection::inspected_type(mir, locals, receiver)
                    })
                    .any(|ty| match mir.types.get(ty) {
                        Some(Type::TypeParam { name }) => owner
                            .is_none_or(|function| !self.states_its_bound(mir, function, *name)),
                        Some(Type::Unknown) => true,
                        _ => false,
                    })
            };
        let owners = super::typedness::closure_owners(mir);
        mir.functions
            .iter()
            .any(|function| is_erased(&function.blocks, &function.locals, Some(function)))
            || mir.closures.iter().any(|closure| {
                let owner = owners
                    .get(&closure.id)
                    .and_then(|index| mir.functions.get(*index));
                is_erased(&closure.blocks, &closure.locals, owner)
            })
    }

    /// Whether the bounded type parameter `name` of the body `function` is a
    /// generic whose declaration states its bound's trait.
    fn states_its_bound(&self, mir: &Mir, function: &MirFunction, name: Symbol) -> bool {
        match declaration_in(mir, function, name) {
            Some((ParamOwner::Function, _)) => self.lifted_type_params(function.id).contains(&name),
            Some((ParamOwner::Class(class), _)) => self
                .bound_traits
                .class_param_trait(class.name, name)
                .is_some(),
            None => false,
        }
    }

    /// The uses that keep a parameter of `function` erased under the answer so
    /// far.
    fn uses_under_the_answer(
        &self,
        mir: &Mir,
        function: &MirFunction,
        graph: &DecisionGraph,
    ) -> Result<Vec<TypeParamUse>, EmitError> {
        let lifted = self.lifted_type_params(function.id);
        if lifted.is_empty() {
            return Ok(Vec::new());
        }
        // A caller that erases the bounded parameter it forwards passes an
        // erased value, which implements no bound trait.
        let mut found: Vec<TypeParamUse> = graph
            .forwards
            .get(&function.id)
            .into_iter()
            .flatten()
            .filter(|forward| {
                lifted.contains(&forward.param)
                    && !self
                        .lifted_type_params(forward.caller)
                        .contains(&forward.given)
            })
            .map(|forward| TypeParamUse {
                param: forward.param,
                site: None,
                reason: UseReason::ForwardedErased,
            })
            .collect();
        // What a callback gave an erased function is of the parameter only by
        // that function's word.
        found.extend(
            graph
                .claimed
                .get(&function.id)
                .into_iter()
                .flatten()
                .filter(|taken| {
                    lifted.contains(&taken.param)
                        && !self
                            .lifted_type_params(taken.callee)
                            .contains(&taken.returned)
                })
                .map(|taken| TypeParamUse {
                    param: taken.param,
                    site: None,
                    reason: UseReason::Claimed,
                }),
        );
        found.extend(type_param_seams::seams(mir, self, function, &lifted)?);
        Ok(found)
    }

    /// The type parameters the function `id` declares as Rust generics.
    pub(crate) fn lifted_type_params(&self, id: FuncId) -> HashSet<Symbol> {
        self.generics
            .borrow()
            .lifted
            .get(&id)
            .cloned()
            .unwrap_or_default()
    }

    /// Whether the function `id` declares a Rust generic.
    pub(crate) fn is_generic_function(&self, id: FuncId) -> bool {
        self.generics.borrow().lifted.contains_key(&id)
    }

    /// Why the signature or the calls of `function` keep `name` erased (see
    /// [`crate::generic_lifting::type_param_refusal`]).
    pub(super) fn type_param_refusal(
        &self,
        mir: &Mir,
        function: &MirFunction,
        name: Symbol,
    ) -> Option<&'static str> {
        crate::generic_lifting::type_param_refusal(
            mir,
            function,
            &self.owned_callback_params,
            &self.bound_traits,
            &self.type_param_elision,
            &self.lifting_facts,
            name,
        )
    }

    /// The generated `F{n}` generic of each borrowed callback parameter of
    /// `function` (see [`crate::generic_lifting::callback_generic_params`]).
    pub(crate) fn callback_generic_params(
        &self,
        mir: &Mir,
        function: &MirFunction,
    ) -> Result<Vec<(LocalId, String)>, EmitError> {
        crate::generic_lifting::callback_generic_params(
            mir,
            function,
            &self.owned_callback_params,
            &self.lifted_type_params(function.id),
            &self.names,
        )
    }

    /// The `<..>` entries `function` declares for its lifted type parameters,
    /// each with the bounds a generated type parameter carries in this crate
    /// (see [`crate::generic_lifting::function_impl_generics_list`]).
    pub(crate) fn function_impl_generics_list(
        &self,
        mir: &Mir,
        function: &MirFunction,
    ) -> Result<Vec<String>, EmitError> {
        crate::generic_lifting::function_impl_generics_list(
            mir,
            function,
            &self.lifted_type_params(function.id),
            &self.bound_traits,
            &self.lifting_facts,
            crate::classes::generated_type_param_bounds(&self.demand),
            &self.map_key_bounds,
        )
    }

    /// Whether `function` owns the callback held in its parameter `local`
    /// (the ownership fixpoint, `compute_owned_callback_params`).
    pub(crate) fn owns_callback_param(&self, function: FuncId, local: LocalId) -> bool {
        self.owned_callback_params.contains(&(function, local))
    }
}

/// A caller that hands its own bounded type parameter to one of a callee's.
struct Forward {
    /// The callee's parameter.
    param: Symbol,
    /// The function that calls it.
    caller: FuncId,
    /// The caller's parameter.
    given: Symbol,
}

/// Which functions' answers each function's answer depends on.
struct DecisionGraph {
    /// The functions with something to decide.
    functions: Vec<FuncId>,
    /// What each one depends on, in program order.
    depends_on: HashMap<FuncId, Vec<FuncId>>,
    /// The bounded parameters forwarded to each function.
    forwards: HashMap<FuncId, Vec<Forward>>,
    /// The calls of each function whose result is only claimed to be of one of
    /// its parameters.
    claimed: BTreeMap<FuncId, Vec<ClaimedResult>>,
}

impl DecisionGraph {
    /// The dependencies among the functions `candidates` holds.
    fn of(mir: &Mir, candidates: &GenericDecision) -> Self {
        let functions: Vec<FuncId> = candidates.lifted.keys().copied().collect();
        let mut depends_on = HashMap::new();
        let mut forwards = HashMap::new();
        for function in functions.iter().filter_map(|id| mir.function(*id)) {
            let forwarded: Vec<Forward> =
                crate::generic_lifting::bound_forwarding_callers(mir, function)
                    .into_iter()
                    .map(|(param, caller, given)| Forward {
                        param,
                        caller,
                        given,
                    })
                    .collect();
            let mut needed: Vec<FuncId> = functions_called(mir, function)
                .into_iter()
                .chain(forwarded.iter().map(|forward| forward.caller))
                .filter(|id| candidates.lifted.contains_key(id))
                .collect();
            needed.sort_unstable();
            needed.dedup();
            depends_on.insert(function.id, needed);
            forwards.insert(function.id, forwarded);
        }
        Self {
            functions,
            depends_on,
            forwards,
            claimed: claimed_results(mir),
        }
    }

    /// The strongly connected groups, each after all it depends on.
    fn groups(&self) -> Vec<Vec<FuncId>> {
        let component_of = strong_components(self.functions.iter().copied(), |id| {
            self.depends_on.get(&id).cloned().unwrap_or_default()
        });
        let mut groups: BTreeMap<usize, Vec<FuncId>> = BTreeMap::new();
        for id in &self.functions {
            if let Some(component) = component_of.get(id) {
                groups.entry(*component).or_default().push(*id);
            }
        }
        groups.into_values().collect()
    }
}

/// The functions `function` calls, from its own body or a closure in it.
fn functions_called(mir: &Mir, function: &MirFunction) -> Vec<FuncId> {
    let mut called = Vec::new();
    let mut seen = HashSet::new();
    let mut pending: Vec<&[BasicBlock]> = vec![&function.blocks];
    while let Some(blocks) = pending.pop() {
        for block in blocks {
            if let Some(Terminator::Call {
                callee: Callee::Static(id, _),
                ..
            }) = &block.terminator
            {
                called.push(*id);
            }
        }
        for id in closures_made(blocks) {
            if seen.insert(id)
                && let Some(closure) = mir.body(BodyOwner::Closure(id))
            {
                pending.push(closure.blocks);
            }
        }
    }
    called
}

impl FunctionEmitter<'_> {
    /// Apply the crate-wide generic decision ([`emit_role::crate_generic_decision`])
    /// to an emitter in the [`emit_role::EmitRole::Own`] role; other roles have
    /// no own generics to decide.
    pub(crate) fn apply_crate_generic_decision(&mut self) {
        if let emit_role::EmitRole::Own { generics } = &mut self.role {
            *generics = emit_role::crate_generic_decision(self.context, self.function);
        }
    }

    /// Force an own item's type parameters out of scope, whatever the crate
    /// decision says (the typedness measurement of closures with no owner). An
    /// inherited copy keeps what its class gives the base's.
    pub(crate) fn erase_own_generics(&mut self) {
        if let emit_role::EmitRole::InheritedCopy { generics, .. } = &mut self.role {
            *generics = emit_role::OwnGenerics::Erased;
            return;
        }
        self.role = emit_role::EmitRole::Own {
            generics: emit_role::OwnGenerics::Erased,
        };
    }
}
