// Every error of a body that does not lower, instead of its first.
//
// A statement that does not lower ends the lowering of its body, so a reader who
// fixes it only then sees the next one. A body that failed is therefore lowered
// once more to find the rest: each statement that fails records its error, and the
// next one is lowered. Nothing of that second run is emitted, since the program has
// already failed.
//
// A name the failed statement would have bound does not exist for those after it.
// Using it is a cascade of the reported error (`SmeltError::cascade`), not another.

/// What lowering a failed body again has found.
#[derive(Debug, Default)]
struct BodyDiagnosis {
    /// The errors, each once, in the order they were met.
    errors: Vec<SmeltError>,
    /// The names that the statements that failed would have bound.
    unbound: HashSet<String>,
}

impl BodyDiagnosis {
    /// Record `error`, unless it follows from another or is known.
    fn add(&mut self, error: SmeltError) {
        if !error.is_cascade() && !self.errors.contains(&error) {
            self.errors.push(error);
        }
    }
}

impl ModuleBuilder<'_> {
    /// Every error of a body whose lowering stopped at `first`, given `lower`, which
    /// lowers it again from its first statement.
    fn every_error(&mut self, first: SmeltError, lower: impl FnOnce(&mut Self) -> Result<(), SmeltError>) -> Vec<SmeltError> {
        let enclosing = self.diagnosis.replace(BodyDiagnosis::default());
        // What it says of the body as a whole (no `return` at its end) may only be
        // for want of the statements that failed.
        drop(lower(self));
        let mut found = std::mem::replace(&mut self.diagnosis, enclosing).unwrap_or_default().errors;
        if !first.is_cascade() && !found.contains(&first) {
            found.insert(0, first);
        }
        found
    }

    /// The outcome of lowering `stmt`: while the errors of a body are looked for,
    /// `error` is recorded with those of the blocks in `stmt`, and the statement
    /// counts as lowered.
    fn statement_failed(&mut self, error: SmeltError, stmt: &Stmt, body: &mut Body, block: smelt_hir::BlockId) -> Result<(), SmeltError> {
        let Some(diagnosis) = self.diagnosis.as_mut() else {
            return Err(error);
        };
        diagnosis.add(error);
        let (stored, _) = Self::own_name_stores(std::slice::from_ref(stmt));
        diagnosis.unbound.extend(stored.into_keys().map(str::to_owned));
        for inner in Self::blocks_of(stmt).into_iter().flatten() {
            self.statement_in_block(inner, body, block)?;
        }
        Ok(())
    }

    /// The blocks of a compound statement that run in the scope it is in.
    fn blocks_of(stmt: &Stmt) -> Vec<&[Stmt]> {
        match stmt {
            Stmt::If(branch) => std::iter::once(branch.body.as_slice()).chain(branch.elif_else_clauses.iter().map(|clause| clause.body.as_slice())).collect(),
            Stmt::For(each) => vec![&each.body, &each.orelse],
            Stmt::While(repeated) => vec![&repeated.body, &repeated.orelse],
            Stmt::With(with) => vec![&with.body],
            Stmt::Match(tested) => tested.cases.iter().map(|case| case.body.as_slice()).collect(),
            Stmt::Try(guarded) => {
                let handlers = guarded.handlers.iter().map(|ExceptHandler::ExceptHandler(handler)| handler.body.as_slice());
                std::iter::once(guarded.body.as_slice()).chain(handlers).chain([guarded.orelse.as_slice(), guarded.finalbody.as_slice()]).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Whether `name` would exist if a definition or a statement already reported
    /// had lowered.
    fn is_failed_name(&self, name: &str) -> bool {
        self.failed_definitions.contains(name) || self.diagnosis.as_ref().is_some_and(|found| found.unbound.contains(name))
    }
}
