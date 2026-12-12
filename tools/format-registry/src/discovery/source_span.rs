//! Rustdoc hides constructor expressions and method bodies. Read only the
//! exact member selected by the compiler inside its owning implementation.
use std::collections::BTreeSet;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use nook_app_common::ObjectVersion;
use quote::ToTokens;
use serde::Deserialize;

use super::{Result, err};

#[derive(Deserialize)]
pub(super) struct SourceSpan {
    filename: PathBuf,
    begin: (NonZeroUsize, NonZeroUsize),
    end: (NonZeroUsize, NonZeroUsize),
}

impl SourceSpan {
    pub(super) fn revision(&self, source: (&Path, Self)) -> Result<ObjectVersion> {
        self.read(source, Self::parse)
    }

    pub(super) fn historical(&self, source: (&Path, Self)) -> Result<BTreeSet<String>> {
        self.read(source, historical_variants)
    }

    fn read<T>(&self, source: (&Path, Self), parse: fn(&str) -> Result<T>) -> Result<T> {
        let (workspace, member) = source;
        if member.filename != self.filename || member.begin < self.begin || member.end > self.end {
            return Err(err("member span outside its impl"));
        }
        let path = workspace.join(&member.filename);
        let source = std::fs::read_to_string(&path)
            .map_err(|error| err(format!("{}: {error}", path.display())))?;
        // Rustdoc reports one-based character positions and an exclusive end.
        let offset = |(line, column): (NonZeroUsize, NonZeroUsize)| -> Result<usize> {
            let mut lines = source.split_inclusive('\n');
            let start: usize = lines.by_ref().take(line.get() - 1).map(str::len).sum();
            let text = lines
                .next()
                .ok_or_else(|| err("member line outside source"))?;
            let column = text
                .char_indices()
                .map(|(byte, _)| byte)
                .chain([text.len()])
                .nth(column.get() - 1)
                .ok_or_else(|| err("member column outside source"))?;
            Ok(start + column)
        };
        let declaration = source
            .get(offset(member.begin)?..offset(member.end)?)
            .ok_or_else(|| err("invalid member span"))?;
        parse(declaration)
            .map_err(|error| err(format!("{}:{}: {error}", path.display(), member.begin.0)))
    }

    fn parse(source: &str) -> Result<ObjectVersion> {
        let invalid = || {
            err(
                "expected const VERSION: ObjectVersion = ObjectVersion::new(positive decimal literal)",
            )
        };
        let item = syn::parse_str::<syn::ImplItemConst>(source).map_err(|_| invalid())?;
        if item.ident != "VERSION" || item.ty.to_token_stream().to_string() != "ObjectVersion" {
            return Err(invalid());
        }
        let syn::Expr::Call(call) = item.expr else {
            return Err(invalid());
        };
        if call.func.to_token_stream().to_string() != "ObjectVersion :: new" || call.args.len() != 1
        {
            return Err(invalid());
        }
        let syn::Expr::Lit(argument) = &call.args[0] else {
            return Err(invalid());
        };
        let syn::Lit::Int(literal) = &argument.lit else {
            return Err(invalid());
        };
        let number = literal.to_string().parse::<u32>().map_err(|_| invalid())?;
        ObjectVersion::try_from(number).map_err(|_| invalid())
    }
}

fn historical_variants(source: &str) -> Result<BTreeSet<String>> {
    use syn::{Expr, FnArg, Pat, Stmt};

    let invalid = || err("expected direct reader.variant(Self::Vn) calls in read_older");
    let method = syn::parse_str::<syn::ImplItemFn>(source).map_err(|_| invalid())?;
    if method.sig.ident != "read_older" || method.sig.inputs.len() != 1 {
        return Err(invalid());
    }
    let Some(FnArg::Typed(input)) = method.sig.inputs.first() else {
        return Err(invalid());
    };
    let Pat::Ident(reader) = input.pat.as_ref() else {
        return Err(invalid());
    };
    let Some((Stmt::Expr(last, None), prior)) = method.block.stmts.split_last() else {
        return Err(invalid());
    };
    let mut variants = BTreeSet::new();
    let calls = prior.iter().map(|stmt| match stmt {
        Stmt::Expr(Expr::Try(step), Some(_)) if step.attrs.is_empty() => Ok(step.expr.as_ref()),
        _ => Err(invalid()),
    });
    for expr in calls.chain([Ok(last)]) {
        let Expr::MethodCall(call) = expr? else {
            return Err(invalid());
        };
        let (Expr::Path(receiver), Some(Expr::Path(argument))) =
            (call.receiver.as_ref(), call.args.first())
        else {
            return Err(invalid());
        };
        let path = &argument.path;
        if !call.attrs.is_empty()
            || !receiver.path.is_ident(&reader.ident)
            || call.method != "variant"
            || call.turbofish.is_some()
            || call.args.len() != 1
            || argument.qself.is_some()
            || path.segments.len() != 2
            || path.segments[0].ident != "Self"
        {
            return Err(invalid());
        }
        let variant = path.segments[1].ident.to_string();
        if !variants.insert(variant.clone()) {
            return Err(err(format!(
                "duplicate historical constructor Self::{variant}"
            )));
        }
    }
    Ok(variants)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn historical_constructors_propagate_every_reader_result() -> Result<()> {
        let parse = |body: &str| {
            historical_variants(&format!(
                "fn read_older(reader: &mut Reader) -> Result<(), Error> {{ {body} }}"
            ))
        };
        assert_eq!(
            parse("reader.variant(Self::V1)?; reader.variant(Self::V4)")?,
            BTreeSet::from(["V1".to_owned(), "V4".to_owned()])
        );
        for invalid in [
            "reader.variant(Self::V1); reader.variant(Self::V4)",
            "reader.variant(Self::V1)?; Ok(())",
            "reader.variant(Other::V1)",
            "other.variant(Self::V1)",
            "reader.variant(Self::V1)?; reader.variant(Self::V1)",
        ] {
            assert!(parse(invalid).is_err(), "accepted {invalid}");
        }
        Ok(())
    }

    #[test]
    fn span_selects_only_the_compiler_owned_const_in_unicode_source() -> Result<()> {
        let directory = tempfile::tempdir()?;
        let span = |start, end| -> Result<SourceSpan> {
            Ok(serde_json::from_value(
                json!({"filename":"fields.rs","begin":start,"end":end}),
            )?)
        };
        let prefix = "impl Versioned for PayloadV7 { /* café 本 */ ";
        let last = "  7 /* stored value */ );";
        let text = format!(
            "// VERSION in an unrelated line\n{prefix}const VERSION: ObjectVersion =\n  ObjectVersion::new(\n{last} }}"
        );
        std::fs::write(directory.path().join("fields.rs"), text)?;
        let owner = span([2, 1], [4, last.len() + 3])?;
        let member = span([2, prefix.chars().count() + 1], [4, last.len() + 1])?;
        assert_eq!(
            owner.revision((directory.path(), member))?,
            ObjectVersion::new(7)
        );
        for bad in [
            span([1, 1], [4, last.len() + 1])?,
            span([2, 1], [4, last.len() + 5])?,
            span([2, 99], [4, last.len() + 1])?,
            span([4, 3], [3, 1])?,
        ] {
            assert!(owner.revision((directory.path(), bad)).is_err());
        }
        Ok(())
    }

    #[test]
    fn direct_typed_construction_rejects_indirection_and_invalid_numbers() {
        for value in [
            "0",
            "1",
            "_",
            "VERSION",
            "Other::new(1)",
            "ObjectVersion::from(1)",
            "ObjectVersion::new(0)",
            "ObjectVersion::new(-1)",
            "ObjectVersion::new(1.0)",
            "ObjectVersion::new(1+1)",
            "ObjectVersion::new(4294967296)",
            "ObjectVersion::new(1,2)",
            "ObjectVersion::new(1u32)",
            "ObjectVersion::new(0x01)",
        ] {
            let declaration = format!("const VERSION: ObjectVersion = {value};");
            assert!(SourceSpan::parse(&declaration).is_err(), "accepted {value}");
        }
        for invalid in [
            "const OTHER: ObjectVersion = ObjectVersion::new(1);",
            "const VERSION: foreign::ObjectVersion = ObjectVersion::new(1);",
            "const VERSION: u32 = 1;",
        ] {
            assert!(SourceSpan::parse(invalid).is_err());
        }
    }
}
