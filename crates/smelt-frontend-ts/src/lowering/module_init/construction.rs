//! `ModuleBuilder` construction: the builder's initial state and the items and
//! const literals carried over from modules lowered earlier.

use super::super::state::class_registry::ClassRegistry;
use super::super::state::const_registry::ConstRegistry;
use super::super::state::fn_ctx::FnCtx;
use super::super::state::function_registry::FunctionRegistry;
use super::super::state::import_scope::ImportScope;
use super::super::state::interface_registry::InterfaceRegistry;
use super::super::state::local_scope::LocalScope;
use super::super::state::lowering_mode::UnknownIndexAccess;
use super::super::state::type_scope::TypeScope;
use super::super::support::{const_literal_from_item, insert_visible_item, item_name};
use super::super::{ConstLiteral, ModuleBuilder, SourceTrust, SpecializationData};
use crate::HirCtx;
use oxc::ast::ast::Program;
use smelt_hir::{FileId, Item, Span};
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
        let (items, classes, interfaces) = Self::visible_items(ctx);
        let const_literals = Self::visible_const_literals(ctx);
        let module_key = crate::context::ModuleKey::of_path(&path);
        ctx.known_modules.insert(module_key.clone());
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
        Self {
            test_tier_module: false,
            file_id,
            path,
            module_key,
            source,
            ctx,
            scope: LocalScope::default(),
            module_globals: HashMap::new(),
            ambient_value_declarations: HashSet::new(),
            mutable_global_items: HashMap::new(),
            items,
            imports: ImportScope::default(),
            export_renames: HashMap::new(),
            conditional_bases: HashMap::new(),
            conditional_classes: HashMap::new(),
            forced_class_name: None,
            switch_break_label: None,
            classes: ClassRegistry::new(classes, class_index_values),
            interfaces: InterfaceRegistry::new(
                interfaces,
                interface_extends,
                interface_index_values,
                interface_call_signatures,
                interface_construct_signatures,
            ),
            types: TypeScope::new(type_alias_fields, callable_fields, callable_object_aliases),
            current_class: None,
            static_initializer_class: None,
            static_method_this: None,
            class_static_blocks: HashMap::new(),
            evaluation_statics: HashMap::new(),
            evaluation_frames: HashMap::new(),
            lowering_evaluation_statics: None,
            module_class_frames: HashMap::new(),
            fn_ctx: FnCtx::default(),
            array_view_receivers: Vec::new(),
            pinned_nodes: Vec::new(),
            claimed_optional_calls: Vec::new(),
            keep_enclosing_this: false,
            overload_pass: crate::lowering::OverloadPass::Strict,
            asymmetric_matchers_lowered: 0,
            presence_widened_bindings: HashMap::new(),
            any_written_bindings: HashSet::new(),
            any_written_returns: HashSet::new(),
            unchecked_params: HashSet::new(),
            function_names: HashMap::new(),
            test_counts_assertions: false,
            test_plan: crate::lowering::testing::TestPlanBuilder::default(),
            defining_local_functions: Vec::new(),
            unknown_index_access,
            object_namespaces: crate::context::Published::default(),
            consts: ConstRegistry::new(const_literals),
            functions: FunctionRegistry::default(),
            specialization,
            pending_host_imports: Vec::new(),
            overload_body_items: Vec::new(),
            excluded_modules,
            ts_facts: None,
            trust: SourceTrust::Unchecked,
            int32_type_depth: 0,
            indexed_access_mode: crate::lowering::ty::deferred_index::IndexedAccessMode::Erase,
            tuple_rest_arrows: HashMap::new(),
            type_param_owners: HashMap::new(),
            receiver_frames: Vec::new(),
            kept_receivers: Vec::new(),
            enum_reverse_names: HashMap::new(),
            enum_objects: HashMap::new(),
            enum_folding_scope: None,
            enum_unfolded_members: HashMap::new(),
            source_facts: super::super::source_facts::SourceFacts::default(),
            literal_record_uses: super::super::literal_record_uses::LiteralRecordUses::default(),
            uniform_literal_lowering: super::super::UniformLiteralLowering::Dictionary,
            union_arm_literal: None,
            literal_adoptions: HashMap::new(),
            asserted_call_return: None,
            erasure_anchor: Span::new(file_id, 0, 0),
        }
    }

    /// Read the syntactic facts every pass asks of this module's parsed
    /// program before any declaration is lowered: the owner of each type
    /// parameter, and the module's declarations and reads. The predeclaration
    /// pass and the full lowering both start here.
    pub(in crate::lowering) fn read_program_facts(&mut self, program: &Program<'_>) {
        self.type_param_owners = super::super::type_param_owners::type_param_owners(program);
        self.adopt_source_facts(super::super::source_facts::SourceFacts::collect(program));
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
        self.source_facts = facts;
    }

    /// Collect items already present in the shared crate for cross-module references.
    pub(in crate::lowering) fn visible_items(
        ctx: &HirCtx,
    ) -> (
        HashMap<String, smelt_hir::ItemId>,
        HashMap<String, smelt_hir::ItemId>,
        HashMap<String, smelt_hir::ItemId>,
    ) {
        let mut items = HashMap::new();
        let mut classes = HashMap::new();
        let mut interfaces = HashMap::new();
        for (idx, item) in ctx.krate.items.iter().enumerate() {
            let item_id = smelt_hir::ItemId(u32::try_from(idx).unwrap_or(u32::MAX));
            let Some(name) = item_name(&ctx.krate, item) else {
                continue;
            };
            if matches!(item, Item::Class(class) if ctx.local_class_expressions.contains(&class.name))
            {
                continue;
            }
            insert_visible_item(
                &mut items,
                &mut classes,
                &mut interfaces,
                name,
                item_id,
                item,
            );
        }
        #[expect(
            clippy::iter_over_hash_type,
            reason = "keyed inserts of distinct aliases"
        )]
        for (alias, item_id) in &ctx.export_aliases {
            let alias = &alias.name;
            let Some(item) = ctx
                .krate
                .items
                .get(usize::try_from(item_id.0).unwrap_or(usize::MAX))
            else {
                continue;
            };
            insert_visible_item(
                &mut items,
                &mut classes,
                &mut interfaces,
                alias,
                *item_id,
                item,
            );
        }
        (items, classes, interfaces)
    }

    /// Collect literal constant items already present in the shared crate.
    pub(in crate::lowering) fn visible_const_literals(
        ctx: &HirCtx,
    ) -> HashMap<String, ConstLiteral> {
        let mut values = HashMap::new();
        for item in &ctx.krate.items {
            let Item::Const(const_item) = item else {
                continue;
            };
            let Some(name) = item_name(&ctx.krate, item) else {
                continue;
            };
            if let Some(value) = const_literal_from_item(&ctx.krate, const_item) {
                values.insert(name.to_owned(), value);
            }
        }
        #[expect(
            clippy::iter_over_hash_type,
            reason = "keyed inserts of distinct aliases"
        )]
        for (alias, item_id) in &ctx.export_aliases {
            let alias = &alias.name;
            let Some(Item::Const(const_item)) = ctx
                .krate
                .items
                .get(usize::try_from(item_id.0).unwrap_or(usize::MAX))
            else {
                continue;
            };
            if let Some(value) = const_literal_from_item(&ctx.krate, const_item) {
                values.insert(alias.to_owned(), value);
            }
        }
        values
    }
}
