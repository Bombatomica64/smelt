# Configuration: `Smelt.toml`

smelt projects are configured via a `Smelt.toml` manifest at the project root, modeled after `Cargo.toml`. The CLI commands (`smelt build`, `smelt check`, `smelt clean`) operate on the current directory's manifest by default.

## Rationale

Passing source files on the command line (`smelt build app.ts`) does not scale beyond toy examples. A manifest gives us:

- A canonical project root.
- A place to declare entry points and let smelt discover the rest via imports.
- A place to pin Rust dependency versions for the generated `Cargo.toml`.
- A place to configure strictness, output paths, and (eventually) optimization levels.
- A familiar mental model for anyone who has used Cargo, npm, or Poetry.

## Example

```toml
[project]
name = "my-app"
version = "0.1.0"
description = "An Express app smelted into Rust"

[sources]
# Entry points. smelt walks imports from here to discover the rest.
entries = ["src/main.ts"]
# Optional: extra roots searched during import resolution.
roots = ["src", "lib"]

[output]
target = "./dist"
crate-name = "my_app"
# "program" emits src/main.rs; "library" emits src/lib.rs.
kind = "program"
# If true, smelt also runs `cargo build` after emitting.
build = false

[rust]
edition = "2024"

[rust.dependencies]
axum = "0.7"
tokio = { version = "1", features = ["full"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[strict]
# v1.0: both flags must be true. Non-strict mode is not supported.
typescript = true
python = true
```

## Section Reference

### `[project]`

| Key           | Type   | Required | Description                              |
| ------------- | ------ | -------- | ---------------------------------------- |
| `name`        | string | yes      | Project name. Used as default crate-name |
| `version`     | string | yes      | Semver. Propagated to generated Cargo.toml |
| `description` | string | no       | Free-form                                |

### `[sources]`

| Key       | Type            | Required | Description                                              |
| --------- | --------------- | -------- | -------------------------------------------------------- |
| `entries` | array of string | yes      | At least one. Paths relative to manifest                 |
| `roots`   | array of string | no       | Extra directories searched when resolving bare imports   |

### `[output]`

| Key          | Type   | Default              | Description                                      |
| ------------ | ------ | -------------------- | ------------------------------------------------ |
| `target`     | string | `./dist`             | Where to emit the generated Rust crate           |
| `crate-name` | string | `project.name` (snake_cased) | Name of the generated Rust crate         |
| `kind`       | string | `"program"`          | Output target kind: `"program"` or `"library"`   |
| `build`      | bool   | `false`              | If true, run `cargo build` after emitting        |
| `source-comments` | bool | `true`            | Start each generated module with `// source: <path>`, the file it comes from, relative to `Smelt.toml` (`../…` outside its folder). Nothing else depends on it. `smelt build --source-comments <true\|false>` decides for one run |

### `[rust]`

| Key            | Type   | Default  | Description                              |
| -------------- | ------ | -------- | ---------------------------------------- |
| `edition`      | string | `2024`   | Rust edition for the generated crate. Only `"2024"` is accepted: generated code and the inlined runtime use let-chains and the 2024 keyword rules, so an older edition is refused when the manifest is read |
| `allocator`    | string | `"mimalloc"` | The program's memory allocator. `"mimalloc"` is C code and needs a C compiler for the target at build time; `"system"` keeps the platform's. A library leaves the choice to the program that uses it |
| `avx2`         | bool   | `true`   | Build a program for x86-64 processors with AVX2 (`x86-64-v3`: Intel since 2013, AMD since 2015), on Linux, macOS and the other Unixes. See below |
| `release-profile` | string | `"optimized"` | `"optimized"` (thin LTO, one codegen unit), `"whole-program"` (fat LTO) or `"default"` (Cargo's own) |

#### AVX2

The flag is in `.cargo/config.toml` of the generated crate, so `smelt build`, `smelt tune` and plain `cargo build` in that folder all use it. No result depends on it.

- A program built with it checks the processor before it starts. Without AVX2 it prints one line that says so and ends with status 1.
- Cargo reads that file only when it runs in the folder: `cargo build --manifest-path dist/Cargo.toml` from elsewhere builds without AVX2, and so does `RUSTFLAGS` in the environment, which replaces every configured flag. Both programs are correct, and neither has the check.
- It also takes the place of a `build.rustflags` in your own Cargo configuration; write yours under `[target.'cfg(unix)']` and Cargo joins them.
- Other processors (ARM) and Windows are built as before. When cross-compiling, `--target` decides.
- A machine without AVX2 that builds without `--target` needs `avx2 = false`, because macros and build scripts get the same flags and run there.
- A `.cargo/config.toml` you wrote in the folder yourself is left alone.
- A library gets no flag: Cargo takes flags from the program being built, never from a dependency.

### `[rust.dependencies]`

Same syntax as a Cargo `[dependencies]` table. These get copied into the generated `Cargo.toml`. smelt may *add* dependencies it knows are needed (e.g. `serde_json` if JSON literals appear), but will never override a user-specified version: an entry here replaces smelt's for that crate, features included, so it has to carry what generated code needs (`tokio` needs `rt`, `macros`, `time`, `net` and `sync`).

### `[build]`

| Key           | Type   | Default  | Description |
| ------------- | ------ | -------- | ----------- |
| `define`      | table  | `{}`     | Build-time defines, spelled like Bun's `--define`; consulted only to decide whether a package's typed version applies |
| `type-errors` | string | `"deny"` | What `smelt build` does when the type checkers (TypeScript's, ty for Python) report an error or cannot run: `"deny"` refuses to lower the program, `"allow"` prints the errors as warnings and lowers it anyway. `--allow-type-errors` allows for one run |

### `[strict]`

| Key          | Type | Default | Description                                            |
| ------------ | ---- | ------- | ------------------------------------------------------ |
| `typescript` | bool | `true`  | v1.0: must be `true`. Reserved for relaxation in v2+   |
| `python`     | bool | `true`  | v1.0: must be `true`. Reserved for relaxation in v2+   |

## Output Layout

Given the example above, `smelt build` produces:

```
dist/
├── Cargo.toml          # generated, do not edit
├── .cargo/config.toml  # build flags (AVX2), programs only
├── src/
│   ├── main.rs         # from src/main.ts
│   └── ...             # other modules discovered via imports
└── .smelt-cache/       # incremental build state (v2.0+)
```

For `output.kind = "library"`, the crate root is `src/lib.rs` instead of `src/main.rs`.

The generated `Cargo.toml` should never be checked into source control. Add `dist/` to `.gitignore` by default in `smelt new`.

## CLI Commands

| Command                     | Description                                             |
| --------------------------- | ------------------------------------------------------- |
| `smelt new <name>`          | Scaffold a new project with `Smelt.toml`, `src/`, etc.  |
| `smelt build`               | Read manifest, transpile, emit Rust crate               |
| `smelt tune [-- <args>]`    | Build a program tuned to a recorded run                 |
| `smelt check`               | Type-check and validate without emitting                |
| `smelt dump-hir <file>`     | Print HIR for a single source file (debug)              |
| `smelt dump-mir <file>`     | Print MIR for a single source file (debug)              |
| `smelt clean`               | Remove `output.target`                                  |

All commands accept `--manifest-path <path>` to override the default search.

## Error Behavior

- Missing `Smelt.toml`: error with suggestion to run `smelt new`.
- Missing required key: error with the section and key name.
- `strict.typescript = false` or `strict.python = false` in v1.0: error explaining strict mode is required.
- Unknown key: warning, not an error. (Future-proofing for newer manifests on older smelt versions.)
