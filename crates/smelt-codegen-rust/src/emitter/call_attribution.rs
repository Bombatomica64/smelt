//! Why each call is as typed as it is: its destination and the implementation
//! it enters, explained apart.
//!
//! The typedness metric ([`super::typedness`]) classifies a call by its result
//! (and, for a call through a value, by that value). A statically known callee
//! counts as concrete whatever its emitted signature is, so a call whose
//! arguments are erased, whose body runs on `SmeltUnknown` and whose result is
//! converted back to `f64` reads as a concrete call. This view keeps that
//! class ([`CallAttribution::counted`]) and states next to it what the call
//! enters ([`CallTarget`]) and the first reason that is not fully typed.
//!
//! # What it reads
//!
//! Settled, optimized MIR and the crate-wide generic decision the emitter uses
//! ([`super::plan::RepresentationPlan`]), so trial renders and the
//! rounds of the settle passes that were thrown away never appear. Every type
//! is rendered by the emitter that renders it in the generated crate: a
//! callee's slots in the callee's own scope, an argument in the caller's.
//! Calls come from [`super::call_sites`], the enumeration the metric counts.
//!
//! # A target, and no target
//!
//! - [`CallTarget::Known`]: a function, a closure or a bound's member whose
//!   signature is decided at compile time. It can be erased; then its `cause`
//!   says why.
//! - [`CallTarget::Runtime`]: a builtin or runtime operation. Smelt's own
//!   code, not an implementation the program's types decide.
//! - [`CallTarget::Unknown`]: a function value whose definition this analysis
//!   does not find (it follows copies, captures, receiver bindings and
//!   conversions), with where the value came from. It says nothing about how
//!   typed the callee is; the callee VALUE's type is
//!   [`CallAttribution::callee`].
//!
//! # Definition and instance
//!
//! A generic definition is typed, but a call can enter it at `T =
//! SmeltUnknown`. [`Implementation::definition`] classifies the emitted
//! signature and [`Implementation::instance`] the signature at this call's
//! type arguments, which [`Implementation::type_arguments`] list.
//!
//! # Limits
//!
//! A static method call names the method its receiver's static type declares;
//! an override reached through a virtual slot is not looked up.
//!
//! MIR keeps where a parameter's name is, not where its declaration ends. A
//! frontend erasure of a parameter is therefore the first decision recorded
//! between its name and what follows it: the next parameter, or for the last
//! one the body's first local or block, a range that also holds the return
//! annotation. An erased result is never matched to a decision, and says so.
//!
//! Names are MIR's, which are already Rust's (`apply_to` for `applyTo`).

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

use super::call_decision::StaticCall;
use serde::{Deserialize, Serialize};
use smelt_hir::{ErasureRecord, Span, Symbol, Type, TypeArgumentValue, TypeArguments, TypeId};
use smelt_mir::{
    BodyOwner, Callee, ClosureId, FuncId, HirOrigin, LocalId, LocalKind, Mir, MirBody, MirClosure,
    MirFunction, Operand, Place, Rvalue, Statement, Terminator,
};

use super::call_sites::{CallSite, Callable, for_each_call};
use super::plan::PlannedContext;
use super::typedness::{Typedness, body_file, closure_owners, counted_call, for_each_body};
use super::{EmitContext, FunctionEmitter};
use crate::EmitError;
use crate::bound_traits::BoundMemberKind;
use crate::destination_instances::{destination_of, instance_at_destination, wider_arguments};
use crate::generic_bindings::{
    CalleeTypeParamBindings, TypeParamBinding, collect_bindings_from_types_in_scope,
    type_param_occurs,
};
use crate::prepared::PreparedProgram;
use crate::type_substitution::TypeSubstitution;

/// The runtime type an erased value is carried in.
const CARRIER: &str = "SmeltUnknown";
/// The type arguments of a call whose source states none.
static NOT_ASKED: TypeArguments = TypeArguments::NOT_ASKED;

/// A type as the generated Rust spells it, and how typed it is.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TypeView {
    /// The Rust type.
    pub rust: String,
    /// Its class.
    pub typedness: Typedness,
}

/// Where the first loss of a type was decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum CauseStage {
    /// The frontend handed MIR an erased type.
    Frontend,
    /// The gate that decides which type parameters can be Rust generics.
    LiftGate,
    /// The trial render of a generic body.
    BodyTrial,
    /// A caller that forwards its own bounded parameter does not lift it.
    Forwarding,
    /// A type Rust rendering has no typed spelling for.
    TypeRendering,
    /// This call's type arguments.
    CallSite,
}

/// The first reason something is erased.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Cause {
    /// The stage that decided it.
    pub stage: CauseStage,
    /// The reason, naming the parameter or type.
    pub detail: String,
}

impl Cause {
    /// A cause.
    fn new(stage: CauseStage, detail: impl Into<String>) -> Self {
        Self {
            stage,
            detail: detail.into(),
        }
    }
}

/// One slot (a parameter or the result) of an implementation's signature.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Slot {
    /// The parameter's name, or `<result>`.
    pub name: String,
    /// Its emitted type.
    #[serde(flatten)]
    pub ty: TypeView,
    /// Why it is erased, when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
}

/// What the source gives a type parameter at one call
/// (`smelt_hir::TypeArguments`), beside what the emitted call enters it at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum StatedArgument {
    /// The checker's type, as the caller's Rust spells it.
    Type(TypeView),
    /// Not known, and why (`smelt_hir::UnresolvedTypeArgument::name`).
    Unresolved(String),
}

/// What a call's destination asks a type parameter to be, where that is wider
/// than what the source gives it (`crate::destination_instances`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum DestinationArgument {
    /// The call is instantiated at the destination's type, because every
    /// argument enters it by wrapping.
    Taken(TypeView),
    /// The call keeps its own instance.
    Kept {
        /// The type the destination asks for.
        wider: TypeView,
        /// Why the call does not take it.
        reason: String,
    },
}

impl DestinationArgument {
    /// This answer for a call that enters its implementation at `entered`: an
    /// implementation that is not generic over the parameter takes no type.
    fn entered_at(self, entered: &TypeView) -> Self {
        match self {
            Self::Taken(wider) if wider.rust != entered.rust => Self::Kept {
                wider,
                reason: "the implementation is not generic over all it returns".to_owned(),
            },
            Self::Taken(_) | Self::Kept { .. } => self,
        }
    }
}

/// One type parameter of a callee at one call.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TypeArgument {
    /// The type parameter.
    pub parameter: String,
    /// What the source gives it; `None` for a method's class parameter, which
    /// the receiver's type gives, and for a base constructor's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stated: Option<StatedArgument>,
    /// The wider type the call's destination asks for; `None` where it asks
    /// for none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub destination: Option<DestinationArgument>,
    /// Whether the emitted definition declares it as a Rust generic.
    pub lifted: bool,
    /// The Rust type the call enters it at.
    #[serde(flatten)]
    pub ty: TypeView,
    /// Why it is erased, when it is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
}

/// What kind of implementation a known target is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum ImplementationKind {
    /// A function, method or constructor.
    Function,
    /// A closure value defined in this program.
    Closure,
    /// A member of a type parameter's bound, called through its Rust trait.
    BoundTrait,
    /// A member of a type parameter's bound, looked up by name on an erased
    /// value because the parameter is not a Rust generic here.
    ErasedLookup,
}

/// The implementation a call enters.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct Implementation {
    /// What it is.
    pub kind: ImplementationKind,
    /// Its name in MIR, a member's with its class.
    pub name: String,
    /// The source file defining it, as MIR records it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// How typed the emitted signature is: its worst slot.
    pub definition: Typedness,
    /// How typed the signature is at this call's type arguments.
    pub instance: Typedness,
    /// The first reason `instance` is erased.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cause: Option<Cause>,
    /// The type parameters its signature spells, at this call.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub type_arguments: Vec<TypeArgument>,
    /// The parameters.
    pub parameters: Vec<Slot>,
    /// The result, without the `Result` a throwing function wraps it in.
    pub result: Slot,
}

/// What a call enters; see the module docs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "target", rename_all = "kebab-case")]
#[non_exhaustive]
pub enum CallTarget {
    /// An implementation whose signature is known.
    Known(Box<Implementation>),
    /// Smelt's runtime.
    Runtime {
        /// The builtin or operation.
        operation: String,
    },
    /// No implementation is known at compile time.
    Unknown {
        /// Where the called value comes from.
        reason: String,
    },
}

/// How MIR spells a call.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
#[non_exhaustive]
pub enum CallKind {
    /// A function known by id.
    Static,
    /// A base constructor run over a derived instance.
    BaseConstructor,
    /// A function value called by a terminator.
    Indirect,
    /// A function value called by a statement.
    Closure,
    /// A function value called with a runtime argument list.
    ClosureSpread,
    /// A function value called with the elements of its rest list.
    ClosureRest,
    /// `f.call(..)` or `f.apply(..)` on an erased value.
    ErasedFunctionMethod,
    /// A method of a type parameter's bound.
    BoundMethod,
    /// A method every arm of a union has.
    UnionMethod,
    /// A method called through `?.`.
    OptionalMethod,
    /// `new value(..)`.
    Construct,
    /// A runtime builtin.
    Builtin,
    /// A runtime operation that can throw.
    Operation,
}

/// One call, explained.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct CallAttribution {
    /// The source file the metric counts the call under.
    pub file: String,
    /// The call's source span.
    #[serde(skip, default = "no_span")]
    pub span: Span,
    /// The function or closure whose body makes the call.
    pub owner: String,
    /// How MIR spells it.
    pub kind: CallKind,
    /// The class the typedness metric counts it under; `None` for a call the
    /// metric does not count.
    pub counted: Option<Typedness>,
    /// Whether an exception handler of the same body catches what it throws.
    pub handled: bool,
    /// The type its result lands in; `None` when the result is stored straight
    /// into a field or an entry.
    pub result: Option<TypeView>,
    /// The type of the function value or receiver it goes through, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub callee: Option<TypeView>,
    /// The argument types, in the caller.
    pub arguments: Vec<TypeView>,
    /// What it enters.
    pub target: CallTarget,
}

/// The span a deserialized record has: spans are resolved to lines before a
/// record is written.
const fn no_span() -> Span {
    Span::new(smelt_hir::FileId(0), 0, 0)
}

/// Every call of a crate, explained.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CallAttributions {
    /// The calls, in body order.
    pub calls: Vec<CallAttribution>,
    /// Whether the crate-wide generic decision reached a fixed point. When it
    /// did not, the emitter uses its first round's answer.
    pub generic_decision_converged: bool,
}

/// Explain every call of settled, optimized MIR. `erasures` are the decisions
/// recorded before emission, by the frontends and the settle passes.
pub(crate) fn attribute(
    program: &PreparedProgram<'_>,
    erasures: &[ErasureRecord],
) -> Result<CallAttributions, EmitError> {
    let mir = program.mir();
    let context = PlannedContext::for_reading(program)?;
    let mut run = Attribution {
        mir,
        context: &context,
        erasures,
        values: FunctionValues::new(mir),
        owners: closure_owners(mir),
        functions: HashMap::new(),
        closures: HashMap::new(),
        calls: Vec::new(),
    };
    for_each_body(mir, &context, |emitter, body, file| {
        run.body(emitter, body, file)
    })?;
    Ok(CallAttributions {
        calls: run.calls,
        generic_decision_converged: context.generic_demotions.borrow().converged,
    })
}

/// The signature of an implementation, before a call instantiates it.
#[derive(Clone)]
struct Signature {
    /// The parameters.
    parameters: Vec<Slot>,
    /// The result.
    result: Slot,
}

impl Signature {
    /// Every slot, parameters first.
    fn slots(&self) -> impl Iterator<Item = &Slot> {
        self.parameters.iter().chain([&self.result])
    }

    /// The worst slot.
    fn typedness(&self) -> Typedness {
        self.slots()
            .map(|slot| slot.ty.typedness)
            .max()
            .unwrap_or(Typedness::Concrete)
    }

    /// The first erased slot's reason.
    fn cause(&self) -> Option<Cause> {
        self.slots().find_map(|slot| {
            let cause = slot.cause.as_ref()?;
            Some(Cause::new(
                cause.stage,
                format!("{}: {}", slot.name, cause.detail),
            ))
        })
    }

    /// This signature entered with `type_arguments`.
    fn entered(
        self,
        kind: ImplementationKind,
        name: String,
        file: Option<String>,
        type_arguments: Vec<TypeArgument>,
    ) -> CallTarget {
        let definition = self.typedness();
        let lifted_at = type_arguments
            .iter()
            .filter(|argument| argument.lifted)
            .map(|argument| argument.ty.typedness)
            .max();
        // An erased slot stays erased at every instance; a generic one is as
        // typed as what the call puts there.
        let instance = match (definition, lifted_at) {
            (Typedness::Generic, Some(worst)) => worst,
            _ => definition,
        };
        let cause = self.cause().or_else(|| {
            type_arguments
                .iter()
                .find_map(|argument| argument.cause.clone())
        });
        CallTarget::Known(Box::new(Implementation {
            kind,
            name,
            file,
            definition,
            instance,
            cause: cause.filter(|_| instance == Typedness::Erased),
            type_arguments,
            parameters: self.parameters,
            result: self.result,
        }))
    }
}

/// One attribution run.
struct Attribution<'run> {
    /// The program.
    mir: &'run Mir,
    /// The emission context its types render in.
    context: &'run EmitContext,
    /// The erasures decided before emission.
    erasures: &'run [ErasureRecord],
    /// Where function values come from.
    values: FunctionValues<'run>,
    /// The function each closure is emitted in.
    owners: HashMap<ClosureId, usize>,
    /// Signatures of functions already rendered.
    functions: HashMap<FuncId, Signature>,
    /// Signatures of closures already rendered.
    closures: HashMap<ClosureId, Signature>,
    /// The calls explained so far.
    calls: Vec<CallAttribution>,
}

impl Attribution<'_> {
    /// Explain the calls of one body. `emitter` is its function's emitter; a
    /// closure body also needs one of its own, for the types of its operands.
    fn body(
        &mut self,
        emitter: &FunctionEmitter<'_>,
        body: MirBody<'_>,
        file: &str,
    ) -> Result<(), EmitError> {
        let mut sites = Vec::new();
        for_each_call(body.blocks, |site| sites.push(site));
        if sites.is_empty() {
            return Ok(());
        }
        let BodyOwner::Closure(id) = body.owner else {
            return self.sites(emitter, emitter, body, file, &sites);
        };
        let closure = emitter.mir_closure(id)?;
        let function = FunctionEmitter::closure_function(self.mir, closure, None)?;
        let child = emitter.child_for_closure(&function, &closure.captures)?;
        self.sites(emitter, &child, body, file, &sites)
    }

    /// Explain `sites`, whose operands `caller` types and which the metric
    /// counts with `emitter`.
    fn sites(
        &mut self,
        emitter: &FunctionEmitter<'_>,
        caller: &FunctionEmitter<'_>,
        body: MirBody<'_>,
        file: &str,
        sites: &[CallSite<'_>],
    ) -> Result<(), EmitError> {
        let owner = self.body_name(body.owner);
        for site in sites {
            let dest = site.dest.and_then(|local| body.local_decl(local));
            let through = match site.callable {
                Callable::Static(_)
                | Callable::BaseInit(_)
                | Callable::Builtin(_)
                | Callable::Operation(_) => None,
                Callable::Indirect(value)
                | Callable::Closure(value)
                | Callable::ClosureSpread(value)
                | Callable::ClosureRest(value)
                | Callable::ErasedFunctionMethod(value)
                | Callable::Construct(value)
                | Callable::ConstructLike(value)
                | Callable::BoundMethod {
                    receiver: value, ..
                }
                | Callable::UnionMethod {
                    receiver: value, ..
                }
                | Callable::OptionalMethod {
                    receiver: value, ..
                } => Some(value),
            };
            let mut arguments: Vec<TypeView> = site
                .args
                .iter()
                .map(|arg| caller.operand_view(arg))
                .collect();
            if let Callable::Operation(operation) = site.callable {
                operation.reads(|operand| arguments.push(caller.operand_view(operand)));
            }
            let attribution = CallAttribution {
                file: file.to_owned(),
                // A temporary carries the span of the expression it holds, which
                // is the call itself; a binding, its declaration.
                span: dest.map_or(site.block_span, |decl| decl.span),
                owner: owner.clone(),
                kind: call_kind(site.callable),
                counted: counted_call(emitter, body, site),
                handled: site.handled,
                result: dest.map(|decl| emitter.type_view(decl.ty)),
                callee: through.map(|value| caller.operand_view(value)),
                arguments,
                target: self.target(caller, body, site)?,
            };
            self.calls.push(attribution);
        }
        Ok(())
    }

    /// What `site` enters.
    fn target(
        &mut self,
        caller: &FunctionEmitter<'_>,
        body: MirBody<'_>,
        site: &CallSite<'_>,
    ) -> Result<CallTarget, EmitError> {
        Ok(match site.callable {
            Callable::Static(id) | Callable::BaseInit(id) => {
                let Some(function) = self.mir.function(id) else {
                    return Ok(CallTarget::Unknown {
                        reason: "a function MIR does not define".to_owned(),
                    });
                };
                let signature = self.function_signature(function)?;
                let type_arguments = self.type_arguments(caller, body, function, site);
                signature.entered(
                    ImplementationKind::Function,
                    function_name(self.mir, function),
                    Some(body_file(self.mir, function.as_mir_body())),
                    type_arguments,
                )
            }
            Callable::Builtin(builtin) => CallTarget::Runtime {
                operation: variant_name(builtin),
            },
            Callable::Operation(operation) => CallTarget::Runtime {
                operation: variant_name(operation),
            },
            Callable::Indirect(value)
            | Callable::Closure(value)
            | Callable::ClosureSpread(value)
            | Callable::ClosureRest(value)
            | Callable::Construct(value) => match self.values.definition(body.owner, value) {
                Ok(id) => self.closure_target(id)?,
                Err(reason) => CallTarget::Unknown { reason },
            },
            Callable::BoundMethod {
                receiver,
                bound,
                method,
            } => self.bound_target(caller, body, receiver, bound, method)?,
            Callable::ErasedFunctionMethod(_) => CallTarget::Unknown {
                reason: "`call`/`apply` resolved on an erased value at run time".to_owned(),
            },
            Callable::UnionMethod { method, .. } => CallTarget::Unknown {
                reason: format!(
                    "`{}` of whichever union arm the value holds",
                    symbol(self.mir, method)
                ),
            },
            Callable::OptionalMethod { method, .. } => CallTarget::Unknown {
                reason: format!(
                    "`?.{}` resolved by the receiver's type",
                    symbol(self.mir, method)
                ),
            },
            Callable::ConstructLike(_) => CallTarget::Unknown {
                reason: "the constructor of an erased value".to_owned(),
            },
        })
    }

    /// The emitted signature of `function`, rendered in its own scope.
    fn function_signature(&mut self, function: &MirFunction) -> Result<Signature, EmitError> {
        if let Some(known) = self.functions.get(&function.id) {
            return Ok(known.clone());
        }
        let mut emitter = FunctionEmitter::new(self.mir, self.context, function)?;
        emitter.apply_crate_generic_decision();
        let parameters = function
            .params
            .iter()
            .filter_map(|param| Some((*param, function.locals.get(param.index())?)))
            .map(|(param, decl)| {
                let declared = declaration(function.as_mir_body(), decl.span);
                let rust = emitter
                    .parameter_decl_type(param)
                    .map_or_else(unrendered, crate::rust::RustType::into_string);
                self.slot(
                    &emitter,
                    function,
                    local_name(self.mir, decl.kind),
                    decl.ty,
                    Some(rust),
                    declared,
                )
            })
            .collect();
        let result = self.slot(
            &emitter,
            function,
            RESULT.to_owned(),
            function.return_ty,
            None,
            None,
        );
        let signature = Signature { parameters, result };
        self.functions.insert(function.id, signature.clone());
        Ok(signature)
    }

    /// The signature of the closure `id`, rendered inside its owning function.
    fn closure_target(&mut self, id: ClosureId) -> Result<CallTarget, EmitError> {
        let (Some(closure), Some(owner)) = (
            self.mir.closure(id),
            self.owners
                .get(&id)
                .and_then(|index| self.mir.functions.get(*index)),
        ) else {
            return Ok(CallTarget::Unknown {
                reason: "a closure no function creates".to_owned(),
            });
        };
        let signature = if let Some(known) = self.closures.get(&id) {
            known.clone()
        } else {
            let mut parent = FunctionEmitter::new(self.mir, self.context, owner)?;
            parent.apply_crate_generic_decision();
            let function = FunctionEmitter::closure_function(self.mir, closure, None)?;
            let emitter = parent.child_for_closure(&function, &closure.captures)?;
            let parameters = closure
                .params
                .iter()
                .filter_map(|param| closure.locals.get(param.index()))
                .map(|decl| {
                    self.slot(
                        &emitter,
                        owner,
                        local_name(self.mir, decl.kind),
                        decl.ty,
                        None,
                        declaration(closure.as_mir_body(), decl.span),
                    )
                })
                .collect();
            let result = self.slot(
                &emitter,
                owner,
                RESULT.to_owned(),
                closure.return_ty,
                None,
                None,
            );
            let signature = Signature { parameters, result };
            self.closures.insert(id, signature.clone());
            signature
        };
        Ok(signature.entered(
            ImplementationKind::Closure,
            self.body_name(BodyOwner::Closure(id)),
            Some(body_file(self.mir, closure.as_mir_body())),
            Vec::new(),
        ))
    }

    /// What `receiver.method(..)` enters through the bound of its type
    /// parameter: the bound's Rust trait where the parameter is a generic, the
    /// member lookup on the erased value where it is not.
    fn bound_target(
        &self,
        caller: &FunctionEmitter<'_>,
        body: MirBody<'_>,
        receiver: &Operand,
        bound: Symbol,
        method: Symbol,
    ) -> Result<CallTarget, EmitError> {
        let name = format!("{}.{}", symbol(self.mir, bound), symbol(self.mir, method));
        let receiver_ty = caller.operand_ty(receiver)?;
        if let Some(member) = caller.bound_trait_member(receiver_ty, bound, method)
            && let BoundMemberKind::Method { params, ret, .. } = &member.kind
        {
            let scope = HashSet::new();
            let slot = |slot_name: String, slot_ty: TypeId| {
                let view = match FunctionEmitter::rust_type_with_scoped_type_params(
                    self.mir,
                    self.context,
                    slot_ty,
                    &TypeSubstitution::lexical(&scope),
                ) {
                    Ok(rendered) => TypeView {
                        typedness: if rendered.spells_erased() {
                            Typedness::Erased
                        } else {
                            Typedness::Concrete
                        },
                        rust: rendered.into_string(),
                    },
                    Err(error) => unrendered_view(error),
                };
                let cause = (view.typedness == Typedness::Erased)
                    .then(|| Cause::new(CauseStage::Frontend, "the bound declares it erased"));
                Slot {
                    name: slot_name,
                    ty: view,
                    cause,
                }
            };
            let signature = Signature {
                parameters: params
                    .iter()
                    .enumerate()
                    .map(|(index, param)| slot(format!("#{index}"), *param))
                    .collect(),
                result: slot(RESULT.to_owned(), *ret),
            };
            return Ok(signature.entered(ImplementationKind::BoundTrait, name, None, Vec::new()));
        }
        let cause = match self.mir.types.get(receiver_ty) {
            Some(Type::TypeParam { name: param })
                if !caller.current_function_has_type_param(*param) =>
            {
                self.emitted_function(body.owner)
                    .and_then(|function| self.demotion(function, *param))
            }
            _ => None,
        }
        .unwrap_or_else(|| {
            Cause::new(
                CauseStage::LiftGate,
                "the bound has no Rust trait carrying this method",
            )
        });
        Ok(CallTarget::Known(Box::new(Implementation {
            kind: ImplementationKind::ErasedLookup,
            name,
            file: None,
            definition: Typedness::Erased,
            instance: Typedness::Erased,
            cause: Some(cause.clone()),
            type_arguments: Vec::new(),
            parameters: Vec::new(),
            result: Slot {
                name: RESULT.to_owned(),
                ty: TypeView {
                    rust: CARRIER.to_owned(),
                    typedness: Typedness::Erased,
                },
                cause: Some(cause),
            },
        })))
    }

    /// One slot of a signature `emitter` renders; `function` declares the type
    /// parameters it may mention.
    fn slot(
        &self,
        emitter: &FunctionEmitter<'_>,
        function: &MirFunction,
        name: String,
        ty: TypeId,
        rust: Option<String>,
        declared_at: Option<Span>,
    ) -> Slot {
        // The backend names a type it cannot spell as it renders it.
        let _earlier = self.context.take_backend_erasures();
        let mut view = emitter.type_view(ty);
        let rendering = self.context.take_backend_erasures();
        if let Some(declared) = rust {
            view.rust = declared;
        }
        let cause = (view.typedness == Typedness::Erased).then(|| {
            let scope = emitter.current_function_type_params();
            function
                .type_params
                .iter()
                .map(|param| param.name)
                .filter(|param| !scope.contains(param) && type_param_occurs(self.mir, ty, *param))
                .find_map(|param| self.demotion(function, param))
                .or_else(|| {
                    rendering.first().map(|record| {
                        Cause::new(
                            CauseStage::TypeRendering,
                            format!("{}: {}", record.reason.name(), record.detail),
                        )
                    })
                })
                .unwrap_or_else(|| self.frontend_cause(declared_at))
        });
        Slot {
            name,
            ty: view,
            cause,
        }
    }

    /// The frontend decision that erased a slot declared in `declared_at`: the
    /// first one recorded there (see the module docs, "Limits").
    fn frontend_cause(&self, declared_at: Option<Span>) -> Cause {
        let recorded = declared_at.and_then(|declared| {
            self.erasures
                .iter()
                .filter(|record| {
                    record.span.file == declared.file
                        && (declared.start..declared.end).contains(&record.span.start)
                })
                .min_by_key(|record| (record.span.start, record.span.end))
        });
        let detail = match recorded {
            Some(record) if record.detail.is_empty() => record.reason.name().to_owned(),
            Some(record) => format!("{}: {}", record.reason.name(), record.detail),
            None => "erased before MIR; the decision is not recorded at this slot".to_owned(),
        };
        Cause::new(CauseStage::Frontend, detail)
    }

    /// Why `function` does not declare its type parameter `name` as a Rust
    /// generic; `None` when `name` is not its own.
    fn demotion(&self, function: &MirFunction, name: Symbol) -> Option<Cause> {
        if !function.type_params.iter().any(|param| param.name == name) {
            return None;
        }
        let (stage, reason) = self.context.own_param_demotion(self.mir, function, name);
        Some(Cause::new(
            stage,
            format!(
                "{} of {}: {reason}",
                symbol(self.mir, name),
                function_name(self.mir, function)
            ),
        ))
    }

    /// The type parameters `function`'s signature spells, at this call.
    fn type_arguments(
        &self,
        caller: &FunctionEmitter<'_>,
        body: MirBody<'_>,
        function: &MirFunction,
        site: &CallSite<'_>,
    ) -> Vec<TypeArgument> {
        let dest_ty = site
            .dest
            .and_then(|local| body.local_decl(local))
            .map(|decl| decl.ty);
        let args = site.args.as_slice();
        let operands: Vec<Operand> = args.iter().map(|arg| (*arg).clone()).collect();
        let slots: Vec<TypeId> = function
            .params
            .iter()
            .filter_map(|param| function.locals.get(param.index()))
            .map(|decl| decl.ty)
            .collect();
        let spelled = |name: Symbol| {
            slots
                .iter()
                .chain([&function.return_ty])
                .any(|ty| type_param_occurs(self.mir, *ty, name))
        };
        let mut arguments = self.class_arguments(caller, function, args, dest_ty);
        arguments.retain(|(name, _)| spelled(*name));
        let lifted = if self.context.is_generic_function(function.id) {
            self.context.liftable_type_params(self.mir, function)
        } else {
            HashSet::new()
        };
        // The emitter's own answer, when the call pins the callee.
        let call = StaticCall {
            function,
            args: &operands,
            dest: dest_ty,
            stated: site.type_args.unwrap_or(&NOT_ASKED),
        };
        let pinned = caller.call_monomorphization(call).ok().flatten();
        let actual: Vec<Option<TypeId>> =
            args.iter().map(|arg| caller.operand_ty(arg).ok()).collect();
        let evidence = pinned.is_none().then(|| {
            let names: Vec<Symbol> = function
                .type_params
                .iter()
                .map(|param| param.name)
                .collect();
            collect_bindings_from_types_in_scope(
                self.mir,
                &names,
                &slots,
                &actual,
                &caller.current_function_type_params(),
                &|name| caller.is_union_arm_param(name),
            )
        });
        let mut found: Vec<TypeArgument> = arguments
            .into_iter()
            .map(|(name, binding)| self.type_argument(caller, name, binding))
            .collect();
        for param in &function.type_params {
            let name = param.name;
            if !spelled(name) {
                continue;
            }
            if !lifted.contains(&name) {
                found.push(TypeArgument {
                    parameter: symbol(self.mir, name),
                    stated: None,
                    destination: None,
                    lifted: false,
                    ty: erased_view(),
                    cause: self.demotion(function, name),
                });
                continue;
            }
            let binding = if let Some(answer) = &pinned {
                answer.bindings.get(name)
            } else {
                // A call that does not pin the callee erases every argument. One
                // at a bare `T` that is erased already keeps its own spelling
                // (`Option<SmeltUnknown>`).
                slots
                    .iter()
                    .zip(&actual)
                    .filter(|(slot, _)| {
                        matches!(self.mir.types.get(**slot), Some(Type::TypeParam { name: own }) if *own == name)
                    })
                    .filter_map(|(_, passed)| *passed)
                    .find(|passed| {
                        crate::generic_bindings::actual_type_is_erased(self.mir, *passed, &|own| {
                            caller.is_union_arm_param(own)
                        })
                    })
                    .map(TypeParamBinding::Concrete)
                    .or_else(|| unpinned(evidence.as_ref(), name))
            };
            found.push(self.type_argument(caller, name, binding));
        }
        if let Some(stated) = site.type_args {
            let declared = self.mir.own_type_params(function);
            let stated = stated.for_params(declared, &self.mir.types, &self.mir.symbols);
            for param in declared {
                let name = symbol(self.mir, param.name);
                if let Some(argument) = found.iter_mut().find(|found| found.parameter == name) {
                    argument.stated = stated.of(param.name).map(|value| match value {
                        TypeArgumentValue::Resolved(ty) => {
                            StatedArgument::Type(caller.type_view(ty))
                        }
                        TypeArgumentValue::Unresolved(reason) => {
                            StatedArgument::Unresolved(reason.name().to_owned())
                        }
                    });
                }
            }
        }
        for (name, asked) in self.destination_arguments(caller, body, call, site.dest) {
            let parameter = symbol(self.mir, name);
            if let Some(argument) = found.iter_mut().find(|known| known.parameter == parameter) {
                argument.destination = Some(asked.entered_at(&argument.ty));
            }
        }
        found
    }

    /// The type parameters `call`'s destination asks a wider type for: the type
    /// of `dest` itself, or of the one place a temporary's value goes to.
    fn destination_arguments(
        &self,
        caller: &FunctionEmitter<'_>,
        body: MirBody<'_>,
        call: StaticCall<'_>,
        dest: Option<LocalId>,
    ) -> Vec<(Symbol, DestinationArgument)> {
        let handed_to = || {
            dest.and_then(|local| destination_of(self.mir, body, caller.function.return_ty, local))
        };
        caller.as_destined(call, |destined| {
            let asked = |slot: TypeId| {
                let wider = wider_arguments(self.mir, destined, slot);
                (!wider.is_empty()).then(|| {
                    (
                        wider,
                        instance_at_destination(self.mir, destined, slot).err(),
                    )
                })
            };
            let Some((asked_for, kept)) = call
                .dest
                .and_then(asked)
                .or_else(|| handed_to().and_then(asked))
            else {
                return Vec::new();
            };
            asked_for
                .into_iter()
                .map(|(name, ty)| {
                    let view = caller.type_view(ty);
                    let argument = match kept {
                        None => DestinationArgument::Taken(view),
                        Some(why) => DestinationArgument::Kept {
                            wider: view,
                            reason: why.reason().to_owned(),
                        },
                    };
                    (name, argument)
                })
                .collect()
        })
    }

    /// The class type parameters a member's signature sees, bound from the
    /// receiver, or from the instance a constructor builds.
    fn class_arguments(
        &self,
        caller: &FunctionEmitter<'_>,
        function: &MirFunction,
        args: &[&Operand],
        dest_ty: Option<TypeId>,
    ) -> Vec<(Symbol, Option<TypeParamBinding>)> {
        let (class, instance) = match function.origin {
            HirOrigin::ClassMethod { class, .. } => (
                class,
                args.first()
                    .and_then(|receiver| caller.operand_ty(receiver).ok())
                    .and_then(|ty| caller.declaring_class_instantiation(function, ty)),
            ),
            HirOrigin::ClassConstructor { class, .. } => (class, dest_ty),
            HirOrigin::Body(_) | HirOrigin::ClassStaticMethod { .. } => return Vec::new(),
        };
        let names: Vec<Symbol> =
            crate::classes::find_class(self.mir, class).map_or_default(|declared| {
                declared
                    .type_params
                    .iter()
                    .map(|param| param.name)
                    .collect()
            });
        // What the instance's Rust type is spelled at, a type parameter of the
        // caller included (`Box_<T>`): `type_argument` reads what is erased.
        let passed = instance.and_then(|ty| match self.mir.types.get(ty) {
            Some(Type::Class { args: given, .. }) if given.len() == names.len() => Some(given),
            _ => None,
        });
        names
            .into_iter()
            .enumerate()
            .map(|(index, name)| {
                let binding = passed.and_then(|given| given.get(index));
                (name, binding.map(|ty| TypeParamBinding::Concrete(*ty)))
            })
            .collect()
    }

    /// A lifted type parameter at the binding a call gives it.
    fn type_argument(
        &self,
        caller: &FunctionEmitter<'_>,
        name: Symbol,
        binding: Option<TypeParamBinding>,
    ) -> TypeArgument {
        let ty = if let Some(TypeParamBinding::Concrete(ty)) = binding {
            caller.type_view(ty)
        } else {
            erased_view()
        };
        let cause = (ty.typedness == Typedness::Erased).then(|| {
            let parameter = symbol(self.mir, name);
            let why = match binding {
                Some(TypeParamBinding::Concrete(_)) => {
                    format!("the call passes it `{}`", ty.rust)
                }
                Some(TypeParamBinding::Erased) => "the argument that binds it is erased".to_owned(),
                Some(TypeParamBinding::Conflict { first, second }) => format!(
                    "arguments bind it to both `{}` and `{}`",
                    caller.type_view(first).rust,
                    caller.type_view(second).rust
                ),
                Some(TypeParamBinding::Unsupported(reason)) => {
                    format!("the call's arguments are not matched ({reason:?})")
                }
                Some(TypeParamBinding::Unbound) | None => {
                    "the call does not pin it, so its arguments are erased".to_owned()
                }
            };
            Cause::new(CauseStage::CallSite, format!("{parameter}: {why}"))
        });
        TypeArgument {
            parameter: symbol(self.mir, name),
            stated: None,
            destination: None,
            lifted: true,
            ty,
            cause,
        }
    }

    /// The function a body is emitted in.
    fn emitted_function(&self, owner: BodyOwner) -> Option<&MirFunction> {
        match owner {
            BodyOwner::Function(id) => self.mir.function(id),
            BodyOwner::Closure(id) => self
                .owners
                .get(&id)
                .and_then(|index| self.mir.functions.get(*index)),
        }
    }

    /// A body's name in the report.
    fn body_name(&self, owner: BodyOwner) -> String {
        match owner {
            BodyOwner::Function(id) => self.mir.function(id).map_or_else(
                || "<anonymous>".to_owned(),
                |function| function_name(self.mir, function),
            ),
            BodyOwner::Closure(id) => {
                let name = self
                    .mir
                    .closure(id)
                    .and_then(|closure| closure.name)
                    .map_or_else(|| "closure".to_owned(), |name| symbol(self.mir, name));
                self.emitted_function(owner).map_or_else(
                    || format!("{name}#{}", id.0),
                    |function| format!("{name}#{} in {}", id.0, function_name(self.mir, function)),
                )
            }
        }
    }
}

/// Where the declaration of the parameter of `body` named at `name` can reach:
/// up to the next thing the body knows the position of.
fn declaration(body: MirBody<'_>, name: Span) -> Option<Span> {
    let end = body
        .locals
        .iter()
        .map(|local| local.span)
        .chain(body.blocks.iter().map(|block| block.span))
        .filter(|span| span.file == name.file && span.start > name.start)
        .map(|span| span.start)
        .min()?;
    Some(Span::new(name.file, name.start, end))
}

/// The evidence for a parameter the call did not pin. A concrete one was still
/// not used: another parameter, a callback or the return kept the call from
/// being pinned as a whole.
fn unpinned(evidence: Option<&CalleeTypeParamBindings>, name: Symbol) -> Option<TypeParamBinding> {
    match evidence?.get(name)? {
        TypeParamBinding::Concrete(_) => None,
        weak @ (TypeParamBinding::Erased
        | TypeParamBinding::Unbound
        | TypeParamBinding::Conflict { .. }
        | TypeParamBinding::Unsupported(_)) => Some(weak),
    }
}

/// The name of a signature's result slot.
const RESULT: &str = "<result>";

/// The erased carrier.
fn erased_view() -> TypeView {
    TypeView {
        rust: CARRIER.to_owned(),
        typedness: Typedness::Erased,
    }
}

/// What stands for a type the emitter refused to render.
fn unrendered(error: EmitError) -> String {
    format!("<{error}>")
}

/// [`unrendered`] as a view; the metric classifies such a type as erased.
fn unrendered_view(error: EmitError) -> TypeView {
    TypeView {
        rust: unrendered(error),
        typedness: Typedness::Erased,
    }
}

impl FunctionEmitter<'_> {
    /// `ty` as this function's Rust spells it.
    fn type_view(&self, ty: TypeId) -> TypeView {
        TypeView {
            rust: self
                .lexical_rust_type(ty, false)
                .map_or_else(unrendered, crate::rust::RustType::into_string),
            typedness: self.typedness_of(ty),
        }
    }

    /// The type of `operand` as this function's Rust spells it.
    fn operand_view(&self, operand: &Operand) -> TypeView {
        self.operand_ty(operand)
            .map_or_else(unrendered_view, |ty| self.type_view(ty))
    }
}

/// How MIR spells the call.
const fn call_kind(callable: Callable<'_>) -> CallKind {
    match callable {
        Callable::Static(_) => CallKind::Static,
        Callable::BaseInit(_) => CallKind::BaseConstructor,
        Callable::Builtin(_) => CallKind::Builtin,
        Callable::Operation(_) => CallKind::Operation,
        Callable::Indirect(_) => CallKind::Indirect,
        Callable::Closure(_) => CallKind::Closure,
        Callable::ClosureSpread(_) => CallKind::ClosureSpread,
        Callable::ClosureRest(_) => CallKind::ClosureRest,
        Callable::ErasedFunctionMethod(_) => CallKind::ErasedFunctionMethod,
        Callable::BoundMethod { .. } => CallKind::BoundMethod,
        Callable::UnionMethod { .. } => CallKind::UnionMethod,
        Callable::OptionalMethod { .. } => CallKind::OptionalMethod,
        Callable::Construct(_) | Callable::ConstructLike(_) => CallKind::Construct,
    }
}

/// A symbol's text.
fn symbol(mir: &Mir, name: Symbol) -> String {
    mir.symbols.get(name).unwrap_or("?").to_owned()
}

/// A function's name, a member's with its class.
fn function_name(mir: &Mir, function: &MirFunction) -> String {
    match function.origin {
        HirOrigin::Body(_) => symbol(mir, function.name),
        HirOrigin::ClassConstructor { class, .. } => format!("new {}", symbol(mir, class)),
        HirOrigin::ClassMethod { class, method, .. }
        | HirOrigin::ClassStaticMethod { class, method, .. } => {
            format!("{}.{}", symbol(mir, class), symbol(mir, method))
        }
    }
}

/// A local's name.
fn local_name(mir: &Mir, kind: LocalKind) -> String {
    match kind {
        LocalKind::Param {
            symbol: Some(name), ..
        }
        | LocalKind::UserBinding(name) => symbol(mir, name),
        LocalKind::Param { symbol: None } | LocalKind::Temp => "_".to_owned(),
    }
}

/// The variant name of a value whose `Debug` form starts with it, without
/// formatting the rest.
#[expect(
    clippy::use_debug,
    reason = "the variant's name in a diagnostic, which only its derived `Debug` spells"
)]
fn variant_name(value: &impl std::fmt::Debug) -> String {
    /// Keeps the leading identifier and stops the formatting after it.
    struct Leading(String);
    impl std::fmt::Write for Leading {
        fn write_str(&mut self, text: &str) -> std::fmt::Result {
            for ch in text.chars() {
                if !ch.is_alphanumeric() && ch != '_' {
                    return Err(std::fmt::Error);
                }
                self.0.push(ch);
            }
            Ok(())
        }
    }
    let mut leading = Leading(String::new());
    let _stopped_early = write!(leading, "{value:?}");
    leading.0
}

/// Finds the closure a function value holds, when only one can be there.
struct FunctionValues<'mir> {
    /// The program.
    mir: &'mir Mir,
    /// The body creating each closure.
    creators: HashMap<ClosureId, BodyOwner>,
    /// How many times each local of each body is written, counting the writes
    /// a closure makes through a capture of it.
    writes: HashMap<(BodyOwner, LocalId), usize>,
}

impl<'mir> FunctionValues<'mir> {
    /// Index the program.
    fn new(mir: &'mir Mir) -> Self {
        let mut creators = HashMap::new();
        let mut writes: HashMap<(BodyOwner, LocalId), usize> = HashMap::new();
        for body in mir.bodies() {
            for (local, count) in body.view().assignment_counts() {
                writes.insert((body.owner, local), count);
            }
            for statement in body.blocks.iter().flat_map(|block| &block.statements) {
                if let Some(Rvalue::Closure { id, .. }) = statement.value() {
                    creators.insert(*id, body.owner);
                }
            }
        }
        // A write through a capture reaches the enclosing local, level by level.
        let captured = |closure: &'mir MirClosure| {
            closure
                .captures
                .iter()
                .filter_map(|capture| Some((capture.target_local?, capture.source_local)))
        };
        let mut reached: HashSet<(ClosureId, LocalId)> = HashSet::new();
        let mut changed = true;
        while changed {
            changed = false;
            for closure in &mir.closures {
                let Some(creator) = creators.get(&closure.id) else {
                    continue;
                };
                for (inner, outer) in captured(closure) {
                    let written = writes
                        .get(&(BodyOwner::Closure(closure.id), inner))
                        .is_some_and(|count| *count > 0);
                    if written && reached.insert((closure.id, inner)) {
                        let total = writes.entry((*creator, outer)).or_default();
                        *total = total.saturating_add(1);
                        changed = true;
                    }
                }
            }
        }
        Self {
            mir,
            creators,
            writes,
        }
    }

    /// The closure `function_value` holds in the body `body_owner`, or where it comes from
    /// when that does not say.
    fn definition(
        &self,
        body_owner: BodyOwner,
        function_value: &Operand,
    ) -> Result<ClosureId, String> {
        /// Copies and captures followed before giving up.
        const MAX_STEPS: usize = 64;
        let mut owner = body_owner;
        let mut value = function_value;
        // The capture followed last, as an operand of the enclosing body.
        let mut captured;
        for _ in 0..MAX_STEPS {
            let local = match value.place() {
                Some(Place::Local(local)) => *local,
                Some(Place::Field { field, .. }) => {
                    return Err(format!(
                        "read from the field `{}`",
                        symbol(self.mir, *field)
                    ));
                }
                Some(Place::Index { .. }) => return Err("read from an element".to_owned()),
                Some(Place::Global { .. }) => return Err("read from a module variable".to_owned()),
                None => return Err("a constant".to_owned()),
            };
            let body = self
                .mir
                .body(owner)
                .ok_or_else(|| "a body MIR does not define".to_owned())?;
            let writes = self.writes.get(&(owner, local)).copied().unwrap_or(0);
            if body.params.contains(&local) {
                return Err("a parameter".to_owned());
            }
            if let Some(capture) = body
                .captures
                .iter()
                .find(|capture| capture.target_local == Some(local))
            {
                let BodyOwner::Closure(closure) = owner else {
                    return Err("a capture outside a closure".to_owned());
                };
                owner = *self
                    .creators
                    .get(&closure)
                    .ok_or_else(|| "a capture of a closure nothing creates".to_owned())?;
                captured = Operand::Copy(Place::Local(capture.source_local));
                value = &captured;
                continue;
            }
            if writes != 1 {
                return Err("a variable assigned more than once".to_owned());
            }
            match written_by(body, local) {
                Some(Written::Value(Rvalue::Closure { id, .. })) => return Ok(*id),
                // Binding a receiver and converting to another function type
                // wrap the same implementation.
                Some(Written::Value(
                    Rvalue::Use(source)
                    | Rvalue::BindThis { callee: source, .. }
                    | Rvalue::BindOwnThis { callee: source }
                    | Rvalue::UnknownCast { value: source, .. },
                )) => value = source,
                Some(Written::Value(Rvalue::GlobalGet { .. })) => {
                    return Err("read from a module variable".to_owned());
                }
                Some(Written::Value(operation)) => {
                    return Err(format!("the result of {}", variant_name(operation)));
                }
                Some(Written::Call(callee)) => {
                    return Err(match callee {
                        Callee::Static(id, _) => self.mir.function(*id).map_or_else(
                            || "returned by a call".to_owned(),
                            |function| {
                                format!("returned by `{}`", function_name(self.mir, function))
                            },
                        ),
                        Callee::Op(operation, _) => {
                            format!("the result of {}", variant_name(operation))
                        }
                        Callee::Indirect(_) | Callee::Builtin(_) | Callee::BaseInit(_) => {
                            "returned by a call".to_owned()
                        }
                    });
                }
                Some(Written::Await) => return Err("an awaited value".to_owned()),
                None => return Err("a caught or host value".to_owned()),
            }
        }
        Err("a chain of copies too long to follow".to_owned())
    }
}

/// What writes a local.
enum Written<'mir> {
    /// An assignment of this value.
    Value(&'mir Rvalue),
    /// The result of a call.
    Call(&'mir Callee),
    /// The result of an await.
    Await,
}

/// The first write of `local` in `body`.
fn written_by(body: MirBody<'_>, local: LocalId) -> Option<Written<'_>> {
    body.blocks.iter().find_map(|block| {
        block
            .statements
            .iter()
            .find(|statement| {
                statement.defs() == Some(local) && !matches!(statement, Statement::StorageLive(_))
            })
            .and_then(|statement| statement.value().map(Written::Value))
            .or_else(|| match &block.terminator {
                Some(Terminator::Call { callee, dest, .. }) if *dest == local => {
                    Some(Written::Call(callee))
                }
                Some(Terminator::Await { dest, .. }) if *dest == local => Some(Written::Await),
                _ => None,
            })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_variant_is_named_without_its_fields() {
        assert_eq!(variant_name(&Some("x(y)")), "Some");
        assert_eq!(variant_name(&CallKind::ClosureRest), "ClosureRest");
    }
}
