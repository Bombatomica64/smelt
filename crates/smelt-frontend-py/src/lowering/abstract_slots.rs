// What an attribute, a result or a name annotated as an abstract collection holds.
// Included into lowering.rs via include!, so this file uses plain comments.
//
// `self.items: Iterable[int]` holds the containers the program puts there. The
// resolver followed them from where they are made (`smelt-py-types`, `slots.rs`):
// where that is one type the attribute has it, and where there are several it is
// one of them, a union in the order the program writes them. A place that a value
// of no known type reaches keeps the container its annotation stands for.
//
// A parameter of a function has no such type: the function is copied for the types
// of each call (`argument_instances.rs`).

/// Who wrote an annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AnnotationWriter {
    /// The program: what stands there is a place that values reach.
    Program,
    /// `ty`, which spells the type of an expression.
    Checker,
}

impl ModuleBuilder<'_> {
    /// The type of what `annotation`, an abstract collection, annotates. `None` when
    /// it is not known.
    fn reaching_type(&mut self, annotation: &Expr) -> Option<TypeId> {
        if self.annotation_writer == AnnotationWriter::Checker {
            return None;
        }
        let spellings = self.resolved_types.slot_types_at(annotation.start()).to_vec();
        let types = spellings.iter().map(|spelling| self.resolved_spelling_to_hir(spelling)).collect::<Option<Vec<_>>>()?;
        let span = self.span(annotation.range());
        (!types.is_empty()).then(|| self.union_from_types(types, span).ok()).flatten()
    }
}
