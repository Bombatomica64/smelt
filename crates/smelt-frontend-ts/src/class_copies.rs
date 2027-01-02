//! Functions that make a class from a class they are given.
//!
//! ```ts
//! function Tagged<T extends Constructor>(Base: T) { return class extends Base { tag = "t"; }; }
//! const TaggedPoint = Tagged(Point);
//! ```
//!
//! Rust has no class whose parent is a value, so the function is written once for
//! each class it is given, as a port writes it:
//!
//! ```ts
//! function Tagged_Point() { return class extends Point { tag = "t"; }; }
//! const TaggedPoint = Tagged_Point();
//! ```
//!
//! [`ClassCopies::find`] follows the argument of each call to the class it is: a
//! class by name, a `const` that holds one, or what another such function makes.
//! Each parse of a module then writes the copies beside the function and calls
//! them ([`rewrite`]), so everything after it sees classes with a known parent. The
//! function itself is left with nothing to do, unless something else reads it.
//!
//! An argument that is more than a name still runs at its place: `Tagged(pick(), "t")`
//! is `Tagged_Point(void pick(), "t")`, for a parameter that nothing reads.
//!
//! A function that answers such a function is copied with it, and its call made to
//! call that copy: `tag("a")(Point)` is `tag_Point("a")()`.
//!
//! A call that may give several classes calls the function itself, which then asks
//! which one it was given ([`choices`]).
//!
//! A class that the program evaluates once is named in the copy. One made at each
//! evaluation (`Tagged(Tagged(Point))`) stays the parameter, which then stands for
//! the class of that place ([`ClassCopies::made_base`]).

#![expect(
    clippy::redundant_pub_crate,
    reason = "parsing and lowering a module call it; `pub` here would be an unreachable_pub"
)]

mod choices;

use std::collections::{BTreeMap, HashMap, HashSet};

use oxc::allocator::{Allocator, Box as ArenaBox, CloneIn as _, TakeIn as _, Vec as ArenaVec};
use oxc::ast::AstKind;
use oxc::ast::ast::{
    Argument, ArrayExpressionElement, ArrowFunctionExpression, BindingIdentifier, BindingPattern,
    CallExpression, Class, ClassElement, Declaration, ExportDeclaration,
    ExportDefaultDeclarationKind, ExportSpecifier, Expression, ForStatementLeft, FormalParameters,
    Function, FunctionBody, IdentifierReference, ImportOrExportKind, ModuleExportName,
    ObjectPropertyKind, Program, Statement, TSType, TSTypeAnnotation, TSTypeName,
    TSTypeParameterDeclaration, TSTypeQueryExprName, VariableDeclaration, VariableDeclarator,
};
use oxc::ast::builder::AstBuilder;
use oxc::ast_visit::{Visit, VisitMut, walk, walk_mut};
use oxc::semantic::{NodeId, Semantic, SymbolId};
use oxc::span::{GetSpan as _, Span};
use oxc::syntax::operator::UnaryOperator;
use oxc::syntax::scope::{ScopeFlags, ScopeId};

use crate::context::{ModuleKey, QualifiedExport};
use crate::module_graph::ModuleGraph;
use crate::prototype_members::Placed;

/// What the name of every import and export added starts with. No source name holds
/// a `#`.
const PREFIX: &str = "given#";

/// A place in a module's source.
type Place = (u32, u32);

/// A function, by the module that declares it and where it starts.
type Maker = (usize, u32);

/// The class a parameter stands for.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Given {
    /// One the program evaluates once, by its name.
    Named(QualifiedExport),
    /// One the runtime has.
    Host(String),
    /// One made at each evaluation of the declaration at `place` of `module`, in
    /// the copy `copy` where that stands in one.
    Made {
        /// The module that declares it.
        module: ModuleKey,
        /// Where.
        place: Place,
        /// The copy it is declared in.
        copy: Option<usize>,
    },
}

/// A class made at each evaluation of its declaration, which another one extends.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct MadeBase {
    /// The module that declares it.
    pub(crate) module: ModuleKey,
    /// Its declaration, as the copy it stands in writes it.
    pub(crate) place: Place,
}

/// The copies of a program.
#[derive(Debug, Default)]
pub(crate) struct ClassCopies {
    /// What each module writes.
    modules: HashMap<ModuleKey, WrittenCopies>,
    /// The class made at each evaluation that a class extends, by the module and the
    /// place of the class that does.
    bases: HashMap<(ModuleKey, Place), MadeBase>,
    /// The classes made at each evaluation that are used by another name than their own.
    held: HashSet<MadeBase>,
    /// The class made at each evaluation that a `const` of a module holds, by the
    /// module and where the name starts.
    kept: HashMap<(ModuleKey, u32), MadeBase>,
    /// The classes the program evaluates once that one evaluated more often extends.
    extended: HashSet<QualifiedExport>,
    /// The class made at each evaluation that each name in a test stands for
    /// (`Base instanceof <name>`).
    told: HashMap<String, MadeBase>,
}

/// What one module writes.
#[derive(Debug, Default)]
pub(crate) struct WrittenCopies {
    /// The copies, each after those it needs.
    copies: Vec<WrittenCopy>,
    /// The name of each function that makes a class and that nothing else reads.
    emptied: HashMap<u32, String>,
    /// The functions that ask which class they were given, by where they start.
    choices: HashMap<u32, WrittenChoice>,
    /// Those of them that another function answers, by where they start.
    answered: HashMap<u32, WrittenChoice>,
    /// The copy each call outside a copy calls.
    calls: HashMap<Place, WrittenCall>,
    /// What is imported, by the module it is from.
    imports: BTreeMap<String, String>,
    /// The name each class of this module that another one names is exported by.
    exports: BTreeMap<String, String>,
    /// Why a class cannot be written, by where what it extends starts.
    endless: HashMap<u32, String>,
}

/// One copy of a function.
#[derive(Debug)]
struct WrittenCopy {
    /// Where the function starts.
    of: u32,
    /// Where the one it answers starts, where the parameters are those of that one.
    inner: Option<u32>,
    /// Its name.
    name: String,
    /// The parameters that stand for a class, and what would hide those classes. A
    /// parameter that hides one is after what says so.
    renamed: Vec<Renamed>,
    /// The copies its calls call.
    calls: HashMap<Place, WrittenCall>,
    /// Tells its classes from those of the other copies.
    ordinal: u32,
    /// The class it stands after, where that is made at each evaluation of the
    /// statements around it. The others stand first beside their function.
    after: Option<After>,
    /// The classes it names that the program evaluates once, by the name each has in it.
    given: Vec<(QualifiedExport, String)>,
    /// The type parameters that each class of it takes over from the class it is given
    /// to extend, which says no type arguments: it extends that class at each of them.
    generic: HashMap<Place, Vec<String>>,
}

/// How a function asks which class it was given.
#[derive(Debug)]
struct WrittenChoice {
    /// Its name.
    name: String,
    /// The copies, each with the class that each parameter must be.
    arms: Vec<WrittenArm>,
    /// The parameters that may be a class.
    parameters: Vec<usize>,
    /// Where each class starts that extends one of those: none is left for it.
    unknown: HashSet<u32>,
    /// What would hide the classes the tests name.
    hiding: Vec<Renamed>,
}

/// One copy a function may choose.
#[derive(Debug)]
struct WrittenArm {
    /// The class each parameter must be, by the parameter.
    tests: Vec<WrittenTest>,
    /// The call of the copy.
    call: WrittenCall,
    /// The copy, where it is written in the place of that call.
    inline: Option<WrittenCopy>,
}

/// Whether a parameter is a class.
#[derive(Debug)]
struct WrittenTest {
    /// The parameter.
    index: usize,
    /// The class.
    class: String,
    /// Whether any evaluation of the class will do: the copy takes the one it is given.
    is_made: bool,
}

/// The class a copy stands after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct After {
    /// Where the class starts.
    class: u32,
    /// The copy the class stands in ([`WrittenCopy::ordinal`]), or 0.
    within: u32,
}

/// The call of a copy.
#[derive(Debug)]
struct WrittenCall {
    /// The name of the copy. None where the call calls what another one answered,
    /// which calls the copy.
    name: Option<String>,
    /// The arguments it does not take, the last first.
    named: Vec<LeftOut>,
    /// How many arguments the function asks for.
    required: usize,
}

/// An argument that a copy does not take, as it names the class.
#[derive(Debug, Clone, Copy)]
struct LeftOut {
    /// Its place.
    index: usize,
    /// Whether a call evaluates more than a name there, for which the copy keeps a
    /// parameter.
    is_evaluated: bool,
}

/// A binding of a copy that has another name there: a parameter that stands for a
/// class, or what has the name of that class.
#[derive(Debug)]
struct Renamed {
    /// Its place among the parameters that stand for a class.
    index: Option<usize>,
    /// Every mention of it, its declaration too.
    mentions: HashSet<Place>,
    /// What each mention becomes.
    name: String,
    /// Whether that is the class, which the calls then do not give.
    is_named: bool,
    /// See [`LeftOut::is_evaluated`].
    is_evaluated: bool,
}

impl WrittenCopies {
    /// Whether the name `class` at `start` is one that a function compares with the class
    /// it was given. That reads nothing: a class that is not evaluated yet is not the
    /// one given.
    pub(crate) fn compares(&self, start: u32, class: &str) -> bool {
        [&self.choices, &self.answered].iter().any(|choices| {
            (choices.get(&start)).is_some_and(|choice| {
                let mut tests = choice.arms.iter().flat_map(|arm| &arm.tests);
                tests.any(|test| test.class == class)
            })
        })
    }
}

impl ClassCopies {
    /// What the module `module` writes.
    pub(crate) fn of(&self, module: &ModuleKey) -> Option<&WrittenCopies> {
        self.modules.get(module)
    }

    /// The specifier by which modules import from each module that has a copy or a
    /// class for one.
    pub(crate) fn specifiers(&self) -> impl Iterator<Item = (String, &ModuleKey)> {
        self.modules.keys().map(|key| (specifier(key), key))
    }

    /// The classes that the function `name` of `module`, a copy, names, by the name each
    /// has in it.
    pub(crate) fn given_to(&self, module: &ModuleKey, name: &str) -> &[(QualifiedExport, String)] {
        let copies = self.modules.get(module).map(|written| &written.copies);
        copies
            .and_then(|copies| copies.iter().find(|copy| copy.name == name))
            .map_or(&[], |copy| &copy.given)
    }

    /// Whether another module names a class of `module`.
    pub(crate) fn names_class_of(&self, module: &ModuleKey) -> bool {
        (self.modules.get(module)).is_some_and(|written| !written.exports.is_empty())
    }

    /// The class made at each evaluation that the class at `place` of `module`
    /// extends, where what it extends says which.
    pub(crate) fn made_base(&self, module: &ModuleKey, place: Place) -> Option<&MadeBase> {
        self.bases.get(&(module.clone(), place))
    }

    /// The class made at each evaluation that the `const` of `module` named at `start`
    /// holds.
    pub(crate) fn kept(&self, module: &ModuleKey, start: u32) -> Option<&MadeBase> {
        self.kept.get(&(module.clone(), start))
    }

    /// Whether a class or a `const` gets `made` by another name than its own: what it
    /// gets is then the class as a value.
    pub(crate) fn is_used_as_a_value(&self, made: &MadeBase) -> bool {
        self.held.contains(made)
    }

    /// The class made at each evaluation that `name` stands for in a test.
    pub(crate) fn told(&self, name: &str) -> Option<&MadeBase> {
        self.told.get(name)
    }

    /// Whether a class evaluated more than once extends `class`, which is evaluated
    /// once.
    pub(crate) fn is_extended_often(&self, class: &QualifiedExport) -> bool {
        self.extended.contains(class)
    }

    /// Why the class that extends what starts at `start` of `module` has no copies.
    pub(crate) fn endless(&self, module: &ModuleKey, start: u32) -> Option<&str> {
        self.modules
            .get(module)?
            .endless
            .get(&start)
            .map(String::as_str)
    }

    /// The copies that the calls of `programs` ask for.
    pub(crate) fn find(programs: &[(ModuleKey, Program<'_>)], graph: &ModuleGraph) -> Self {
        let units = programs
            .iter()
            .map(|(key, program)| Unit::of(key.clone(), program))
            .collect::<Vec<_>>();
        let mut search = Search {
            graph,
            by_key: (units.iter().enumerate())
                .map(|(index, unit)| (unit.key.clone(), index))
                .collect(),
            units: &units,
            makers: HashMap::new(),
            copies: Vec::new(),
            open: Vec::new(),
            order: Vec::new(),
            endless: Vec::new(),
            untold: Vec::new(),
            unfollowed: Vec::new(),
            choices: BTreeMap::new(),
        };
        search.find_makers();
        let calls = search.follow_calls();
        search.find_reads(&calls);
        search.find_choices();
        let bases = search.bases();
        let told = search.told();
        Self {
            modules: search.written(calls),
            told,
            ..bases
        }
    }
}

/// Whether a class of `program` may be evaluated more than once.
pub(crate) fn may_have_copies(program: &Program<'_>) -> bool {
    let mut classes = RepeatedClasses::default();
    classes.visit_program(program);
    classes.found
}

/// The visitor of [`may_have_copies`].
#[derive(Default)]
struct RepeatedClasses {
    /// How many functions and loops are around.
    around: usize,
    /// Whether there is one.
    found: bool,
}

impl<'a> Visit<'a> for RepeatedClasses {
    fn enter_node(&mut self, kind: AstKind<'a>) {
        self.around += usize::from(repeats(&kind));
        self.found |= self.around > 0 && matches!(kind, AstKind::Class(_));
    }

    fn leave_node(&mut self, kind: AstKind<'a>) {
        self.around -= usize::from(repeats(&kind));
    }
}

/// Whether what stands in `kind` may be evaluated more than once.
fn repeats(kind: &AstKind<'_>) -> bool {
    kind.is_function_like()
        || matches!(
            kind,
            AstKind::ForStatement(_)
                | AstKind::ForInStatement(_)
                | AstKind::ForOfStatement(_)
                | AstKind::WhileStatement(_)
                | AstKind::DoWhileStatement(_)
        )
}

/// Whether nothing runs past the end of `body`, as far as its last statement says.
fn is_answered(body: &FunctionBody<'_>) -> bool {
    matches!(
        body.statements.last(),
        Some(Statement::ReturnStatement(_) | Statement::ThrowStatement(_))
    )
}

/// Whether `element` is left to the classes that extend its own.
fn is_abstract(element: &ClassElement<'_>) -> bool {
    match element {
        ClassElement::MethodDefinition(method) => method.r#type.is_abstract(),
        ClassElement::PropertyDefinition(field) => field.r#type.is_abstract(),
        ClassElement::AccessorProperty(field) => field.r#type.is_abstract(),
        _ => false,
    }
}

/// What an import from `module` is from.
fn specifier(module: &ModuleKey) -> String {
    format!("{PREFIX}{}", module.as_str())
}

/// Whether `value` only names one: reading it does nothing else.
pub(crate) fn is_a_name(value: &Expression<'_>) -> bool {
    match value.get_inner_expression() {
        Expression::Identifier(_) => true,
        Expression::StaticMemberExpression(member) => {
            matches!(&member.object, Expression::Identifier(_))
        }
        _ => false,
    }
}

/// Where `node` is.
fn place(node: &impl oxc::span::GetSpan) -> Place {
    let span = node.span();
    (span.start, span.end)
}

/// One module, with what its names mean.
struct Unit<'p> {
    /// The module.
    key: ModuleKey,
    /// Its names.
    semantic: Semantic<'p>,
    /// Its functions that have a name a call can use, by where they start.
    functions: HashMap<u32, NamedFunction<'p>>,
    /// Its calls.
    calls: Vec<&'p CallExpression<'p>>,
    /// Its classes, by where they start.
    classes: HashMap<u32, NodeId>,
}

/// A function that a declaration or a `const` names.
struct NamedFunction<'p> {
    /// The name.
    name: &'p str,
    /// Its parameters.
    parameters: &'p FormalParameters<'p>,
    /// What it answers, each `return` of it. None where it may end without one, or
    /// answers a promise or an iterator.
    answers: Vec<&'p Expression<'p>>,
    /// Where it is.
    span: Span,
    /// The function that answers it, and nothing else, which has the name.
    within: Option<Span>,
}

impl NamedFunction<'_> {
    /// Where what has the name is.
    fn declared(&self) -> Span {
        self.within.unwrap_or(self.span)
    }

    /// How many arguments a call has to give it.
    fn required(&self) -> usize {
        let items = &self.parameters.items;
        let last = (items.iter()).rposition(|own| !own.optional && own.initializer.is_none());
        last.map_or(0, |last| last.saturating_add(1))
    }
}

/// What an expression is, as far as its names say.
enum Value<'p> {
    /// A class, and the module that declares it.
    Class(usize, &'p Class<'p>),
    /// A function.
    Function(Maker),
    /// A parameter of a function, by its place.
    Parameter(Maker, usize),
    /// What a call answers.
    Call(usize, &'p CallExpression<'p>),
    /// A global.
    Global(&'p str),
}

impl<'p> Unit<'p> {
    /// The names, functions and calls of the module `key`.
    fn of(key: ModuleKey, program: &'p Program<'_>) -> Self {
        let semantic = oxc::semantic::SemanticBuilder::new()
            .with_build_nodes(true)
            .build(program)
            .semantic;
        let mut unit = Self {
            key,
            semantic,
            functions: HashMap::new(),
            calls: Vec::new(),
            classes: HashMap::new(),
        };
        let mut answers: HashMap<NodeId, Vec<&'p Expression<'p>>> = HashMap::new();
        let (mut functions, mut silent) = (Vec::new(), HashSet::new());
        for node in unit.semantic.nodes().iter() {
            match node.kind() {
                AstKind::CallExpression(call) => unit.calls.push(call),
                AstKind::Class(class) => {
                    unit.classes.insert(class.span.start, node.id());
                }
                AstKind::ReturnStatement(returned) => {
                    let Some(function) = unit.enclosing_function(node.id()) else {
                        continue;
                    };
                    if let Some(value) = &returned.argument {
                        answers.entry(function).or_default().push(value);
                    } else {
                        silent.insert(function);
                    }
                }
                AstKind::Function(function) => {
                    let is_plain = !function.r#async && !function.generator;
                    if !is_plain || !(function.body.as_ref()).is_some_and(|body| is_answered(body))
                    {
                        silent.insert(node.id());
                    }
                    functions.push((node.id(), &*function.params, function.span));
                }
                AstKind::ArrowFunctionExpression(arrow) => {
                    if let Some(value) = arrow.body.as_expression() {
                        answers.entry(node.id()).or_default().push(value);
                    }
                    let is_block = arrow.body.as_function_body();
                    if arrow.r#async || is_block.is_some_and(|body| !is_answered(body)) {
                        silent.insert(node.id());
                    }
                    functions.push((node.id(), &*arrow.params, arrow.span));
                }
                _ => {}
            }
        }
        let mut unnamed = HashMap::new();
        let mut answered = Vec::new();
        for (node, parameters, span) in functions {
            let answers = (answers.remove(&node))
                .filter(|_| !silent.contains(&node))
                .unwrap_or_default();
            let Some((name, _)) = unit.name_of(node) else {
                unnamed.insert(span.start, (parameters, answers, span));
                continue;
            };
            if let [answer] = answers.as_slice()
                && let answer = answer.get_inner_expression()
                && answer.is_function()
            {
                answered.push((answer.span().start, name, span));
            }
            let function = NamedFunction {
                name,
                parameters,
                answers,
                span,
                within: None,
            };
            unit.functions.insert(span.start, function);
        }
        for (start, name, within) in answered {
            if let Some((parameters, given, span)) = unnamed.remove(&start) {
                let function = NamedFunction {
                    name,
                    parameters,
                    answers: given,
                    span,
                    within: Some(within),
                };
                unit.functions.insert(start, function);
            }
        }
        unit
    }

    /// The function around `node`.
    fn enclosing_function(&self, node: NodeId) -> Option<NodeId> {
        self.semantic
            .nodes()
            .ancestors(node)
            .find(|around| around.kind().is_function_like())
            .map(oxc::semantic::AstNode::id)
    }

    /// The name of the function or class `node`, that of its declaration or of the
    /// `const` it initializes alone, and whether that stands at the top of the
    /// module.
    fn name_of(&self, node: NodeId) -> Option<(&'p str, bool)> {
        let nodes = self.semantic.nodes();
        let mut statement = node;
        let name = match (nodes.kind(node), nodes.parent_kind(node)) {
            (_, AstKind::VariableDeclarator(declarator)) => {
                let declaration = nodes.parent_id(nodes.parent_id(node));
                let AstKind::VariableDeclaration(variable) = nodes.kind(declaration) else {
                    return None;
                };
                let BindingPattern::BindingIdentifier(name) = &declarator.id else {
                    return None;
                };
                if !variable.kind.is_const() || variable.declarations.len() != 1 {
                    return None;
                }
                statement = declaration;
                name.name.as_str()
            }
            (AstKind::Function(function), _) if function.is_declaration() => {
                function.id.as_ref()?.name.as_str()
            }
            (AstKind::Class(class), _) if class.is_declaration() => {
                class.id.as_ref()?.name.as_str()
            }
            _ => return None,
        };
        let around = match nodes.parent_kind(statement) {
            AstKind::ExportDeclaration(_) | AstKind::ExportDefaultDeclaration(_) => {
                nodes.parent_id(statement)
            }
            _ => statement,
        };
        Some((
            name,
            matches!(nodes.parent_kind(around), AstKind::Program(_)),
        ))
    }

    /// The binding `name` reads.
    fn symbol(&self, name: &IdentifierReference<'_>) -> Option<SymbolId> {
        let reference = name.reference_id.get()?;
        self.semantic.scoping().get_reference(reference).symbol_id()
    }

    /// Whether each name that `function` reads from around it means the same in
    /// `scope`.
    fn means_the_same(&self, function: Span, scope: ScopeId) -> bool {
        let (nodes, scoping) = (self.semantic.nodes(), self.semantic.scoping());
        let mut names = nodes.iter().filter_map(|node| match node.kind() {
            AstKind::IdentifierReference(name) if function.contains_inclusive(name.span) => {
                Some(name)
            }
            _ => None,
        });
        names.all(|name| {
            let symbol = self.symbol(name);
            symbol.is_some_and(|symbol| function.contains_inclusive(scoping.symbol_span(symbol)))
                || scoping.find_binding(scope, name.name) == symbol
        })
    }

    /// Every mention of the binding `symbol`, its declaration too.
    fn mentions(&self, symbol: SymbolId) -> HashSet<Place> {
        let nodes = self.semantic.nodes();
        (self.semantic.symbol_references(symbol))
            .map(|reference| place(&nodes.kind(reference.node_id())))
            .chain([place(&self.semantic.scoping().symbol_span(symbol))])
            .collect()
    }
}

/// A function that makes a class from its parameters.
#[derive(Default)]
struct Making {
    /// The parameters that stand for the class.
    parameters: Vec<usize>,
    /// Whether something reads the function that is no call with a known class.
    is_read: bool,
}

/// A copy, as the search knows it.
struct Copy {
    /// The function.
    maker: Maker,
    /// What its parameters stand for.
    given: Vec<(usize, Given)>,
    /// The parameters for which a call evaluates more than a name.
    evaluated: HashSet<usize>,
    /// Its name.
    name: String,
    /// The copies its calls call.
    calls: HashMap<Place, Called>,
    /// Where it stands.
    standing: Standing,
    /// See [`WrittenCopy::generic`].
    generic: HashMap<Place, Vec<String>>,
    /// Whether it stands in the function that chooses it, as what is around that is in
    /// scope there.
    is_inline: bool,
}

/// What a call does with a copy.
#[derive(Clone, Copy)]
enum Called {
    /// It calls the copy, with the classes it does not take left out.
    Copy(usize),
    /// It calls the copy, which answers the function that is given the classes.
    Outer(usize),
    /// It calls that function.
    Inner(usize),
}

/// A call of a function that makes a class.
struct Call<'p> {
    /// That function.
    maker: Maker,
    /// The call that answers it, by its module, where no name says it.
    outer: Option<(usize, &'p CallExpression<'p>)>,
}

/// Where a copy stands.
#[derive(Default)]
struct Standing {
    /// The class it stands after.
    after: Option<After>,
    /// The name of each parameter's class that it finds there, by the parameter.
    names: HashMap<usize, String>,
}

impl Copy {
    /// Whether it names the class of the parameter `index`, `given`, so that the calls
    /// do not give it.
    fn names(&self, index: usize, given: &Given) -> bool {
        !matches!(given, Given::Made { .. }) || self.standing.names.contains_key(&index)
    }

    /// The arguments its calls do not give, the last first.
    fn left_out(&self) -> Vec<LeftOut> {
        (self.given.iter().rev())
            .filter(|(index, given)| self.names(*index, given))
            .map(|(index, _)| LeftOut {
                index: *index,
                is_evaluated: self.evaluated.contains(index),
            })
            .collect()
    }
}

/// The search for the copies of a program.
struct Search<'s, 'p> {
    /// What imports name.
    graph: &'s ModuleGraph,
    /// The modules.
    units: &'s [Unit<'p>],
    /// Their places among `units`.
    by_key: HashMap<ModuleKey, usize>,
    /// The functions that make a class from a class.
    makers: HashMap<Maker, Making>,
    /// The copies found.
    copies: Vec<Copy>,
    /// Those whose calls are being followed.
    open: Vec<usize>,
    /// The copies, each after those it needs.
    order: Vec<usize>,
    /// The functions that need a copy of themselves for a class such a copy makes.
    endless: Vec<Maker>,
    /// The functions that may be given any class such a function makes.
    untold: Vec<Maker>,
    /// The calls, by their module, that no name says the class of, with what they call.
    unfollowed: Vec<(Maker, usize, &'p CallExpression<'p>)>,
    /// The copies that each function chooses among. None where it cannot be written.
    choices: BTreeMap<Maker, Option<Vec<usize>>>,
}

impl<'p> Search<'_, 'p> {
    /// The module at `index`.
    fn unit(&self, index: usize) -> Option<&Unit<'p>> {
        self.units.get(index)
    }

    /// The function `maker`.
    fn function(&self, (unit, start): Maker) -> Option<&NamedFunction<'p>> {
        self.unit(unit)?.functions.get(&start)
    }

    /// What `expression` of the module `unit` is.
    fn value(&self, unit: usize, expression: &'p Expression<'p>) -> Option<Value<'p>> {
        match expression.get_inner_expression() {
            Expression::Identifier(name) => self.named(unit, name),
            Expression::ClassExpression(class) => Some(Value::Class(unit, class)),
            Expression::FunctionExpression(function) => {
                Some(Value::Function((unit, function.span.start)))
            }
            Expression::ArrowFunctionExpression(arrow) => {
                Some(Value::Function((unit, arrow.span.start)))
            }
            Expression::CallExpression(call) => Some(Value::Call(unit, call)),
            // `decorate(Shape) ?? Shape`: the class a decorator answers. One that can
            // answer nothing is no class here.
            Expression::LogicalExpression(either) if either.operator.is_coalesce() => {
                self.value(unit, &either.left)
            }
            Expression::StaticMemberExpression(member) => {
                let Expression::Identifier(namespace) = &member.object else {
                    return None;
                };
                let path = format!("{}.{}", namespace.name, member.property.name);
                self.exported(&self.graph.binding_named(&self.unit(unit)?.key, &path)?)
            }
            _ => None,
        }
    }

    /// What the name `name` of the module `unit` is.
    fn named(&self, unit: usize, name: &'p IdentifierReference<'p>) -> Option<Value<'p>> {
        let Some(symbol) = self.unit(unit)?.symbol(name) else {
            return Some(Value::Global(name.name.as_str()));
        };
        self.bound(unit, symbol)
    }

    /// What the binding `symbol` of the module `unit` holds, always.
    fn bound(&self, unit: usize, symbol: SymbolId) -> Option<Value<'p>> {
        let module = self.unit(unit)?;
        let scoping = module.semantic.scoping();
        if scoping.symbol_flags(symbol).is_import() {
            let local = scoping.symbol_name(symbol);
            return self.exported(&self.graph.imported_declaration(&module.key, local)?);
        }
        if scoping.symbol_is_mutated(symbol) {
            return None;
        }
        let nodes = module.semantic.nodes();
        let declared = scoping.symbol_declaration(symbol);
        match nodes.kind(declared) {
            AstKind::Class(class) => Some(Value::Class(unit, class)),
            AstKind::Function(function) => Some(Value::Function((unit, function.span.start))),
            AstKind::VariableDeclarator(declarator)
                if matches!(&declarator.id, BindingPattern::BindingIdentifier(_)) =>
            {
                self.value(unit, declarator.init.as_ref()?)
            }
            AstKind::FormalParameter(parameter) => {
                let AstKind::FormalParameters(list) = nodes.parent_kind(declared) else {
                    return None;
                };
                let is_plain = matches!(&parameter.pattern, BindingPattern::BindingIdentifier(_))
                    && parameter.initializer.is_none();
                let index = (list.items.iter()).position(|item| item.span == parameter.span)?;
                let function = nodes.kind(nodes.parent_id(nodes.parent_id(declared)));
                (is_plain && function.is_function_like())
                    .then(|| Value::Parameter((unit, function.span().start), index))
            }
            _ => None,
        }
    }

    /// What the top of a module declares as `declared`.
    fn exported(&self, declared: &QualifiedExport) -> Option<Value<'p>> {
        let unit = *self.by_key.get(&declared.module)?;
        let scoping = self.unit(unit)?.semantic.scoping();
        let symbol = scoping.find_binding(scoping.root_scope_id(), declared.name.as_str().into());
        self.bound(unit, symbol?)
    }

    /// Finds the functions that make a class from a parameter: a class of theirs
    /// extends it, or they give it to such a function.
    fn find_makers(&mut self) {
        let mut found = Vec::new();
        for (index, unit) in self.units.iter().enumerate() {
            for node in unit.semantic.nodes().iter() {
                if let AstKind::Class(class) = node.kind()
                    && let Some(heritage) = &class.heritage
                    && let Some(Value::Parameter(maker, parameter)) =
                        self.value(index, &heritage.expression)
                {
                    found.push((maker, parameter));
                }
            }
        }
        while !found.is_empty() {
            for (maker, parameter) in std::mem::take(&mut found) {
                if self.function(maker).is_none() {
                    continue;
                }
                let making = self.makers.entry(maker).or_default();
                if !making.parameters.contains(&parameter) {
                    making.parameters.push(parameter);
                    making.parameters.sort_unstable();
                }
            }
            for (index, unit) in self.units.iter().enumerate() {
                for call in &unit.calls {
                    let Some((_, making)) = self.called(index, call) else {
                        continue;
                    };
                    for &parameter in &making.parameters {
                        if let Some(Value::Parameter(maker, own)) = (call.arguments)
                            .get(parameter)
                            .and_then(|argument| self.value(index, argument.as_expression()?))
                            && !(self.makers.get(&maker))
                                .is_some_and(|of| of.parameters.contains(&own))
                            && self.function(maker).is_some()
                        {
                            found.push((maker, own));
                        }
                    }
                }
            }
        }
    }

    /// The function that makes a class which `call` of the module `unit` calls.
    fn called(&self, unit: usize, call: &'p CallExpression<'p>) -> Option<(Call<'p>, &Making)> {
        let called = self.function_of(unit, call)?;
        let making = self.makers.get(&called.maker)?;
        Some((called, making))
    }

    /// The function that `call` of the module `unit` calls.
    fn function_of(&self, unit: usize, call: &'p CallExpression<'p>) -> Option<Call<'p>> {
        match self.value(unit, &call.callee)? {
            Value::Function(maker) => Some(Call { maker, outer: None }),
            Value::Call(at, outer) => {
                let Value::Function(function) = self.value(at, &outer.callee)? else {
                    return None;
                };
                let [answer] = self.function(function)?.answers.as_slice() else {
                    return None;
                };
                let maker = (function.0, answer.get_inner_expression().span().start);
                self.function(maker)?.within?;
                // The outer call is made for this one: nothing else has its answer.
                let is_only_one = match call.callee.get_inner_expression() {
                    Expression::Identifier(name) => {
                        at == unit
                            && self.unit(unit).is_some_and(|unit| {
                                let references = unit
                                    .symbol(name)
                                    .map(|symbol| unit.semantic.symbol_references(symbol).count());
                                references == Some(1)
                            })
                    }
                    Expression::CallExpression(_) => true,
                    _ => false,
                };
                is_only_one.then_some(Call {
                    maker,
                    outer: Some((at, outer)),
                })
            }
            _ => None,
        }
    }

    /// The class `expression` of the module `unit` is, read in the copy `copy`.
    fn given(
        &mut self,
        unit: usize,
        expression: &'p Expression<'p>,
        copy: Option<usize>,
    ) -> Option<Given> {
        match self.value(unit, expression)? {
            Value::Class(declared, class) => self.given_class(declared, class, copy),
            Value::Global("undefined") | Value::Function(_) => None,
            Value::Global(name) => Some(Given::Host(name.to_owned())),
            Value::Parameter(maker, index) => {
                let copy = self.copies.get(copy?)?;
                let mut given = copy.given.iter().filter(|_| copy.maker == maker);
                Some(given.find(|(own, _)| *own == index)?.1.clone())
            }
            Value::Call(at, call) => {
                let maker = self.function_of(at, call)?.maker;
                let made = if self.makers.contains_key(&maker) {
                    Some(self.copy_of(at, call, copy)?)
                } else {
                    None
                };
                self.answer(maker, made)
            }
        }
    }

    /// The class that `class`, declared in the module `unit`, is in `copy`.
    fn given_class(&self, unit: usize, class: &'p Class<'p>, copy: Option<usize>) -> Option<Given> {
        let module = self.unit(unit)?;
        let node = class.node_id.get();
        if module.enclosing_function(node).is_some() {
            let inside = copy.filter(|copy| {
                let own = self.copies.get(*copy).map(|copy| copy.maker);
                own.is_some_and(|(at, start)| {
                    at == unit
                        && self
                            .function((at, start))
                            .is_some_and(|function| function.span.contains_inclusive(class.span))
                })
            });
            return Some(Given::Made {
                module: module.key.clone(),
                place: place(class),
                copy: inside,
            });
        }
        let (name, is_top_level) = module.name_of(node)?;
        is_top_level.then(|| {
            Given::Named(QualifiedExport {
                module: module.key.clone(),
                name: name.to_owned(),
            })
        })
    }

    /// The one class that `function` answers, called as `copy` where it has copies.
    fn answer(&mut self, function: Maker, copy: Option<usize>) -> Option<Given> {
        let answers = self.function(function)?.answers.clone();
        let mut one = None;
        for answer in answers {
            let given = self.given(function.0, answer, copy)?;
            if one.get_or_insert_with(|| given.clone()) != &given {
                return None;
            }
        }
        one
    }

    /// The copy that `call` of the module `unit`, read in `copy`, calls.
    fn copy_of(
        &mut self,
        unit: usize,
        call: &'p CallExpression<'p>,
        copy: Option<usize>,
    ) -> Option<usize> {
        let (Call { maker, .. }, making) = self.called(unit, call)?;
        let parameters = making.parameters.clone();
        let (mut given, mut evaluated) = (Vec::new(), HashSet::new());
        for parameter in parameters {
            let argument = call.arguments.get(parameter)?.as_expression()?;
            if !is_a_name(argument) {
                evaluated.insert(parameter);
            }
            given.push((parameter, self.given(unit, argument, copy)?));
        }
        self.copy_for(maker, given, evaluated, false)
    }

    /// The copy of `maker` for `given`, where a call evaluates more than a name for the
    /// parameters `evaluated`.
    fn copy_for(
        &mut self,
        maker: Maker,
        given: Vec<(usize, Given)>,
        evaluated: HashSet<usize>,
        is_inline: bool,
    ) -> Option<usize> {
        if let Some((id, known)) = (self.copies.iter_mut().enumerate())
            .find(|(_, one)| one.maker == maker && one.given == given && one.is_inline == is_inline)
        {
            known.evaluated.extend(evaluated);
            return Some(id);
        }
        // A class that a copy of this function makes, while that copy is still being
        // followed: each copy asks for the next.
        let from_open = |class: &Given| matches!(class, Given::Made { copy: Some(by), .. } if self.open.contains(by));
        if self
            .open
            .iter()
            .any(|open| self.copies.get(*open).is_some_and(|one| one.maker == maker))
            && given.iter().any(|(_, class)| from_open(class))
        {
            self.endless.push(maker);
            return None;
        }
        let standing = self.standing(maker, &given)?;
        let name = self.name(maker, &given)?;
        let id = self.copies.len();
        self.copies.push(Copy {
            maker,
            given,
            evaluated,
            name,
            calls: HashMap::new(),
            standing,
            generic: HashMap::new(),
            is_inline,
        });
        self.open.push(id);
        for inner in self.calls_in(maker) {
            let Some((called, _)) = self.called(maker.0, inner) else {
                continue;
            };
            if let Some(copied) = self.copy_of(maker.0, inner, Some(id)) {
                let calls = Self::calls_of(&called, inner, copied);
                if let Some(written) = self.copies.get_mut(id) {
                    written.calls.extend(calls.map(|(_, at, own)| (at, own)));
                }
            } else {
                self.unfollowed.push((called.maker, maker.0, inner));
                self.is_read(called.maker);
            }
        }
        self.open.pop();
        self.order.push(id);
        Some(id)
    }

    /// What `call`, which is `called`, and the call before it do with the copy `copy`. The
    /// module is that of the one before; `call` itself has none.
    fn calls_of(
        called: &Call<'p>,
        call: &'p CallExpression<'p>,
        copy: usize,
    ) -> impl Iterator<Item = (Option<usize>, Place, Called)> + use<'p> {
        let outer =
            (called.outer).map(|(unit, outer)| (Some(unit), place(outer), Called::Outer(copy)));
        let own = if outer.is_some() {
            Called::Inner(copy)
        } else {
            Called::Copy(copy)
        };
        outer.into_iter().chain([(None, place(call), own)])
    }

    /// Where a copy of `maker` for `given` stands: after the last of those classes that
    /// a function which is not finished yet declares, or where the copies that make
    /// the others stand. `None` where the names of either mean something else there.
    fn standing(&self, maker: Maker, given: &[(usize, Given)]) -> Option<Standing> {
        let mut standing = Standing::default();
        let mut beside = Vec::new();
        for (index, one) in given {
            let Given::Made {
                module,
                place: (class, _),
                copy,
            } = one
            else {
                continue;
            };
            let after = if let Some(finished) = copy.filter(|copy| !self.open.contains(copy)) {
                self.copies.get(finished)?.standing.after
            } else {
                let unit = self.unit(maker.0).filter(|unit| unit.key == *module)?;
                let (name, _) = unit.name_of(*unit.classes.get(class)?)?;
                standing.names.insert(*index, name.to_owned());
                beside.push((name, *class));
                Some(After {
                    class: *class,
                    within: copy.map_or(0, ordinal),
                })
            };
            if let Some(after) = after
                && (standing.after).is_none_or(|last| last.class < after.class)
            {
                standing.after = Some(after);
            }
        }
        if let Some(last) = standing.after {
            let unit = self.unit(maker.0)?;
            let class = *unit.classes.get(&last.class)?;
            let scope = unit.semantic.nodes().get_node(class).scope_id();
            let is_seen = beside.into_iter().all(|(name, start)| {
                (unit.semantic.scoping().find_binding(scope, name.into()))
                    .and_then(|symbol| self.bound(maker.0, symbol))
                    .is_some_and(
                        |value| matches!(value, Value::Class(_, seen) if seen.span.start == start),
                    )
            });
            if !is_seen || !unit.means_the_same(self.function(maker)?.declared(), scope) {
                return None;
            }
        }
        Some(standing)
    }

    /// Marks `maker` as read by something that is no call with a known class.
    fn is_read(&mut self, maker: Maker) {
        if let Some(making) = self.makers.get_mut(&maker) {
            making.is_read = true;
        }
    }

    /// The calls in `maker` of functions that make a class.
    fn calls_in(&self, maker: Maker) -> Vec<&'p CallExpression<'p>> {
        let (Some(unit), Some(function)) = (self.unit(maker.0), self.function(maker)) else {
            return Vec::new();
        };
        (unit.calls.iter().copied())
            .filter(|call| function.span.contains_inclusive(call.span))
            .filter(|call| self.called(maker.0, call).is_some())
            .collect()
    }

    /// A name for the copy of `maker` for `given`.
    fn name(&self, maker: Maker, given: &[(usize, Given)]) -> Option<String> {
        let mut name = self.function(maker)?.name.to_owned();
        for (_, class) in given {
            name.push('#');
            match class {
                Given::Named(own) => name.push_str(&own.name),
                Given::Host(own) => name.push_str(own),
                Given::Made { copy, .. } => {
                    let copy = copy.and_then(|copy| self.copies.get(copy));
                    name.push_str(copy.map_or("local", |copy| &copy.name));
                }
            }
        }
        let same = self.copies.iter().filter(|copy| copy.name == name).count();
        if same > 0 {
            name = format!("{name}#{same}");
        }
        Some(name)
    }

    /// Follows every call that stands in no function that makes a class: the copy of
    /// each, by its module and place.
    fn follow_calls(&mut self) -> Vec<(usize, Place, Called)> {
        let mut followed = Vec::new();
        for (index, unit) in self.units.iter().enumerate() {
            for call in &unit.calls {
                let Some((called, _)) = self.called(index, call) else {
                    continue;
                };
                let is_inside = unit.functions.iter().any(|(start, function)| {
                    self.makers.contains_key(&(index, *start))
                        && function.span.contains_inclusive(call.span)
                });
                if is_inside {
                    continue;
                }
                let Some(copy) = self.copy_of(index, call, None) else {
                    self.unfollowed.push((called.maker, index, call));
                    self.is_read(called.maker);
                    continue;
                };
                followed.extend(
                    Self::calls_of(&called, call, copy)
                        .map(|(module, at, own)| (module.unwrap_or(index), at, own)),
                );
            }
        }
        followed
    }

    /// Finds the reads of the functions that make a class that are no call: each
    /// can give the function any class.
    fn find_reads(&mut self, followed: &[(usize, Place, Called)]) {
        let is_followed = |unit: usize, at: Place| {
            followed
                .iter()
                .any(|(index, place, _)| (*index, *place) == (unit, at))
                || self
                    .copies
                    .iter()
                    .any(|copy| copy.maker.0 == unit && copy.calls.contains_key(&at))
        };
        // Each function that answers one that makes a class, with that one.
        let outer: HashMap<Maker, Maker> = (self.makers.keys())
            .filter_map(|maker| {
                let within = self.function(*maker)?.within?;
                Some(((maker.0, within.start), *maker))
            })
            .collect();
        let mut read = Vec::new();
        for (index, unit) in self.units.iter().enumerate() {
            let nodes = unit.semantic.nodes();
            for node in nodes.iter() {
                let AstKind::IdentifierReference(name) = node.kind() else {
                    continue;
                };
                let is_known = match nodes.parent_kind(node.id()) {
                    AstKind::CallExpression(call) => {
                        call.callee.span() == name.span
                            && (outer.is_empty()
                                || is_followed(index, place(call))
                                || !matches!(self.named(index, name), Some(Value::Function(function))
                                    if outer.contains_key(&function)))
                    }
                    AstKind::VariableDeclarator(_)
                    | AstKind::ExportSpecifier(_)
                    | AstKind::ExportDefaultDeclaration(_)
                    | AstKind::TSTypeQuery(_) => true,
                    _ => false,
                };
                if !is_known && let Some(Value::Function(maker)) = self.named(index, name) {
                    read.push(outer.get(&maker).copied().unwrap_or(maker));
                }
            }
        }
        for maker in read {
            self.is_read(maker);
        }
    }

    /// What each class extends that the names say: the one made at each evaluation,
    /// by the class that does, and the classes evaluated once that one evaluated
    /// more often extends.
    fn bases(&mut self) -> ClassCopies {
        let units = self.units;
        let mut found = ClassCopies::default();
        for (index, unit) in units.iter().enumerate() {
            let nodes = unit.semantic.nodes();
            for node in nodes.iter() {
                if let AstKind::VariableDeclarator(declarator) = node.kind() {
                    self.keep(index, node.id(), declarator, &mut found);
                }
                let AstKind::Class(class) = node.kind() else {
                    continue;
                };
                let Some(heritage) = &class.heritage else {
                    continue;
                };
                let in_copies = (self.copies.iter().enumerate())
                    .filter(|(_, copy)| {
                        copy.maker.0 == index
                            && (self.function(copy.maker))
                                .is_some_and(|maker| maker.span.contains_inclusive(class.span))
                    })
                    .map(|(copy, _)| Some(copy));
                let is_named = matches!(
                    self.value(index, &heritage.expression),
                    Some(Value::Class(..))
                );
                let is_repeated =
                    (nodes.ancestors(node.id())).any(|around| repeats(&around.kind()));
                for copy in in_copies.chain([None]).collect::<Vec<_>>() {
                    let given = self.given(index, &heritage.expression, copy);
                    if let (Some(id), Some(given)) = (copy, &given)
                        && heritage.type_arguments.is_none()
                    {
                        let parameters = self.parameters_of(given);
                        if let Some(written) = self.copies.get_mut(id)
                            && !parameters.is_empty()
                        {
                            written.generic.insert(place(class), parameters);
                        }
                    }
                    match given {
                        Some(Given::Made {
                            module,
                            place: declared,
                            copy: made_in,
                        }) => {
                            let base = MadeBase {
                                module,
                                place: place_in(declared, made_in),
                            };
                            let at = place_in(place(class), copy);
                            if !is_named {
                                found.held.insert(base.clone());
                            }
                            found.bases.insert((unit.key.clone(), at), base);
                        }
                        Some(Given::Named(base)) if is_repeated => {
                            self.extend(base, &mut found.extended);
                        }
                        _ => {}
                    }
                }
            }
        }
        found
    }

    /// The type parameters of the class `given`, with those it takes over from the one
    /// it extends.
    fn parameters_of(&mut self, given: &Given) -> Vec<String> {
        let (unit, class, copy) = match given {
            Given::Host(_) => return Vec::new(),
            Given::Named(class) => match self.exported(class) {
                Some(Value::Class(unit, class)) => (unit, class, None),
                _ => return Vec::new(),
            },
            Given::Made {
                module,
                place: (start, _),
                copy,
            } => {
                let found = self.by_key.get(module).and_then(|index| {
                    let unit = self.units.get(*index)?;
                    match unit.semantic.nodes().kind(*unit.classes.get(start)?) {
                        AstKind::Class(class) => Some((*index, class)),
                        _ => None,
                    }
                });
                let Some((unit, class)) = found else {
                    return Vec::new();
                };
                (unit, class, *copy)
            }
        };
        let mut parameters: Vec<_> = (class.type_parameters.iter())
            .flat_map(|declared| &declared.params)
            .map(|parameter| parameter.name.name.to_string())
            .collect();
        if copy.is_some()
            && let Some(heritage) = &class.heritage
            && heritage.type_arguments.is_none()
            && let Some(base) = self.given(unit, &heritage.expression, copy)
        {
            parameters.extend(self.parameters_of(&base));
        }
        parameters
    }

    /// Adds the class that `declarator`, a `const` of the module `unit` itself, gets
    /// from a call to those `found`.
    fn keep(
        &mut self,
        unit: usize,
        node: NodeId,
        declarator: &'p VariableDeclarator<'p>,
        found: &mut ClassCopies,
    ) {
        let units = self.units;
        let Some(module) = units.get(unit) else {
            return;
        };
        let nodes = module.semantic.nodes();
        let key = &module.key;
        let at_top = |around: NodeId| match nodes.parent_kind(around) {
            AstKind::Program(_) => true,
            AstKind::ExportDeclaration(_) => {
                matches!(
                    nodes.parent_kind(nodes.parent_id(around)),
                    AstKind::Program(_)
                )
            }
            _ => false,
        };
        if let BindingPattern::BindingIdentifier(name) = &declarator.id
            && matches!(nodes.parent_kind(node), AstKind::VariableDeclaration(all) if all.kind.is_const())
            && at_top(nodes.parent_id(node))
            && let Some(init) = &declarator.init
            && let Some(Given::Made {
                module: declared_in,
                place: declared,
                copy,
            }) = self.given(unit, init, None)
        {
            let made = MadeBase {
                module: declared_in,
                place: place_in(declared, copy),
            };
            found.held.insert(made.clone());
            found.kept.insert((key.clone(), name.span.start), made);
        }
    }

    /// Adds `class` and every class it extends to `extended`.
    fn extend(&mut self, class: QualifiedExport, extended: &mut HashSet<QualifiedExport>) {
        let mut next = Some(class);
        while let Some(name) = next.take() {
            let value = self.exported(&name);
            if extended.insert(name)
                && let Some(Value::Class(unit, declared)) = value
                && let Some(heritage) = &declared.heritage
                && let Some(Given::Named(base)) = self.given(unit, &heritage.expression, None)
            {
                next = Some(base);
            }
        }
    }

    /// What each module writes, with the calls `followed`.
    fn written(self, followed: Vec<(usize, Place, Called)>) -> HashMap<ModuleKey, WrittenCopies> {
        let mut written = HashMap::new();
        for (unit, at, copy) in followed {
            if let Some(call) = self.write_call(&mut written, unit, copy) {
                self.module(&mut written, unit).calls.insert(at, call);
            }
        }
        for &id in &self.order {
            let Some(copy) = self.copies.get(id) else {
                continue;
            };
            if !copy.is_inline
                && let Some(made) = self.copy_written(&mut written, id)
            {
                (self.module(&mut written, copy.maker.0).copies).push(made);
            }
        }
        for (maker, copies) in &self.choices {
            if let Some(copies) = copies
                && let Some(choice) = self.write_choice(&mut written, *maker, copies)
            {
                let is_answered =
                    (self.function(*maker)).is_some_and(|function| function.within.is_some());
                let module = self.module(&mut written, maker.0);
                if is_answered {
                    module.answered.insert(maker.1, choice);
                } else {
                    module.choices.insert(maker.1, choice);
                }
            }
        }
        #[expect(clippy::iter_over_hash_type, reason = "keyed inserts, one per maker")]
        for (maker, making) in &self.makers {
            if !making.is_read
                && let Some(function) = self.function(*maker)
            {
                let name = function.name.to_owned();
                (self.module(&mut written, maker.0).emptied)
                    .insert(function.declared().start, name);
            }
        }
        for &maker in &self.endless {
            self.write_refused(&mut written, maker, |name| {
                format!(
                    "`{name}` gives itself the class it makes (`{name}` -> its class -> \
                     `{name}`), so the number of its classes is known only when it runs; Rust \
                     needs each of them written"
                )
            });
        }
        for &maker in &self.untold {
            self.write_refused(&mut written, maker, |name| {
                format!(
                    "`{name}` may be given the class it makes, through a value nothing is known \
                     of (`{name}` -> its class -> that value -> `{name}`), so the number of its \
                     classes is known only when it runs; Rust needs \
                     each of them written"
                )
            });
        }
        written
    }

    /// The copy `id`.
    fn copy_written(
        &self,
        written: &mut HashMap<ModuleKey, WrittenCopies>,
        id: usize,
    ) -> Option<WrittenCopy> {
        let copy = self.copies.get(id)?;
        let unit = copy.maker.0;
        let function = self.function(copy.maker)?;
        let calls = (copy.calls.iter())
            .filter_map(|(at, called)| Some((*at, self.write_call(written, unit, *called)?)))
            .collect();
        let (mut renamed, mut parameters) = (Vec::new(), Vec::new());
        let mut classes = Vec::new();
        for (index, given) in &copy.given {
            let name = self.write_given(written, copy, *index, given);
            let is_named = copy.names(*index, given);
            if let Given::Named(class) = given {
                classes.push((class.clone(), name.clone()));
            }
            if is_named {
                renamed.extend(self.hiding(copy.maker, &name));
            }
            let is_evaluated = copy.evaluated.contains(index);
            let own = self.parameter(copy.maker, *index, (name, is_named));
            parameters.extend(own.map(|own| Renamed {
                is_evaluated,
                ..own
            }));
        }
        renamed.append(&mut parameters);
        Some(WrittenCopy {
            of: function.declared().start,
            inner: function.within.map(|_| copy.maker.1),
            name: copy.name.clone(),
            renamed,
            calls,
            ordinal: ordinal(id),
            after: copy.standing.after,
            given: classes,
            generic: copy.generic.clone(),
        })
    }

    /// What the module at `unit` writes.
    fn module<'w>(
        &self,
        written: &'w mut HashMap<ModuleKey, WrittenCopies>,
        unit: usize,
    ) -> &'w mut WrittenCopies {
        let key = self.unit(unit).map(|unit| unit.key.clone());
        written
            .entry(key.unwrap_or_else(|| ModuleKey::of_path("")))
            .or_default()
    }

    /// What a call in the module `unit` that is `called` becomes; the module imports the
    /// copy from another one.
    fn write_call(
        &self,
        written: &mut HashMap<ModuleKey, WrittenCopies>,
        unit: usize,
        called: Called,
    ) -> Option<WrittenCall> {
        let (Called::Copy(copy) | Called::Outer(copy) | Called::Inner(copy)) = called;
        let copy = self.copies.get(copy)?;
        if matches!(called, Called::Inner(_)) {
            return Some(WrittenCall {
                name: None,
                named: copy.left_out(),
                required: self.function(copy.maker)?.required(),
            });
        }
        if !copy.is_inline
            && copy.maker.0 != unit
            && let Some(from) = self.unit(copy.maker.0)
        {
            let from = specifier(&from.key);
            (self.module(written, unit).imports).insert(copy.name.clone(), from);
        }
        let named = match called {
            Called::Outer(_) => Vec::new(),
            Called::Copy(_) | Called::Inner(_) => copy.left_out(),
        };
        let maker = self.function(copy.maker)?;
        let function = match (&called, maker.within) {
            (Called::Outer(_), Some(outer)) => self.function((copy.maker.0, outer.start))?,
            _ => maker,
        };
        Some(WrittenCall {
            name: Some(copy.name.clone()),
            named,
            required: function.required(),
        })
    }

    /// How `maker` chooses among `copies`.
    fn write_choice(
        &self,
        written: &mut HashMap<ModuleKey, WrittenCopies>,
        maker: Maker,
        copies: &[usize],
    ) -> Option<WrittenChoice> {
        let (unit, function) = (self.unit(maker.0)?, self.function(maker)?);
        let parameters = self.makers.get(&maker)?.parameters.clone();
        let (mut arms, mut hiding) = (Vec::new(), Vec::new());
        for &id in copies {
            let copy = self.copies.get(id)?;
            let mut tests = Vec::new();
            for (index, given) in &copy.given {
                let is_made = matches!(given, Given::Made { .. });
                let class = match self.told_by(given) {
                    Some((name, _)) => name,
                    None => self.write_given(written, copy, *index, given),
                };
                hiding.extend(self.hiding(maker, &class));
                tests.push(WrittenTest {
                    index: *index,
                    class,
                    is_made,
                });
            }
            let call = self.write_call(written, maker.0, Called::Copy(id))?;
            let inline = if copy.is_inline {
                Some(self.copy_written(written, id)?)
            } else {
                None
            };
            arms.push(WrittenArm {
                tests,
                call,
                inline,
            });
        }
        let classes = unit.semantic.nodes().iter();
        let unknown = classes.filter_map(|node| match node.kind() {
            AstKind::Class(class) if function.span.contains_inclusive(class.span) => {
                let base = &class.heritage.as_ref()?.expression;
                self.hangs_on(maker, (maker.0, base))
                    .then_some(class.span.start)
            }
            _ => None,
        });
        Some(WrittenChoice {
            name: function.name.to_owned(),
            arms,
            unknown: unknown.collect(),
            parameters,
            hiding,
        })
    }

    /// Whether the class that `expression`, in the module `unit`, is depends on the class
    /// that `maker` is given.
    fn hangs_on(&self, maker: Maker, (unit, expression): (usize, &'p Expression<'p>)) -> bool {
        match self.value(unit, expression) {
            Some(Value::Parameter(of, index)) => {
                of == maker
                    && (self.makers.get(&maker)).is_some_and(|own| own.parameters.contains(&index))
            }
            Some(Value::Call(at, call)) => self.called(at, call).is_some_and(|(_, making)| {
                making.parameters.iter().any(|index| {
                    (call.arguments.get(*index))
                        .and_then(|argument| argument.as_expression())
                        .is_some_and(|argument| self.hangs_on(maker, (at, argument)))
                })
            }),
            _ => false,
        }
    }

    /// The name that stands for the class `given` in a test, where one is made at each
    /// evaluation, with that class.
    fn told_by(&self, given: &Given) -> Option<(String, MadeBase)> {
        let Given::Made {
            module,
            place,
            copy,
        } = given
        else {
            return None;
        };
        let unit = self.by_key.get(module)?;
        let (start, end) = place_in(*place, *copy);
        let base = MadeBase {
            module: module.clone(),
            place: (start, end),
        };
        Some((format!("{PREFIX}{unit}:{start}:{end}"), base))
    }

    /// The names that stand for classes in the tests written; see [`ClassCopies::told`].
    fn told(&self) -> HashMap<String, MadeBase> {
        (self.choices.values().flatten().flatten())
            .filter_map(|copy| self.copies.get(*copy))
            .flat_map(|copy| &copy.given)
            .filter_map(|(_, given)| self.told_by(given))
            .collect()
    }

    /// What the parameter `index` of `copy`, which stands for `given`, becomes.
    fn write_given(
        &self,
        written: &mut HashMap<ModuleKey, WrittenCopies>,
        copy: &Copy,
        index: usize,
        given: &Given,
    ) -> String {
        let unit = copy.maker.0;
        match given {
            Given::Host(name) => name.clone(),
            Given::Named(class) => {
                if self.unit(unit).is_some_and(|unit| unit.key == class.module) {
                    return class.name.clone();
                }
                let name = format!("{PREFIX}{}", class.name);
                (self.module(written, unit).imports).insert(name.clone(), specifier(&class.module));
                (written.entry(class.module.clone()).or_default().exports)
                    .insert(name.clone(), class.name.clone());
                name
            }
            Given::Made { .. } => (copy.standing.names.get(&index).cloned())
                .unwrap_or_else(|| format!("{}#{index}", copy.name)),
        }
    }

    /// The parameter `index` of `maker`, which becomes `name`.
    fn parameter(
        &self,
        maker: Maker,
        index: usize,
        (name, is_named): (String, bool),
    ) -> Option<Renamed> {
        let unit = self.unit(maker.0)?;
        let parameter = self.function(maker)?.parameters.items.get(index)?;
        let BindingPattern::BindingIdentifier(binding) = &parameter.pattern else {
            return None;
        };
        Some(Renamed {
            index: Some(index),
            mentions: unit.mentions(binding.symbol_id.get()?),
            name,
            is_named,
            is_evaluated: false,
        })
    }

    /// What `maker` declares as `name`, which a class of that name must not become.
    fn hiding(&self, maker: Maker, name: &str) -> Vec<Renamed> {
        let (Some(unit), Some(function)) = (self.unit(maker.0), self.function(maker)) else {
            return Vec::new();
        };
        let scoping = unit.semantic.scoping();
        (scoping.symbol_ids())
            .filter(|symbol| {
                scoping.symbol_name(*symbol) == name
                    && (function.declared()).contains_inclusive(scoping.symbol_span(*symbol))
            })
            .map(|symbol| Renamed {
                index: None,
                mentions: unit.mentions(symbol),
                name: format!("{name}#own"),
                is_named: false,
                is_evaluated: false,
            })
            .collect()
    }

    /// Says why the classes of `maker` cannot be written.
    fn write_refused(
        &self,
        written: &mut HashMap<ModuleKey, WrittenCopies>,
        maker: Maker,
        reason: impl FnOnce(&str) -> String,
    ) {
        let (Some(unit), Some(function)) = (self.unit(maker.0), self.function(maker)) else {
            return;
        };
        let reason = reason(function.name);
        let heritages = unit
            .semantic
            .nodes()
            .iter()
            .filter_map(|node| match node.kind() {
                AstKind::Class(class) if function.span.contains_inclusive(class.span) => {
                    Some(class.heritage.as_ref()?.expression.span().start)
                }
                _ => None,
            });
        (self.module(written, maker.0).endless).extend(heritages.map(|at| (at, reason.clone())));
    }
}

/// What tells the classes of the copy `copy` from those of the others: their
/// declarations end this many places later.
fn ordinal(copy: usize) -> u32 {
    u32::try_from(copy).map_or(u32::MAX, |copy| copy.saturating_add(1))
}

/// Where the class at `(start, end)` stands in the copy `copy`.
fn place_in((start, end): Place, copy: Option<usize>) -> Place {
    (start, end.saturating_add(copy.map_or(0, ordinal)))
}

/// Write what `copies` says of `program`; see the module docs.
pub(crate) fn rewrite<'a>(
    program: &mut Program<'a>,
    copies: &WrittenCopies,
    allocator: &'a Allocator,
) {
    let mut writer = CopyWriter {
        copies,
        allocator,
        builder: AstBuilder::new(allocator),
        copy: None,
        choice: None,
        depth: 0,
        functions: HashMap::new(),
        placed: HashSet::new(),
    };
    writer.functions = {
        let mut originals = Originals {
            writer: &writer,
            functions: HashMap::new(),
        };
        originals.visit_program(program);
        originals.functions
    };
    let mut links = crate::prototype_members::imports(&copies.imports, allocator);
    links.extend(writer.exports());
    writer.visit_program(program);
    let own = std::mem::replace(&mut program.body, ArenaVec::new_in(&allocator));
    program.body.extend(links);
    program.body.extend(own);
}

/// The visitor of [`rewrite`].
struct CopyWriter<'c, 'a> {
    /// What to write.
    copies: &'c WrittenCopies,
    /// Holds what is written.
    allocator: &'a Allocator,
    /// Builds it.
    builder: AstBuilder<'a>,
    /// The copy being written, with the class each type parameter it lost names.
    copy: Option<(&'c WrittenCopy, Vec<(String, String)>)>,
    /// The function being written that chooses among its copies.
    choice: Option<&'c WrittenChoice>,
    /// How many lists of statements are around.
    depth: usize,
    /// The functions that have copies, as the source writes them, by where they
    /// start.
    functions: HashMap<u32, Function<'a>>,
    /// The copies that stand after a class and are written.
    placed: HashSet<u32>,
}

impl<'c, 'a> CopyWriter<'c, 'a> {
    /// The exports of the classes that other modules name.
    fn exports(&self) -> Vec<Statement<'a>> {
        let span = Span::new(0, 0);
        let builder = &self.builder;
        let specifiers = (self.copies.exports.iter())
            .map(|(exported, local)| {
                let local =
                    IdentifierReference::new(span, self.allocator.alloc_str(local), builder);
                ExportSpecifier::new(
                    span,
                    ModuleExportName::IdentifierReference(local),
                    ModuleExportName::new_identifier_name(
                        span,
                        self.allocator.alloc_str(exported),
                        builder,
                    ),
                    ImportOrExportKind::Value,
                    builder,
                )
            })
            .collect::<Vec<_>>();
        if specifiers.is_empty() {
            return Vec::new();
        }
        Vec::from([Statement::new_export_named_declaration(
            span,
            ArenaVec::from_iter_in(specifiers, &self.allocator),
            ImportOrExportKind::Value,
            builder,
        )])
    }

    /// The function that `statement` declares or names, as a declaration.
    fn declared(&self, statement: &Statement<'a>) -> Option<Function<'a>> {
        let allocator = self.allocator;
        let variable = |variable: &VariableDeclaration<'a>| {
            let mut variable = variable.clone_in(allocator);
            crate::lowering::function_of_const(&mut variable, &self.builder, allocator)
        };
        Some(match statement {
            Statement::FunctionDeclaration(function) => function.clone_in(allocator).unbox(),
            Statement::VariableDeclaration(declaration) => variable(declaration)?,
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => function.clone_in(allocator).unbox(),
                Declaration::VariableDeclaration(declaration) => variable(declaration)?,
                _ => return None,
            },
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    function.clone_in(allocator).unbox()
                }
                _ => return None,
            },
            _ => return None,
        })
    }

    /// The copy `copy` of its function.
    fn write_copy(&mut self, copy: &'c WrittenCopy) -> Option<Statement<'a>> {
        let mut function = self.functions.get(&copy.of)?.clone_in(self.allocator);
        let name = self.allocator.alloc_str(&copy.name);
        function.id = Some(BindingIdentifier::new(function.span, name, &self.builder));
        let named = if copy.inner.is_none() {
            self.leave_out(copy, &mut function.params, &mut function.type_parameters)
        } else {
            Vec::new()
        };
        function.return_type = None;
        let around = self.copy.replace((copy, named));
        walk_mut::walk_function(self, &mut function, ScopeFlags::Function);
        self.copy = around;
        let span = function.span;
        let function = ArenaBox::new_in(function, &self.allocator);
        if self.depth > 1 {
            return Some(Statement::FunctionDeclaration(function));
        }
        let declared = Declaration::FunctionDeclaration(function);
        let export = ExportDeclaration::boxed(span, declared, &self.builder);
        Some(Statement::ExportDeclaration(export))
    }

    /// Takes the parameters that `copy` names a class for out of `parameters`, and the
    /// type parameters that say what those are. Answers the class each of these names.
    fn leave_out(
        &self,
        copy: &WrittenCopy,
        parameters: &mut FormalParameters<'a>,
        types: &mut Option<ArenaBox<'a, TSTypeParameterDeclaration<'a>>>,
    ) -> Vec<(String, String)> {
        let mut named = Vec::new();
        for written in copy.renamed.iter().rev() {
            let Some(index) = written.index else {
                continue;
            };
            let Some(parameter) = parameters.items.get_mut(index) else {
                continue;
            };
            let unknown = TSType::new_ts_unknown_keyword(parameter.span, &self.builder);
            let annotation = TSTypeAnnotation::boxed(parameter.span, unknown, &self.builder);
            if let Some(annotation) = parameter.type_annotation.replace(annotation)
                && let TSType::TSTypeReference(reference) = &annotation.type_annotation
                && let TSTypeName::IdentifierReference(name) = &reference.type_name
            {
                named.push((name.name.to_string(), written.name.clone()));
            }
            if !written.is_named {
                continue;
            }
            if !written.is_evaluated {
                parameters.items.remove(index);
                continue;
            }
            let at = parameter.span;
            let nothing = TSType::new_ts_undefined_keyword(at, &self.builder);
            parameter.type_annotation = Some(TSTypeAnnotation::boxed(at, nothing, &self.builder));
            // No mention of the parameter: those name the class.
            let name = self.allocator.alloc_str(&format!("{PREFIX}{index}"));
            let at = Span::empty(at.start);
            parameter.pattern = BindingPattern::new_binding_identifier(at, name, &self.builder);
        }
        if let Some(declared) = types {
            (declared.params)
                .retain(|own| !named.iter().any(|(name, _)| own.name.name == name.as_str()));
        }
        *types = types.take().filter(|declared| !declared.params.is_empty());
        named
    }

    /// The copy being written, where the function at `start` is the one that is given its
    /// classes.
    fn inner_of(&self, start: u32) -> Option<&'c WrittenCopy> {
        let (copy, _) = self.copy.as_ref()?;
        (copy.inner == Some(start)).then_some(*copy)
    }

    /// Leaves the function of `statement` with nothing to do: every call of it calls
    /// a copy.
    fn empty(&self, statement: &mut Statement<'a>) {
        let text = "function f(): never { throw new TypeError(\"no class was given\"); }";
        let mut parsed = crate::prototype_members::parse(text, self.allocator);
        Placed(statement.span()).visit_program(&mut parsed);
        let Some(Statement::FunctionDeclaration(mut empty)) = parsed.body.pop() else {
            return;
        };
        let start = Self::function_start(statement);
        let name = start.and_then(|start| self.copies.emptied.get(&start));
        let Some(name) = name else {
            return;
        };
        let name = self.allocator.alloc_str(name);
        empty.id = Some(BindingIdentifier::new(empty.span, name, &self.builder));
        Self::put(statement, empty);
    }

    /// Writes `function` in the place of the one that `statement` declares or names.
    fn put(statement: &mut Statement<'a>, function: ArenaBox<'a, Function<'a>>) {
        match statement {
            Statement::ExportDeclaration(export) => {
                export.declaration = Declaration::FunctionDeclaration(function);
            }
            Statement::ExportDefaultDeclaration(export) => {
                export.declaration = ExportDefaultDeclarationKind::FunctionDeclaration(function);
            }
            _ => *statement = Statement::FunctionDeclaration(function),
        }
    }

    /// Makes the function of `statement` ask which class it was given; see [`choices`].
    fn choose(&mut self, statement: &mut Statement<'a>, choice: &'c WrittenChoice) {
        let Some(mut function) = Self::function_start(statement)
            .and_then(|start| Some(self.functions.get(&start)?.clone_in(self.allocator)))
        else {
            return;
        };
        let span = function.span;
        let name = self.allocator.alloc_str(&choice.name);
        function.id = Some(BindingIdentifier::new(span, name, &self.builder));
        function.return_type = Some(self.any(span));
        let asked = self.asked(&mut function.params, choice);
        self.choice = Some(choice);
        walk_mut::walk_function(self, &mut function, ScopeFlags::Function);
        self.choice = None;
        if let Some(body) = &mut function.body {
            self.ask(&mut body.statements, choice, asked, None, span);
        }
        Self::put(statement, ArenaBox::new_in(function, &self.allocator));
    }

    /// Makes `function`, which another one answers, ask which class it was given.
    fn choose_answered(&mut self, function: &mut Expression<'a>, choice: &'c WrittenChoice) {
        let (own, span) = (function.clone_in(self.allocator), function.span());
        self.choice = Some(choice);
        let asked = match function {
            Expression::ArrowFunctionExpression(arrow) => {
                arrow.return_type = Some(self.any(span));
                let asked = self.asked(&mut arrow.params, choice);
                walk_mut::walk_arrow_function_expression(self, arrow);
                self.answer_in_block(arrow);
                asked
            }
            Expression::FunctionExpression(function) => {
                function.return_type = Some(self.any(span));
                let asked = self.asked(&mut function.params, choice);
                walk_mut::walk_function(self, function, ScopeFlags::Function);
                asked
            }
            _ => return,
        };
        self.choice = None;
        let statements = match function {
            Expression::ArrowFunctionExpression(arrow) => arrow
                .body
                .as_function_body_mut()
                .map(|body| &mut body.statements),
            Expression::FunctionExpression(function) => {
                function.body.as_mut().map(|body| &mut body.statements)
            }
            _ => None,
        };
        if let Some(statements) = statements {
            self.ask(statements, choice, asked, Some(&own), span);
        }
    }

    /// Makes `(x) => value` the same with a `return`.
    fn answer_in_block(&self, arrow: &mut ArrowFunctionExpression<'a>) {
        let Some(value) = arrow.body.as_expression_mut() else {
            return;
        };
        let value = value.take_in(&self.allocator);
        let mut parsed = self.statements("(() => { return 0; })", &[], arrow.span);
        if let Some(Statement::ExpressionStatement(statement)) = parsed.pop()
            && let Expression::ParenthesizedExpression(inner) = statement.unbox().expression
            && let Expression::ArrowFunctionExpression(block) = inner.unbox().expression
        {
            arrow.body = block.unbox().body;
            if let Some(body) = arrow.body.as_function_body_mut()
                && let Some(Statement::ReturnStatement(answer)) = body.statements.first_mut()
            {
                answer.argument = Some(value);
            }
        }
    }

    /// Makes the `parameters` of a function that chooses take any value.
    fn asked(&self, parameters: &mut FormalParameters<'a>, choice: &WrittenChoice) -> Asked<'a> {
        let (mut names, mut taken) = (Vec::new(), Vec::new());
        for (index, parameter) in parameters.items.iter_mut().enumerate() {
            if choice.parameters.contains(&index) {
                parameter.type_annotation = Some(self.any(parameter.span));
            }
            let name = if let BindingPattern::BindingIdentifier(name) = &parameter.pattern {
                name.name.to_string()
            } else {
                // The copy takes it apart as well.
                let name = format!("{PREFIX}{index}");
                let own = self.allocator.alloc_str(&name);
                let at = Span::empty(parameter.span.start);
                let whole = BindingPattern::new_binding_identifier(at, own, &self.builder);
                taken.push((
                    std::mem::replace(&mut parameter.pattern, whole),
                    name.clone(),
                    at,
                ));
                name
            };
            names.push(name);
        }
        let rest = parameters.rest.as_ref().and_then(|rest| {
            let name = rest.rest.argument.get_identifier_name()?;
            Some((name.to_string(), Span::empty(rest.span.start)))
        });
        Asked { names, rest, taken }
    }

    /// Writes the questions of `choice` before the `statements` of a function.
    fn ask(
        &mut self,
        statements: &mut ArenaVec<'a, Statement<'a>>,
        choice: &'c WrittenChoice,
        asked: Asked<'a>,
        own: Option<&Expression<'a>>,
        span: Span,
    ) {
        let after = std::mem::replace(statements, ArenaVec::new_in(&self.allocator));
        for arm in &choice.arms {
            let given = (asked.names.as_slice(), asked.rest.as_ref());
            let arm = self.arm(arm, given, own, span);
            statements.extend(arm);
        }
        for (pattern, name, at) in asked.taken {
            statements.push(self.take_apart(pattern, &name, at));
        }
        statements.extend(after);
    }

    /// `undefined as any`.
    fn absent(&self, span: Span) -> Argument<'a> {
        let absent = Expression::new_identifier(span, "undefined", &self.builder);
        let any = TSType::new_ts_any_keyword(span, &self.builder);
        Expression::new_ts_as_expression(span, absent, any, &self.builder).into()
    }

    /// The type `any`.
    fn any(&self, span: Span) -> ArenaBox<'a, TSTypeAnnotation<'a>> {
        let any = TSType::new_ts_any_keyword(span, &self.builder);
        TSTypeAnnotation::boxed(span, any, &self.builder)
    }

    /// The statements that `text` writes at `span`, where `$0`, `$1` and so on are `names`.
    fn statements(&self, text: &str, names: &[&str], span: Span) -> Vec<Statement<'a>> {
        let mut parsed = crate::prototype_members::parse(text, self.allocator);
        Placed(span).visit_program(&mut parsed);
        let names = names.iter().map(|name| self.allocator.alloc_str(name));
        Numbered(names.collect()).visit_program(&mut parsed);
        parsed.body.into_iter().collect()
    }

    /// `if (Base === Point) return Tagged_Point(size);`. Where the copy stands there
    /// itself, it is `own` with its classes.
    fn arm(
        &mut self,
        arm: &'c WrittenArm,
        (parameters, rest): (&[String], Option<&(String, Span)>),
        own: Option<&Expression<'a>>,
        span: Span,
    ) -> Vec<Statement<'a>> {
        let mut names: Vec<&str> = Vec::new();
        let mut number = |name| {
            names.push(name);
            format!("${}", names.len().saturating_sub(1))
        };
        let tests: Vec<_> = (arm.tests.iter())
            .filter_map(|test| {
                let parameter = number(parameters.get(test.index)?);
                let asks = if test.is_made { "instanceof" } else { "===" };
                Some(format!("{parameter} {asks} {}", number(&test.class)))
            })
            .collect();
        let callee = number(arm.call.name.as_deref().unwrap_or_default());
        let mut given: Vec<_> = (parameters.iter().enumerate())
            .filter_map(|(index, name)| {
                (arm.call.named.iter().find(|left| left.index == index)).map_or_else(
                    || Some(number(name)),
                    |left| left.is_evaluated.then(|| "undefined".to_owned()),
                )
            })
            .collect();
        given.extend(rest.map(|(rest, _)| format!("...{}", number(rest))));
        let text = format!(
            "if ({}) return {callee}({});",
            tests.join(" && "),
            given.join(", ")
        );
        let mut written = self.statements(&text, &names, span);
        if let Some(Statement::IfStatement(asks)) = written.first_mut()
            && let Statement::ReturnStatement(answer) = &mut asks.consequent
            && let Some(Expression::CallExpression(call)) = &mut answer.argument
        {
            // What is spread has to be iterable, which its place says: it is not that
            // of what is compared.
            if let Some((_, at)) = rest
                && let Some(Argument::SpreadElement(more)) = call.arguments.last_mut()
            {
                Placed(*at).visit_expression(&mut more.argument);
            }
            if let (Some(copy), Some(own)) = (&arm.inline, own) {
                let mut own = own.clone_in(self.allocator);
                self.copy = Some((copy, Vec::new()));
                self.visit_expression(&mut own);
                self.copy = None;
                call.callee = own;
            }
        }
        written
    }

    /// `const { size } = given;`, for the parameter `pattern`.
    fn take_apart(&self, pattern: BindingPattern<'a>, name: &str, span: Span) -> Statement<'a> {
        let mut statements = self.statements("const taken = $0;", &[name], span);
        if let Some(Statement::VariableDeclaration(declaration)) = statements.first_mut()
            && let Some(taken) = declaration.declarations.first_mut()
        {
            taken.id = pattern;
        }
        (statements.pop()).unwrap_or_else(|| Statement::new_empty_statement(span, &self.builder))
    }

    /// Throws what Node does for a class that extends no class, or says that the program
    /// was not seen to give the one that `class` extends.
    fn no_class(&mut self, class: &mut Class<'a>) -> Vec<Statement<'a>> {
        let text = "const class_given: any = 0; \
                    throw new TypeError(typeof class_given === \"function\" \
                    ? `class ${class_given.name} cannot be extended here: no call was seen to give it` \
                    : `Class extends value ${String(class_given)} is not a constructor or null`);";
        let mut statements = self.statements(text, &[], class.span);
        if let Some(Statement::VariableDeclaration(given)) = statements.first_mut()
            && let Some(given) = given.declarations.first_mut()
            && let Some(base) = &mut class.heritage
        {
            let mut base = base.expression.take_in(&self.allocator);
            self.visit_expression(&mut base);
            given.init = Some(base);
        }
        statements
    }

    /// Where the function starts that `statement` declares, or that the `const` it
    /// declares alone names.
    fn function_start(statement: &Statement<'a>) -> Option<u32> {
        let variable = |variable: &VariableDeclaration<'a>| {
            let init = variable.declarations.first()?.init.as_ref()?;
            Some(init.get_inner_expression().span().start)
        };
        match statement {
            Statement::FunctionDeclaration(function) => Some(function.span.start),
            Statement::VariableDeclaration(declaration) => variable(declaration),
            Statement::ExportDeclaration(export) => match &export.declaration {
                Declaration::FunctionDeclaration(function) => Some(function.span.start),
                Declaration::VariableDeclaration(declaration) => variable(declaration),
                _ => None,
            },
            Statement::ExportDefaultDeclaration(export) => match &export.declaration {
                ExportDefaultDeclarationKind::FunctionDeclaration(function) => {
                    Some(function.span.start)
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Makes `class` one of the type parameters `given` too, and what it extends that at
    /// each of them.
    fn take_over(&self, class: &mut Class<'a>, given: &[String]) {
        let names: Vec<_> = given.iter().map(|name| format!("{name}_given")).collect();
        let text = format!("class C<{0}> extends B<{0}> {{}}", names.join(", "));
        let mut parsed = crate::prototype_members::parse(&text, self.allocator);
        Placed(class.span).visit_program(&mut parsed);
        let Some(Statement::ClassDeclaration(mut parsed)) = parsed.body.pop() else {
            return;
        };
        match (&mut class.type_parameters, parsed.type_parameters.take()) {
            (Some(own), Some(mut taken)) => {
                let taken = std::mem::replace(&mut taken.params, ArenaVec::new_in(&self.allocator));
                own.params.extend(taken);
            }
            (own, taken) => *own = taken,
        }
        if let (Some(extends), Some(read)) = (&mut class.heritage, &mut parsed.heritage) {
            extends.type_arguments = read.type_arguments.take();
        }
    }

    /// Whether the class at `start` extends what may be no class the program was seen to
    /// give.
    fn lacks_class(&self, start: u32) -> bool {
        self.copy.is_none() && (self.choice).is_some_and(|choice| choice.unknown.contains(&start))
    }

    /// What `name` at `span` becomes.
    fn mention(&self, span: Span) -> Option<&'a str> {
        let renamed = match (&self.copy, self.choice) {
            (Some((copy, _)), _) => &copy.renamed,
            (None, Some(choice)) => &choice.hiding,
            (None, None) => return None,
        };
        let name = (renamed.iter().rev())
            .find(|parameter| parameter.mentions.contains(&(span.start, span.end)))?;
        Some(self.allocator.alloc_str(&name.name))
    }
}

/// The parameters of a function that chooses among its copies.
struct Asked<'a> {
    /// The name of each.
    names: Vec<String>,
    /// That of the rest, and its place.
    rest: Option<(String, Span)>,
    /// What those without a name of their own take apart, by the name they got, and the
    /// place of each.
    taken: Vec<(BindingPattern<'a>, String, Span)>,
}

/// Writes each name `$0`, `$1` and so on as the one of that place.
struct Numbered<'a>(Vec<&'a str>);

impl<'a> VisitMut<'a> for Numbered<'a> {
    fn visit_identifier_reference(&mut self, name: &mut IdentifierReference<'a>) {
        let number = (name.name.strip_prefix('$')).and_then(|number| number.parse::<usize>().ok());
        if let Some(own) = number.and_then(|number| self.0.get(number)) {
            name.name = (*own).into();
        }
    }
}

/// Finds the functions that have copies; see [`CopyWriter::functions`].
struct Originals<'w, 'c, 'a> {
    /// Reads them.
    writer: &'w CopyWriter<'c, 'a>,
    /// Those found.
    functions: HashMap<u32, Function<'a>>,
}

impl<'a> Visit<'a> for Originals<'_, '_, 'a> {
    fn visit_statement(&mut self, statement: &Statement<'a>) {
        if let Some(start) = CopyWriter::function_start(statement)
            && (self.writer.copies.choices.contains_key(&start)
                || (self.writer.copies.copies.iter()).any(|copy| copy.of == start))
            && let Some(function) = self.writer.declared(statement)
        {
            self.functions.insert(start, function);
        }
        walk::walk_statement(self, statement);
    }
}

impl<'a> VisitMut<'a> for CopyWriter<'_, 'a> {
    fn visit_function(&mut self, function: &mut Function<'a>, flags: ScopeFlags) {
        if let Some(copy) = self.inner_of(function.span.start) {
            let named = self.leave_out(copy, &mut function.params, &mut function.type_parameters);
            function.return_type = None;
            self.copy = Some((copy, named));
        }
        walk_mut::walk_function(self, function, flags);
    }

    fn visit_arrow_function_expression(&mut self, arrow: &mut ArrowFunctionExpression<'a>) {
        if let Some(copy) = self.inner_of(arrow.span.start) {
            let named = self.leave_out(copy, &mut arrow.params, &mut arrow.type_parameters);
            arrow.return_type = None;
            self.copy = Some((copy, named));
        }
        walk_mut::walk_arrow_function_expression(self, arrow);
    }

    fn visit_statements(&mut self, statements: &mut ArenaVec<'a, Statement<'a>>) {
        self.depth += 1;
        let copies = self.copies;
        let within = self.copy.as_ref().map_or(0, |(copy, _)| copy.ordinal);
        // A function is there before any statement runs, so the copies may stand
        // first: each before what extends a class it makes.
        let mut written = ArenaVec::new_in(&self.allocator);
        if within == 0 {
            let starts = (statements.iter())
                .filter_map(Self::function_start)
                .collect::<HashSet<_>>();
            for copy in &copies.copies {
                if copy.after.is_none() && starts.contains(&copy.of) {
                    written.extend(self.write_copy(copy));
                }
            }
        }
        let own = std::mem::replace(statements, ArenaVec::new_in(&self.allocator));
        for mut statement in own {
            let span = statement.span();
            if Self::function_start(&statement)
                .is_some_and(|start| copies.emptied.contains_key(&start))
            {
                self.empty(&mut statement);
            } else if let Some(choice) = (self.copy.is_none() && self.choice.is_none())
                .then(|| copies.choices.get(&Self::function_start(&statement)?))
                .flatten()
            {
                self.choose(&mut statement, choice);
            } else if let Statement::ClassDeclaration(class) = &mut statement
                && self.lacks_class(span.start)
            {
                // Nothing after it runs.
                written.extend(self.no_class(class));
                break;
            } else {
                self.visit_statement(&mut statement);
            }
            written.push(statement);
            for copy in &copies.copies {
                if let Some(after) = copy.after
                    && after.within == within
                    && span.start <= after.class
                    && after.class < span.end
                    && self.placed.insert(copy.ordinal)
                {
                    written.extend(self.write_copy(copy));
                }
            }
        }
        *statements = written;
        self.depth -= 1;
    }

    fn visit_expression(&mut self, value: &mut Expression<'a>) {
        if let Expression::ClassExpression(class) = value
            && self.lacks_class(class.span.start)
        {
            let span = class.span;
            let thrown = self.no_class(class);
            let mut made = self.statements("(() => {})()", &[], span);
            if let Some(Statement::ExpressionStatement(statement)) = made.pop() {
                let mut called = statement.unbox().expression;
                if let Expression::CallExpression(call) = &mut called
                    && let Expression::ParenthesizedExpression(callee) = &mut call.callee
                    && let Expression::ArrowFunctionExpression(arrow) = &mut callee.expression
                    && let Some(body) = arrow.body.as_function_body_mut()
                {
                    body.statements.extend(thrown);
                }
                *value = called;
            }
            return;
        }
        let answered = (self.copy.is_none() && self.choice.is_none())
            .then(|| self.copies.answered.get(&value.span().start))
            .flatten();
        if let Some(choice) = answered
            && value.is_function()
        {
            self.choose_answered(value, choice);
            return;
        }
        walk_mut::walk_expression(self, value);
    }

    fn visit_call_expression(&mut self, call: &mut CallExpression<'a>) {
        walk_mut::walk_call_expression(self, call);
        // A copy also holds what stands around the function that makes the class.
        let own = (self.copy.as_ref()).and_then(|(copy, _)| copy.calls.get(&place(call)));
        if let Some(written) = own.or_else(|| self.copies.calls.get(&place(call))) {
            if let Some(name) = &written.name {
                let at = call.callee.span();
                let name = self.allocator.alloc_str(name);
                call.callee = Expression::new_identifier(at, name, &self.builder);
            }
            call.type_arguments = None;
            // Only a call through a name without a type leaves one out, which is then
            // read at the type of its parameter as what such code gives.
            let at = Span::empty(call.span.end);
            while call.arguments.len() < written.required
                && !call.arguments.iter().any(Argument::is_spread)
            {
                call.arguments.push(self.absent(at));
            }
            for left in &written.named {
                if !left.is_evaluated {
                    call.arguments.remove(left.index);
                } else if let Some(argument) = (call.arguments)
                    .get_mut(left.index)
                    .and_then(|argument| argument.as_expression_mut())
                {
                    let (at, value) = (argument.span(), argument.take_in(&self.allocator));
                    let void = UnaryOperator::Void;
                    *argument = Expression::new_unary_expression(at, void, value, &self.builder);
                }
            }
        }
    }

    fn visit_identifier_reference(&mut self, name: &mut IdentifierReference<'a>) {
        if let Some(written) = self.mention(name.span) {
            name.name = written.into();
        }
    }

    fn visit_binding_identifier(&mut self, name: &mut BindingIdentifier<'a>) {
        if let Some(written) = self.mention(name.span) {
            name.name = written.into();
        }
    }

    fn visit_ts_type(&mut self, ty: &mut TSType<'a>) {
        if let Some((_, named)) = &self.copy
            && let TSType::TSTypeReference(reference) = ty
            && let TSTypeName::IdentifierReference(name) = &reference.type_name
            && let Some((_, class)) = named.iter().find(|(own, _)| own == name.name.as_str())
        {
            let class = TSTypeQueryExprName::new_identifier_reference(
                name.span,
                self.allocator.alloc_str(class),
                &self.builder,
            );
            *ty = TSType::new_ts_type_query(reference.span, class, None, &self.builder);
            return;
        }
        walk_mut::walk_ts_type(self, ty);
    }

    fn visit_class(&mut self, class: &mut Class<'a>) {
        walk_mut::walk_class(self, class);
        if let Some((copy, _)) = &self.copy {
            // Where a decorator answers it, it takes the place of a class that code
            // constructs. The checker refuses every other `new` of an abstract class.
            class.r#abstract &= class.body.body.iter().any(is_abstract);
            if let Some(given) = copy.generic.get(&place(class)) {
                self.take_over(class, given);
            }
            class.span.end = class.span.end.saturating_add(copy.ordinal);
        }
    }
}
