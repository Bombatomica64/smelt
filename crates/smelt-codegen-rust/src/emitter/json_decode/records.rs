//! Direct decoding of arrays of flat value records. Require a distinct,
//! required first string literal on the same property of every union arm.
//! It proves which single arm can succeed even when shapes overlap. An
//! exact key sequence proves that no extra or duplicate key was skipped.
//! A miss discards the partial array and leaves diagnostics, property order
//! and the general first-success union semantics to the original decoder.

use super::*;

impl FunctionEmitter<'_> {
    /// Build a concrete list without first allocating a dynamic object tree.
    pub(super) fn direct_records(&self, ty: TypeId) -> Option<String> {
        let Type::List(item) = self.mir.types.get(ty)? else {
            return None;
        };
        let mut body = String::new();
        if let Some(arms) = self.concrete_union_members(*item) {
            let first = self.json_decode_interface(*arms.first()?)?.fields.first()?;
            body.push_str(&self.record_key(first.name)?);
            body.push_str("let smelt_tag = smelt_reader.read_string()?;\n");
            let mut seen = HashSet::new();
            for (index, arm) in arms.iter().enumerate() {
                let interface = self.json_decode_interface(*arm)?;
                let field = interface.fields.first()?;
                let facts = self.json_property_facts(interface, field);
                let [smelt_hir::Literal::String(tag)] = facts.literals.as_slice() else {
                    return None;
                };
                if field.name != first.name
                    || !seen.insert(tag.clone())
                    || !matches!(self.mir.types.get(field.ty), Some(Type::String))
                {
                    return None;
                }
                let row = self.direct_record(*arm, true)?;
                body.push_str(&format!(
                    "if smelt_tag.eq_str({tag:?}) {{ return Some({}::M{index}({row})); }}\n",
                    self.union_name(*item)
                ));
            }
            body.push_str("None");
        } else {
            body = format!("Some({})", self.direct_record(*item, false)?);
        }
        Some(format!(
            "let smelt_text: &str = &text.host_text();\n    if let Some(smelt_rows) = SmeltJsonReader::try_records(smelt_text, |smelt_reader| {{\n{body}\n}}) {{ return Ok(SmeltList::new(smelt_rows)); }}\n    "
        ))
    }

    /// Match unescaped property names. Escaped spellings use the full parser.
    fn record_key(&self, name: Symbol) -> Option<String> {
        let key = self
            .mir
            .names
            .get(name)
            .or_else(|| self.mir.symbols.get(name))?;
        if key.chars().any(|c| c < ' ' || matches!(c, '"' | '\\')) {
            return None;
        }
        let quoted = format!("\"{key}\"");
        Some(format!(
            "smelt_reader.expect_token({quoted:?}.as_bytes())?; smelt_reader.expect_token(b\":\")?; "
        ))
    }

    /// An exact by-value initializer, with the discriminant already consumed for a union.
    fn direct_record(&self, ty: TypeId, tagged: bool) -> Option<String> {
        let interface = self.json_decode_interface(ty)?;
        if self.context.is_reference_class(interface.name) || interface.fields.is_empty() {
            return None;
        }
        let mut fields = Vec::new();
        for (i, field) in interface.fields.iter().enumerate() {
            let name = self
                .context
                .names()
                .field(self.mir, field.name)
                .into_string();
            if tagged && i == 0 {
                fields.push(format!("{name}: smelt_tag"));
                continue;
            }
            if !self
                .json_property_facts(interface, field)
                .literals
                .is_empty()
            {
                return None;
            }
            let field_type = self.mir.types.get(field.ty)?;
            let read = if matches!(field_type, Type::String) {
                "smelt_reader.read_string()?"
            } else if matches!(field_type, Type::Float) {
                "smelt_reader.number().ok()?"
            } else if matches!(field_type, Type::Bool) {
                "if smelt_reader.eat(b\"true\") { true } else { smelt_reader.expect_token(b\"false\")?; false }"
            } else {
                return None;
            };
            let comma = if i == 0 {
                ""
            } else {
                "smelt_reader.expect_token(b\",\")?; "
            };
            let key = self.record_key(field.name)?;
            fields.push(format!("{name}: {{ {comma}{key}{read} }}"));
        }
        if crate::json_extras::storage(self.mir, self.context, interface.name)
            == Some(crate::json_extras::ExtrasStorage::Field)
        {
            fields.push(crate::json_extras::empty_field_init().to_string());
        }
        Some(format!(
            "{} {{ {} }}",
            self.rendered_type(ty).ok()?,
            fields.join(", ")
        ))
    }
}
