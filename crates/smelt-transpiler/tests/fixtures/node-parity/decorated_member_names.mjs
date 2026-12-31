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
var __setFunctionName = (this && this.__setFunctionName) || function (f, name, prefix) {
    if (typeof name === "symbol") name = name.description ? "[".concat(name.description, "]") : "";
    return Object.defineProperty(f, "name", { configurable: true, value: prefix ? "".concat(prefix, " ", name) : name });
};
// Members named what no function can be, and the name the decorator reads off each.
const log = [];
const seen = [];
function traced(value, context) {
    log.push(`${context.kind} ${String(context.name)}: ${value.name}`);
    seen.push(value);
    return function (...given) { return value.apply(this, given); };
}
function noted(value, _context) { seen.push(value); return undefined; }
function started(_value, context) {
    log.push(`field ${String(context.name)}`);
    return (first) => first + 1;
}
function doubled(value, context) {
    log.push(`accessor ${String(context.name)}`);
    return { get() { return value.get.call(this) * 2; } };
}
let Router = (() => {
    let _staticExtraInitializers = [];
    let _instanceExtraInitializers = [];
    let _static_default_decorators;
    let _static_delete_decorators;
    let _static_delete_initializers = [];
    let _static_delete_extraInitializers = [];
    let _static_for_decorators;
    let _static_for_initializers = [];
    let _static_for_extraInitializers = [];
    let _delete_decorators;
    let _new_decorators;
    let _eval_decorators;
    let _arguments_decorators;
    let _get_class_decorators;
    let _set_class_decorators;
    let _private_run_decorators;
    let _private_run_descriptor;
    let _member_decorators;
    let _in_decorators;
    let _in_initializers = [];
    let _in_extraInitializers = [];
    let _if_decorators;
    let _if_initializers = [];
    let _if_extraInitializers = [];
    return class Router {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _delete_decorators = [traced];
            _new_decorators = [traced];
            _eval_decorators = [traced];
            _arguments_decorators = [traced];
            _static_default_decorators = [traced];
            _get_class_decorators = [traced];
            _set_class_decorators = [traced];
            _private_run_decorators = [traced];
            _member_decorators = [traced];
            _static_delete_decorators = [started];
            _in_decorators = [started];
            _if_decorators = [doubled];
            _static_for_decorators = [doubled];
            __esDecorate(this, null, _static_default_decorators, { kind: "method", name: "default", static: true, private: false, access: { has: obj => "default" in obj, get: obj => obj.default }, metadata: _metadata }, null, _staticExtraInitializers);
            __esDecorate(this, null, _static_for_decorators, { kind: "accessor", name: "for", static: true, private: false, access: { has: obj => "for" in obj, get: obj => obj.for, set: (obj, value) => { obj.for = value; } }, metadata: _metadata }, _static_for_initializers, _static_for_extraInitializers);
            __esDecorate(this, null, _delete_decorators, { kind: "method", name: "delete", static: false, private: false, access: { has: obj => "delete" in obj, get: obj => obj.delete }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _new_decorators, { kind: "method", name: "new", static: false, private: false, access: { has: obj => "new" in obj, get: obj => obj.new }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _eval_decorators, { kind: "method", name: "eval", static: false, private: false, access: { has: obj => "eval" in obj, get: obj => obj.eval }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _arguments_decorators, { kind: "method", name: "arguments", static: false, private: false, access: { has: obj => "arguments" in obj, get: obj => obj.arguments }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _get_class_decorators, { kind: "getter", name: "class", static: false, private: false, access: { has: obj => "class" in obj, get: obj => obj.class }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _set_class_decorators, { kind: "setter", name: "class", static: false, private: false, access: { has: obj => "class" in obj, set: (obj, value) => { obj.class = value; } }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, _private_run_descriptor = { value: __setFunctionName(function () { return "run " + this.hits; }, "#run") }, _private_run_decorators, { kind: "method", name: "#run", static: false, private: true, access: { has: obj => #run in obj, get: obj => obj.#run }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _member_decorators, { kind: "method", name: "x y", static: false, private: false, access: { has: obj => "x y" in obj, get: obj => obj["x y"] }, metadata: _metadata }, null, _instanceExtraInitializers);
            __esDecorate(this, null, _if_decorators, { kind: "accessor", name: "if", static: false, private: false, access: { has: obj => "if" in obj, get: obj => obj.if, set: (obj, value) => { obj.if = value; } }, metadata: _metadata }, _if_initializers, _if_extraInitializers);
            __esDecorate(null, null, _static_delete_decorators, { kind: "field", name: "delete", static: true, private: false, access: { has: obj => "delete" in obj, get: obj => obj.delete, set: (obj, value) => { obj.delete = value; } }, metadata: _metadata }, _static_delete_initializers, _static_delete_extraInitializers);
            __esDecorate(null, null, _in_decorators, { kind: "field", name: "in", static: false, private: false, access: { has: obj => "in" in obj, get: obj => obj.in, set: (obj, value) => { obj.in = value; } }, metadata: _metadata }, _in_initializers, _in_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        hits = (__runInitializers(this, _instanceExtraInitializers), 0);
        delete(path) { this.hits += 1; return "delete " + path; }
        new() { return "new"; }
        eval(text) { return "eval " + text; }
        arguments() { return "arguments"; }
        static default() { return "default"; }
        get class() { return this.hits; }
        set class(hits) { this.hits = hits; }
        get #run() { return _private_run_descriptor.value; }
        "x y"() { return "x y"; }
        static delete = (__runInitializers(this, _staticExtraInitializers), __runInitializers(this, _static_delete_initializers, 1));
        in = __runInitializers(this, _in_initializers, 2);
        #if_accessor_storage = (__runInitializers(this, _in_extraInitializers), __runInitializers(this, _if_initializers, 3));
        get if() { return this.#if_accessor_storage; }
        set if(value) { this.#if_accessor_storage = value; }
        static #for_accessor_storage = (__runInitializers(this, _static_delete_extraInitializers), __runInitializers(this, _static_for_initializers, 4));
        static get for() { return Router.#for_accessor_storage; }
        static set for(value) { Router.#for_accessor_storage = value; }
        run() { return this.#run(); }
        constructor() {
            __runInitializers(this, _if_extraInitializers);
        }
        static {
            __runInitializers(this, _static_for_extraInitializers);
        }
    };
})();
const router = new Router();
console.log(log.join("\n"));
console.log(router.delete("/a"), router.new(), router.eval("1"), router.arguments(), Router.default(), router["x y"]());
router.class = 7;
console.log(router.class, router.run(), Router.delete, router.in, router.if, Router.for);
// A class whose name begins what a function is written with, and a static method of its name.
seen.length = 0;
let func = (() => {
    let _staticExtraInitializers = [];
    let _instanceExtraInitializers = [];
    let _static_func_decorators;
    let _run_decorators;
    return class func {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _run_decorators = [noted, noted, traced];
            _static_func_decorators = [noted, traced];
            __esDecorate(this, null, _static_func_decorators, { kind: "method", name: "func", static: true, private: false, access: { has: obj => "func" in obj, get: obj => obj.func }, metadata: _metadata }, null, _staticExtraInitializers);
            __esDecorate(this, null, _run_decorators, { kind: "method", name: "run", static: false, private: false, access: { has: obj => "run" in obj, get: obj => obj.run }, metadata: _metadata }, null, _instanceExtraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
            __runInitializers(this, _staticExtraInitializers);
        }
        run() { return 1; }
        static func() { return 2; }
        constructor() {
            __runInitializers(this, _instanceExtraInitializers);
        }
    };
})();
console.log(new func().run(), func.func(), seen[3] === seen[4], seen.length);
