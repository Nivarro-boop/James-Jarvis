//! Baut den Prompt für ein lokales Modell aus seiner eigenen Chatvorlage (Jinja in der GGUF-Datei).
//! Hat die Datei keine Vorlage, gilt eine schlichte ChatML-Vorlage mit Werkzeugen im Hermes-Stil.

use minijinja::{Environment, Error, ErrorKind, Value as Jinja};
use serde_json::Value;

/// Ersatz, wenn das Modell keine Vorlage mitbringt.
pub const CHATML: &str = r#"{%- if tools %}<|im_start|>system
{% if messages[0].role == 'system' %}{{ messages[0].content }}

{% endif %}# Tools

You may call one or more functions to assist with the user query.

You are provided with function signatures within <tools></tools> XML tags:
<tools>
{%- for tool in tools %}
{{ tool | tojson }}
{%- endfor %}
</tools>

For each function call, return a json object with function name and arguments within <tool_call></tool_call> XML tags:
<tool_call>
{"name": <function-name>, "arguments": <args-json-object>}
</tool_call><|im_end|>
{% elif messages[0].role == 'system' %}<|im_start|>system
{{ messages[0].content }}<|im_end|>
{% endif %}
{%- for message in messages %}
{%- if message.role == 'user' %}<|im_start|>user
{{ message.content }}<|im_end|>
{% elif message.role == 'assistant' %}<|im_start|>assistant
{{ message.content }}
{%- if message.tool_calls %}{% for call in message.tool_calls %}
<tool_call>
{"name": "{{ call.function.name }}", "arguments": {{ call.function.arguments | tojson }}}
</tool_call>{% endfor %}{% endif %}<|im_end|>
{% elif message.role == 'tool' %}<|im_start|>user
<tool_response>
{{ message.content }}
</tool_response><|im_end|>
{% endif %}
{%- endfor %}
{%- if add_generation_prompt %}<|im_start|>assistant
{% endif %}"#;

/// JSON wie Pythons `json.dumps(…, ensure_ascii=False)`: mit Leerzeichen nach `,` und `:`.
pub fn python_json(value: &Value) -> String {
    let mut out = String::new();
    write_json(value, &mut out);
    out
}

fn write_json(value: &Value, out: &mut String) {
    match value {
        Value::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_json(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            out.push('{');
            for (i, (key, item)) in map.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push_str(": ");
                write_json(item, out);
            }
            out.push('}');
        }
        other => out.push_str(&other.to_string()),
    }
}

fn tojson(value: Jinja, _kwargs: minijinja::value::Kwargs) -> Result<Jinja, Error> {
    let json = serde_json::to_value(&value)
        .map_err(|e| Error::new(ErrorKind::InvalidOperation, e.to_string()))?;
    Ok(Jinja::from_safe_string(python_json(&json)))
}

fn raise_exception(message: String) -> Result<Jinja, Error> {
    Err(Error::new(ErrorKind::InvalidOperation, message))
}

/// Rendert die Vorlage mit Nachrichten und Werkzeugen. Denken ist aus: Antworten kommen schneller.
pub fn render(template: &str, messages: &Value, tools: &Value) -> Result<String, String> {
    let mut env = Environment::new();
    env.set_unknown_method_callback(minijinja_contrib::pycompat::unknown_method_callback);
    env.add_filter("tojson", tojson);
    env.add_function("raise_exception", raise_exception);
    env.add_template("chat", template)
        .map_err(|e| format!("Die Chatvorlage des Modells ist ungültig: {e}"))?;
    let tools = match tools {
        Value::Array(list) if !list.is_empty() => Jinja::from_serialize(tools),
        _ => Jinja::from(()),
    };
    env.get_template("chat")
        .and_then(|t| {
            t.render(minijinja::context! {
                messages => Jinja::from_serialize(messages),
                tools => tools,
                add_generation_prompt => true,
                enable_thinking => false,
                bos_token => "",
                eos_token => "",
            })
        })
        .map_err(|e| format!("Die Chatvorlage des Modells ließ sich nicht anwenden: {e}"))
}

/// Wo im Prompt die Teile enden, die sich selten ändern (in Bytes): zuerst der Teil bis zum
/// System-Text (bei Qwen: alle Werkzeuge), dann der Teil bis zur ersten Frage (mit System-Text).
/// Die Engine liest diese Anfänge einmal und hebt sie auf, statt sie jedes Mal neu zu lesen.
pub fn stable_prefixes(template: &str, system: &str, tools: &Value, prompt: &str) -> Vec<usize> {
    // Mit Platzhaltern rendern: Wo der Platzhalter steht, endet der gleichbleibende Anfang.
    // Gilt nur, wenn der echte Prompt genau so beginnt.
    let end_at = |system: &str, user: &str, mark: char| {
        let messages = serde_json::json!([
            {"role": "system", "content": system},
            {"role": "user", "content": user}
        ]);
        let out = render(template, &messages, tools).ok()?;
        let end = out.find(mark)?;
        (end > 0 && prompt.starts_with(&out[..end])).then_some(end)
    };
    let mut ends: Vec<usize> = [
        end_at("\u{1}", "\u{2}", '\u{1}'),
        end_at(system, "\u{2}", '\u{2}'),
    ]
    .into_iter()
    .flatten()
    .collect();
    ends.sort_unstable();
    ends.dedup();
    ends
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn python_style_json_has_spaces_and_keeps_umlauts() {
        assert_eq!(
            python_json(&json!({"a": [1, 2], "b": "Grüß"})),
            r#"{"a": [1, 2], "b": "Grüß"}"#
        );
    }

    #[test]
    fn chatml_fallback_renders_tools_calls_and_results() {
        let messages = json!([
            {"role": "system", "content": "Du bist James."},
            {"role": "user", "content": "Wetter?"},
            {"role": "assistant", "content": "", "tool_calls": [
                {"id": "1", "type": "function", "function": {"name": "get_weather", "arguments": {"city": "Wien"}}}
            ]},
            {"role": "tool", "tool_call_id": "1", "content": "Sonnig"}
        ]);
        let tools = json!([{"type": "function", "function": {"name": "get_weather", "description": "Wetter", "parameters": {}}}]);
        let prompt = render(CHATML, &messages, &tools).unwrap();
        assert!(prompt.starts_with("<|im_start|>system\nDu bist James.\n\n# Tools"));
        // serde_json sortiert Schlüssel: "function" steht vor "type".
        assert!(prompt.contains(
            r#"{"function": {"description": "Wetter", "name": "get_weather", "parameters": {}}, "type": "function"}"#
        ));
        assert!(prompt.contains(r#"{"name": "get_weather", "arguments": {"city": "Wien"}}"#));
        assert!(prompt.contains("<tool_response>\nSonnig\n</tool_response>"));
        assert!(prompt.ends_with("<|im_start|>assistant\n"));
    }

    #[test]
    fn stable_prefixes_end_before_system_text_and_before_the_question() {
        let tools = json!([{"type": "function", "function": {"name": "t", "description": "d", "parameters": {}}}]);
        let messages = json!([
            {"role": "system", "content": "Du bist James."},
            {"role": "user", "content": "Hallo"}
        ]);
        let prompt = render(CHATML, &messages, &tools).unwrap();
        let ends = stable_prefixes(CHATML, "Du bist James.", &tools, &prompt);
        // ChatML setzt den System-Text vor die Werkzeuge: Der erste Anfang ist dann sehr kurz.
        assert_eq!(&prompt[..ends[0]], "<|im_start|>system\n");
        assert!(prompt[..ends[1]].ends_with("<|im_start|>user\n"));
        assert!(prompt[..ends[1]].contains("</tools>"));
        // Anderer System-Text: Nur der Anfang davor gilt noch.
        let other = stable_prefixes(CHATML, "Anders.", &tools, &prompt);
        assert_eq!(other, vec![ends[0]]);
    }

    #[test]
    fn python_methods_namespace_and_exceptions_work() {
        let template = "{%- set ns = namespace(n=0) %}{% for m in messages[::-1] %}{% set ns.n = ns.n + 1 %}{{ m.content.split('</think>')[-1].lstrip() }}{% if m.content.startswith('B') %}!{% endif %}{% endfor %}{{ ns.n }}{% if tools is none %}-{% endif %}{% if bad %}{{ raise_exception('kaputt') }}{% endif %}";
        let out = render(
            template,
            &json!([{"content": "a</think> A"}, {"content": "B"}]),
            &json!([]),
        )
        .unwrap();
        assert_eq!(out, "B!A2-");
        let err = render("{{ raise_exception('kaputt') }}", &json!([]), &json!([])).unwrap_err();
        assert!(err.contains("kaputt"));
    }
}
