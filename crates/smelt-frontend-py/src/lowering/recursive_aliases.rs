// Aliases that name themselves, alone (`type Link = tuple[int, Link] | None`) or through each
// other (`type Left = list[Right] | int`, `type Right = tuple[Left, Left]`).
//
// Each right-hand side of such a circle lowers with the names of the circle left as names,
// and `TypeInterner::close_recursion_among` puts the types in their place. Read one after the
// other, each would hold the one before it as it was then, and never come to an end.

/// The names and right-hand sides of aliases that lead to each other.
type AliasCircle = std::rc::Rc<[(String, Expr)]>;

/// The circles among the aliases that `body` declares, by the name of each alias in one.
fn alias_circles(body: &[Stmt]) -> HashMap<String, AliasCircle> {
    let aliases: Vec<(&str, &Expr)> = body.iter().filter_map(ModuleBuilder::type_alias_parts).collect();
    let place: HashMap<&str, usize> = aliases.iter().enumerate().map(|(at, (name, _))| (*name, at)).collect();
    let named: Vec<Vec<usize>> = aliases
        .iter()
        .map(|(_, value)| {
            let mut mentions = MentionedNames::default();
            ruff_python_ast::visitor::Visitor::visit_expr(&mut mentions, value);
            mentions.0.iter().filter_map(|name| place.get(name.as_str()).copied()).collect()
        })
        .collect();
    let leads_to = |at: usize| named.get(at).cloned().unwrap_or_default();
    let component = smelt_hir::strong_components::strong_components(0..aliases.len(), leads_to);
    let mut members: std::collections::BTreeMap<usize, Vec<usize>> = std::collections::BTreeMap::new();
    for at in 0..aliases.len() {
        if let Some(circle) = component.get(&at) {
            members.entry(*circle).or_default().push(at);
        }
    }
    let mut circles = HashMap::new();
    for circle in members.into_values() {
        // An alias alone is a circle when it names itself.
        if matches!(circle.as_slice(), [only] if !leads_to(*only).contains(only)) {
            continue;
        }
        let declared = circle.iter().filter_map(|at| aliases.get(*at));
        let parts: AliasCircle = declared.map(|(name, value)| ((*name).to_owned(), Expr::clone(value))).collect();
        circles.extend(parts.iter().map(|(name, _)| (name.clone(), AliasCircle::clone(&parts))));
    }
    circles
}

/// The names a type mentions, in quoted parts too.
#[derive(Default)]
struct MentionedNames(Vec<String>);

impl<'a> ruff_python_ast::visitor::Visitor<'a> for MentionedNames {
    fn visit_expr(&mut self, expr: &'a Expr) {
        match expr {
            Expr::Name(name) => self.0.push(name.id.as_str().to_owned()),
            Expr::StringLiteral(text) => {
                if let Ok(parsed) = ruff_python_parser::parse_expression(text.value.to_str()) {
                    let mut quoted = Self::default();
                    ruff_python_ast::visitor::Visitor::visit_expr(&mut quoted, &parsed.syntax().body);
                    self.0.append(&mut quoted.0);
                }
            }
            _ => ruff_python_ast::visitor::walk_expr(self, expr),
        }
    }
}

impl ModuleBuilder<'_> {
    /// The type of the alias `name` of `circle`, declared at `span`.
    fn recursive_alias_type(&mut self, name: &str, circle: &AliasCircle, span: Span) -> Result<TypeId, SmeltError> {
        let known: Vec<_> = circle.iter().map(|(member, _)| (member, self.type_aliases.remove(member))).collect();
        let enclosing = std::mem::replace(&mut self.function_type_params, ScopedParams::of(Vec::new()));
        let mut failed = None;
        let mut bodies = Vec::new();
        for (member, value) in circle.iter() {
            match self.annotation_to_hir(value) {
                Ok(body) => bodies.push((self.intern_name(member), body)),
                Err(error) if member == name => failed = Some(error),
                // Its own statement says what it is that has no type.
                Err(_) => {}
            }
        }
        self.function_type_params = enclosing;
        for (member, alias) in known {
            self.type_aliases.extend(alias.map(|held| (member.clone(), held)));
        }
        if let Some(error) = failed {
            return Err(error);
        }
        let own = self.intern_name(name);
        let ty = self.ctx.krate.types.close_recursion_among(own, &bodies);
        if self.ctx.krate.types.recursive_alias(ty) == Some(own) {
            self.declare_recursive_alias(own, ty, span);
        }
        Ok(ty)
    }
}
