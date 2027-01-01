//! Buffered DeepSeek tool-call decoding. The whole envelope is validated before dispatch.
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Map, Value, json};

use crate::stream_parser::{MAX_STREAM_RECORD_BYTES, validate_tool_schema};

const OPEN: &str = "<｜DSML｜";
const CLOSE: &str = "</｜DSML｜";

pub(crate) fn contains_markup(raw: &str) -> bool {
    raw.contains(OPEN) || raw.contains(CLOSE)
}

pub(crate) fn parse(raw: &str) -> Result<Value> {
    ensure!(raw.len() <= MAX_STREAM_RECORD_BYTES * 4, "DSML response exceeded size limit");
    let mut reader = Reader { rest: raw };
    ensure!(reader.tag(false, "calls")?.is_empty(), "DSML calls cannot have attributes");
    let mut steps = Vec::new();
    let mut terminal = false;
    while !reader.at_close("calls") {
        ensure!(!terminal, "DSML contains an action after completion");
        let start_len = reader.rest.len();
        let mut attrs = reader.tag(false, "invoke")?;
        let tool = attrs.remove("name").context("DSML invoke requires a name")?;
        let tool = tool.as_str().context("DSML tool name must be a string")?;
        ensure!(attrs.is_empty(), "DSML invoke has unsupported attributes");
        let mut args = Map::new();
        let mut wrapped_args = None;
        while !reader.at_close("invoke") {
            let mut attrs = reader.tag(false, "parameter")?;
            let name = attrs.remove("name").context("DSML parameter requires a name")?;
            let name = name.as_str().context("DSML parameter name must be a string")?;
            let kind = attrs.remove("string").context("DSML parameter requires a string flag")?;
            ensure!(attrs.is_empty() && !name.is_empty(), "Invalid DSML parameter attributes");
            let end = reader.rest.find(CLOSE).context("Unclosed DSML parameter")?;
            let body = &reader.rest[..end];
            let value = match kind.as_str() {
                Some("true") => Value::String(body.to_owned()),
                Some("false") => serde_json::from_str(body).context("Invalid JSON in DSML parameter")?,
                _ => bail!("DSML string flag must be true or false"),
            };
            reader.rest = &reader.rest[end..];
            reader.tag(true, "parameter")?;
            if name == "args" {
                ensure!(wrapped_args.is_none() && args.is_empty(), "DSML args cannot be mixed or repeated");
                ensure!(value.is_object(), "DSML args must be a JSON object");
                wrapped_args = Some(value);
            } else {
                ensure!(wrapped_args.is_none() && !args.contains_key(name), "DSML parameter is mixed or repeated");
                args.insert(name.to_owned(), value);
            }
        }
        reader.tag(true, "invoke")?;
        ensure!(start_len - reader.rest.len() <= MAX_STREAM_RECORD_BYTES, "DSML invocation exceeded size limit");
        let mut args = wrapped_args.unwrap_or(Value::Object(args));
        let tool = if tool == "finish" { "done" } else { tool };
        if tool == "done" {
            let summary = args.get("summary").or_else(|| args.get("text")).or_else(|| args.get("message"))
                .and_then(Value::as_str).filter(|s| !s.trim().is_empty())
                .context("DSML completion requires a summary")?.to_owned();
            args.as_object_mut().unwrap().insert("summary".into(), Value::String(summary));
            terminal = true;
        } else {
            validate_tool_schema(tool, &args).map_err(|e| anyhow!(e))?;
        }
        steps.push(json!({"tool": tool, "args": args}));
    }
    reader.tag(true, "calls")?;
    ensure!(matches!(reader.rest.trim(), "" | "<｜end▁of▁sentence｜>"), "Unexpected content after DSML calls");
    ensure!(!steps.is_empty(), "Empty DSML calls envelope");
    Ok(json!({"steps": steps}))
}

struct Reader<'a> {
    rest: &'a str,
}

impl Reader<'_> {
    fn at_close(&self, name: &str) -> bool {
        self.rest.trim_start().strip_prefix(CLOSE)
            .and_then(|s| s.split_once('>')).is_some_and(|(tag, _)| tag.trim() == name)
    }

    fn tag(&mut self, closing: bool, name: &str) -> Result<Map<String, Value>> {
        let prefix = if closing { CLOSE } else { OPEN };
        let after = self.rest.trim_start().strip_prefix(prefix).context("Expected DSML tag")?;
        let (tag, remaining) = after.split_once('>').context("Unclosed DSML tag")?;
        let tag = tag.trim();
        let mut attrs = tag.strip_prefix(name).context("Unexpected DSML tag")?;
        ensure!(attrs.is_empty() || attrs.starts_with(char::is_whitespace), "Unexpected DSML tag name");
        let mut values = Map::new();
        while !attrs.trim_start().is_empty() {
            ensure!(!closing, "DSML closing tags cannot have attributes");
            let (key, rest) = attrs.trim_start().split_once('=').context("Invalid DSML attribute")?;
            let key = key.trim();
            ensure!(!key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'), "Invalid DSML attribute name");
            let rest = rest.trim_start();
            let quote = rest.chars().next().filter(|c| matches!(*c, '"' | '\'')).context("DSML attributes must be quoted")?;
            let (value, rest) = rest[1..].split_once(quote).context("Unclosed DSML attribute")?;
            ensure!(values.insert(key.to_owned(), Value::String(value.to_owned())).is_none(), "Repeated DSML attribute");
            ensure!(rest.is_empty() || rest.starts_with(char::is_whitespace), "Missing DSML attribute separator");
            attrs = rest;
        }
        self.rest = remaining;
        Ok(values)
    }
}
