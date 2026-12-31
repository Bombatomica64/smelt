// A bare dict base has no declared key or value type. Use the same
// dictionary storage and operations as dict(source), keeping the class
// around it so user methods and class checks still see the instance.

/// The qualified base cannot collide with a program class named dict.
const DICT_BASE: &str = "builtins.dict";

/// Methods inherited from dict. Each instance copies its input, including
/// the empty default. The stored entries retain their Python objects.
const DICT_METHODS: &str = r"
def __init__(self, source: dict[object, object] = {}) -> None:
    self.__smelt_entries: dict[object, object] = dict(source)
def __getitem__(self, key: object) -> object:
    return self.__smelt_entries[key]
def __setitem__(self, key: object, value: object) -> None:
    self.__smelt_entries[key] = value
def __len__(self) -> int:
    return len(self.__smelt_entries)
def __repr__(self) -> str:
    return repr(self.__smelt_entries)
def get(self, key: object, default: object = None) -> object:
    return self.__smelt_entries.get(key, default)
def __contains__(self, key: object) -> bool:
    return key in self.__smelt_entries
";

impl ModuleBuilder<'_> {
    /// Resolve the base at the class definition, before the class body
    /// can bind any names of its own.
    fn inherits_dict(&self, class: &StmtClassDef) -> bool {
        let [base] = class.bases() else { return false };
        let scope = self.bindings.class_statement_scope(class.range.start());
        self.bindings.resolve(base, scope).is_some_and(|resolved| resolved.qualified_name() == Some(DICT_BASE))
    }

    /// Supply inherited methods before the ordinary class pass collects
    /// fields and declares method signatures.
    fn with_dict_methods(&self, class: &StmtClassDef) -> Result<Option<StmtClassDef>, SmeltError> {
        if !self.inherits_dict(class) || class.body.iter().filter_map(Stmt::as_function_def_stmt).any(|method| method.name.as_str() == "__init__") {
            return Ok(None);
        }
        let range = class.name.range;
        let mut expanded = class.clone();
        let methods = Self::template_statements(DICT_METHODS, range, self.span(range))?;
        for mut stmt in methods {
            if let Stmt::FunctionDef(method) = &mut stmt {
                if class.body.iter().filter_map(Stmt::as_function_def_stmt).any(|own| own.name.as_str() == method.name.as_str()) {
                    continue;
                }
                method.range = range;
            }
            expanded.body.push(stmt);
        }
        Ok(Some(expanded))
    }
}
