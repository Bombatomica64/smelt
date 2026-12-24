//! `Map` and `Set` as base classes.
//!
//! `class Registry extends Map<string, Row>` needs a base with a constructor,
//! fields and methods, which the built-in container types do not have. The base
//! is an ordinary generic class that holds the container and forwards to it,
//! written in TypeScript (`containers.ts`) and lowered like any other module,
//! once, before the first module that extends one. Everything a subclass does
//! with its base (overriding, `super`, inherited members, being passed on as
//! its base) is then what it does with a class of the program.

use oxc::ast::ast::{Class, Expression, Program};
use oxc::ast_visit::{Visit, walk};
use smelt_hir::{FileId, Symbol};

use super::{HirCtx, ModuleBuilder, SmeltError};
use crate::context::QualifiedExport;

/// The module declaring the base classes.
const SOURCE: &str = include_str!("containers.ts");

/// The path the module is lowered under.
const PATH: &str = "smelt/containers.ts";

/// The file of its spans, which no file of the program has.
const FILE: FileId = FileId(u32::MAX);

/// Each global container and the class that stands for it in an `extends`
/// clause.
const CONTAINERS: [(&str, &str); 2] = [("Map", "SmeltMapObject"), ("Set", "SmeltSetObject")];

/// The class that stands for the global `name` in an `extends` clause.
fn container_class(name: &str) -> Option<&'static str> {
    CONTAINERS
        .iter()
        .find(|(global, _)| *global == name)
        .map(|(_, class)| *class)
}

/// Finds a class that names `Map` or `Set` as its base.
#[derive(Default)]
struct ContainerBases {
    /// Whether one was found.
    found: bool,
}

impl<'a> Visit<'a> for ContainerBases {
    fn visit_class(&mut self, class: &Class<'a>) {
        self.found |= class.heritage.as_ref().is_some_and(|heritage| {
            matches!(&heritage.expression, Expression::Identifier(base) if container_class(&base.name).is_some())
        });
        walk::walk_class(self, class);
    }
}

/// Lower the base classes if a class of `program` extends one of them and no
/// module before it did.
///
/// # Errors
///
/// Returns the errors of lowering the built-in module.
pub(in crate::lowering) fn declare_container_classes(
    program: &Program<'_>,
    ctx: &mut HirCtx,
) -> Result<(), Vec<SmeltError>> {
    if ctx.container_classes_declared {
        return Ok(());
    }
    let mut bases = ContainerBases::default();
    bases.visit_program(program);
    if !bases.found {
        return Ok(());
    }
    ctx.container_classes_declared = true;
    super::record_module_declarations(SOURCE, FILE, PATH, ctx);
    super::predeclare_type_declarations_with_path(SOURCE, FILE, PATH, ctx)?;
    let lowered = super::to_hir_with_path(SOURCE, FILE, PATH, ctx)?;
    for (global, class) in CONTAINERS {
        let symbol = ctx.krate.symbols.intern(class);
        ctx.krate
            .container_classes
            .push((symbol, global.to_owned()));
    }
    // It only declares: nothing of it runs.
    if let Some(module) = ctx
        .krate
        .modules
        .iter_mut()
        .find(|module| module.id == lowered)
    {
        "smelt_containers".clone_into(&mut module.name);
        module.body = None;
    }
    Ok(())
}

impl ModuleBuilder<'_> {
    /// The base class an `extends` clause naming `name` means, when `name` is
    /// the global `Map` or `Set`.
    pub(in crate::lowering) fn container_base(&mut self, name: &str) -> Option<Symbol> {
        let class = container_class(name)?;
        if self.classes.is_known(name) || self.names_import_value(name) {
            return None;
        }
        // Its members are found under its own name, as an imported class's are.
        let declared = QualifiedExport {
            module: self.ctx.module_key(PATH),
            name: class.to_owned(),
        };
        self.bind_declaration(&declared, class);
        Some(self.ctx.krate.symbols.intern(class))
    }
}
