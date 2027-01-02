// A date format, and the locales it is given, as values whose type the program does not know.

// @smelt:item smelt_asked_locales when locale_tag & unknown
/// The tags that a value gives a format as its locales: a text, a list of them, or a value that gives none.
fn smelt_asked_locales(locales: &SmeltUnknown) -> Vec<String> {
    let tag = |value: &SmeltUnknown| match value {
        SmeltUnknown::String(tag) => Some(tag.to_string_lossy().into_owned()),
        SmeltUnknown::Object(object) => match object.get("__smelt_intl_locale") { Some(SmeltUnknown::String(tag)) => Some(tag.to_string_lossy().into_owned()), _ => None },
        _ => None,
    };
    match locales {
        SmeltUnknown::Null => smelt_format_error("TypeError", "Cannot convert undefined or null to object".to_owned()),
        SmeltUnknown::Array(items) => items.iter().map(|item| tag(&item).unwrap_or_else(|| smelt_format_error("TypeError", "Language ID should be string or object.".to_owned()))).collect(),
        value => tag(value).into_iter().collect(),
    }
}
// @smelt:item-end

// @smelt:item impl_IntoSmeltUnknown_for_SmeltDateFormat when date_format & unknown
/// Erase a `SmeltDateFormat` for a dynamic boundary.
//~
//~ The live value stays in the record's origin slot, so narrowing hands out the same format.
smelt_key_by_erasure!(SmeltDateFormat);
impl IntoSmeltUnknown for SmeltDateFormat { fn into_smelt_unknown(self) -> SmeltUnknown { let (id, origin) = (self.id, self); smelt_with_host_origin(SmeltUnknown::Object(SmeltObject::with_id(id, Vec::from([("__smelt_intl_datetimeformat".to_owned(), SmeltUnknown::Bool(true))]))), origin) } }

impl SmeltFromUnknown for SmeltDateFormat { fn smelt_from_unknown(value: SmeltUnknown) -> Self { smelt_restore_host_origin::<Self>(&value).unwrap_or_default() } }
// @smelt:item-end

// @smelt:item smelt_date_format_host_method when date_format & unknown
/// A method of an erased format, found by its name where the program runs.
fn smelt_date_format_host_method(object: &SmeltObject, name: &str) -> Option<SmeltUnknown> {
    if !object.contains_key("__smelt_intl_datetimeformat") || name != "format" { return None; }
    let format = SmeltDateFormat::smelt_from_unknown(SmeltUnknown::Object(object.clone()));
    Some(SmeltUnknown::Function(::std::rc::Rc::new(move |args: Vec<SmeltUnknown>| {
        let time = match args.first() {
            None | Some(SmeltUnknown::Undefined) => smelt_date_now(),
            Some(SmeltUnknown::Number(time)) => *time,
            Some(SmeltUnknown::Object(date)) => match date.get("__smelt_date") { Some(SmeltUnknown::Number(time)) => time, _ => f64::NAN },
            Some(_) => f64::NAN,
        };
        Ok(SmeltUnknown::String(format.format(time).into()))
    })))
}
// @smelt:item-end
