//! The generic form endpoint: `POST /r/<run>/__submit/<form>`.
//!
//! Takes URL-encoded or multipart bodies. The fields are recorded as `forms.<form>`, with
//! a repeated field as a list and an uploaded file as `{ name, size, type, text }`. The
//! `_next` field, if present, is where to redirect afterwards, below the run's base.

use axum::body::Bytes;
use axum::extract::{FromRequest, Multipart, Path, Request, State};
use axum::http::header;
use axum::response::Response;
use serde_json::{Map, Value, json};

use super::{Shared, html, run_id};

/// The most bytes of an uploaded text file kept in the record.
const TEXT_KEPT: usize = 2000;

/// `POST /r/<run>/__submit/<form>`.
pub async fn submit(
    State(state): State<Shared>,
    Path((run, form)): Path<(String, String)>,
    request: Request,
) -> Response {
    let run = match run_id(&run) {
        Ok(run) => run,
        Err(response) => return response,
    };
    if form.is_empty()
        || form.len() > 64
        || !form
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return html::bad_request("Bad form name.");
    }
    let is_multipart = request
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("multipart/form-data"));
    let fields = if is_multipart {
        match Multipart::from_request(request, &()).await {
            Ok(multipart) => read_multipart(multipart).await,
            Err(_) => return html::bad_request("Bad multipart body."),
        }
    } else {
        match Bytes::from_request(request, &()).await {
            Ok(bytes) => Ok(read_urlencoded(&bytes)),
            Err(_) => return html::bad_request("Bad body."),
        }
    };
    let Ok(mut fields) = fields else {
        return html::bad_request("Bad multipart body.");
    };
    let next = match fields.remove("_next") {
        Some(Value::String(next)) if html::safe_next(&next) => Some(next),
        _ => None,
    };
    let record = Value::Object(fields);
    state.runs.with(&run, |r| {
        r.set(&format!("forms.{form}"), record.clone());
        r.push("forms_log", json!({ "form": form, "fields": record }));
        r.log("submit", json!({ "form": form }));
    });
    match next {
        Some(next) => html::see_other(&format!("{}{next}", run.base())),
        None => html::page(
            &run.base(),
            "site.css",
            "Received",
            "<main class=\"wrap\"><h1>Thanks</h1><p>Your form was received.</p></main>",
        ),
    }
}

/// Adds a field, turning a repeated name into a list.
fn add(fields: &mut Map<String, Value>, name: String, value: Value) {
    match fields.get_mut(&name) {
        Some(Value::Array(items)) => items.push(value),
        Some(existing) => {
            let first = existing.take();
            *existing = Value::Array(vec![first, value]);
        }
        None => {
            fields.insert(name, value);
        }
    }
}

fn read_urlencoded(body: &[u8]) -> Map<String, Value> {
    let mut fields = Map::new();
    for (name, value) in url::form_urlencoded::parse(body) {
        add(
            &mut fields,
            name.into_owned(),
            Value::String(value.into_owned()),
        );
    }
    fields
}

async fn read_multipart(mut multipart: Multipart) -> Result<Map<String, Value>, ()> {
    let mut fields = Map::new();
    while let Some(field) = multipart.next_field().await.map_err(|_| ())? {
        let name = field.name().unwrap_or_default().to_owned();
        let file_name = field.file_name().map(str::to_owned);
        let mime = field.content_type().map(str::to_owned);
        let bytes = field.bytes().await.map_err(|_| ())?;
        let value = match file_name {
            Some(file_name) if !file_name.is_empty() || !bytes.is_empty() => {
                let text = std::str::from_utf8(&bytes)
                    .ok()
                    .map(|t| t.chars().take(TEXT_KEPT).collect::<String>());
                json!({ "name": file_name, "size": bytes.len(), "type": mime, "text": text })
            }
            // An empty file input.
            Some(_) => Value::Null,
            None => Value::String(String::from_utf8_lossy(&bytes).into_owned()),
        };
        add(&mut fields, name, value);
    }
    Ok(fields)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_fields_become_lists() {
        let fields = read_urlencoded(b"topic=news&topic=events&freq=weekly&name=Ada+L%2E");
        assert_eq!(fields["topic"], json!(["news", "events"]));
        assert_eq!(fields["freq"], json!("weekly"));
        assert_eq!(fields["name"], json!("Ada L."));
    }
}
