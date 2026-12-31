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
var __runInitializers = (this && this.__runInitializers) || function (thisArg, initializers, value) {
    var useValue = arguments.length > 2;
    for (var i = 0; i < initializers.length; i++) {
        value = useValue ? initializers[i].call(thisArg, value) : initializers[i].call(thisArg);
    }
    return useValue ? value : void 0;
};
// The decorator of a field answers a function its first value goes through.
function trimmed(_value, _context) {
    return function (value) { return value.trim(); };
}
function plus(by) {
    return function (_value, _context) {
        return (value) => value + by;
    };
}
const seen = [];
function noted(_value, context) {
    seen.push(`${context.kind} ${String(context.name)} ${context.static} ${context.private}`);
}
let Form = (() => {
    let _static_total_decorators;
    let _static_total_initializers = [];
    let _static_total_extraInitializers = [];
    let _static_private_hidden_decorators;
    let _static_private_hidden_initializers = [];
    let _static_private_hidden_extraInitializers = [];
    let _name_decorators;
    let _name_initializers = [];
    let _name_extraInitializers = [];
    let _count_decorators;
    let _count_initializers = [];
    let _count_extraInitializers = [];
    let _plain_decorators;
    let _plain_initializers = [];
    let _plain_extraInitializers = [];
    let _private_own_decorators;
    let _private_own_initializers = [];
    let _private_own_extraInitializers = [];
    return class Form {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(null) : void 0;
            _name_decorators = [trimmed];
            _count_decorators = [plus(1), plus(10)];
            _plain_decorators = [noted];
            _static_total_decorators = [plus(100)];
            _static_private_hidden_decorators = [noted];
            _private_own_decorators = [plus(2)];
            __esDecorate(null, null, _static_total_decorators, { kind: "field", name: "total", static: true, private: false, access: { has: obj => "total" in obj, get: obj => obj.total, set: (obj, value) => { obj.total = value; } }, metadata: _metadata }, _static_total_initializers, _static_total_extraInitializers);
            __esDecorate(null, null, _static_private_hidden_decorators, { kind: "field", name: "#hidden", static: true, private: true, access: { has: obj => #hidden in obj, get: obj => obj.#hidden, set: (obj, value) => { obj.#hidden = value; } }, metadata: _metadata }, _static_private_hidden_initializers, _static_private_hidden_extraInitializers);
            __esDecorate(null, null, _name_decorators, { kind: "field", name: "name", static: false, private: false, access: { has: obj => "name" in obj, get: obj => obj.name, set: (obj, value) => { obj.name = value; } }, metadata: _metadata }, _name_initializers, _name_extraInitializers);
            __esDecorate(null, null, _count_decorators, { kind: "field", name: "count", static: false, private: false, access: { has: obj => "count" in obj, get: obj => obj.count, set: (obj, value) => { obj.count = value; } }, metadata: _metadata }, _count_initializers, _count_extraInitializers);
            __esDecorate(null, null, _plain_decorators, { kind: "field", name: "plain", static: false, private: false, access: { has: obj => "plain" in obj, get: obj => obj.plain, set: (obj, value) => { obj.plain = value; } }, metadata: _metadata }, _plain_initializers, _plain_extraInitializers);
            __esDecorate(null, null, _private_own_decorators, { kind: "field", name: "#own", static: false, private: true, access: { has: obj => #own in obj, get: obj => obj.#own, set: (obj, value) => { obj.#own = value; } }, metadata: _metadata }, _private_own_initializers, _private_own_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        tag;
        name = __runInitializers(this, _name_initializers, "  ada ");
        count = (__runInitializers(this, _name_extraInitializers), __runInitializers(this, _count_initializers, 5));
        plain = (__runInitializers(this, _count_extraInitializers), __runInitializers(this, _plain_initializers, ["a"]));
        static total = __runInitializers(this, _static_total_initializers, 1);
        static #hidden = (__runInitializers(this, _static_total_extraInitializers), __runInitializers(this, _static_private_hidden_initializers, 3));
        #own = (__runInitializers(this, _plain_extraInitializers), __runInitializers(this, _private_own_initializers, 1));
        constructor(tag) {
            __runInitializers(this, _private_own_extraInitializers);
            this.tag = tag;
        }
        sum() { return this.count + this.#own + Form.#hidden; }
        static {
            __runInitializers(this, _static_private_hidden_extraInitializers);
        }
    };
})();
let Wide = (() => {
    let _classSuper = Form;
    let _extra_decorators;
    let _extra_initializers = [];
    let _extra_extraInitializers = [];
    return class Wide extends _classSuper {
        static {
            const _metadata = typeof Symbol === "function" && Symbol.metadata ? Object.create(_classSuper[Symbol.metadata] ?? null) : void 0;
            _extra_decorators = [plus(1000)];
            __esDecorate(null, null, _extra_decorators, { kind: "field", name: "extra", static: false, private: false, access: { has: obj => "extra" in obj, get: obj => obj.extra, set: (obj, value) => { obj.extra = value; } }, metadata: _metadata }, _extra_initializers, _extra_extraInitializers);
            if (_metadata) Object.defineProperty(this, Symbol.metadata, { enumerable: true, configurable: true, writable: true, value: _metadata });
        }
        extra = __runInitializers(this, _extra_initializers, this.count);
        constructor() {
            super(...arguments);
            __runInitializers(this, _extra_extraInitializers);
        }
    };
})();
const form = new Form("t");
console.log(JSON.stringify(form.name), form.count, form.plain.join(), Form.total, form.sum(), form.tag);
const wide = new Wide("w");
console.log(wide.extra, wide.count, Object.keys(wide).join());
wide.count += 1;
form.plain.push("b");
console.log(wide.count, form.count, form.plain.length, new Form("u").plain.length);
console.log(seen.join("; "));
export {};
