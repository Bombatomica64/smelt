//! Rust emission for the `node:http` server operations.
//!
//! One module rather than four arms in `fetch_types.rs`, because `node:http`
//! shares nothing with the fetch types but the `SmeltHeaders` conversion it
//! borrows for `writeHead`. The runtime types these render against live in
//! [`smelt-runtime`'s `http_server.rs`].
//!
//! # Callbacks here are not erased
//!
//! Both callbacks the module takes — the request handler and the listening
//! callback — have signatures fixed by `node:http`, so they are adapted into
//! their real Rust types rather than pushed through the erased callable ABI.
//! The adapter is what makes the source's own function type (which may or may
//! not be `may_throw`, and answers whatever the arrow body answers) meet the
//! runtime's `Result<(), _>`: it calls, discards the answer, and reports the
//! error the source could raise.

use super::*;
use crate::rust::RustExpr;

impl FunctionEmitter<'_> {
    /// Emit `createServer(handler)`.
    ///
    /// The handler operand carries the source's own function type. It is
    /// wrapped rather than passed through so the server always holds the one
    /// signature `SmeltHttpHandler` names, whatever the source's arrow was
    /// inferred as.
    pub(super) fn http_create_server_expr(&self, handler: &Operand) -> Result<RustExpr, EmitError> {
        let adapted = self.http_handler_adapter(handler)?;
        Ok(RustExpr::atom(format!(
            "SmeltHttpServer::new({adapted})",
            adapted = adapted.delimited()
        )))
    }

    /// Emit a server answering requests with a fetch handler.
    ///
    /// The handler is called the way the Node adapter calls it: with the
    /// request alone, every further parameter absent. Those must be optional
    /// (Hono's `app.fetch(request, env?, executionCtx?)`), so each takes its
    /// absent value. Whatever the handler answers — a `Response`, a promise of
    /// one, or a union of the two — is erased through the ordinary erasure and
    /// written back by `smelt_fetch_server_respond`, which awaits a promise;
    /// a throwing handler's error becomes the adapter's 500.
    pub(super) fn http_create_fetch_server_expr(
        &self,
        fetch: &Operand,
    ) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(fetch)?;
        let Some(Type::Function(function)) = self.mir.types.get(ty) else {
            return Err(EmitError::new(
                "`serve` needs a function as its `fetch` handler",
            ));
        };
        let Some(request_ty) = function.params.first().copied() else {
            return Err(EmitError::new(
                "a `fetch` handler takes the request as its first parameter",
            ));
        };
        let mut text = self.operand_expr(fetch)?;
        if matches!(fetch, Operand::Copy(_)) {
            text = text.cloned_value();
        }
        let request_by_reference = self.param_passed_by_mut_ref(function, 0)
            || self.callback_param_is_shared_reference(function, 0, request_ty);
        let mut args = vec![if request_by_reference {
            "&smelt_fetch_request".to_owned()
        } else {
            "smelt_fetch_request".to_owned()
        }];
        let required = function.required_params.unwrap_or(function.params.len());
        for (index, param) in function.params.iter().enumerate().skip(1) {
            if index < required {
                return Err(EmitError::new(
                    "a `fetch` handler is called with the request alone, so its other parameters must be optional",
                ));
            }
            args.push(self.default_value(*param)?.into_string());
        }
        let call = format!("smelt_fetch({})", args.join(", "));
        let erased = self.erase_rendered(&RustExpr::path("smelt_answer"), function.return_ty)?;
        let answer = if function.may_throw {
            format!(
                "{call}.map(|smelt_answer| {erased})",
                erased = erased.delimited()
            )
        } else {
            self.carrier_format(self.carrier()?, format_args!("{{ let smelt_answer = {call}; Ok::<SmeltUnknown, Box<dyn ::std::error::Error>>({erased}) }}", erased = erased.delimited()))
        };
        Ok(RustExpr::atom(format!(
            "SmeltHttpServer::new({{ let smelt_fetch = {text}; ::std::rc::Rc::new(move |smelt_request: SmeltIncomingMessage, smelt_response: SmeltServerResponse| {{ let smelt_fetch_request = smelt_fetch_server_request(&smelt_request); smelt_fetch_server_respond(smelt_response, {answer}); Ok(()) }}) as SmeltHttpHandler }})",
            text = text.delimited()
        )))
    }

    /// Wrap a source request handler into a `SmeltHttpHandler`.
    ///
    /// A `copy` of a function-typed operand is left un-cloned by
    /// `operand_expr` (a callee position only borrows it), but this adapter
    /// MOVES the value into a closure, so it takes its own handle — the same
    /// correction the emitter's listener erasure needs.
    fn http_handler_adapter(&self, handler: &Operand) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(handler)?;
        let mut text = self.operand_expr(handler)?;
        if matches!(handler, Operand::Copy(_))
            && matches!(self.mir.types.get(ty), Some(Type::Function(_)))
        {
            text = text.cloned_value();
        }
        let call = self.discarded_call("smelt_handler(smelt_request, smelt_response)", ty);
        Ok(RustExpr::atom(format!(
            "{{ let smelt_handler = {text}; ::std::rc::Rc::new(move |smelt_request: SmeltIncomingMessage, smelt_response: SmeltServerResponse| {{ {call} Ok(()) }}) as SmeltHttpHandler }}",
            text = text.delimited()
        )))
    }

    /// Emit a `node:http` `Server` member operation.
    pub(super) fn http_server_op_expr(
        &self,
        op: smelt_hir::HttpServerOp,
        server: &Operand,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let receiver = self.operand_expr(server)?;
        match op {
            smelt_hir::HttpServerOp::Listen => {
                let float_ty = self.type_id(Type::Float)?;
                let Some(port) = args.first() else {
                    return Err(EmitError::new("`Server.listen` requires a port"));
                };
                let port_text = self.value_at_type(port, float_ty)?;
                // The frontend has already sorted the overloads
                // (`listen(port)`, `listen(port, cb)`, `listen(port, host)`,
                // `listen(port, host, cb)`) into a fixed operand order, so this
                // reads positionally: index 1 is the host when present, index 2
                // the callback.
                let host_text = match args.get(1) {
                    Some(host) => {
                        let string_ty = self.type_id(Type::String)?;
                        format!(
                            "Some(({}).to_string())",
                            self.value_at_type(host, string_ty)?.delimited()
                        )
                    }
                    None => "None".to_owned(),
                };
                let callback_text = match args.get(2) {
                    Some(callback) => {
                        format!(
                            "Some({})",
                            self.http_listen_callback_expr(callback)?.delimited()
                        )
                    }
                    None => "None".to_owned(),
                };
                Ok(RustExpr::loose(format!(
                    "{receiver}.listen({port_text}, {host_text}, {callback_text})?",
                    receiver = receiver.tight(),
                    port_text = port_text.delimited()
                )))
            }
            smelt_hir::HttpServerOp::Close => Ok(RustExpr::loose(format!(
                "{receiver}.close()?",
                receiver = receiver.tight()
            ))),
            smelt_hir::HttpServerOp::Address => {
                let record =
                    self.address_info_record_expr("smelt_address", "smelt_family", "smelt_port")?;
                Ok(receiver.postfix(format!(
                    ".address().map(|(smelt_address, smelt_family, smelt_port)| {record})",
                    record = record.delimited()
                )))
            }
        }
    }

    /// Build the generated `AddressInfo` record from three bound names.
    ///
    /// The frontend declares `AddressInfo` as an interface with the three
    /// required keys Node answers (`address`, `family`, `port`), so its Rust
    /// storage is the ordinary generated struct: a by-value `AddressInfo { .. }`,
    /// or the shared-cell handle when the program writes one of its fields.
    /// Nothing here is erased — `server.address()` is `Option<AddressInfo>`.
    fn address_info_record_expr(
        &self,
        address: &str,
        family: &str,
        port: &str,
    ) -> Result<RustExpr, EmitError> {
        let interface = self
            .mir
            .interfaces
            .iter()
            .find(|interface| self.mir.symbols.get(interface.name) == Some("AddressInfo"))
            .ok_or_else(|| {
                EmitError::new(
                    "`server.address()` needs the AddressInfo record the frontend declares",
                )
            })?;
        let fields = format!(
            "address: JsString::from({address}), family: JsString::from({family}), port: {port}"
        );
        if self.context.is_reference_class(interface.name) {
            let cell = crate::structural_views::cases::new_cell(
                self.context,
                interface.name,
                &format!("AddressInfoInner {{ {fields} }}"),
            )?;
            return Ok(RustExpr::chain(format!("AddressInfo({cell})")));
        }
        Ok(RustExpr::loose(format!("AddressInfo {{ {fields} }}")))
    }

    /// Wrap a source listening callback into the runtime's `Rc<dyn Fn() -> ..>`.
    fn http_listen_callback_expr(&self, callback: &Operand) -> Result<RustExpr, EmitError> {
        let ty = self.operand_ty(callback)?;
        let mut text = self.operand_expr(callback)?;
        if matches!(callback, Operand::Copy(_))
            && matches!(self.mir.types.get(ty), Some(Type::Function(_)))
        {
            text = text.cloned_value();
        }
        let call = self.discarded_call("smelt_listening()", ty);
        Ok(RustExpr::atom(format!(
            "{{ let smelt_listening = {text}; ::std::rc::Rc::new(move || {{ {call} Ok(()) }}) as ::std::rc::Rc<dyn Fn() -> Result<(), Box<dyn ::std::error::Error>>> }}",
            text = text.delimited()
        )))
    }

    /// The `SmeltHeaders` of a record `init` in which a value may be a list, with one
    /// header for each item; `None` for any other value.
    fn headers_by_value(&self, init: &RustExpr, ty: TypeId) -> Result<Option<RustExpr>, EmitError> {
        let Some(&Type::Dict(_, value)) = self.mir.types.get(ty) else {
            return Ok(None);
        };
        let Some(texts) = self.listed_header_texts(value)? else {
            return Ok(None);
        };
        Ok(Some(RustExpr::atom(format!(
            "SmeltHeaders::from_pairs({}.iter().flat_map(|(smelt_name, smelt_union_arm)| {texts}.into_iter().map(|smelt_text| (smelt_name.clone(), smelt_text)).collect::<Vec<_>>()).collect::<Vec<_>>())",
            init.tight()
        ))))
    }

    /// The texts that the header value `smelt_union_arm`, a reference to a value of
    /// type `ty`, sends; `None` where it is never a list.
    fn listed_header_texts(&self, ty: TypeId) -> Result<Option<String>, EmitError> {
        let each = |items: &str, item: TypeId| -> Result<String, EmitError> {
            let text = self.text_of_held(item)?;
            Ok(format!(
                "{items}.iter().map(|smelt_union_arm| {text}).collect::<Vec<_>>()"
            ))
        };
        let one =
            |ty| -> Result<String, EmitError> { Ok(format!("vec![{}]", self.text_of_held(ty)?)) };
        match self.mir.types.get(ty) {
            Some(&Type::List(item)) => each("smelt_union_arm.to_vec()", item).map(Some),
            Some(Type::Unknown) => Ok(Some(format!(
                "match smelt_union_arm {{ SmeltUnknown::Array(smelt_items) => {}, _ => {} }}",
                each("smelt_items.to_vec()", ty)?,
                one(ty)?
            ))),
            Some(Type::Union(_)) => {
                let Some(members) = self.concrete_union_members(ty) else {
                    return Ok(None);
                };
                let mut is_listed = false;
                let mut arms = Vec::new();
                for (index, member) in members.iter().enumerate() {
                    let listed = self.listed_header_texts(*member)?;
                    is_listed |= listed.is_some();
                    let texts = match listed {
                        Some(texts) => texts,
                        None => one(*member)?,
                    };
                    arms.push(format!(
                        "{}::M{index}(smelt_union_arm) => {texts}",
                        self.union_name(ty)
                    ));
                }
                Ok(is_listed.then(|| format!("match smelt_union_arm {{ {} }}", arms.join(", "))))
            }
            _ => Ok(None),
        }
    }

    /// Emit a `node:http` `IncomingMessage` property read.
    ///
    /// `headers` needs the DESTINATION type: `req.headers` is a
    /// `Record<string, string>`, and which Rust container that is depends on
    /// the crate — a plain `HashMap`, or the reference-semantics `SmeltRecord`
    /// when the program stores the value where JS object identity matters. The
    /// runtime answers name/value pairs and the container is named here, so
    /// neither choice is baked into the prelude.
    pub(super) fn incoming_message_op_expr(
        &self,
        op: smelt_hir::IncomingMessageOp,
        message: &Operand,
        dest_ty: TypeId,
    ) -> Result<RustExpr, EmitError> {
        let receiver = self.operand_expr(message)?;
        Ok(match op {
            smelt_hir::IncomingMessageOp::Method => RustExpr::chain(format!(
                "JsString::from({receiver}.method())",
                receiver = receiver.tight()
            )),
            smelt_hir::IncomingMessageOp::Url => RustExpr::chain(format!(
                "JsString::from({receiver}.url())",
                receiver = receiver.tight()
            )),
            smelt_hir::IncomingMessageOp::Headers => {
                let container = self.signature_type(dest_ty)?;
                // The host's header pairs are UTF-8; the record holds JavaScript strings.
                RustExpr::loose(format!(
                    "<{container} as ::std::iter::FromIterator<(JsString, JsString)>>::from_iter({receiver}.headers().into_iter().map(|(smelt_name, smelt_value)| (JsString::from(smelt_name), JsString::from(smelt_value))))",
                    receiver = receiver.tight()
                ))
            }
        })
    }

    /// Emit a `node:http` `ServerResponse` member operation.
    pub(super) fn server_response_op_expr(
        &self,
        op: smelt_hir::ServerResponseOp,
        response: &Operand,
        args: &[Operand],
    ) -> Result<RustExpr, EmitError> {
        let receiver = self.operand_expr(response)?;
        let string_ty = self.type_id(Type::String)?;
        let float_ty = self.type_id(Type::Float)?;
        let arg_at = |index: usize| -> Result<&Operand, EmitError> {
            args.get(index).ok_or_else(|| {
                EmitError::new(format!(
                    "`ServerResponse` operation {op:?} is missing an argument"
                ))
            })
        };
        Ok(match op {
            smelt_hir::ServerResponseOp::StatusCode => receiver.postfix(".status_code()"),
            smelt_hir::ServerResponseOp::SetStatusCode => {
                let value = self.value_at_type(arg_at(0)?, float_ty)?;
                receiver.postfix(format!(
                    ".set_status_code({value})",
                    value = value.delimited()
                ))
            }
            smelt_hir::ServerResponseOp::SetHeader => {
                let name = self.value_at_type(arg_at(0)?, string_ty)?;
                let value = self.value_at_type(arg_at(1)?, string_ty)?;
                // Answers the response so the statement has a value to discard
                // and `res.setHeader(..)` composes like the other members.
                RustExpr::atom(format!(
                    "{{ {receiver}.set_header({name}, {value}); {receiver_owned} }}",
                    receiver_owned = receiver.cloned_value().tight(),
                    receiver = receiver.tight(),
                    name = name.looked_at().delimited(),
                    value = value.looked_at().delimited()
                ))
            }
            smelt_hir::ServerResponseOp::GetHeader => {
                let name = self.value_at_type(arg_at(0)?, string_ty)?;
                receiver.postfix(format!(
                    ".get_header({name})",
                    name = name.looked_at().delimited()
                ))
            }
            smelt_hir::ServerResponseOp::WriteHead => {
                let status = self.value_at_type(arg_at(0)?, float_ty)?;
                // The headers argument goes through the SAME `HeadersInit`
                // conversion `new Headers(init)` uses, so an object literal, a
                // pair list and a `Headers` all mean here what they mean there
                // rather than through a second, drifting reader. Only a list of
                // values differs: here each is a header of its own.
                let headers_text = match args.get(1) {
                    Some(headers) => {
                        let headers_ty = self.operand_ty(headers)?;
                        let headers_value = self.operand_expr(headers)?;
                        let converted = match self.headers_by_value(&headers_value, headers_ty)? {
                            Some(listed) => listed,
                            None => self.headers_conversion_expr(&headers_value, headers_ty)?,
                        };
                        format!(
                            "Some({converted}.entries_in_insertion_order())",
                            converted = converted.tight()
                        )
                    }
                    None => "None".to_owned(),
                };
                receiver.postfix(format!(
                    ".write_head({status}, {headers_text})",
                    status = status.delimited()
                ))
            }
            smelt_hir::ServerResponseOp::Write => {
                let chunk = self.value_at_type(arg_at(0)?, string_ty)?;
                receiver.postfix(format!(
                    ".write({chunk})",
                    chunk = chunk.looked_at().delimited()
                ))
            }
            smelt_hir::ServerResponseOp::End => {
                let chunk = match args.first() {
                    Some(chunk) => format!(
                        "Some(({}).to_string())",
                        self.value_at_type(chunk, string_ty)?.delimited()
                    ),
                    None => "None".to_owned(),
                };
                receiver.postfix(format!(".end({chunk})"))
            }
        })
    }

    /// Emit `fetch(request)`: the whole request, not just its URL.
    ///
    /// Lives beside the server emission rather than with the one-line
    /// `reqwest::get` because it is the same shape in the other direction — a
    /// `SmeltRequest` taken apart into a transport call, where the server takes
    /// a transport call apart into a `SmeltIncomingMessage`.
    ///
    /// The body is TAKEN (`take_bytes`), which is what makes `request.bodyUsed`
    /// true afterwards exactly as the spec says a fetched request is consumed;
    /// an empty body is sent as no body rather than as zero bytes, so a GET
    /// built this way is indistinguishable on the wire from a plain one.
    pub(super) fn http_fetch_request_expr(&self, request: &Operand) -> Result<RustExpr, EmitError> {
        let request_text = self.operand_expr(request)?;
        Ok(RustExpr::atom(format!(
            "SmeltFuture::from_future(Box::pin(async move {{ \
             let smelt_request = {request_text}; \
             let smelt_method = reqwest::Method::from_bytes(smelt_request.method().as_bytes()).unwrap_or(reqwest::Method::GET); \
             let mut smelt_builder = reqwest::Client::new().request(smelt_method, smelt_request.url()); \
             for (smelt_name, smelt_value) in smelt_request.headers().entries_in_insertion_order() {{ smelt_builder = smelt_builder.header(smelt_name, smelt_value); }} \
             let smelt_sent = smelt_request.body().take_bytes()?; \
             if !smelt_sent.is_empty() {{ smelt_builder = smelt_builder.body(smelt_sent); }} \
             let smelt_http = smelt_builder.send().await.expect(\"HTTP request failed\"); \
             let smelt_final = smelt_http.url().as_str().to_owned(); \
             let smelt_status = f64::from(smelt_http.status().as_u16()); \
             let smelt_reason = smelt_http.status().canonical_reason().unwrap_or_default().to_owned(); \
             let smelt_pairs: Vec<(String, String)> = smelt_http.headers().iter().map(|(smelt_name, smelt_value)| (smelt_name.as_str().to_owned(), smelt_value.to_str().unwrap_or_default().to_owned())).collect(); \
             let smelt_bytes = smelt_http.bytes().await.expect(\"HTTP response body read failed\").to_vec(); \
             Ok::<_, {ERROR_BOX}>(SmeltResponse::fetched(&smelt_request.url(), smelt_final, smelt_status, smelt_reason, SmeltHeaders::from_pairs(smelt_pairs), smelt_bytes)) }}))",
            request_text = request_text.delimited()
        )))
    }

    /// The statement that makes `call`, to a callback of type `ty`, and drops its
    /// answer: what it throws is thrown on, and a promise it rejects is reported.
    fn discarded_call(&self, call: &str, ty: TypeId) -> String {
        match self.mir.types.get(ty) {
            Some(Type::Function(function))
                if matches!(
                    self.mir.types.get(function.return_ty),
                    Some(Type::Future(_))
                ) =>
            {
                format!(
                    "let smelt_answered = {call}; {};",
                    Self::discarded_promise("smelt_answered")
                )
            }
            Some(Type::Function(function)) if function.may_throw => format!("{call}?;"),
            _ => format!("let _ = {call};"),
        }
    }
}
