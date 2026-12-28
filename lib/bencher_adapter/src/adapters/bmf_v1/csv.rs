use std::borrow::Cow;

/// One CSV field and the input after it. The caller checks the delimiter or record ending.
pub(super) fn field(input: &str) -> Option<(Cow<'_, str>, &str)> {
    if let Some(quoted) = input.strip_prefix('"') {
        return quoted_field(quoted);
    }
    let end = input.find([',', '"', '\r', '\n']).unwrap_or(input.len());
    let (field, after) = input.split_at_checked(end)?;
    Some((Cow::Borrowed(field), after))
}

/// A field after its opening quote, each doubled quote one quote, and the input after its
/// closing quote.
fn quoted_field(input: &str) -> Option<(Cow<'_, str>, &str)> {
    let mut field = String::new();
    let mut rest = input;
    loop {
        let (text, after) = rest.split_once('"')?;
        field.push_str(text);
        if let Some(after) = after.strip_prefix('"') {
            field.push('"');
            rest = after;
        } else {
            return Some((Cow::Owned(field), after));
        }
    }
}
