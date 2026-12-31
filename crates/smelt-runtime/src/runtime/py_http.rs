// @smelt:item SmeltPyRequest when py_http
/// The request keeps a snapshot of the caller's headers. Sending it builds
/// a fresh transport request, so the Python object can be reused.
#[derive(Clone, Debug)]
struct SmeltPyRequest {
    url: String,
    data: Option<SmeltPyBytes>,
    headers: ::std::collections::BTreeMap<String, String>,
    method: Option<String>,
}

#[allow(dead_code)]
impl SmeltPyRequest {
    fn new(url: &str, data: &Option<SmeltPyBytes>, headers: &SmeltRecord<String, String>, method: &Option<String>) -> Result<Self, Box<dyn ::std::error::Error>> {
        if !url.contains(':') {
            return Err(smelt_py_value_error(&format!("unknown url type: {url:?}")));
        }
        let headers = headers.iter().map(|(key, value)| {
            let mut canonical = key.to_ascii_lowercase();
            if let Some(first) = canonical.get_mut(..1) {
                first.make_ascii_uppercase();
            }
            (canonical, value)
        }).collect();
        Ok(Self { url: url.to_owned(), data: data.clone(), headers, method: method.clone() })
    }

    fn method(&self) -> String {
        self.method.clone().unwrap_or_else(|| if self.data.is_some() { "POST" } else { "GET" }.to_owned())
    }

    fn url(&self) -> String { self.url.clone() }

    fn header(&self, name: &str, default: &Option<String>) -> Option<String> {
        self.headers.get(name).cloned().or_else(|| default.clone())
    }

    fn open(&self, data: &Option<SmeltPyBytes>) -> Result<SmeltPyHTTPResponse, Box<dyn ::std::error::Error>> {
        self.send(data, None)
    }

    #[allow(clippy::trivially_copy_pass_by_ref, reason = "Python library calls borrow numeric operands")]
    fn timed(&self, data: &Option<SmeltPyBytes>, timeout: &f64) -> Result<SmeltPyHTTPResponse, Box<dyn ::std::error::Error>> {
        let duration = ::std::time::Duration::try_from_secs_f64(*timeout)
            .map_err(|_range| smelt_py_value_error("Timeout value out of range"))?;
        self.send(data, Some(duration))
    }

    fn send(&self, data: &Option<SmeltPyBytes>, timeout: Option<::std::time::Duration>) -> Result<SmeltPyHTTPResponse, Box<dyn ::std::error::Error>> {
        let client = ::reqwest::blocking::Client::builder().timeout(timeout).build().map_err(Self::failure)?;
        let payload = data.as_ref().or(self.data.as_ref());
        let verb = self.method.as_deref().unwrap_or_else(|| if payload.is_some() { "POST" } else { "GET" });
        let method = ::reqwest::Method::from_bytes(verb.as_bytes()).map_err(|_method| smelt_py_value_error("Invalid HTTP method"))?;
        let mut request = client.request(method, &self.url);
        for (key, value) in &self.headers {
            request = request.header(key, value);
        }
        if let Some(bytes) = payload {
            if !self.headers.contains_key("Content-type") {
                request = request.header("Content-Type", "application/x-www-form-urlencoded");
            }
            request = request.body(bytes.0.to_vec());
        }
        let response = request.send().map_err(Self::failure)?;
        let status = response.status();
        let reply = SmeltPyHTTPResponse {
            status: status.as_u16(),
            headers: SmeltPyHTTPMessage(response.headers().clone()),
            stream: ::std::rc::Rc::new(::std::cell::RefCell::new(Some(response))),
        };
        if status.is_success() {
            return Ok(reply);
        }
        let message = format!("HTTP Error {}: {}", status.as_u16(), status.canonical_reason().unwrap_or_default());
        let mut error = SmeltPyException::new(
            &["HTTPError", "URLError", "OSError", "Exception", "BaseException"],
            vec![SmeltPyException::arg(&message)],
        );
        error.http = Some(SmeltPyUrlError { reason: status.canonical_reason().unwrap_or_default().to_owned(), response: Some(reply) });
        Err(error.into_error())
    }

    fn failure(error: ::reqwest::Error) -> Box<dyn ::std::error::Error> {
        let reason = error.without_url().to_string();
        let mut failure = SmeltPyException::new(
            &["URLError", "OSError", "Exception", "BaseException"],
            vec![SmeltPyException::arg(&format!("<urlopen error {reason}>"))],
        );
        failure.http = Some(SmeltPyUrlError { reason, response: None });
        failure.into_error()
    }
}

/// A transport failure has a reason but no HTTP reply.
#[derive(Clone, Debug)]
struct SmeltPyUrlError {
    reason: String,
    response: Option<SmeltPyHTTPResponse>,
}

#[allow(dead_code)]
impl SmeltPyUrlError {
    fn reason(error: &SmeltPyException) -> Result<String, Box<dyn ::std::error::Error>> {
        error.http.as_ref().map(|url| url.reason.clone()).ok_or_else(|| smelt_py_error(
            &["AttributeError", "Exception", "BaseException"], "exception has no URL reason",
        ))
    }
}

/// Message.get returns the first value, while HTTPResponse.getheader
/// joins repeated fields with a comma.
#[derive(Clone, Debug)]
struct SmeltPyHTTPMessage(::reqwest::header::HeaderMap);

#[allow(dead_code)]
impl SmeltPyHTTPMessage {
    fn text(value: &::reqwest::header::HeaderValue) -> String {
        value.as_bytes().iter().copied().map(char::from).collect()
    }

    fn get(&self, name: &str, default: &Option<String>) -> Option<String> {
        self.0.get(name).map(Self::text).or_else(|| default.clone())
    }
}

/// Clones share a single read position and close together. Headers and
/// status remain available after the context manager closes the stream.
#[derive(Clone, Debug)]
struct SmeltPyHTTPResponse {
    status: u16,
    headers: SmeltPyHTTPMessage,
    stream: ::std::rc::Rc<::std::cell::RefCell<Option<::reqwest::blocking::Response>>>,
}

#[allow(dead_code)]
impl SmeltPyHTTPResponse {
    fn headers(&self) -> SmeltPyHTTPMessage { self.headers.clone() }

    fn from_error(error: &SmeltPyException) -> Result<&Self, Box<dyn ::std::error::Error>> {
        error.http.as_ref().and_then(|url| url.response.as_ref()).ok_or_else(|| smelt_py_error(
            &["AttributeError", "Exception", "BaseException"], "exception has no HTTP response",
        ))
    }

    fn error_code(error: &SmeltPyException) -> Result<SmeltPyInt, Box<dyn ::std::error::Error>> {
        Ok(Self::from_error(error)?.status())
    }

    fn error_headers(error: &SmeltPyException) -> Result<SmeltPyHTTPMessage, Box<dyn ::std::error::Error>> {
        Ok(Self::from_error(error)?.headers())
    }

    fn error_read(error: &SmeltPyException, amount: &Option<SmeltPyInt>) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        Self::from_error(error)?.read(amount)
    }

    fn enter(&self) -> Result<Self, Box<dyn ::std::error::Error>> {
        if self.stream.borrow().is_none() {
            return Err(smelt_py_value_error("I/O operation on closed file."));
        }
        Ok(self.clone())
    }

    fn close(&self) { self.stream.borrow_mut().take(); }

    fn status(&self) -> SmeltPyInt { i64::from(self.status).into() }

    fn header(&self, name: &str, default: &Option<String>) -> Option<String> {
        let values = self.headers.0.get_all(name).iter().map(SmeltPyHTTPMessage::text).collect::<Vec<_>>();
        if values.is_empty() { default.clone() } else { Some(values.join(", ")) }
    }

    fn read(&self, amount: &Option<SmeltPyInt>) -> Result<SmeltPyBytes, Box<dyn ::std::error::Error>> {
        use ::std::io::Read as _;
        let mut stream = self.stream.borrow_mut();
        let mut bytes = Vec::new();
        if let Some(response) = stream.as_mut() {
            let limit = amount.as_ref().and_then(|n| u64::try_from(n.to_i64_saturating()).ok()).unwrap_or(u64::MAX);
            response.take(limit).read_to_end(&mut bytes).map_err(|error| {
                smelt_py_error(&["OSError", "Exception", "BaseException"], &error.to_string())
            })?;
        }
        Ok(SmeltPyBytes(bytes.into()))
    }
}
// @smelt:item-end
