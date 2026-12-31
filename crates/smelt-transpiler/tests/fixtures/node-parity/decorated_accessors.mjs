var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
var __esDecorate = (this && this.__esDecorate) || function (ctor, descriptorIn, decorators, contextIn, initializers, extraInitializers) {
    function accept(f) { if (f !== void 0 && typeof f !== "function") throw new TypeError("Function expected"); return f; }
    var kind = contextIn.kind, key = kind === "getter" ? "get" : kind === "setter" ? "set" : "value";
    var target = !descriptorIn && ctor ? contextIn["static"] ? ctor : ctor.prototype : null;
    var descriptor = descriptorIn || (target ? Object.getOwnPropertyDescriptor(target, contextIn.name) : {});
    var _, done = false;
    for (var i = decorators.length - 1; i >= 0; i--) {
        var context = {};
        for (var p in contextIn) context[p] = p === "access" ? {} : contextIn[p];
        for (var p in contextIn.access) context.access[p] = contextIn.access[p];
        context.addInitializer = function (f) { if (done) throw new TypeError("Cannot add initializers after decoration has completed"); extraInitializers.push(accept(f || null)); };
        var result = (0, decorators[i])(kind === "accessor" ? { get: descriptor.get, set: descriptor.set } : descriptor[key], context);
        if (kind === "accessor") {
            if (result === void 0) continue;
            if (result === null || typeof result !== "object") throw new TypeError("Object expected");
            if (_ = accept(result.get)) descriptor.get = _;
            if (_ = accept(result.set)) descriptor.set = _;
            if (_ = accept(result.init)) initializers.unshift(_);
        }
        else if (_ = accept(result)) {
            if (kind === "field") initializers.unshift(_);
            else descriptor[key] = _;
        }
    }
    if (target) Object.defineProperty(target, contextIn.name, descriptor);
    done = true;
};
const log = [];
function counted(value, context) {
    return function () { log.push(`get ${String(context.name)}`); return value.call(this) * 2; };
}
function clamped(max) {
    return function (value, _context) {
        return function (v) { log.push(`set ${v}`); value.call(this, Math.min(v, max)); };
    };
}
function watched(_value, context) { log.push(`${context.kind} ${String(context.name)}`); }
let Dial = (() => {
    let _staticExtraInitializers = [];
    let _instanceExtraInitializers = [];
    let _static_get_made_decorators;
    let _static_set_made_decorators;
    let _get_level_decorators;
    let _set_level_decorators;
    let _get_double_decorators;
    let _set_quiet_decorators;
    return class Dial {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _get_level_decorators = [counted];
            _set_level_decorators = [clamped(10)];
            _get_double_decorators = [watched, counted];
            _set_quiet_decorators = [watched];
            _static_get_made_decorators = [counted];
            _static_set_made_decorators = [clamped(3)];
            __esDecorate(this, null, _static_get_made_decorators, { kind: "getter", name: "made", static: true, private: false, access: { has: obj => "made" in obj, get: obj => obj.made }, metadata: _metadata }, null, _staticExtraInitializers);
            __esDecorate(this, null, _static_set_made_decorators, { kind: "setter", name: "made", static: true, private: false, access: { has: obj => "made" in obj, set: (obj, value) => { obj.made = value; } }, metadata: _metadata }, null, _staticExtraInitializers);
            __esDecorate(this, null, _get_level_decorators, { kind: "getter", name: "level", static: false, private: false, access: { has: obj => "level" in obj, get: obj => obj.level }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _set_level_decorators, { kind: "setter", name: "level", static: false, private: false, access: { has: obj => "level" in obj, set: (obj, value) => { obj.level = value; } }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _get_double_decorators, { kind: "getter", name: "double", static: false, private: false, access: { has: obj => "double" in obj, get: obj => obj.double }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _set_quiet_decorators, { kind: "setter", name: "quiet", static: false, private: false, access: { has: obj => "quiet" in obj, set: (obj, value) => { obj.quiet = value; } }, metadata: _metadata }, null, _instanceExtraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        static #made = (__runInitializers(this, _staticExtraInitializers), 7);
        #level = (__runInitializers(this, _instanceExtraInitializers), 1);
        get level() { return this.#level; }
        set level(v) { this.#level = v; }
        get double() { return this.#level * 2; }
        set quiet(v) { this.#level = v; }
        static get made() { return Dial.#made; }
        static set made(v) { Dial.#made = v; }
    };
})();
class Knob extends Dial {
    get both() { return this.level + super.double; }
}
const d = new Dial();
console.log(d.level, d.double);
d.level = 50;
console.log(d.level);
d.level += 1;
console.log(d.level);
d.quiet = 4;
console.log(d.level);
console.log(Dial.made);
Dial.made = 9;
console.log(Dial.made);
const k = new Knob();
k.level = 3;
console.log(k.both, k.level, "level" in k, Object.keys(k).length);
console.log(log.join("; "));
export {};
