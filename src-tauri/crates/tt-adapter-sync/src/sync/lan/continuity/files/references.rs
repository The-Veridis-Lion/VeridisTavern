use std::collections::BTreeMap;

use base64::Engine as _;
use serde_json::value::RawValue;
use tt_adapter_storage_core::png_metadata::{
    CHUNK_TYPE_IEND, CHUNK_TYPE_ITXT, CHUNK_TYPE_TEXT, CHUNK_TYPE_ZTXT, PNG_SIGNATURE,
    read_next_png_chunk, read_preferred_text_chunk, replace_text_chunks, text_chunk_keyword,
    write_text_chunk, write_utf8_text_chunk,
};

use super::{DomainError, LIMIT, Object, STANDARD, card_reader, header, invalid};

fn card_binding(card_json: &str) -> Option<&RawValue> {
    let card: Object<'_> = serde_json::from_str(card_json).ok()?;
    let data: Object<'_> = serde_json::from_str(card.get("data")?.get()).ok()?;
    let extensions: Object<'_> = serde_json::from_str(data.get("extensions")?.get()).ok()?;
    extensions.get("world").copied()
}

fn binding_name(raw: Option<&RawValue>) -> Option<String> {
    serde_json::from_str::<String>(raw?.get())
        .ok()
        .filter(|name| !name.is_empty())
}

fn chat_binding(data: &[u8]) -> Result<Option<&RawValue>, DomainError> {
    let chat = std::str::from_utf8(data).map_err(|_| invalid())?;
    Ok(header(chat)?.metadata.get("world_info").copied())
}

fn persona_json(data: &[u8]) -> Result<Option<String>, DomainError> {
    Ok(
        read_preferred_text_chunk(std::io::Cursor::new(data), &["persona"])?
            .map(|chunk| chunk.text),
    )
}

fn persona_binding(text: &str) -> Option<&RawValue> {
    let persona: Object<'_> = serde_json::from_str(text).ok()?;
    let description: Object<'_> = serde_json::from_str(persona.get("description")?.get()).ok()?;
    description.get("lorebook").copied()
}

pub(super) fn persona_world(data: &[u8]) -> Result<Option<String>, DomainError> {
    let Some(text) = persona_json(data)? else {
        return Ok(None);
    };
    serde_json::from_str::<tt_domain::models::persona::Persona>(&text).map_err(|_| invalid())?;
    Ok(binding_name(persona_binding(&text)))
}

fn card_chunk_key(keyword: &[u8]) -> Option<&'static str> {
    ["ccv3", "chara"]
        .into_iter()
        .find(|key| keyword.eq_ignore_ascii_case(key.as_bytes()))
}

/// Visit the card payloads in original PNG order. The decoder bounds compressed
/// text and the raw chunk reader lets us preserve every other chunk byte-for-byte.
fn visit_card_payloads(
    data: &[u8],
    mut visit: impl FnMut(usize, usize, &str, &str) -> Result<(), DomainError>,
) -> Result<(), DomainError> {
    let reader = card_reader(data, false)?;
    let info = reader.info();
    let mut compressed = info
        .compressed_latin1_text
        .iter()
        .filter(|text| card_chunk_key(text.keyword.as_bytes()).is_some());
    let mut international = info
        .utf8_text
        .iter()
        .filter(|text| card_chunk_key(text.keyword.as_bytes()).is_some());
    let mut end = PNG_SIGNATURE.len();
    while let Some(chunk) = read_next_png_chunk(data, &mut end)? {
        if chunk.chunk_type == CHUNK_TYPE_IEND {
            break;
        }
        let Some(keyword) = text_chunk_keyword(chunk.chunk_type, chunk.data)? else {
            continue;
        };
        let Some(key) = card_chunk_key(keyword) else {
            continue;
        };
        let encoded = match chunk.chunk_type {
            CHUNK_TYPE_TEXT => std::str::from_utf8(&chunk.data[keyword.len() + 1..])
                .ok()
                .map(ToOwned::to_owned),
            CHUNK_TYPE_ZTXT => compressed
                .next()
                .filter(|text| text.keyword.eq_ignore_ascii_case(key))
                .and_then(|text| {
                    let mut text = text.clone();
                    text.decompress_text_with_limit(LIMIT).ok()?;
                    text.get_text().ok()
                }),
            CHUNK_TYPE_ITXT => international
                .next()
                .filter(|text| text.keyword.eq_ignore_ascii_case(key))
                .and_then(|text| {
                    let mut text = text.clone();
                    text.decompress_text_with_limit(LIMIT).ok()?;
                    text.get_text().ok()
                }),
            _ => None,
        };
        // A valid V3 card may carry an unused legacy payload. Leave unparseable
        // secondary metadata intact.
        if let Some(json) = encoded
            .and_then(|text| STANDARD.decode(text.trim()).ok())
            .and_then(|bytes| String::from_utf8(bytes).ok())
        {
            visit(end - chunk.raw.len(), end, key, &json)?;
        }
    }
    Ok(())
}

#[cfg(test)]
pub(in super::super) fn world_reference(
    path: &str,
    data: &[u8],
) -> Result<Option<String>, DomainError> {
    if path.starts_with("chats/") {
        return Ok(binding_name(chat_binding(data)?));
    }
    if path.starts_with("characters/") {
        let mut v3 = None;
        let mut v2 = None;
        visit_card_payloads(data, |_, _, key, json| {
            let target = if key == "ccv3" { &mut v3 } else { &mut v2 };
            target.get_or_insert_with(|| binding_name(card_binding(json)));
            Ok(())
        })?;
        return Ok(v3.or(v2).flatten());
    }
    Ok(None)
}

fn replacement(
    raw: Option<&RawValue>,
    names: &BTreeMap<String, String>,
) -> Result<Option<String>, DomainError> {
    let Some(name) = binding_name(raw) else {
        return Ok(None);
    };
    names
        .get(&name)
        .filter(|target| target.as_str() != name)
        .map(|target| serde_json::to_string(target).map_err(|_| invalid()))
        .transpose()
}

fn value_offset(data: &[u8], raw: &RawValue) -> usize {
    raw.get().as_ptr() as usize - data.as_ptr() as usize
}

/// Apply exact, filename-stem mappings only to the incoming object's binding.
/// Leave original messages, plugin metadata, lorebook bodies and pixels intact.
pub(in super::super) fn remap_world_references(
    path: &str,
    mut data: Vec<u8>,
    names: &BTreeMap<String, String>,
) -> Result<Vec<u8>, DomainError> {
    if names.is_empty() {
        return Ok(data);
    }
    if path.starts_with("chats/") {
        if let Some(raw) = chat_binding(&data)?
            && let Some(replacement) = replacement(Some(raw), names)?
        {
            let start = value_offset(&data, raw);
            let end = start + raw.get().len();
            if data.len() - raw.get().len() + replacement.len() > LIMIT {
                return Err(invalid());
            }
            data.splice(start..end, replacement.bytes());
        }
    } else if path.starts_with("User Avatars/") {
        if let Some(mut text) = persona_json(&data)?
            && let Some(raw) = persona_binding(&text)
            && let Some(target) = replacement(Some(raw), names)?
        {
            let offset = value_offset(text.as_bytes(), raw);
            text.replace_range(offset..offset + raw.get().len(), &target);
            let mut chunk = Vec::new();
            write_utf8_text_chunk(&mut chunk, "persona", &text);
            data = replace_text_chunks(&data, &["persona"], &chunk)?;
            if data.len() > LIMIT {
                return Err(invalid());
            }
        }
    } else if path.starts_with("characters/") {
        let mut output = Vec::new();
        let mut copied = 0;
        visit_card_payloads(&data, |start, end, key, json| {
            if let Some(raw) = card_binding(json)
                && let Some(replacement) = replacement(Some(raw), names)?
            {
                let offset = value_offset(json.as_bytes(), raw);
                let mut updated = json.to_owned();
                updated.replace_range(offset..offset + raw.get().len(), &replacement);
                output.extend_from_slice(&data[copied..start]);
                write_text_chunk(&mut output, key, &STANDARD.encode(updated.as_bytes()));
                if output.len() > LIMIT {
                    return Err(invalid());
                }
                copied = end;
            }
            Ok(())
        })?;
        if copied != 0 {
            if output.len() + data.len() - copied > LIMIT {
                return Err(invalid());
            }
            output.extend_from_slice(&data[copied..]);
            data = output;
        }
    }
    Ok(data)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tt_adapter_storage_core::png_metadata::read_text_chunks_from_png;

    fn names() -> BTreeMap<String, String> {
        BTreeMap::from([("BIMBO".into(), "BIMBO (paired)".into())])
    }

    #[test]
    fn persona_keeps_its_bound_world_when_incoming_name_collides() {
        let mut png = Vec::new();
        let original =
            r#"{"name":"BIMBO","description":{"lorebook":"BIMBO","extra":9007199254740993}}"#;
        {
            let mut encoder = png::Encoder::new(&mut png, 1, 1);
            encoder
                .add_itxt_chunk("persona".into(), original.into())
                .unwrap();
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[77])
                .unwrap();
        }
        assert_eq!(persona_world(&png).unwrap().as_deref(), Some("BIMBO"));
        let mapped = remap_world_references("User Avatars/a.png", png, &names()).unwrap();
        assert_eq!(
            persona_json(&mapped).unwrap().unwrap(),
            original.replace(r#""lorebook":"BIMBO""#, r#""lorebook":"BIMBO (paired)""#)
        );
    }

    #[test]
    fn world_rename_only_edits_the_exact_chat_header_binding() {
        let path = "chats/card/story.jsonl";
        let data = "\u{feff} \r\n{\"chat_metadata\":{\"world_info\":\"BIMBO\",\"ignore\":\"BIMBO\",\"counter\":9007199254740993}}\r\n{\"mes\":\"BIMBO\"}";
        let renamed = remap_world_references(path, data.as_bytes().to_vec(), &names()).unwrap();
        assert_eq!(
            world_reference(path, &renamed).unwrap().as_deref(),
            Some("BIMBO (paired)")
        );
        assert_eq!(
            renamed,
            data.replace(
                r#""world_info":"BIMBO""#,
                r#""world_info":"BIMBO (paired)""#
            )
            .as_bytes()
        );
        let differently_cased = data.replace(r#""world_info":"BIMBO""#, r#""world_info":"Bimbo""#);
        assert_eq!(
            remap_world_references(path, differently_cased.as_bytes().to_vec(), &names()).unwrap(),
            differently_cased.as_bytes()
        );
    }

    fn non_card_chunks(data: &[u8]) -> Vec<&[u8]> {
        let mut chunks = Vec::new();
        let mut offset = PNG_SIGNATURE.len();
        while let Some(chunk) = read_next_png_chunk(data, &mut offset).unwrap() {
            if text_chunk_keyword(chunk.chunk_type, chunk.data)
                .unwrap()
                .and_then(card_chunk_key)
                .is_none()
            {
                chunks.push(chunk.raw);
            }
        }
        chunks
    }

    #[test]
    fn rewrites_both_card_versions_and_preserves_opaque_metadata_and_pixels() {
        let path = "characters/card.png";
        let card = r#"{"data": {"name":"cards", "extensions":{ "world":"BIMBO", "opaque":{"precise":9007199254740993,"name":"BIMBO"} }}}"#;
        let mut data = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut data, 1, 1);
            encoder
                .add_text_chunk("caption".into(), "image metadata".into())
                .unwrap();
            encoder
                .add_ztxt_chunk("ccv3".into(), STANDARD.encode(card))
                .unwrap();
            encoder
                .add_itxt_chunk("chara".into(), STANDARD.encode(card))
                .unwrap();
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[177]).unwrap();
        }
        assert_eq!(
            world_reference(path, &data).unwrap().as_deref(),
            Some("BIMBO")
        );
        let renamed = remap_world_references(path, data.clone(), &names()).unwrap();
        assert_eq!(non_card_chunks(&data), non_card_chunks(&renamed));
        assert_eq!(
            world_reference(path, &renamed).unwrap().as_deref(),
            Some("BIMBO (paired)")
        );
        let expected = card.replace(r#""world":"BIMBO""#, r#""world":"BIMBO (paired)""#);
        let text = read_text_chunks_from_png(&renamed).unwrap();
        for key in ["ccv3", "chara"] {
            let value = text.iter().find(|chunk| chunk.keyword == key).unwrap();
            assert_eq!(STANDARD.decode(&value.text).unwrap(), expected.as_bytes());
        }
    }
}
