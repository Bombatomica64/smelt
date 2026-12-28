//! The ordered prepasses of module lowering, as a typestate, and the export
//! publication that closes a lowered module.
//!
//! Lowering a module's statements needs a stack of module-wide facts that are
//! each computed from the ones before: host imports can only be classified
//! once every import is read and the module is known to be a test module or
//! not; signatures can only be lowered once the module's own type names
//! shadow the global ones and its class names are pending; a function body can
//! only be lowered once every signature it may call is predeclared. Moving one
//! of these steps would still compile and break resolution silently, which is
//! why the order lives in one place.
//!
//! Each phase here consumes the token the previous one returned and returns
//! the next. The tokens have a private field, so only the phase that precedes
//! them can make one: calling a phase out of order — or skipping one — is a
//! compile error. The individual passes a phase runs are called from that
//! phase only.

use std::collections::HashSet;

use oxc::ast::ast::{Program, Statement};
use oxc::span::GetSpan;
use smelt_hir::Module;

use super::super::support::implemented_function_names;
use super::ModuleBuilder;
use crate::SmeltError;
use crate::module_graph::ModuleRecord;

/// Every import declaration has been read; host imports are still pending.
pub(in crate::lowering) struct ImportsRead {
    /// Unforgeable outside this module.
    _sealed: (),
}

/// Module-wide facts the phases establish and later lowering reads.
pub(in crate::lowering) struct ModuleFacts {
    /// Names of functions the module implements (overload signatures of these
    /// are not lowered on their own).
    pub(in crate::lowering) implemented_functions: HashSet<String>,
}

/// Host imports are classified and the module's own type names shadow the
/// global ones; type aliases, enums and module globals are declared.
pub(in crate::lowering) struct ModuleTypesDeclared {
    /// Facts established so far.
    facts: ModuleFacts,
    /// Unforgeable outside this module.
    _sealed: (),
}

/// Mutable and class-value module globals are lifted to slots.
pub(in crate::lowering) struct ModuleBindingsCollected {
    /// Facts established so far.
    facts: ModuleFacts,
    /// Module bindings read from a separately lowered body.
    item_reads: HashSet<String>,
    /// Unforgeable outside this module.
    _sealed: (),
}

/// Class and interface names are pending, and class type-parameter defaults
/// and constructor parameter types are readable.
pub(in crate::lowering) struct ClassScopeDeclared {
    /// Facts established so far.
    facts: ModuleFacts,
    /// Module bindings read from a separately lowered body.
    item_reads: HashSet<String>,
    /// Unforgeable outside this module.
    _sealed: (),
}

/// Every function signature, overload, type predicate and function static
/// property is declared: bodies may now be lowered.
pub(in crate::lowering) struct SignaturesDeclared {
    /// Unforgeable outside this module.
    _sealed: (),
}

impl ModuleBuilder<'_> {
    /// Phases 1, 2 and 4 for a module whose own lowering comes later
    /// (`import_cycles`): everything a signature of it reads, and no item.
    pub(super) fn declare_early_scope(&mut self, program: &Program<'_>) -> ModuleFacts {
        let mut module = self.empty_module();
        let imports = self.read_imports(program, &mut module);
        // An import of a crate module that has not lowered is no host import.
        let mut pending = std::mem::take(&mut self.pending_host_imports);
        pending.retain(|import| {
            self.ctx
                .module_graph
                .resolve_specifier(&self.module_key, &import.module)
                .is_none()
        });
        self.pending_host_imports = pending;
        // The module declares no item here, so its own bindings stay unbound.
        self.pending_self_imports.clear();
        let types = self.declare_module_types(program, imports);
        let bindings = ModuleBindingsCollected {
            facts: types.facts,
            item_reads: HashSet::new(),
            _sealed: (),
        };
        self.declare_class_scope(program, bindings).facts
    }

    /// Phase 1: read every import declaration of the module.
    pub(in crate::lowering) fn read_imports(
        &mut self,
        program: &Program<'_>,
        module: &mut Module,
    ) -> ImportsRead {
        for statement in &program.body {
            if let Statement::ImportDeclaration(import) = statement {
                self.anchor_top_level_statement(
                    self.span(statement.span().start, statement.span().end),
                );
                self.import_declaration(import, module);
            }
        }
        // A namespace the module declares is read as an imported one is.
        let namespaces = self
            .ctx
            .module_graph
            .module(&self.module_key)
            .into_iter()
            .flat_map(ModuleRecord::own_namespaces)
            .map(str::to_owned)
            .collect::<Vec<_>>();
        for path in namespaces {
            self.imports.mark_namespace(path);
        }
        // An exported second name of an imported class is the class, read
        // as an import of it is (`names_class_in_time`).
        for (alias, class) in self.imported_class_aliases(program) {
            self.bind_declaration(&class, &alias);
        }
        ImportsRead { _sealed: () }
    }

    /// Phase 2: classify the host imports and declare the module's own type
    /// names, type aliases, enums and globals.
    pub(in crate::lowering) fn declare_module_types(
        &mut self,
        program: &Program<'_>,
        _imports: ImportsRead,
    ) -> ModuleTypesDeclared {
        let test_module = self.is_test_tier_program(program);
        self.test_tier_module = test_module;
        if test_module {
            self.mark_ambient_test_builtins(program);
        }
        self.classify_pending_host_imports(test_module);
        let implemented_functions = implemented_function_names(program);
        self.shadow_cross_module_overloads(&implemented_functions);
        // Declared before any type reference is lowered (the alias predeclaration
        // below is the first), so a module type that shares a global lib type's
        // spelling shadows it everywhere in the module; see
        // `ModuleBuilder::source_shadows_global`.
        self.types
            .declare_module_type_names(Self::program_type_declaration_names(program));
        self.predeclare_type_items(program, |_| true);
        self.collect_module_enums(program);
        self.collect_module_globals(program);
        ModuleTypesDeclared {
            facts: ModuleFacts {
                implemented_functions,
            },
            _sealed: (),
        }
    }

    /// Phase 3: lift module bindings that separately lowered bodies read into
    /// module slots.
    pub(in crate::lowering) fn collect_module_bindings(
        &mut self,
        program: &Program<'_>,
        module: &mut Module,
        errors: &mut Vec<SmeltError>,
        types: ModuleTypesDeclared,
    ) -> ModuleBindingsCollected {
        // Every module binding a separately lowered body reads — a hoisted
        // item, a replayed const initializer, or a module slot's own
        // initializer function — has no module-body local to read through.
        // Each one must resolve to a provably identical folded value or to a
        // module slot; see `collect_item_context_reads`.
        let mut item_reads = Self::collect_item_context_reads(program, self.test_tier_module);
        // An importer reads an exported binding from its own functions. `export
        // const` declares its items itself; a name a specifier exports (`const x
        // = f(); export { x }`) is reached through its slot.
        item_reads.extend(self.specifier_exported_names(program));
        // So does a module an import cycle lowered before this one.
        item_reads.extend(self.reserved_names());
        // An import of the module's own export is another name for the
        // declaration's binding: reading it is reading the binding.
        self.add_self_import_targets(&mut item_reads);
        // The walk over the whole program (`analyze_program`), or, for a
        // module lowered without one, over the module alone.
        self.assignment_proofs = self
            .ctx
            .assignment_proofs
            .get(&self.module_key)
            .cloned()
            .unwrap_or_else(|| crate::lowering::absent_reads::module_proofs(program, &self.source));
        self.collect_declared_slots(program, &item_reads, module);
        self.collect_mutable_globals(program, &item_reads, module, errors);
        self.forget_lifted_const_collections();
        // The bindings only a test module's tests and hooks read: their slot
        // must be one an item context can evaluate, or they keep the per-test
        // replay they had (`collect_class_value_globals`).
        let test_only_reads = if self.test_tier_module {
            let base = Self::collect_item_context_reads(program, false);
            item_reads.difference(&base).cloned().collect()
        } else {
            HashSet::new()
        };
        self.collect_class_value_globals(program, &item_reads, &test_only_reads, module);
        ModuleBindingsCollected {
            facts: types.facts,
            item_reads,
            _sealed: (),
        }
    }

    /// Phase 4: make the module's class and interface names pending, with the
    /// class type surfaces signatures need.
    pub(in crate::lowering) fn declare_class_scope(
        &mut self,
        program: &Program<'_>,
        bindings: ModuleBindingsCollected,
    ) -> ClassScopeDeclared {
        // A module top-level `function Foo(){ this.a = … }` used with `new Foo()`,
        // `x instanceof Foo`, or `Foo.prototype.m = …` is a JavaScript
        // constructor function, not a plain function. Both name sets are handed
        // to the registry in one call, before any function item is predeclared:
        // it treats every constructor-function name as a pending class name so a
        // `new Foo()` lowered before the synthesis still resolves nominally, and
        // `predeclare_function_item` skips the names it reports.
        self.classes.declare_module_scope(
            Self::program_class_names(program),
            Self::module_constructor_function_names(program),
        );
        self.interfaces.declare_module_scope(
            Self::program_interface_names(program),
            crate::lowering::decls::empty_interfaces::empty_interfaces(program),
        );
        // Class TYPE parameters — and in particular their DEFAULTS — have to be
        // readable before any signature is lowered: the forward-function-type
        // and predeclaration passes below lower type references while no class
        // item exists yet, and a reference that omits defaulted trailing
        // arguments must still take them. Runs after the class name scope is
        // declared so each declaration is recorded under the symbol a later
        // reference resolves to.
        self.collect_class_type_parameter_defaults(program);
        self.collect_class_constructor_param_types(program);
        ClassScopeDeclared {
            facts: bindings.facts,
            item_reads: bindings.item_reads,
            _sealed: (),
        }
    }

    /// Phase 5: declare every signature a body may call, then refine what
    /// could only be typed once they exist. Returns the facts the statement
    /// lowering reads, with the token that allows it.
    pub(in crate::lowering) fn declare_signatures(
        &mut self,
        program: &Program<'_>,
        errors: &mut Vec<SmeltError>,
        scope: ClassScopeDeclared,
    ) -> (SignaturesDeclared, ModuleFacts) {
        let ClassScopeDeclared {
            facts, item_reads, ..
        } = scope;
        self.collect_overload_signatures(program, &facts.implemented_functions);
        self.collect_forward_function_types(program, &facts.implemented_functions);
        self.predeclare_function_items(program, &facts.implemented_functions, errors);
        self.declare_module_class_fields(program);
        self.declare_class_shells(program, &Self::classes_read_above(program), errors);
        self.predeclare_interfaces(program);
        // Type predicates carried by arrows, predicate-typed variables and class
        // methods are recorded before any body is lowered, like the function
        // declarations' own (`predeclare_function_item`), so a hoisted body
        // calling one declared further down still narrows through it.
        self.collect_type_predicate_signatures(program);
        // `collect_module_globals` ran before any function item existed, so an
        // unannotated `const x = makeX()` could not resolve its callee and was
        // recorded `Unknown`. With every function signature declared, those bindings
        // are typed again from their initializers.
        self.refine_unknown_module_global_types(program, &item_reads);
        // Static properties on function declarations (`partial.placeholder = …`)
        // are collected as a PREPASS, right after the function items they hang off
        // are predeclared and before any body is lowered. A function's own body
        // routinely reads its own static — es-toolkit `partial` passes
        // `partial.placeholder` to its implementation — which is a forward
        // reference to a statement that appears after the declaration, so
        // collecting these in source order would leave that read unresolved.
        self.collect_function_static_properties(program, errors);
        (SignaturesDeclared { _sealed: () }, facts)
    }

    /// Closing step: publish the module's exported bindings, and list the functions
    /// that only the module can call.
    ///
    /// Takes the [`SignaturesDeclared`] token by value, the last use of the
    /// typestate: a binding is read off the module scope once everything the
    /// module declares is in it, so this runs once, after the signature phase
    /// and the statement lowering that follows it.
    pub(in crate::lowering) fn record_module_exports(
        &mut self,
        program: &Program<'_>,
        module: &Module,
        _lowered: SignaturesDeclared,
    ) {
        self.publish_module_bindings(&module.items);
        self.record_private_functions(program, &module.items);
    }
}
