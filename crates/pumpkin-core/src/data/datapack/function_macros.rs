use super::function_loader::MAX_COMMAND_LENGTH;
use pumpkin_nbt::{NbtCompound, tag::NbtTag};
use std::borrow::Cow;

/// Only the original template is scanned. A dollar sign in a supplied value is literal.
fn variables(mut text: &str, mut visit: impl FnMut(&str, &str)) -> Result<&str, &'static str> {
    let mut found = false;
    while let Some((prefix, rest)) = text.split_once("$(") {
        let (name, tail) = rest.split_once(')').ok_or("Unterminated macro variable")?;
        if !name
            .chars()
            .all(|c| c == '_' || (c.len_utf16() == 1 && c.is_alphanumeric()))
        {
            return Err("Invalid macro variable name");
        }
        visit(prefix, name);
        text = tail;
        found = true;
    }
    if !found {
        return Err("No variables in macro");
    }
    Ok(text)
}

pub(super) fn validate(text: &str) -> Result<(), &'static str> {
    variables(text, |_, _| {}).map(|_| ())
}

fn decimal(value: f64) -> String {
    let formatted = format!("{value:.15}");
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_owned()
}

fn argument_value(value: &NbtTag) -> Cow<'_, str> {
    Cow::Owned(match value {
        NbtTag::String(text) => return Cow::Borrowed(text),
        NbtTag::Byte(n) => n.to_string(),
        NbtTag::Short(n) => n.to_string(),
        NbtTag::Long(n) => n.to_string(),
        NbtTag::Float(n) => decimal(f64::from(*n)),
        NbtTag::Double(n) => decimal(*n),
        other => other.to_string(),
    })
}

#[derive(Debug, PartialEq, Eq)]
pub enum MacroError {
    MissingArguments,
    Missing(String),
    Invalid(&'static str),
    Parse(String, String),
}

pub(super) fn expand(
    template: &str,
    arguments: Option<&NbtCompound>,
) -> Result<String, MacroError> {
    let args = arguments.ok_or(MacroError::MissingArguments)?;
    let mut output = String::new();
    let mut remaining = MAX_COMMAND_LENGTH;
    let mut append = |text: &str| {
        remaining = remaining
            .checked_sub(text.encode_utf16().count())
            .ok_or(MacroError::Invalid("Expanded command is too long"))?;
        output.push_str(text);
        Ok(())
    };
    let mut result = Ok(());
    let tail = variables(template, |prefix, name| {
        if result.is_ok() {
            result = append(prefix).and_then(|()| {
                let value = args
                    .get(name)
                    .ok_or_else(|| MacroError::Missing(name.to_owned()))?;
                append(&argument_value(value))
            });
        }
    })
    .map_err(MacroError::Invalid)?;
    result?;
    append(tail)?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expansion_is_single_pass_and_bounded_in_utf16_units() {
        let mut args = NbtCompound::new();
        args.put_string("target", "$(other)".to_owned());
        args.put_double("value", -1.25);
        assert_eq!(
            expand("say $(target):$(value)/$(value)", Some(&args)).as_deref(),
            Ok("say $(other):-1.25/-1.25")
        );
        args.put_string("target", "😀".repeat(MAX_COMMAND_LENGTH / 4));
        assert!(expand("say $(target)$(target)", Some(&args)).is_err());
    }
}
