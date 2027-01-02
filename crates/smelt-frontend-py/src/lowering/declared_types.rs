/// Where the classes and protocols of a crate are among its items.
///
/// Items are only ever added, and one that is replaced keeps its kind and name, so what
/// was found stays right and each lookup reads only the items added since the last.
#[derive(Debug, Default)]
struct DeclaredTypes {
    /// How many items were read.
    read: usize,
    /// The first class of each name.
    classes: HashMap<Symbol, usize>,
    /// The first protocol of each name.
    protocols: HashMap<Symbol, usize>,
}

impl DeclaredTypes {
    /// Reads the items added to `items` since the last time.
    fn update(&mut self, items: &[Item]) {
        for (index, item) in items.iter().enumerate().skip(self.read) {
            match item {
                Item::Class(class) => self.classes.entry(class.name).or_insert(index),
                Item::Interface(protocol) => self.protocols.entry(protocol.name).or_insert(index),
                _ => continue,
            };
        }
        self.read = items.len();
    }
}

impl ModuleBuilder<'_> {
    /// The lowered class item named by `class_sym`.
    fn class_item_named(&self, class_sym: Symbol) -> Option<&Class> {
        let items = &self.ctx.krate.items;
        let mut declared = self.declared_types.borrow_mut();
        declared.update(items);
        match items.get(*declared.classes.get(&class_sym)?)? {
            Item::Class(class) => Some(class),
            _ => None,
        }
    }

    /// Whether any protocol is lowered.
    fn has_protocols(&self) -> bool {
        let mut declared = self.declared_types.borrow_mut();
        declared.update(&self.ctx.krate.items);
        !declared.protocols.is_empty()
    }

    /// The lowered protocol named by `name`.
    fn protocol_item_named(&self, name: Symbol) -> Option<&smelt_hir::Interface> {
        let items = &self.ctx.krate.items;
        let mut declared = self.declared_types.borrow_mut();
        declared.update(items);
        match items.get(*declared.protocols.get(&name)?)? {
            Item::Interface(protocol) => Some(protocol),
            _ => None,
        }
    }
}
