//! Interpret rustdoc's expanded Serde attributes with Serde's own derive grammar.
//! Field types come from the compiler graph. Unit placeholders suffice for name/shape rules.
use serde_derive_internals::{Ctxt, Derive, ast};
use serde_json::{Value, json};
use syn::{Meta, Token, parse::Parser, punctuated::Punctuated};

use super::document::{array, string};
use super::{Result, err};

pub(super) fn skipped(attrs: &[String]) -> Result<bool> {
    let mut write = false;
    let mut read = false;
    for attr in attrs {
        let meta = syn::Attribute::parse_outer
            .parse_str(attr)
            .map_err(|e| err(e.to_string()))?;
        for attr in meta {
            let args = attr
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .map_err(|e| err(e.to_string()))?;
            for option in args {
                let name = option.path();
                write |= name.is_ident("skip") || name.is_ident("skip_serializing");
                read |= name.is_ident("skip") || name.is_ident("skip_deserializing");
            }
        }
    }
    Ok(write && read)
}

fn annotations(value: &Value) -> Result<String> {
    Ok(array(&value["attrs"])?
        .iter()
        .map(string)
        .collect::<Result<Vec<_>>>()?
        .join(" "))
}
fn body(value: &Value) -> Result<String> {
    let fields = array(&value["fields"])?;
    let material = fields
        .iter()
        .map(|f| {
            let attrs = annotations(f)?;
            Ok(if value["style"] == "struct" {
                let name = string(&f["name"])?;
                format!("{attrs} r#{name}: ()")
            } else {
                format!("{attrs} ()")
            })
        })
        .collect::<Result<Vec<_>>>()?
        .join(",");
    match value["style"].as_str() {
        Some("tuple") => Ok(format!("({material})")),
        Some("struct") => Ok(format!("{{{material}}}")),
        Some("unit") => Ok(String::new()),
        _ => Err(err("unknown field style")),
    }
}
fn names(fields: &[ast::Field<'_>]) -> Vec<Value> {
    fields
        .iter()
        .map(|f| {
            let name = f.attrs.name();
            json!({"write":name.serialize_name(),"read":name.deserialize_name()})
        })
        .collect()
}
pub(super) fn definition(value: &Value) -> Result<Value> {
    if value["kind"] == "type_alias" {
        return Ok(value.clone());
    }
    let name = string(&value["name"])?;
    let attrs = annotations(value)?;
    let decl = if value["kind"] == "enum" {
        let vs = array(&value["variants"])?
            .iter()
            .map(|v| {
                Ok(format!(
                    "{} r#{} {}",
                    annotations(v)?,
                    string(&v["name"])?,
                    body(&v["body"])?
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        format!("{attrs} enum r#{name} {{ {} }}", vs.join(","))
    } else {
        let material = body(&value["body"])?;
        let end = if value["body"]["style"] == "struct" {
            ""
        } else {
            ";"
        };
        format!("{attrs} struct r#{name} {material}{end}")
    };
    let item: syn::DeriveInput =
        syn::parse_str(&decl).map_err(|e| err(format!("Serde descriptor for {name}: {e}")))?;
    let ctx = Ctxt::new();
    let parsed = ast::Container::from_ast(&ctx, &item, Derive::Serialize);
    ctx.check()
        .map_err(|e| err(format!("Serde descriptor for {name}: {e}")))?;
    let parsed = parsed.ok_or_else(|| err(format!("missing Serde descriptor for {name}")))?;
    let mut out = value.clone();
    out["serdeNames"]=match parsed.data {
        ast::Data::Enum(vs)=>Value::Array(vs.iter().map(|v|{
            let name=v.attrs.name();
            json!({"write":name.serialize_name(),"read":name.deserialize_name(),"fields":names(&v.fields)})
        }).collect()),
        ast::Data::Struct(_,fs)=>Value::Array(names(&fs)),
    };
    Ok(out)
}
