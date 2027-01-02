//! `ModuleBuilder` construction: the builder's initial state.

use super::super::state::class_registry::ClassRegistry;
use super::super::state::const_registry::ConstRegistry;
use super::super::state::fn_ctx::FnCtx;
use super::super::state::function_registry::FunctionRegistry;
use super::super::state::import_scope::ImportScope;
use super::super::state::interface_registry::InterfaceRegistry;
use super::super::state::local_scope::LocalScope;
use super::super::state::lowering_mode::UnknownIndexAccess;
use super::super::state::type_scope::TypeScope;
use super::super::{InitializerLowering, ModuleBuilder, SourceTrust, SpecializationData};
use crate::HirCtx;
use oxc::ast::ast::Program;
use smelt_hir::{FileId, Span};
use std::collections::{HashMap, HashSet};

impl<'ctx> ModuleBuilder<'ctx> {
    /// Create a new module builder.
    pub(in crate::lowering) fn new(
        file_id: FileId,
        path: String,
        source: String,
        ctx: &'ctx mut HirCtx,
        specialization: Option<SpecializationData>,
        excluded_modules: Vec<String>,
    ) -> Self {
        let module_key = ctx.module_key(&path);
        let recursive_literals = ctx
            .module_graph
            .recursive_aliases()
            .literals_of(&module_key);
        let type_alias_fields = ctx.type_alias_fields.clone();
        let interface_extends = ctx.interface_extends.clone();
        let interface_index_values = ctx.interface_index_values.clone();
        let class_index_values = ctx.class_index_values.clone();
        let interface_call_signatures = ctx.interface_call_signatures.clone();
        let interface_construct_signatures = ctx.interface_construct_signatures.clone();
        let callable_fields = ctx.callable_fields.clone();
        let callable_object_aliases = ctx.callable_object_aliases.clone();
        let unknown_index_access =
            UnknownIndexAccess::for_module(Self::is_declaration_type_test_path(&path));
        let mut builder = Self {
            test_tier_module: false,
            file_id,
            path,
            module_key,
            source,
            ctx,
            scope: LocalScope::default(),
            module_globals: HashMap::new(),
            ambient_value_declarations: HashSet::new(),
            initializer_lowering: InitializerLowering::Value,
            mutable_global_items: HashMap::new(),
            items: HashMap::new(),
            imports: ImportScope::default(),
            conditional_bases: HashMap::new(),
            conditional_classes: HashMap::new(),
            forced_class_name: None,
            switch_break_label: None,
            classes: ClassRegistry::new(class_index_values),
            interfaces: InterfaceRegistry::new(
                interface_extends,
                interface_index_values,
                interface_call_signatures,
                interface_construct_signatures,
            ),
            types: TypeScope::new(type_alias_fields, callable_fields, callable_object_aliases),
            current_class: None,
            private_scopes: Vec::new(),
            tested_private_class: None,
            this_type: None,
            static_initializer_class: None,
            stage: super::super::Stage::Items,
            only_declared: Vec::new(),
            unmarked_bindings: std::collections::BTreeSet::new(),
            enums_by_symbol: HashMap::new(),
            static_method_this: None,
            super_setters: HashMap::new(),
            class_static_blocks: HashMap::new(),
            decorated_slots: crate::lowering::decorators::SlotTypes::default(),
            lowering_evaluation_statics: None,
            fn_ctx: FnCtx::default(),
            array_view_receivers: Vec::new(),
            pinned_nodes: Vec::new(),
            erased_chain_receivers: 0,
            claimed_optional_calls: Vec::new(),
            keep_enclosing_this: false,
            asymmetric_matchers_lowered: 0,
            presence_tests: super::super::presence_tested_locals::PresenceTests::default(),
            any_written_bindings: HashSet::new(),
            any_written_returns: HashSet::new(),
            hoisted_return_signatures: HashMap::new(),
            unchecked_params: HashSet::new(),
            open_callback_arguments: HashSet::new(),
            open_record_callbacks: HashMap::new(),
            function_names: HashMap::new(),
            required_members: crate::lowering::assertion_views::RequiredMembers::default(),
            optional_receivers: HashSet::new(),
            claimed_by_caller: HashSet::new(),
            test_counts_assertions: false,
            test_plan: crate::lowering::testing::TestPlanBuilder::default(),
            defining_local_functions: Vec::new(),
            unknown_index_access,
            object_namespaces: crate::context::Published::default(),
            consts: ConstRegistry::default(),
            functions: FunctionRegistry::default(),
            specialization,
            pending_host_imports: Vec::new(),
            pending_self_imports: Vec::new(),
            overload_body_items: Vec::new(),
            kept_return: None,
            waiting_instances: HashMap::new(),
            waiting_overloads: Vec::new(),
            settled_slots: HashMap::new(),
            instance_wants: None,
            named_accesses: Vec::new(),
            key_parameters: HashMap::new(),
            lowered: crate::lowering::decls::overload_bodies::LoweredBody::Declaration,
            lifted_functions: HashSet::new(),
            unsettled_calls: (Vec::new(), 0..0),
            own_generics: HashSet::new(),
            excluded_modules,
            ts_facts: None,
            trust: SourceTrust::Unchecked,
            int32_type_depth: 0,
            indexed_access_mode: crate::lowering::ty::deferred_index::IndexedAccessMode::Erase,
            tuple_rest_arrows: HashMap::new(),
            type_param_owners: HashMap::new(),
            receiver_frames: Vec::new(),
            kept_receivers: Vec::new(),
            iterated_constants: HashMap::new(),
            enum_folding_scope: None,
            source_facts: super::super::source_facts::SourceFacts::default(),
            literal_record_uses: super::super::literal_record_uses::LiteralRecordUses::default(),
            empty_literal_lowering: super::super::EmptyLiteralLowering::OpenType,
            recursive_literals,
            unnarrowed_reads: HashSet::new(),
            type_origin: super::super::TypeOrigin::Module,
            spelled_declarations: super::super::checker_types::SpelledDeclarations::default(),
            open_intersections: Vec::new(),
            checked_early_reads: HashSet::new(),
            assignment_proofs: crate::lowering::absent_reads::AssignmentProofs::default(),
            unproven_reads: HashMap::new(),
            literal_adoptions: HashMap::new(),
            asserted_call_return: None,
            expected_of_name: None,
            erasure_anchor: Span::new(file_id, 0, 0),
        };
        builder.bind_ambient_declarations();
        builder
    }

    /// Bind the globals the program declares (`interface Env {}` in a `.d.ts`
    /// with no import or export, or in a `declare global` block), which every
    /// module sees without importing them. They are the only declarations of
    /// another module in scope before this one's imports are read.
    fn bind_ambient_declarations(&mut self) {
        for module in self.ctx.ambient_modules.clone() {
            self.bind_module_exports(&module);
        }
        for (name, declared) in self.ctx.module_graph.global_types().declared() {
            self.bind_declaration(&declared, &name);
        }
    }

    /// Read the syntactic facts every pass asks of this module's parsed
    /// program before any declaration is lowered: the owner of each type
    /// parameter, and the module's declarations and reads. The predeclaration
    /// pass and the full lowering both start here.
    pub(in crate::lowering) fn read_program_facts(&mut self, program: &Program<'_>) {
        self.type_param_owners = super::super::type_param_owners::type_param_owners(program);
        self.adopt_source_facts(super::super::source_facts::SourceFacts::collect(program));
        for module in self.ctx.loaded_modules.modules().to_vec() {
            self.loaded_namespace_type(&module);
        }
    }

    /// Adopt what the TypeScript checker established about this module, when
    /// its facts cover it, and how far lowering may trust the source.
    pub(in crate::lowering) fn adopt_checker_facts(
        &mut self,
        facts: Option<&'ctx smelt_ts_model::TsTypeFacts>,
        trust: SourceTrust,
    ) {
        self.ts_facts = facts.filter(|facts| facts.has_file(&self.path));
        self.trust = trust;
    }

    /// Install the module's facts and publish the member names it declares.
    fn adopt_source_facts(&mut self, facts: super::super::source_facts::SourceFacts) {
        self.ctx
            .declared_member_names
            .extend(facts.declared_members().cloned());
        self.ctx
            .declared_getter_names
            .extend(facts.declared_getters().cloned());
        self.source_facts = facts;
    }
}
