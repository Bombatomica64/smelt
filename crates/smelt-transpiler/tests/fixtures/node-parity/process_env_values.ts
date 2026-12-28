/** `process.env` is one object: aliased, passed on, taken apart, listed and written. */
const { env, argv } = process;
console.log(env.NOPE_X === undefined, typeof env, Array.isArray(argv), env.PATH === process.env.PATH, env["PATH"] === env.PATH);
const { PATH, NOPE_Y = "default" } = process.env; console.log(PATH === env.PATH, NOPE_Y);
const { env: { NOPE_Z = "z" } } = process; console.log(NOPE_Z);
function port(from: NodeJS.ProcessEnv): string { return from.SMELT_PORT ?? "3000"; }
function named(from: Record<string, string | undefined>, name: string): string { return from[name] ?? "none"; }
console.log(port(process.env), named(env, "SMELT_PORT"));
process.env.SMELT_PORT = "80"; console.log(port(process.env), named(env, "SMELT_PORT"), env.SMELT_PORT, process.env.SMELT_PORT);
env.SMELT_PORT = "81"; console.log(process.env.SMELT_PORT, "SMELT_PORT" in process.env, "NOPE_X" in env, Object.keys(env).includes("SMELT_PORT"));
delete process.env.SMELT_PORT; console.log(env.SMELT_PORT, "SMELT_PORT" in env, { ...env }.PATH === PATH, process.env === env);
const own = process; console.log(own.env.PATH === PATH, own.argv.length === argv.length);
export {};
