// @smelt:item SmeltPyParseResult when py_url
/// Python preserves encoded components, relative paths and dot segments.
/// A WHATWG URL would resolve them against a base and normalize the path.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
struct SmeltPyParseResult {
    scheme: String,
    netloc: String,
    path: String,
    params: String,
    query: String,
    fragment: String,
}

#[allow(dead_code)]
impl SmeltPyParseResult {
    fn parse(
        url: &str,
        default_scheme: &str,
        allow_fragments: bool,
    ) -> Result<Self, Box<dyn ::std::error::Error>> {
        let clean = url
            .trim_start_matches(|c| c <= ' ')
            .replace(['\r', '\n', '\t'], "");
        let input = clean.as_str();
        let scheme_prefix = input.split_once(':').filter(|(prefix, _)| {
            prefix.starts_with(|c: char| c.is_ascii_alphabetic())
                && prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        });
        let (scheme, tail) = scheme_prefix.map_or_else(
            || (default_scheme.replace(['\r', '\n', '\t'], ""), input),
            |(s, rest)| (s.to_ascii_lowercase(), rest),
        );
        let (netloc, rest) = tail.strip_prefix("//").map_or(("", tail), |authority| {
            authority.split_at(authority.find(['/', '?', '#']).unwrap_or(authority.len()))
        });
        if netloc.contains(['[', ']']) {
            let host = Self::host_part(netloc);
            let Some((address, suffix)) = host.strip_prefix('[').and_then(|s| s.split_once(']'))
            else {
                return Err(smelt_py_value_error("Invalid IPv6 URL"));
            };
            let ip = address.split_once('%').map_or(address, |(ip, _)| ip);
            let future = address
                .strip_prefix('v')
                .and_then(|s| s.split_once('.'))
                .is_some_and(|(version, body)| {
                    !version.is_empty()
                        && version.bytes().all(|b| b.is_ascii_hexdigit())
                        && !body.is_empty()
                });
            if !(suffix.is_empty() || suffix.starts_with(':'))
                || (!future && ip.parse::<::std::net::Ipv6Addr>().is_err())
            {
                return Err(smelt_py_value_error("Invalid IPv6 URL"));
            }
        }
        let (before_fragment, fragment) = if allow_fragments {
            rest.split_once('#').unwrap_or((rest, ""))
        } else {
            (rest, "")
        };
        let (path, query) = before_fragment
            .split_once('?')
            .unwrap_or((before_fragment, ""));
        let (path, params) = Self::split_params(&scheme, path);
        Ok(Self {
            scheme,
            netloc: netloc.into(),
            path: path.into(),
            params: params.into(),
            query: query.into(),
            fragment: fragment.into(),
        })
    }

    fn split_params<'a>(scheme: &str, path: &'a str) -> (&'a str, &'a str) {
        // Only the final segment has parameters, and only for uses_params schemes.
        let params_at = if matches!(
            scheme,
            "" | "ftp"
                | "hdl"
                | "prospero"
                | "http"
                | "imap"
                | "https"
                | "shttp"
                | "rtsp"
                | "rtsps"
                | "rtspu"
                | "sip"
                | "sips"
                | "mms"
                | "sftp"
                | "tel"
        ) {
            let start = path.rfind('/').map_or(0, |i| i + 1);
            path[start..].find(';').map(|i| start + i)
        } else {
            None
        };
        params_at.map_or((path, ""), |i| (&path[..i], &path[i + 1..]))
    }

    fn scheme(&self) -> String {
        self.scheme.clone()
    }
    fn netloc(&self) -> String {
        self.netloc.clone()
    }
    fn path(&self) -> String {
        self.path.clone()
    }
    fn params(&self) -> String {
        self.params.clone()
    }
    fn query(&self) -> String {
        self.query.clone()
    }
    fn fragment(&self) -> String {
        self.fragment.clone()
    }
    fn host_part(netloc: &str) -> &str {
        netloc.rsplit_once('@').map_or(netloc, |(_, host)| host)
    }
    fn hostname(&self) -> Option<String> {
        let host = Self::host_part(&self.netloc);
        let name = host
            .strip_prefix('[')
            .and_then(|s| s.split_once(']').map(|(ip, _)| ip))
            .unwrap_or_else(|| host.split_once(':').map_or(host, |(name, _)| name));
        if name.is_empty() {
            return None;
        }
        Some(name.split_once('%').map_or_else(
            || name.to_lowercase(),
            |(addr, zone)| format!("{}%{zone}", addr.to_lowercase()),
        ))
    }
    fn geturl(&self) -> String {
        let mut result = String::new();
        if !self.scheme.is_empty() {
            result.push_str(&self.scheme);
            result.push(':');
        }
        let uses_netloc = matches!(
            self.scheme.as_str(),
            "ftp"
                | "http"
                | "gopher"
                | "nntp"
                | "telnet"
                | "imap"
                | "wais"
                | "file"
                | "mms"
                | "https"
                | "shttp"
                | "snews"
                | "prospero"
                | "rtsp"
                | "rtsps"
                | "rtspu"
                | "rsync"
                | "svn"
                | "svn+ssh"
                | "sftp"
                | "nfs"
                | "git"
                | "git+ssh"
                | "ws"
                | "wss"
                | "itms-services"
        );
        if !self.netloc.is_empty() || (uses_netloc && !self.path.starts_with("//")) {
            result.push_str("//");
            result.push_str(&self.netloc);
            if (!self.path.is_empty() || !self.params.is_empty()) && !self.path.starts_with('/') {
                result.push('/');
            }
        }
        result.push_str(&self.path);
        for (marker, value) in [
            (';', &self.params),
            ('?', &self.query),
            ('#', &self.fragment),
        ] {
            if !value.is_empty() {
                result.push(marker);
                result.push_str(value);
            }
        }
        result
    }

    fn quote(text: &str, safe: &str) -> String {
        Self::escape(text, safe, false)
    }

    fn quote_plus(text: &str, safe: &str) -> String {
        Self::escape(text, safe, true)
    }

    fn escape(text: &str, safe: &str, plus: bool) -> String {
        let mut result = String::with_capacity(text.len());
        for byte in text.bytes() {
            // Python follows RFC 3986 for '*' and '~'. Only ASCII bytes
            // from the caller's safe set can pass through unchanged.
            match byte {
                b' ' => result.push_str(if plus {
                    "+"
                } else if safe.contains(' ') {
                    " "
                } else {
                    "%20"
                }),
                b'~' => result.push('~'),
                b if b.is_ascii() && safe.contains(char::from(b)) => result.push(char::from(b)),
                b'*' => result.push_str("%2A"),
                _ => result.extend(::url::form_urlencoded::byte_serialize(&[byte])),
            }
        }
        result
    }

    // Both signatures have scalar string values, so doseq never expands them.
    fn encode_pairs(query: &SmeltList<(String, String)>, _doseq: bool, safe: &str) -> String {
        Self::encode(query.iter(), safe)
    }

    fn encode_map(query: &SmeltRecord<String, String>, _doseq: bool, safe: &str) -> String {
        Self::encode(query.iter(), safe)
    }

    fn encode(pairs: impl Iterator<Item = (String, String)>, safe: &str) -> String {
        let mut result = String::new();
        for (key, value) in pairs {
            if !result.is_empty() {
                result.push('&');
            }
            result.push_str(&Self::quote_plus(&key, safe));
            result.push('=');
            result.push_str(&Self::quote_plus(&value, safe));
        }
        result
    }

    fn unquote(text: &str) -> String {
        if !text.contains('%') {
            return text.to_owned();
        }
        Self::unquote_plus(&text.replace('+', "%2B"))
    }
    fn unquote_plus(text: &str) -> String {
        // Decode one form value. Protect literal field separators from the parser.
        let field = format!("={}", text.replace('&', "%26"));
        ::url::form_urlencoded::parse(field.as_bytes())
            .next()
            .map_or_else(String::new, |(_, v)| v.into_owned())
    }

    fn fields(
        qs: &str,
        keep: bool,
        strict: bool,
        separator: &str,
    ) -> Result<Vec<(String, String)>, Box<dyn ::std::error::Error>> {
        if separator.is_empty() {
            return Err(smelt_py_value_error(
                "Separator must be of type string or bytes.",
            ));
        }
        let mut pairs = Vec::new();
        if qs.is_empty() {
            return Ok(pairs);
        }
        for field in qs.split(separator) {
            if field.is_empty() && !strict {
                continue;
            }
            let (key, value) = match field.split_once('=') {
                Some(pair) => pair,
                None if strict => {
                    return Err(smelt_py_value_error(&format!(
                        "bad query field: {}",
                        field.to_owned().py_repr()
                    )));
                }
                None => (field, ""),
            };
            if keep || !value.is_empty() {
                pairs.push((Self::unquote_plus(key), Self::unquote_plus(value)));
            }
        }
        Ok(pairs)
    }
    fn pairs(
        qs: &str,
        keep: bool,
        strict: bool,
        separator: &str,
    ) -> Result<SmeltList<(String, String)>, Box<dyn ::std::error::Error>> {
        Self::fields(qs, keep, strict, separator).map(SmeltList::new)
    }
    fn groups(
        qs: &str,
        keep: bool,
        strict: bool,
        separator: &str,
    ) -> Result<SmeltRecord<String, SmeltList<String>>, Box<dyn ::std::error::Error>> {
        let groups = SmeltRecord::<String, SmeltList<String>>::new();
        for (key, value) in Self::fields(qs, keep, strict, separator)? {
            groups
                .entry_or_insert(key, SmeltList::default)
                .borrow_mut()
                .push(value);
        }
        Ok(groups)
    }
}
impl SmeltPyRepr for SmeltPyParseResult {
    fn py_str(&self) -> String {
        self.py_repr()
    }
    fn py_repr(&self) -> String {
        format!(
            "ParseResult(scheme={}, netloc={}, path={}, params={}, query={}, fragment={})",
            self.scheme.py_repr(),
            self.netloc.py_repr(),
            self.path.py_repr(),
            self.params.py_repr(),
            self.query.py_repr(),
            self.fragment.py_repr()
        )
    }
}
impl ::std::fmt::Display for SmeltPyParseResult {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        f.write_str(&self.py_repr())
    }
}
// @smelt:item-end
