export const seen = [];
export function note(value, context) { seen.push(`${typeof value} ${String(context.name)} ${context.private}`); }
export function traced(value, context) {
    return function (...args) { seen.push(`in ${String(context.name)}`); return value.call(this, ...args); };
}
