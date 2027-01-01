//! In-memory tsrs program construction.
//!
//! Smelt hands the checker the exact source text it parsed with oxc, so the
//! program is built over an in-memory file system rooted at [`ROOT`] instead
//! of the real disk. The TypeScript lib files come from tsrs's bundled copies
//! (`include_str!`-embedded), which keeps type facts hermetic: the same input
//! text always produces the same types, whatever is installed on the machine.
//!
//! The program is single-threaded. tsrs, like TypeScript, may split a program
//! across several checkers, and types from different checkers cannot be
//! compared. Smelt needs one consistent type identity across every file, so
//! everything goes through one checker.

#![expect(
    clippy::redundant_pub_crate,
    reason = "program construction is called from the crate root"
)]

use std::collections::{HashMap, HashSet};
use std::fmt::{Display, Write as _};
use std::sync::{Arc, Mutex, OnceLock};

use tsrs_ast::{SourceFile, SourceFileParseOptions};
use tsrs_compiler::{CompilerHost, Program, ProgramOptions, new_compiler_host, new_program};
use tsrs_contentmapper as contentmapper;
use tsrs_core::tspath::Path as TsPath;
use tsrs_core::{CompilerOptions, Context, P, Tristate};
use tsrs_diagnostics::Message;
use tsrs_tsoptions::{self as tsoptions, ParseConfigHost, ParsedCommandLine};
use tsrs_vfs::{FS, bundled, cachedvfs, vfstest};

use crate::TsTypesError;
use crate::layered_fs::ROOT;
use crate::module_edges::ModuleEdge;

/// Path of the declaration of the test frameworks Smelt models itself.
const TEST_FRAMEWORK_DECLARATIONS: &str = "/smelt/__smelt_test_frameworks.d.ts";

/// The test-framework surface Smelt lowers natively, as the checker sees it.
///
/// The program holds only the project's own sources, so `vitest` would resolve to
/// nothing and `vi.fn(impl)` would be `any`, losing the signature of every mock:
/// `memoize(vi.fn((a: number[]) => 0), { getCacheKey: (x) => x.join() })` could
/// not type `x`. `vi.fn` keeps the implementation's type, which is optional
/// as in vitest (`vi.fn<() => void>()` names the type alone).
///
/// A mock (`SmeltMock<F>`) is the function with vitest's `MockInstance` API, its
/// members typed from `F` as vitest types them (`mock.calls` are
/// `Parameters<F>[]`, `mockReturnValue` takes a `ReturnType<F>`); a thrown or
/// rejected value is the source's `unknown`.
///
/// The assertion API (`expect`, `expectTypeOf`, `describe`, ...) is
/// [`SmeltTestApi`]: callable with type arguments and chainable through any
/// member, as vitest's own types are. `any` refused a type argument
/// (`expectTypeOf(x).toEqualTypeOf<T>()` was TS2347, "untyped function calls
/// may not accept type arguments"), an error vitest's declarations never give.
const TEST_FRAMEWORK_TEXT: &str = r#"
type SmeltProcedure = (...args: any[]) => any;
type SmeltMockResult<R> =
  | { type: "return"; value: R }
  | { type: "throw"; value: unknown }
  | { type: "incomplete"; value: undefined };
type SmeltMockSettledResult<R> =
  | { type: "fulfilled"; value: R }
  | { type: "rejected"; value: unknown }
  | { type: "incomplete"; value: undefined };
interface SmeltMockState<F extends SmeltProcedure> {
  calls: Parameters<F>[];
  lastCall: Parameters<F> | undefined;
  results: SmeltMockResult<ReturnType<F>>[];
  settledResults: SmeltMockSettledResult<Awaited<ReturnType<F>>>[];
  instances: ReturnType<F>[];
  contexts: ThisParameterType<F>[];
  invocationCallOrder: number[];
}
interface SmeltMockInstance<F extends SmeltProcedure> {
  mock: SmeltMockState<F>;
  getMockName(): string;
  mockName(name: string): this;
  mockClear(): this;
  mockReset(): this;
  mockRestore(): void;
  getMockImplementation(): F | undefined;
  mockImplementation(implementation: F): this;
  mockImplementationOnce(implementation: F): this;
  withImplementation(implementation: F, callback: () => Promise<void>): Promise<this>;
  withImplementation(implementation: F, callback: () => void): this;
  mockReturnThis(): this;
  mockReturnValue(value: ReturnType<F>): this;
  mockReturnValueOnce(value: ReturnType<F>): this;
  mockResolvedValue(value: Awaited<ReturnType<F>>): this;
  mockResolvedValueOnce(value: Awaited<ReturnType<F>>): this;
  mockRejectedValue(error: unknown): this;
  mockRejectedValueOnce(error: unknown): this;
}
type SmeltMock<F extends SmeltProcedure> = F & SmeltMockInstance<F>;
type SmeltMethod<T> = T extends SmeltProcedure ? T : SmeltProcedure;
interface SmeltVi {
  fn<F extends SmeltProcedure = SmeltProcedure>(implementation?: F): SmeltMock<F>;
  spyOn<T, K extends keyof T>(object: T, method: K, accessType?: "get" | "set"): SmeltMock<SmeltMethod<T[K]>>;
  [member: string]: any;
}
interface SmeltTestApi {
  <A = any, B = any, C = any>(...args: any[]): SmeltTestApi;
  [member: string]: SmeltTestApi;
}
interface SmeltTestContext {
  task: any;
  skip: (...args: any[]) => any;
  signal: AbortSignal;
  expect: SmeltTestApi;
  onTestFailed: (handler: SmeltProcedure) => void;
  onTestFinished: (handler: SmeltProcedure) => void;
  [member: string]: any;
}
type SmeltTestName = string | number | Function;
interface SmeltEach<Context> {
  (strings: TemplateStringsArray, ...values: any[]): (name: SmeltTestName, fn: (context: any) => any, options?: any) => void;
  <T extends any[] | [any]>(cases: ReadonlyArray<T>): (name: SmeltTestName, fn: (...args: T) => any, options?: any) => void;
  <T>(cases: ReadonlyArray<T>): (name: SmeltTestName, fn: (...args: T[]) => any, options?: any) => void;
}
interface SmeltCaseApi<Context> {
  (name: SmeltTestName, fn?: (context: Context) => any, options?: any): void;
  (name: SmeltTestName, options: object, fn?: (context: Context) => any): void;
  each: SmeltEach<Context>;
  for: SmeltEach<Context>;
  skip: SmeltCaseApi<Context>;
  only: SmeltCaseApi<Context>;
  todo: SmeltCaseApi<Context>;
  concurrent: SmeltCaseApi<Context>;
  sequential: SmeltCaseApi<Context>;
  shuffle: SmeltCaseApi<Context>;
  fails: SmeltCaseApi<Context>;
  skipIf(condition: any): SmeltCaseApi<Context>;
  runIf(condition: any): SmeltCaseApi<Context>;
  extend<T = {}>(fixtures: any): SmeltCaseApi<Context & T>;
}
type SmeltHook<Context> = (fn: (context: Context) => any, timeout?: number) => void;
declare module "vitest" {
  export const vi: SmeltVi;
  export const describe: SmeltCaseApi<void>, suite: SmeltCaseApi<void>;
  export const it: SmeltCaseApi<SmeltTestContext>, test: SmeltCaseApi<SmeltTestContext>, bench: SmeltCaseApi<void>;
  export const expect: SmeltTestApi, expectTypeOf: SmeltTestApi, assertType: SmeltTestApi, assert: SmeltTestApi;
  export const beforeAll: SmeltHook<any>, afterAll: SmeltHook<any>;
  export const beforeEach: SmeltHook<SmeltTestContext>, afterEach: SmeltHook<SmeltTestContext>;
  export const onTestFailed: (handler: SmeltProcedure) => void, onTestFinished: (handler: SmeltProcedure) => void;
  export type Mock<F extends SmeltProcedure = SmeltProcedure> = SmeltMock<F>;
  export type MockInstance<F extends SmeltProcedure = SmeltProcedure> = SmeltMock<F>;
  export type MockedFunction<F extends SmeltProcedure> = SmeltMock<F>;
  export type Mocked<T> = T & { [K in keyof T]: T[K] extends SmeltProcedure ? SmeltMock<T[K]> : T[K] };
  export type TestContext = SmeltTestContext;
  export type TaskContext = SmeltTestContext;
  export type RunnerTestSuite = any;
  export type RunnerTestCase = any;
  export type RunnerTask = any;
  export type Suite = any;
  export type Test = any;
  export type ExpectStatic = SmeltTestApi;
  export type Assertion<T = any> = SmeltTestApi;
}
declare module "@effect/vitest" {
  export * from "vitest";
}
declare module "@fast-check/vitest" {
  export * from "vitest";
}
"#;

/// Whether every program already declares the module `specifier`: a test
/// framework Smelt models, or a module of the vendored `@types/node`
/// (`"fs"`, `"node:fs"`, `"timers/promises"`).
#[must_use]
pub fn declares_module(specifier: &str) -> bool {
    let double = format!("declare module \"{specifier}\"");
    let single = format!("declare module '{specifier}'");
    TEST_FRAMEWORK_TEXT.contains(&double)
        || crate::node_types::NODE_TYPE_FILES
            .iter()
            .any(|(_, text)| text.contains(&double) || text.contains(&single))
}

/// A whole program for the checker: the sources it walks, declarations it
/// only reads, and what its imports name.
///
/// The transpiler builds one from the module graph it lowers, so each import
/// names the very file Smelt resolved it to (`module_edges`), and a
/// module Smelt provides without TypeScript source (a Python module imported
/// from TypeScript) is a `declarations` entry at the path the import names.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct CheckProgram {
    /// Files whose types are collected, as for [`crate::analyze`].
    pub sources: Vec<SourceInput>,
    /// Files in the program that are only read (generated declarations).
    pub declarations: Vec<SourceInput>,
    /// The imports whose module is a source or declaration of the program.
    pub module_edges: Vec<ModuleEdge>,
    /// The `tsconfig.json` of the project on disk, which says how strictly its
    /// sources are written ([`strictness`]).
    pub project_config: Option<String>,
}

impl CheckProgram {
    /// A program of `sources` with nothing else.
    #[must_use]
    pub fn of_sources(sources: Vec<SourceInput>) -> Self {
        Self {
            sources,
            ..Self::default()
        }
    }

    /// This program with `declarations` read alongside its sources.
    #[must_use]
    pub fn with_declarations(mut self, declarations: Vec<SourceInput>) -> Self {
        self.declarations = declarations;
        self
    }

    /// This program with its imports resolving through `module_edges`.
    #[must_use]
    pub fn with_module_edges(mut self, module_edges: Vec<ModuleEdge>) -> Self {
        self.module_edges = module_edges;
        self
    }

    /// This program as strict as the `tsconfig.json` at `path` says.
    #[must_use]
    pub fn with_project_config(mut self, path: impl Into<String>) -> Self {
        self.project_config = Some(path.into());
        self
    }
}

/// The program path of a file located at `location`, as [`SourceInput`] places it.
fn program_path_of(location: &str) -> String {
    format!(
        "{ROOT}/{}",
        normalize_segments(&location.replace('\\', "/"))
    )
}

/// The path and the text of the library's declarations of what a decorator is
/// told (`lib.decorators.d.ts`), which every program the checker reads has.
#[must_use]
pub fn decorator_declarations() -> Option<(String, &'static str)> {
    let path = format!("{}/lib.decorators.d.ts", bundled::lib_path());
    let text = bundled::embedded_file(&path)?;
    Some((path, text))
}

/// Whether the file at `path` is a declaration file of the library, which the
/// checker has already.
#[must_use]
pub fn is_library_file(path: &str) -> bool {
    path.starts_with(&bundled::lib_path())
}

/// One source file to analyse.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct SourceInput {
    /// Path relative to the project root, with `/` separators (`src/index.ts`).
    pub path: String,
    /// Exact source text; byte offsets into it are the span keys of the results.
    pub text: String,
    /// Where the file lives, when `path` (the key results are filed under)
    /// is not itself a path that keeps relative imports resolvable, such as a
    /// working-directory-relative `../src/lib.ts`. Absolute paths are best.
    pub location: Option<String>,
    /// Whether a Python module of the project imports this file, so that Python
    /// code reads the values it exports.
    pub read_by_python: bool,
    /// Whether this is code of a package under the types the package declares, which
    /// nobody checked it against ([`crate::analyze_published`]).
    pub published: bool,
}

impl SourceInput {
    /// Creates an input from a relative path and its source text.
    #[must_use]
    pub fn new(path: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            text: text.into(),
            location: None,
            read_by_python: false,
            published: false,
        }
    }

    /// Says whether the file is code of a package under the types it declares.
    #[must_use]
    pub const fn published(mut self, published: bool) -> Self {
        self.published = published;
        self
    }

    /// Says whether a Python module of the project imports the file.
    #[must_use]
    pub const fn read_by_python(mut self, read: bool) -> Self {
        self.read_by_python = read;
        self
    }

    /// Places the file at `location` in the program while keeping `path` as its key.
    #[must_use]
    pub fn located_at(mut self, location: impl Into<String>) -> Self {
        self.location = Some(location.into());
        self
    }

    /// Path of this file relative to [`ROOT`].
    ///
    /// Relative inputs keep their layout; absolute inputs (`/home/me/pkg/a.ts`)
    /// are re-rooted under [`ROOT`] with their full path, so relative imports
    /// between inputs resolve exactly as they do on disk.
    pub(crate) fn root_relative_path(&self) -> String {
        normalize_segments(
            &self
                .location
                .as_ref()
                .unwrap_or(&self.path)
                .replace('\\', "/"),
        )
    }

    /// Absolute path of this file inside the virtual program.
    pub(crate) fn program_path(&self) -> String {
        program_path_of(self.location.as_ref().unwrap_or(&self.path))
    }
}

/// Resolves `.` and `..` segments and drops leading `/` and `./`.
///
/// The in-memory file system keys files by their exact path, so a dependency
/// recorded as `pkg/app/../src/lib.ts` must be stored as `pkg/src/lib.ts` for
/// the relative import `../src/lib` to find it.
fn normalize_segments(path: &str) -> String {
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    segments.join("/")
}

/// Supplies the config parser with the virtual file system.
struct ConfigHost {
    /// File system the config file is read from.
    fs: Arc<dyn FS>,
}

impl ParseConfigHost for ConfigHost {
    fn fs(&self) -> &dyn FS {
        &*self.fs
    }

    fn get_current_directory(&self) -> &'static str {
        ROOT
    }
}

/// Renders the `tsconfig.json` for `program`.
///
/// What the project itself says of strictness goes over these ([`strictness`]).
/// The options are the strict profile Smelt's check pipeline requires
/// (`specs/check-pipeline.md`): `strict` (exact optional properties off, as
/// in `tsc --strict`), the newest ECMAScript lib (Smelt models ES2024 APIs
/// such as `String.prototype.isWellFormed`; one it does not model is refused
/// by lowering, not by the checker) with the DOM libs that type the web
/// globals Smelt models (`URL`, `fetch`, `TextEncoder`) and Node's own
/// declarations (`types: ["node"]`, the vendored `@types/node`) for the host
/// globals and `node:` modules, bundler resolution so extensionless and `.ts`
/// relative imports between inputs resolve where no edge of the program says
/// what they name ([`crate::module_edges`]), `module: preserve` so that a file
/// may have both `import` declarations and `import x = require(..)`, and
/// `moduleDetection: force` because Smelt treats every file as a module (an import-free file is
/// not a global script whose declarations collide).
///
/// `preserve` differs from `esnext` here in one thing: `import x =
/// require(..)` and `export =` are allowed. The rest stays. What follows from
/// `module` when it is not written (`moduleResolution`, `resolveJsonModule`)
/// comes from the resolution, which is `bundler` for both; a required module
/// resolves by the `require` condition and an imported one by `import` under
/// both; `esModuleInterop` and `allowSyntheticDefaultImports` are always on
/// since TypeScript 6; and which imports are left out matters only to the
/// JavaScript a checker emits, which Smelt does not use.
fn tsconfig_json(program: &CheckProgram) -> String {
    let mut files = format!(
        "\"{}\"",
        TEST_FRAMEWORK_DECLARATIONS.trim_start_matches("/smelt/")
    );
    for input in program.sources.iter().chain(&program.declarations) {
        let _ = write!(
            files,
            ",\"{}\"",
            input.root_relative_path().replace('"', "\\\"")
        );
    }
    let node = json_string(NODE_CONDITION);
    format!(
        r#"{{
  "compilerOptions": {{
    "strict": true,
    "target": "esnext",
    "lib": ["esnext", "dom", "dom.iterable"],
    "module": "preserve",
    "moduleDetection": "force",
    "moduleResolution": "bundler",
    "allowImportingTsExtensions": true,
    "noEmit": true,
    "skipLibCheck": true,
    "types": ["node"],
    "customConditions": [{node}]
  }},
  "files": [{files}]
}}"#
    )
}

/// `text` as a JSON string literal.
fn json_string(text: &str) -> String {
    let mut quoted = String::from("\"");
    for ch in text.chars() {
        match ch {
            '"' => quoted.push_str("\\\""),
            '\\' => quoted.push_str("\\\\"),
            other => quoted.push(other),
        }
    }
    quoted.push('"');
    quoted
}

/// The compiler options of the `tsconfig.json` at `path`, with all it extends.
fn project_options(path: &str) -> Option<P<CompilerOptions>> {
    let host = ConfigHost {
        fs: Arc::new(tsrs_vfs::osvfs::fs()),
    };
    // An empty list of files, so that nothing is searched for them.
    let text = format!("{{\"extends\": {}, \"files\": []}}", json_string(path));
    let directory = path
        .rsplit_once('/')
        .map_or("/", |(directory, _)| directory);
    let name = format!("{directory}/smelt.tsconfig.json");
    let source = tsoptions::new_tsconfig_source_file_from_file_path(
        &name,
        tsrs_core::tspath::to_path(&name, directory, true),
        &text,
    );
    let parsed = tsoptions::parse_json_source_file_config_file_content(
        source,
        &host,
        directory,
        None,
        None,
        &name,
        &[],
        None,
    );
    parsed.parsed_config.compiler_options
}

/// The condition packages are read under because the program is one of Node's.
/// The checker leaves it to the project where a bundler resolves.
const NODE_CONDITION: &str = "node";

/// The `customConditions` of the project whose `tsconfig.json` is at `path`:
/// the conditions its packages are read under besides Node's own.
#[must_use]
pub fn custom_conditions(path: &str) -> Vec<String> {
    let options = project_options(path);
    options
        .and_then(|found| found.custom_conditions.clone())
        .unwrap_or_default()
}

/// The checks of the strict family that the project's `tsconfig.json` at `path`,
/// with all it extends, turns off.
///
/// A project written without one of them has code that check refuses, and that
/// `tsc` accepts: a parameter without a type is `any` where `noImplicitAny` is
/// off. The one that stays on whatever the project says is `strictNullChecks`:
/// without it a type does not say where `null` and `undefined` are, and the
/// generated program would be wrong about them. The other options of the
/// project are not read here. They say where output goes, or report more, or
/// are Smelt's to fix (the library, the module kind). Its `customConditions` are
/// taken, since lowering resolves packages under them too.
///
/// A file that is missing or is no configuration turns nothing off.
fn strictness(path: &str) -> CompilerOptions {
    let mut relaxed = CompilerOptions::default();
    let Some(options) = project_options(path) else {
        return relaxed;
    };
    let is_off = |own: Tristate| {
        own == Tristate::False || own == Tristate::Unknown && options.strict == Tristate::False
    };
    for (own, taken) in [
        (options.no_implicit_any, &mut relaxed.no_implicit_any),
        (options.no_implicit_this, &mut relaxed.no_implicit_this),
        (
            options.strict_bind_call_apply,
            &mut relaxed.strict_bind_call_apply,
        ),
        (
            options.strict_builtin_iterator_return,
            &mut relaxed.strict_builtin_iterator_return,
        ),
        (
            options.strict_function_types,
            &mut relaxed.strict_function_types,
        ),
        (
            options.strict_property_initialization,
            &mut relaxed.strict_property_initialization,
        ),
        (
            options.use_unknown_in_catch_variables,
            &mut relaxed.use_unknown_in_catch_variables,
        ),
    ] {
        if is_off(own) {
            *taken = Tristate::False;
        }
    }
    if let Some(own) = &options.custom_conditions {
        let node = std::iter::once(NODE_CONDITION.to_owned());
        relaxed.custom_conditions = Some(node.chain(own.iter().cloned()).collect());
    }
    relaxed
}

/// Immutable static declarations shared across every program in the process:
/// the test-framework declarations and the vendored `@types/node` files.
struct StaticBaseFiles {
    /// Virtual file system holding all static base files.
    fs: Arc<dyn FS>,
    /// Program paths of every file stored in [`Self::fs`].
    paths: HashSet<String>,
}

/// Returns the process-wide static declaration file system and its path set,
/// constructed once on first use.
fn static_base_files() -> &'static StaticBaseFiles {
    static BASE: OnceLock<StaticBaseFiles> = OnceLock::new();
    BASE.get_or_init(|| {
        let count = crate::node_types::NODE_TYPE_FILES.len().saturating_add(1);
        let mut entries = Vec::with_capacity(count);
        let mut paths = HashSet::with_capacity(count);
        entries.push((
            TEST_FRAMEWORK_DECLARATIONS.to_owned(),
            TEST_FRAMEWORK_TEXT.to_owned(),
        ));
        paths.insert(TEST_FRAMEWORK_DECLARATIONS.to_owned());
        for (path, text) in crate::node_types::NODE_TYPE_FILES {
            let full = format!("{ROOT}/{path}");
            paths.insert(full.clone());
            entries.push((full, (*text).to_owned()));
        }
        StaticBaseFiles {
            // The files never change, and every program asks for the same ones:
            // each import of `@types/node` looks for a package in each directory
            // above it.
            fs: Arc::new(cachedvfs::from(vfstest::from_map(entries, true))),
            paths,
        }
    })
}

/// Whether `file_name` refers to an immutable embedded TypeScript lib or
/// vendored static declaration whose parsed AST can be safely shared across
/// every program in the process.
fn is_immutable_stdlib_file(file_name: &str) -> bool {
    bundled::embedded_file(file_name).is_some() || static_base_files().paths.contains(file_name)
}

/// One process-wide cached entry for a parsed immutable declaration file.
type CachedSourceSlot = Arc<OnceLock<Option<P<SourceFile>>>>;

/// The slots of every declaration file asked for so far.
type SourceSlots = Mutex<HashMap<SourceFileParseOptions, CachedSourceSlot>>;

/// Process-wide parse cache for immutable TypeScript stdlib (`lib.*.d.ts`) and
/// vendored declaration (`@types/node`, test framework) [`SourceFile`]s, keyed
/// by [`SourceFileParseOptions`].
///
/// Each entry holds its own [`OnceLock`], so concurrent checker threads parse
/// distinct lib files in parallel while ensuring each file is parsed (and
/// bound via [`SourceFile::bind_once`]) at most once per process.
fn cached_stdlib_slot(opts: &SourceFileParseOptions) -> CachedSourceSlot {
    static CACHE: OnceLock<SourceSlots> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let mut guard = cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(slot) = guard.get(opts) {
        return Arc::clone(slot);
    }
    let slot = Arc::new(OnceLock::new());
    guard.insert(opts.clone(), Arc::clone(&slot));
    slot
}

/// [`CompilerHost`] wrapper that caches parsed [`SourceFile`]s for immutable
/// TypeScript standard library and vendored Node declaration files across
/// programs within the process.
struct CachingCompilerHost {
    /// Underlying tsrs compiler host.
    inner: Arc<dyn CompilerHost>,
}

impl CompilerHost for CachingCompilerHost {
    fn fs(&self) -> &dyn FS {
        self.inner.fs()
    }

    fn default_library_path(&self) -> &str {
        self.inner.default_library_path()
    }

    fn get_current_directory(&self) -> &str {
        self.inner.get_current_directory()
    }

    fn trace(&self, msg: &'static Message, args: &[&dyn Display]) {
        self.inner.trace(msg, args);
    }

    fn get_source_file(&self, opts: SourceFileParseOptions) -> Option<P<SourceFile>> {
        if !is_immutable_stdlib_file(&opts.file_name) {
            return self.inner.get_source_file(opts);
        }
        let slot = cached_stdlib_slot(&opts);
        *slot.get_or_init(|| {
            // Allocate cached stdlib ASTs in the permanent thread arena so
            // they always outlive any per-program region.
            let _arena = tsrs_core::arena::enter_thread_arena();
            self.inner.get_source_file(opts)
        })
    }

    fn get_content_mapped_source_files(
        &self,
        parse_options: SourceFileParseOptions,
        mapper: &contentmapper::Mapper,
    ) -> Result<contentmapper::SourceFiles, contentmapper::Error> {
        self.inner
            .get_content_mapped_source_files(parse_options, mapper)
    }

    fn content_mapper_project(&self) -> Option<Arc<dyn contentmapper::Project>> {
        self.inner.content_mapper_project()
    }

    fn get_resolved_project_reference(
        &self,
        file_name: &str,
        path: TsPath,
    ) -> Option<P<ParsedCommandLine>> {
        self.inner.get_resolved_project_reference(file_name, path)
    }
}

/// Builds the program for `inputs`.
///
/// The program and its file system are leaked: tsrs hands out `&'static`
/// programs whose arena outlives every type and node it produced. Immutable
/// bundled `lib.*.d.ts` and vendored `@types/node` [`SourceFile`]s are parsed
/// and bound once per process and reused across every program.
///
/// # Errors
///
/// Returns [`TsTypesError::Config`] when the generated `tsconfig.json` does
/// not parse; option diagnostics are reported as part of the error.
pub(crate) fn build_program(program: &CheckProgram) -> Result<&'static Program, TsTypesError> {
    let config_path = format!("{ROOT}/tsconfig.json");
    let mut files: Vec<(String, String)> = Vec::with_capacity(
        program
            .sources
            .len()
            .saturating_add(program.declarations.len())
            .saturating_add(1),
    );
    files.extend(
        program
            .sources
            .iter()
            .chain(&program.declarations)
            .map(|input| (input.program_path(), input.text.clone())),
    );
    files.push((config_path.clone(), tsconfig_json(program)));
    let memory: Arc<dyn FS> = Arc::new(vfstest::from_map(files, true));
    let static_base = Arc::clone(&static_base_files().fs);
    let fs: Arc<dyn FS> = Arc::new(bundled::wrap_fs(crate::layered_fs::LayeredFs::new(
        static_base,
        memory,
    )));
    let config_host = ConfigHost {
        fs: Arc::clone(&fs),
    };
    let relaxed = program.project_config.as_deref().map(strictness);
    let (config, diagnostics) = tsoptions::get_parsed_command_line_of_config_file(
        &config_path,
        relaxed.as_ref(),
        None,
        &config_host,
        None,
    );
    let Some(parsed) = config.filter(|_| diagnostics.is_empty()) else {
        let messages: Vec<&str> = diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message_text())
            .collect();
        return Err(TsTypesError::Config(messages.join("; ")));
    };
    let inner_host = new_compiler_host(ROOT, fs, &bundled::lib_path(), None, None, None);
    let host: Arc<dyn CompilerHost> = Arc::new(CachingCompilerHost { inner: inner_host });
    let mut options = ProgramOptions::new(P::new(parsed), host);
    options.single_threaded = Tristate::True;
    options.create_module_resolver = Some(crate::module_edges::resolver_of(
        &program.module_edges,
        program_path_of,
    ));
    new_program(&Context::background(), options)
        .map_err(|error| TsTypesError::Checker(format!("building the program: {error:?}")))
}

#[cfg(test)]
#[expect(
    clippy::panic_in_result_fn,
    reason = "tests assert on the options and use `?` for setup failures"
)]
mod tests {
    use std::{fs, io};

    use super::{custom_conditions, strictness};

    /// What a project changes, in text, and its conditions.
    type Changed = (String, Vec<String>);

    /// What a project changes whose `tsconfig.json` has the options `own`, over a
    /// file it extends with the options `base`.
    fn changed(base: &str, own: &str) -> io::Result<Changed> {
        let directory = tempfile::tempdir()?;
        let file = directory.path().join("tsconfig.json");
        let options = |text: &str| format!("\"compilerOptions\": {{{text}}}");
        fs::write(
            directory.path().join("base.json"),
            format!("{{{}}}", options(base)),
        )?;
        fs::write(
            &file,
            format!("{{\"extends\": \"./base.json\", {}}}", options(own)),
        )?;
        let path = file.display().to_string();
        Ok((format!("{:?}", strictness(&path)), custom_conditions(&path)))
    }

    #[test]
    fn each_check_of_the_strict_family_is_the_projects_to_turn_off() -> io::Result<()> {
        let (nothing, _) = changed("", "")?;
        for option in tsrs_tsoptions::OPTIONS_DECLARATIONS.iter() {
            if !option.strict_flag {
                continue;
            }
            let off = format!("\"{}\": false", option.name);
            let on = format!("\"{}\": true", option.name);
            // Without it a type does not say where `null` is.
            let kept = option.name == "strictNullChecks";
            assert_eq!(changed(&off, "")?.0 == nothing, kept, "{off}");
            assert_eq!(changed("\"strict\": false", &on)?.0, {
                let others = tsrs_tsoptions::OPTIONS_DECLARATIONS
                    .iter()
                    .filter(|other| other.strict_flag && other.name != option.name)
                    .map(|other| format!("\"{}\": false", other.name))
                    .collect::<Vec<_>>();
                changed("", &others.join(", "))?.0
            });
            assert_eq!(changed(&off, &on)?.0, nothing, "{on}");
        }
        Ok(())
    }

    #[test]
    fn a_project_says_its_conditions_where_its_configuration_is_whole() -> io::Result<()> {
        let (_, own) = changed("\"customConditions\": [\"source\"]", "")?;
        assert_eq!(own, ["source"]);
        let missing = custom_conditions("/not/there/tsconfig.json");
        assert_eq!(missing, Vec::<String>::new());
        Ok(())
    }
}
