// The checks of a Python call whose argument count only the run tells
// (`f(*xs, **extra)`), with CPython's errors in CPython's order.

// @smelt:item smelt_py_bind_arguments when py_call_binding
/// The parameter list a call binds.
#[allow(dead_code)]
struct SmeltPyCallShape {
    //~ The function as an error names it.
    callee: &'static str,
    //~ Each parameter but `*args` and `**kwargs`, and whether it has a default.
    parameters: &'static [(&'static str, bool)],
    //~ How many a call passes by position only.
    positional_only: usize,
    //~ How many a call may pass by position.
    positional: usize,
    //~ Whether it has a `*args`.
    takes_items: bool,
    //~ Whether it has a `**kwargs`.
    takes_names: bool,
    //~ Whether it is a class without an `__init__`, which takes nothing.
    is_plain_class: bool,
}

/// The `TypeError` of a call that does not fit its function.
#[allow(dead_code)]
fn smelt_py_call_error(message: &str) -> Box<dyn ::std::error::Error> {
    SmeltPyException::new(&["TypeError", "Exception", "BaseException"], vec![SmeltPyException::arg(&message.to_owned())]).into_error()
}

/// `'a'`, `'a' and 'b'`, `'a', 'b', and 'c'`.
#[allow(dead_code)]
fn smelt_py_named_list(names: &[&str]) -> String {
    let quoted = names.iter().map(|name| format!("'{name}'")).collect::<Vec<_>>();
    match quoted.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first, second] => format!("{first} and {second}"),
        [leading @ .., last] => format!("{}, and {last}", leading.join(", ")),
    }
}

/// `CPython`'s edit distance between two names: a change of case costs 1, any
/// other step 2.
#[allow(dead_code)]
fn smelt_py_name_distance(left: &[u8], right: &[u8]) -> usize {
    let mut row = (0..=right.len()).map(|index| index * 2).collect::<Vec<_>>();
    for (above, one) in left.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = (above + 1) * 2;
        for (index, other) in right.iter().enumerate() {
            let change = if one == other { 0 } else if one.eq_ignore_ascii_case(other) { 1 } else { 2 };
            let answer = (diagonal + change).min(row[index] + 2).min(row[index + 1] + 2);
            diagonal = row[index + 1];
            row[index + 1] = answer;
        }
    }
    row[right.len()]
}

/// The parameter `CPython` suggests for the unknown keyword `name`.
#[allow(dead_code)]
fn smelt_py_suggested_name(name: &str, parameters: &[(&'static str, bool)]) -> Option<&'static str> {
    let mut best: Option<(usize, &'static str)> = None;
    for (parameter, _) in parameters {
        let limit = (name.len() + parameter.len() + 3) * 2 / 6;
        let distance = smelt_py_name_distance(name.as_bytes(), parameter.as_bytes());
        if *parameter != name && distance <= limit && best.is_none_or(|(least, _)| distance < least) {
            best = Some((distance, parameter));
        }
    }
    best.map(|(_, parameter)| parameter)
}

/// Raise the `TypeError` `CPython` raises for a call that passes `given` values
/// by position and `names` by keyword, if `shape` does not take them.
#[allow(dead_code)]
fn smelt_py_bind_arguments(shape: &SmeltPyCallShape, given: &SmeltPyInt, names: &SmeltList<String>) -> Result<(), Box<dyn ::std::error::Error>> {
    let given = usize::try_from(given.to_i64_saturating()).unwrap_or(0);
    let callee = shape.callee;
    let names = names.borrow();
    if shape.is_plain_class && (given > 0 || !names.is_empty()) {
        return Err(smelt_py_call_error(&format!("{callee}() takes no arguments")));
    }
    let mut bound = (0..shape.parameters.len()).map(|index| index < given.min(shape.positional)).collect::<Vec<_>>();
    for name in names.iter() {
        if let Some(index) = (shape.positional_only..shape.parameters.len()).find(|index| shape.parameters[*index].0 == name) {
            if bound[index] { return Err(smelt_py_call_error(&format!("{callee}() got multiple values for argument '{name}'"))); }
            bound[index] = true;
        } else if !shape.takes_names {
            let by_position = shape.parameters[..shape.positional_only].iter().filter(|(parameter, _)| names.iter().any(|name| name == parameter)).map(|(parameter, _)| *parameter).collect::<Vec<_>>();
            if !by_position.is_empty() {
                return Err(smelt_py_call_error(&format!("{callee}() got some positional-only arguments passed as keyword arguments: '{}'", by_position.join(", "))));
            }
            let suggestion = smelt_py_suggested_name(name, &shape.parameters[shape.positional_only..]).map(|parameter| format!(". Did you mean '{parameter}'?")).unwrap_or_default();
            return Err(smelt_py_call_error(&format!("{callee}() got an unexpected keyword argument '{name}'{suggestion}")));
        }
    }
    if given > shape.positional && !shape.takes_items {
        let least = shape.parameters[..shape.positional].iter().filter(|(_, defaulted)| !defaulted).count();
        let takes = if least < shape.positional { format!("from {least} to {}", shape.positional) } else { shape.positional.to_string() };
        let plural = if least < shape.positional || shape.positional != 1 { "s" } else { "" };
        let by_name = bound[shape.positional..].iter().filter(|taken| **taken).count();
        let passed = if by_name == 0 { given.to_string() } else {
            format!("{given} positional argument{} (and {by_name} keyword-only argument{})", if given == 1 { "" } else { "s" }, if by_name == 1 { "" } else { "s" })
        };
        let were = if given == 1 && by_name == 0 { "was" } else { "were" };
        return Err(smelt_py_call_error(&format!("{callee}() takes {takes} positional argument{plural} but {passed} {were} given")));
    }
    for (kind, range) in [("positional", 0..shape.positional), ("keyword-only", shape.positional..shape.parameters.len())] {
        let missing = range.filter(|index| !bound[*index] && !shape.parameters[*index].1).map(|index| shape.parameters[index].0).collect::<Vec<_>>();
        if !missing.is_empty() {
            let plural = if missing.len() == 1 { "" } else { "s" };
            return Err(smelt_py_call_error(&format!("{callee}() missing {} required {kind} argument{plural}: {}", missing.len(), smelt_py_named_list(&missing))));
        }
    }
    Ok(())
}

/// Add the names `added` to those a call already passes, or raise `CPython`'s
/// `TypeError` for one that is among them.
#[allow(dead_code)]
fn smelt_py_add_keywords(callee: &str, names: &SmeltList<String>, added: &SmeltList<String>) -> Result<(), Box<dyn ::std::error::Error>> {
    let added = added.borrow().clone();
    let mut names = names.borrow_mut();
    for name in added {
        if names.contains(&name) { return Err(smelt_py_call_error(&format!("{callee}() got multiple values for keyword argument '{name}'"))); }
        names.push(name);
    }
    Ok(())
}

// @smelt:item-end
