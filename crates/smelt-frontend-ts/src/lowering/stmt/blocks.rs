//! Statement blocks: building a HIR block from a statement and closing its lexical
//! scope.

use crate::SmeltError;
use crate::lowering::ModuleBuilder;
use oxc::ast::ast::Statement;
use smelt_hir::Body;

impl ModuleBuilder<'_> {
    /// Create a block from a statement (wrapping if needed).
    pub(in crate::lowering) fn block_from_statement(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::BlockId, SmeltError> {
        let span = self.statement_span(statement);
        let block = body.push_block(span);
        self.statement_into_block(statement, body, block)?;
        Ok(block)
    }

    /// Lower `statement` into the existing `block`, after whatever the block
    /// already holds, with a block statement's lexical scope opened and closed
    /// around it as [`Self::block_from_statement`] does.
    pub(in crate::lowering) fn statement_into_block(
        &mut self,
        statement: &Statement<'_>,
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        if let Statement::BlockStatement(block_stmt) = statement {
            self.block_statements(&block_stmt.body, body, block)
        } else {
            self.statement_in_block(statement, body, block)
        }
    }

    /// Lower the statements of a JavaScript block into `block`, in a scope of
    /// their own.
    pub(in crate::lowering) fn block_statements(
        &mut self,
        statements: &[Statement<'_>],
        body: &mut Body,
        block: smelt_hir::BlockId,
    ) -> Result<(), SmeltError> {
        self.with_block_scope(statements, body, block, |this, body| {
            // A nested `function` declaration is bound for its whole BLOCK, not
            // just from its textual position (`lowering::hoisting`).
            crate::lowering::hoisting::hoisted_statements(statements)
                .into_iter()
                .try_for_each(|statement| this.statement_in_block(statement, body, block))
        })
    }

    /// Run `lower` in the scope of the block that `statements` are: what they
    /// declare, variables and types, is bound for all of it and ends with it, on
    /// every exit.
    pub(in crate::lowering) fn with_block_scope<'s, 'src: 's, R>(
        &mut self,
        statements: impl IntoIterator<Item = &'s Statement<'src>> + Clone,
        body: &mut Body,
        block: smelt_hir::BlockId,
        lower: impl FnOnce(&mut Self, &mut Body) -> Result<R, SmeltError>,
    ) -> Result<R, SmeltError> {
        let saved = self.scope.snapshot_bindings();
        let shadows = self.classes.shadow_depth();
        self.classes.note_body(true);
        let lowered = self
            .predeclare_block_forward_reads(statements.clone(), body, block)
            .and_then(|()| lower(self, body));
        self.classes.note_body(false);
        self.classes.close_shadows(shadows);
        self.scope
            .close_lexical_block(&saved, &Self::lexically_declared_names(statements));
        lowered
    }

    /// The names a statement list declares LEXICALLY at its own level:
    /// `let`/`const` declarators (not `var`, which is function-scoped) and
    /// functions; a nested `for (let ..)` head's bindings are handled by the loop
    /// itself.
    /// Used to close the block's scope ([`LocalScope::close_lexical_block`]).
    pub(in crate::lowering) fn lexically_declared_names<'s, 'src: 's>(
        statements: impl IntoIterator<Item = &'s Statement<'src>>,
    ) -> Vec<String> {
        let mut names = Vec::new();
        for statement in statements {
            if let Statement::FunctionDeclaration(function) = statement
                && let Some(id) = &function.id
            {
                names.push(id.name.to_string());
            }
            if let Statement::VariableDeclaration(decl) = statement
                && !matches!(decl.kind, oxc::ast::ast::VariableDeclarationKind::Var)
            {
                for declarator in &decl.declarations {
                    Self::binding_pattern_names(&declarator.id, &mut names);
                }
            }
        }
        names
    }

    /// Create a HIR block from a JavaScript block statement.
    pub(in crate::lowering) fn block_from_block_statement(
        &mut self,
        block_stmt: &oxc::ast::ast::BlockStatement<'_>,
        body: &mut Body,
    ) -> Result<smelt_hir::BlockId, SmeltError> {
        let block = body.push_block(self.span(block_stmt.span.start, block_stmt.span.end));
        self.block_statements(&block_stmt.body, body, block)?;
        Ok(block)
    }
}
