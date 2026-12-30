//! Use the argument types of calls to the same class to fill missing
//! constructor parameters. Each instance has one field layout, so all calls
//! must agree. Keep the defining file's offsets even for an imported class.

use super::{
    HasType, HashMap, Ranged, ResolvedModuleTypes, SemanticModel, Stmt, Type, TypeCollector,
};
use ruff_python_ast::{Expr, ExprCall};

/// The declaration and what callers supplied for each unannotated parameter.
struct Constructor<'db> {
    /// Index in the program's source list.
    file: usize,
    /// Only parameters without a written type, excluding the receiver.
    parameters: Vec<Parameter<'db>>,
}

/// A slot as seen by a caller of the class.
struct Parameter<'db> {
    /// Byte offset in the defining file.
    offset: u32,
    /// A keyword-only parameter has no position.
    position: Option<usize>,
    /// A positional-only parameter cannot be passed by name.
    keyword: Option<String>,
    /// Resolve the default in the class's module, never in the caller's.
    default: Option<Type<'db>>,
    /// Distinct argument types. An unknown argument prevents inference.
    supplied: std::collections::HashSet<Option<String>>,
}

/// Keys are ty bindings, never the spelling used at a call site.
#[derive(Default)]
#[expect(
    clippy::redundant_pub_crate,
    reason = "the parent type collector needs this internal type, but it is not part of the public API"
)]
pub(crate) struct Constructors<'db>(HashMap<Type<'db>, Constructor<'db>>);

impl<'db> Constructors<'db> {
    /// Index ordinary constructors before visiting any callers.
    pub(super) fn index(&mut self, file: usize, model: &SemanticModel<'db>, body: &[Stmt]) {
        for stmt in body {
            let Stmt::ClassDef(class) = stmt else {
                continue;
            };
            let Some(init) = class.body.iter().rev().find_map(|member| match member {
                Stmt::FunctionDef(method) if method.name.as_str() == "__init__" => Some(method),
                _ => None,
            }) else {
                continue;
            };
            if !init.decorator_list.is_empty() {
                continue;
            }
            let params = &init.parameters;
            let positional = params.posonlyargs.len().saturating_add(params.args.len());
            let parameters: Vec<_> = params
                .iter_non_variadic_params()
                .enumerate()
                .skip(1)
                .filter(|(_, param)| param.annotation().is_none())
                .map(|(index, param)| Parameter {
                    offset: param.parameter.start().to_u32(),
                    position: (index < positional).then(|| index.saturating_sub(1)),
                    keyword: (index >= params.posonlyargs.len()).then(|| param.name().to_string()),
                    default: param
                        .default
                        .as_deref()
                        .and_then(|expr| expr.inferred_type(model)),
                    supplied: std::collections::HashSet::new(),
                })
                .collect();
            if !parameters.is_empty()
                && let Some(key @ Type::ClassLiteral(_)) = class.inferred_type(model)
            {
                self.0.insert(key, Constructor { file, parameters });
            }
        }
    }

    /// The binding type and a written annotation always take precedence.
    pub(super) fn finish(self, db: &'db super::SmeltTyDb, modules: &mut [ResolvedModuleTypes]) {
        let environment = super::ProgramEnvironment::from_program(db.program());
        for constructor in self.0.into_values() {
            if let Some(module) = modules.get_mut(constructor.file) {
                for mut param in constructor.parameters {
                    // With no visible callers the default is the only evidence.
                    // An unknown argument blocks this fallback.
                    if param.supplied.is_empty()
                        && let Some(default) = param.default
                    {
                        param
                            .supplied
                            .insert(super::displayable_type(db, &environment, default));
                    }
                    if param.supplied.len() == 1
                        && let Some(Some(ty)) = param.supplied.into_iter().next()
                    {
                        module.param_types.entry(param.offset).or_insert(ty);
                    }
                }
            }
        }
    }
}

impl TypeCollector<'_, '_> {
    /// Bind positional and named arguments, excluding the implicit receiver.
    pub(super) fn record_constructor(&mut self, call: &ExprCall) {
        if self.constructors.0.is_empty() {
            return;
        }
        let Some(key) = call.func.inferred_type(self.model) else {
            return;
        };
        let Some(constructor) = self.constructors.0.get_mut(&key) else {
            return;
        };
        let args = &call.arguments;
        let unpacked = args.args.iter().any(Expr::is_starred_expr)
            || args.keywords.iter().any(|kw| kw.arg.is_none());
        for param in &mut constructor.parameters {
            let argument = param.position.and_then(|i| args.args.get(i)).or_else(|| {
                args.find_keyword(param.keyword.as_deref()?)
                    .map(|kw| &kw.value)
            });
            let supplied = match argument {
                _ if unpacked => None,
                Some(expr) => expr.inferred_type(self.model),
                None => param.default,
            };
            let spelling =
                supplied.and_then(|ty| super::displayable_type(self.db, self.environment, ty));
            param.supplied.insert(spelling);
        }
    }
}
