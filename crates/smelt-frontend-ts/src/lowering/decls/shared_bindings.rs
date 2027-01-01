//! Bindings a class evaluated more than once shares with its enclosing scope.
//!
//! A per-evaluation class moves each binding its members read into its
//! statics frame ("Captures" in `decls::evaluation_statics`): the frame's field
//! stands for the name for the rest of the class's block. That is one variable
//! only while the binding is declared in that block. A binding declared further
//! out and reassigned there (`let prefix = ..; for (..) { class T { show() {
//! return prefix } } prefix += "b" }`) is ONE variable for every evaluation of
//! the class and for the enclosing code, which JavaScript's closures share by
//! reference.
//!
//! # Rule
//!
//! Such a binding (`SourceFacts::shared_with_reevaluated_class`) lives in a
//! cell from its declaration on: a hidden one-field class whose instance is a
//! shared handle. The enclosing code reads and writes the cell's field, each
//! evaluation's frame stores the cell itself, and the members read and write
//! the field through it.
//!
//! Requirement: every read sees the latest write, whoever made it, as in
//! Node (`a0,ab1,abb2` for the program above), and the binding keeps its
//! declared type in the cell (`String` stays `JsString`); a binding no such
//! class shares keeps its plain local.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use crate::lowering::body_arena::BodyArena;
use crate::lowering::decls::evaluation_statics::CapturedBinding;
use crate::lowering::state::local_scope::FrameAlias;
use smelt_hir::{
    Body, CaptureMode, ClosureCapture, Expr, ExprKind, Field, Item, LocalDecl, Pattern, Span, Stmt,
    Type, Visibility,
};

/// A binding cell: its class's type, and the field holding the value with
/// the value's type. Each cell has its own value field, which names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BindingCell {
    /// The cell class's type.
    pub(crate) ty: smelt_hir::TypeId,
    /// The field holding the value.
    pub(crate) field: smelt_hir::Symbol,
    /// The value's type.
    pub(crate) value_ty: smelt_hir::TypeId,
}

impl ModuleBuilder<'_> {
    /// Move the local binding `name`, just declared at `binding` and
    /// initialized, into a cell when a class evaluated more than once shares
    /// it (see the module docs); from here on the name is the cell's field.
    pub(in crate::lowering) fn share_binding_with_classes(
        &mut self,
        name: &str,
        binding: oxc::span::Span,
        body: &mut Body,
    ) -> Result<(), SmeltError> {
        if !self
            .source_facts
            .shared_with_reevaluated_class(name, binding)
        {
            return Ok(());
        }
        let Some(local) = self.scope.lookup(name) else {
            return Ok(());
        };
        let span = self.span(binding.start, binding.end);
        let block = self.stmt_sink_block(body);
        self.move_binding_into_cell(name, local, span, body, block)?;
        Ok(())
    }

    /// Move `local`, the binding `name`, into a new cell made at the end of
    /// `block`, and bind the name to the cell's field; returns that place.
    pub(in crate::lowering) fn move_binding_into_cell(
        &mut self,
        name: &str,
        local: smelt_hir::LocalId,
        span: Span,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<FrameAlias, SmeltError> {
        let value_ty = Self::local_ty(body, local);
        let (cell_class, cell) = self.binding_cell_class(name, value_ty, span)?;
        let cell_local = body.push_local(LocalDecl {
            name: Some(self.intern_synthesized_name(&format!("{name}__smelt_cell"))),
            ty: cell.ty,
            mutable: false,
            span,
        });
        let construct = body.push_expr(Expr {
            kind: ExprKind::New {
                class: cell_class,
                args: Vec::new(),
                type_args: smelt_hir::TypeArguments::SYNTHESIZED_USE,
            },
            ty: cell.ty,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(cell_local));
        body.push_stmt_to_block(
            block,
            Stmt::Let {
                pat,
                ty: cell.ty,
                value: Some(construct),
            },
        );
        let alias = FrameAlias {
            base: cell_local,
            via: None,
            field: cell.field,
            ty: value_ty,
        };
        let target = Self::frame_alias_expr(alias, span, body);
        let value = body.push_expr(Expr {
            kind: ExprKind::Local(local),
            ty: value_ty,
            span,
        });
        body.push_stmt_to_block(block, Stmt::Assign { target, value });
        self.scope.bind_alias(name.to_owned(), alias);
        Ok(alias)
    }

    /// The cell the name `name` currently lives in, when
    /// [`Self::share_binding_with_classes`] moved it into one.
    pub(in crate::lowering) fn binding_cell_of(&self, name: &str) -> Option<BindingCell> {
        let alias = self.scope.alias(name).filter(|alias| alias.via.is_none())?;
        self.ctx.binding_cells.get(&alias.field).copied()
    }

    /// Bind a captured binding's name in a member body whose frame is
    /// reached from `base` (through `via` in an instance member): to the
    /// frame field; for another per-evaluation class, to a local holding that
    /// class's frame; for a binding living in a cell, to the cell's value
    /// through a local holding the cell the frame stores.
    pub(in crate::lowering) fn bind_frame_capture(
        &mut self,
        capture: &CapturedBinding,
        base: smelt_hir::LocalId,
        via: Option<(smelt_hir::Symbol, smelt_hir::TypeId)>,
        span: Span,
        body: &mut Body,
    ) {
        let frame_field = FrameAlias {
            base,
            via,
            field: capture.field,
            ty: capture.ty,
        };
        if capture.names_class {
            let frame = Self::frame_alias_expr(frame_field, span, body);
            let name = self.intern_source_name(&capture.name);
            let local = body.push_local(LocalDecl {
                name: Some(name),
                ty: capture.ty,
                mutable: false,
                span,
            });
            let pat = body.push_pattern(Pattern::Binding(local));
            body.push_stmt(Stmt::Let {
                pat,
                ty: capture.ty,
                value: Some(frame),
            });
            self.scope.bind(capture.name.clone(), local);
            return;
        }
        let Some(cell) = capture.cell else {
            self.scope.bind_alias(capture.name.clone(), frame_field);
            return;
        };
        let value = Self::frame_alias_expr(frame_field, span, body);
        let cell_local = body.push_local(LocalDecl {
            name: Some(self.intern_synthesized_name(&format!("{}__smelt_cell", capture.name))),
            ty: cell.ty,
            mutable: false,
            span,
        });
        let pat = body.push_pattern(Pattern::Binding(cell_local));
        body.push_stmt(Stmt::Let {
            pat,
            ty: cell.ty,
            value: Some(value),
        });
        self.scope.bind_alias(
            capture.name.clone(),
            FrameAlias {
                base: cell_local,
                via: None,
                field: cell.field,
                ty: cell.value_ty,
            },
        );
    }

    /// Captures for the closure `body` the frames that `frames`, names of
    /// `outer_body` standing for fields of one, are reached through: each once.
    /// The names then stand for the same fields in the closure.
    pub(in crate::lowering) fn capture_frames(
        &mut self,
        frames: Vec<(String, FrameAlias)>,
        outer_body: &Body,
        body: &mut Body,
    ) -> Vec<ClosureCapture> {
        let mut captures: Vec<ClosureCapture> = Vec::new();
        for (name, alias) in frames {
            let known = (captures.iter())
                .find(|capture| capture.source_local == alias.base)
                .and_then(|capture| capture.body_local);
            let base = if let Some(base) = known {
                base
            } else {
                let Some(frame) = outer_body.local_at(alias.base) else {
                    continue;
                };
                let symbol = frame
                    .name
                    .unwrap_or_else(|| self.ctx.krate.symbols.intern("__smelt_frame"));
                let base = body.push_local(LocalDecl {
                    name: Some(symbol),
                    ty: frame.ty,
                    mutable: false,
                    span: frame.span,
                });
                captures.push(ClosureCapture {
                    source_local: alias.base,
                    body_local: Some(base),
                    symbol,
                    ty: frame.ty,
                    mode: CaptureMode::ByRef,
                });
                base
            };
            self.scope.bind_alias(name, FrameAlias { base, ..alias });
        }
        captures
    }

    /// Mint the hidden one-field class of a binding cell: its name, and the
    /// cell.
    fn binding_cell_class(
        &mut self,
        name: &str,
        value_ty: smelt_hir::TypeId,
        span: Span,
    ) -> Result<(smelt_hir::Symbol, BindingCell), SmeltError> {
        let index = self.ctx.binding_cells.len();
        let cell_name = smelt_hir::SynthesizedName::new(format!("SmeltCell_{name}_{index}"));
        let cell_text = cell_name.as_str().to_owned();
        let cell_class = self.intern_synthesized_type_name(&cell_name);
        let ty = self.ctx.krate.types.intern(Type::Class {
            name: cell_class,
            args: Vec::new(),
        });
        let field = self.intern_synthesized_name(&format!("__smelt_cell_{name}_{index}"));
        let cell = BindingCell {
            ty,
            field,
            value_ty,
        };
        self.ctx.binding_cells.insert(field, cell);
        let fields = vec![Field {
            name: field,
            ty: value_ty,
            visibility: Visibility::Hidden,
            optional: false,
            span,
        }];
        self.classes.set_fields(cell_text.clone(), fields.clone());
        let constructor = self.synthesize_default_class_constructor(
            &cell_text,
            cell_class,
            ty,
            false,
            &[],
            span,
        )?;
        let item = self
            .ctx
            .krate
            .push_item(Item::Class(Box::new(smelt_hir::Class {
                name: cell_class,
                span,
                kind: smelt_hir::ClassKind::Plain,
                type_params: Vec::new(),
                base: None,
                base_args: Vec::new(),
                fields,
                static_fields: Vec::new(),
                descriptors: Vec::new(),
                constructor: Some(constructor),
                methods: Vec::new(),
                static_methods: Vec::new(),
                abstract_methods: Vec::new(),
                implements: Vec::new(),
                protocols: Vec::new(),
                extra_bases: Vec::new(),
                statics_of: None,
                own_methods: Vec::new(),
            })));
        self.classes.register(cell_text, item);
        Ok((cell_class, cell))
    }
}
