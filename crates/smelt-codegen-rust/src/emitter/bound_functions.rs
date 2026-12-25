//! What a bound function (`target.bind(self, ..)`) reports about itself.
//!
//! Rule (ECMA-262 `Function.prototype.bind`): the result's `length` is the
//! target's, less the bound arguments and never below zero, and its `name` is
//! `"bound "` and the target's, both read once, when `bind` is called. The
//! frontend marks the closure it builds ([`FunctionLength::Bound`]) and captures
//! the target first.
//!
//! Where the target is one known function both are constants. Otherwise they
//! are read off the target when the closure is created and recorded for its
//! allocation, as every closure's own are (`closure_call`), in a program that
//! reads them.

use super::*;
use crate::rust::RustExpr;
use smelt_hir::{FunctionLength, FunctionType};

/// The function a bound function calls.
#[derive(Clone, Copy)]
pub(super) struct BoundTarget {
    /// The local of the creating function that holds it.
    local: LocalId,
    /// How many arguments are bound.
    arguments: usize,
}

impl BoundTarget {
    /// The target of `closure`, when `bind` made it.
    pub(super) fn of(closure: &MirClosure) -> Option<Self> {
        let Some(FunctionLength::Bound { arguments }) = closure.length else {
            return None;
        };
        let target = closure.captures.first()?;
        Some(Self {
            local: target.source_local,
            arguments,
        })
    }

    /// The target as an operand of the creating function.
    fn operand(self) -> Operand {
        Operand::Copy(Place::Local(self.local))
    }
}

/// The locals of `function` whose value becomes the target of a bound function,
/// through copies and receivers installed on the way.
pub(super) fn bound_target_locals(mir: &Mir, function: &MirFunction) -> HashSet<LocalId> {
    let mut targets: HashSet<LocalId> = closure_definitions(function)
        .values()
        .filter_map(|id| mir.closures.get(usize::try_from(id.0).ok()?))
        .filter_map(|closure| Some(BoundTarget::of(closure)?.local))
        .collect();
    let mut grew = !targets.is_empty();
    while grew {
        grew = false;
        for statement in function.blocks.iter().flat_map(|block| &block.statements) {
            if let Statement::Assign { dest, value } = statement
                && targets.contains(dest)
                && let Rvalue::Use(source)
                | Rvalue::BindThis { callee: source, .. }
                | Rvalue::BindOwnThis { callee: source } = value
                && let Some(local) = source.local()
            {
                grew |= targets.insert(local);
            }
        }
    }
    targets
}

impl FunctionEmitter<'_> {
    /// Whether this function creates `closure`, so that its captures name this
    /// function's locals.
    fn creates_closure(&self, closure: &MirClosure) -> bool {
        self.closure_definitions()
            .values()
            .any(|id| *id == closure.id)
    }

    /// The `Function.prototype.length` of `closure`, unless it is a bound
    /// function whose target is not one known function here.
    pub(super) fn static_length_of(
        &self,
        closure: &MirClosure,
    ) -> Result<Option<usize>, EmitError> {
        let Some(target) = BoundTarget::of(closure) else {
            return Ok(Some(function_name::closure_length(closure)));
        };
        if !self.creates_closure(closure) {
            return Ok(None);
        }
        Ok(self
            .static_closure_length(&target.operand())?
            .map(|length| length.saturating_sub(target.arguments)))
    }

    /// The `Function.prototype.name` of `closure` (`""` when anonymous), unless
    /// it is a bound function whose target is not one known function here.
    pub(super) fn static_name_of(&self, closure: &MirClosure) -> Result<Option<String>, EmitError> {
        let Some(target) = BoundTarget::of(closure) else {
            return Ok(Some(self.closure_source_name(closure)));
        };
        if !self.creates_closure(closure) {
            return Ok(None);
        }
        Ok(self
            .static_function_name(&target.operand())?
            .map(|name| format!("bound {name}")))
    }

    /// The length of `closure`, an `f64` read where the closure is created.
    pub(super) fn created_length_expr(&self, closure: &MirClosure) -> Result<RustExpr, EmitError> {
        if let Some(length) = self.static_length_of(closure)? {
            return Ok(RustExpr::atom(format!("{length}.0")));
        }
        let Some(target) = BoundTarget::of(closure) else {
            return Err(EmitError::new("only a bound function's length is unknown"));
        };
        let own = self.len_expr(&target.operand(), self.type_id(Type::Float)?)?;
        if target.arguments == 0 {
            return Ok(own);
        }
        Ok(RustExpr::chain(format!(
            "({own} - {arguments}.0).max(0.0)",
            own = own.tight(),
            arguments = target.arguments
        )))
    }

    /// The name of a bound function whose target is only known at run time.
    pub(super) fn bound_name_expr(&self, closure: &MirClosure) -> Result<RustExpr, EmitError> {
        let Some(target) = BoundTarget::of(closure) else {
            return Err(EmitError::new("only a bound function's name is unknown"));
        };
        Ok(match self.dynamic_function_name_expr(&target.operand())? {
            Some(name) => RustExpr::atom(format!(
                "format!(\"bound {{}}\", {name})",
                name = name.delimited()
            )),
            None => RustExpr::string_literal("bound "),
        })
    }

    /// `bound`, the wrapper that installs a receiver for the calls of `callee`,
    /// with the length and name of `callee` recorded when a bound function will
    /// read them off it. Only a function not known here needs them recorded.
    pub(super) fn record_bound_target(
        &self,
        callee: &Operand,
        function: &FunctionType,
        bound: RustExpr,
    ) -> Result<RustExpr, EmitError> {
        let demand = self.context.demand();
        let (lengths, names) = (
            demand.has(Need::FunctionLengths) && self.static_closure_length(callee)?.is_none(),
            demand.has(Need::FunctionNames) && self.static_function_name(callee)?.is_none(),
        );
        if !(lengths || names) || !self.becomes_bound_target(callee) {
            return Ok(bound);
        }
        let length = if lengths {
            let implied = function_name::signature_length(function);
            format!(
                " {register}(&smelt_bound_target, {read}(&{callee}, {implied}.0));",
                register = smelt_stdlib::runtime_symbols::function_length::REGISTER_ONCE,
                read = smelt_stdlib::runtime_symbols::function_length::READ_TYPED_OR,
                callee = self.operand_expr(callee)?.tight(),
            )
        } else {
            String::new()
        };
        let answer = match self.dynamic_function_name_expr(callee)? {
            Some(name) if names => format!(
                "smelt_named_function(smelt_bound_target, {name})",
                name = name.delimited()
            ),
            Some(_) | None => "smelt_bound_target".to_owned(),
        };
        Ok(RustExpr::atom(format!(
            "{{ let smelt_bound_target = {bound};{length} {answer} }}",
            bound = bound.delimited()
        )))
    }

    /// Whether a receiver installed on `callee` makes the target of a bound
    /// function.
    fn becomes_bound_target(&self, callee: &Operand) -> bool {
        let targets = bound_target_locals(self.mir, self.function);
        self.function
            .blocks
            .iter()
            .flat_map(|block| &block.statements)
            .any(|statement| {
                matches!(
                    statement,
                    Statement::Assign {
                        dest,
                        value: Rvalue::BindThis { callee: source, .. }
                            | Rvalue::BindOwnThis { callee: source },
                    } if source == callee && targets.contains(dest)
                )
            })
    }
}
