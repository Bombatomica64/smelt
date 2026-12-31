"use strict";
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
// The order in which the decorators of every kind of member are evaluated, called and run.
const log = [];
function d(tag) {
    log.push(`eval ${tag}`);
    return function (value, c) {
        log.push(`call ${tag} ${c.kind} ${String(c.name)} ${c.static} ${c.private} ${typeof value} ${Object.keys(c.access).join("/")}`);
        c.addInitializer(function () { log.push(`extra ${tag}`); });
        if (c.kind === "field")
            return function (v) { log.push(`init ${tag} ${v}`); return v; };
        if (c.kind === "accessor")
            return { init(v) { log.push(`ainit ${tag} ${v}`); return v; } };
    };
}
let C = (() => {
    let _staticExtraInitializers = [];
    let _instanceExtraInitializers = [];
    let _static_s_decorators;
    let _static_s_initializers = [];
    let _static_s_extraInitializers = [];
    let _static_sa_decorators;
    let _static_sa_initializers = [];
    let _static_sa_extraInitializers = [];
    let _static_sm_decorators;
    let _x_decorators;
    let _x_initializers = [];
    let _x_extraInitializers = [];
    let _run_decorators;
    let _get_g_decorators;
    let _set_g_decorators;
    let _a_decorators;
    let _a_initializers = [];
    let _a_extraInitializers = [];
    let _private_p_decorators;
    let _private_p_initializers = [];
    let _private_p_extraInitializers = [];
    let _u_decorators;
    let _u_initializers = [];
    let _u_extraInitializers = [];
    return class C {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _x_decorators = [d("f1"), d("f2")];
            _run_decorators = [d("m")];
            _static_s_decorators = [d("sf")];
            _get_g_decorators = [d("g")];
            _set_g_decorators = [d("st")];
            _a_decorators = [d("a1"), d("a2")];
            _static_sa_decorators = [d("sa")];
            _static_sm_decorators = [d("sm")];
            _private_p_decorators = [d("p")];
            _u_decorators = [d("u")];
            __esDecorate(this, null, _static_sa_decorators, { kind: "accessor", name: "sa", static: true, private: false, access: { has: obj => "sa" in obj, get: obj => obj.sa, set: (obj, value) => { obj.sa = value; } }, metadata: _metadata }, _static_sa_initializers, _static_sa_extraInitializers);
            __esDecorate(this, null, _static_sm_decorators, { kind: "method", name: "sm", static: true, private: false, access: { has: obj => "sm" in obj, get: obj => obj.sm }, metadata: _metadata }, null, _staticExtraInitializers);
            __esDecorate(this, null, _run_decorators, { kind: "method", name: "run", static: false, private: false, access: { has: obj => "run" in obj, get: obj => obj.run }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _get_g_decorators, { kind: "getter", name: "g", static: false, private: false, access: { has: obj => "g" in obj, get: obj => obj.g }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _set_g_decorators, { kind: "setter", name: "g", static: false, private: false, access: { has: obj => "g" in obj, set: (obj, value) => { obj.g = value; } }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _a_decorators, { kind: "accessor", name: "a", static: false, private: false, access: { has: obj => "a" in obj, get: obj => obj.a, set: (obj, value) => { obj.a = value; } }, metadata: _metadata }, _a_initializers, _a_extraInitializers);
            __esDecorate(null, null, _static_s_decorators, { kind: "field", name: "s", static: true, private: false, access: { has: obj => "s" in obj, get: obj => obj.s, set: (obj, value) => { obj.s = value; } }, metadata: _metadata }, _static_s_initializers, _static_s_extraInitializers);
            __esDecorate(null, null, _x_decorators, { kind: "field", name: "x", static: false, private: false, access: { has: obj => "x" in obj, get: obj => obj.x, set: (obj, value) => { obj.x = value; } }, metadata: _metadata }, _x_initializers, _x_extraInitializers);
            __esDecorate(null, null, _private_p_decorators, { kind: "field", name: "#p", static: false, private: true, access: { has: obj => #p in obj, get: obj => obj.#p, set: (obj, value) => { obj.#p = value; } }, metadata: _metadata }, _private_p_initializers, _private_p_extraInitializers);
            __esDecorate(null, null, _u_decorators, { kind: "field", name: "u", static: false, private: false, access: { has: obj => "u" in obj, get: obj => obj.u, set: (obj, value) => { obj.u = value; } }, metadata: _metadata }, _u_initializers, _u_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        x = (__runInitializers(this, _instanceExtraInitializers), __runInitializers(this, _x_initializers, (log.push("x value"), 1)));
        run() { }
        static s = (__runInitializers(this, _staticExtraInitializers), __runInitializers(this, _static_s_initializers, 2));
        get g() { return 1; }
        set g(v) { }
        #a_accessor_storage = (__runInitializers(this, _x_extraInitializers), __runInitializers(this, _a_initializers, 3));
        get a() { return this.#a_accessor_storage; }
        set a(value) { this.#a_accessor_storage = value; }
        static #sa_accessor_storage = (__runInitializers(this, _static_s_extraInitializers), __runInitializers(this, _static_sa_initializers, 4));
        static get sa() { return C.#sa_accessor_storage; }
        static set sa(value) { C.#sa_accessor_storage = value; }
        static sm() { }
        #p = (__runInitializers(this, _a_extraInitializers), __runInitializers(this, _private_p_initializers, 5));
        y = (__runInitializers(this, _private_p_extraInitializers), log.push("y value"), 1);
        u = __runInitializers(this, _u_initializers, void 0);
        static {
            __runInitializers(this, _static_sa_extraInitializers);
        }
        static { log.push("static block"); }
        static last = (log.push("last"), 0);
        constructor() {
            __runInitializers(this, _u_extraInitializers);
            log.push("ctor");
        }
    };
})();
log.push("made");
new C();
console.log(log.join("\n"));
