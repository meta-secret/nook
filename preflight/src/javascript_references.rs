use crate::javascript_literals::{JavaScriptLiteral, JavaScriptLiteralFailure, ModuleArgument};
use crate::javascript_scopes::{BindingQuery, BindingVisibility, GlobalOrigin, VarScope};
use crate::typescript_runtime::{ImportUse, TypeScriptRuntimeNode};
pub(crate) use crate::wasm_module_sources::ModuleSpecifier;
use std::collections::HashMap;
use std::iter;
use std::rc::Rc;
use tree_sitter::Node;

/// A member path and an identifier containing a literal dot are different keys.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct JavaScriptName(Rc<Spelling>);

#[derive(Debug, Eq, Hash, PartialEq)]
enum Spelling {
    Identifier(String),
    Member {
        owner: JavaScriptName,
        property: JavaScriptName,
    },
}

impl From<String> for JavaScriptName {
    fn from(text: String) -> Self {
        Self(Rc::new(Spelling::Identifier(text)))
    }
}

impl From<&str> for JavaScriptName {
    fn from(text: &str) -> Self {
        Self::from(text.to_owned())
    }
}

impl PartialEq<&str> for JavaScriptName {
    fn eq(&self, other: &&str) -> bool {
        let Self(spelling) = self;
        matches!(spelling.as_ref(), Spelling::Identifier(text) if text == other)
    }
}

impl JavaScriptName {
    pub(crate) fn qualify(&self, property: &Self) -> Self {
        Self(Rc::new(Spelling::Member {
            owner: self.clone(),
            property: property.clone(),
        }))
    }

    pub(crate) fn lexical_owner(&self) -> &Self {
        let Self(spelling) = self;
        match spelling.as_ref() {
            Spelling::Identifier(_) => self,
            Spelling::Member { owner, .. } => owner.lexical_owner(),
        }
    }

    pub(crate) fn member_of(&self, namespace: &Self) -> ReferenceName {
        let Self(spelling) = self;
        match spelling.as_ref() {
            Spelling::Member { owner, property } if owner == namespace => {
                ReferenceName::Static(property.clone())
            }
            Spelling::Member { .. } | Spelling::Identifier(_) => ReferenceName::Unsupported,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ReferenceName {
    Static(JavaScriptName),
    Dynamic,
    Incomplete,
    Unsupported,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum SpecifierName {
    Original,
    Repeated,
    Renamed(JavaScriptName),
}

pub(crate) struct ExplicitSpecifier<'a> {
    pub(crate) imported: &'a JavaScriptName,
    pub(crate) local: JavaScriptName,
}

impl From<ExplicitSpecifier<'_>> for SpecifierName {
    fn from(ExplicitSpecifier { imported, local }: ExplicitSpecifier<'_>) -> Self {
        match imported == &local {
            true => Self::Repeated,
            false => Self::Renamed(local),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct NamedSpecifier {
    pub(crate) imported: JavaScriptName,
    pub(crate) spelling: SpecifierName,
    pub(crate) position: tree_sitter::Point,
    pub(crate) usage: ImportUse,
}

impl NamedSpecifier {
    pub(crate) fn local(&self) -> &JavaScriptName {
        match &self.spelling {
            SpecifierName::Original | SpecifierName::Repeated => &self.imported,
            SpecifierName::Renamed(local) => local,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Specifier {
    Named(NamedSpecifier),
    Dynamic,
    Incomplete,
    Unsupported,
}

impl CheckedSource {
    pub(crate) fn specifier(&self, node: Node<'_>) -> Specifier {
        match self.specifiers.get(&node.into()) {
            Some(specifier) => specifier.clone(),
            None => Specifier::Unsupported,
        }
    }

    fn classify_specifier(&self, node: Node<'_>) -> Specifier {
        let Some(name) = node.child_by_field_name("name") else {
            return Specifier::Incomplete;
        };
        let imported = match self.name(name) {
            ReferenceName::Static(imported) => imported,
            ReferenceName::Incomplete => return Specifier::Incomplete,
            ReferenceName::Dynamic => return Specifier::Dynamic,
            ReferenceName::Unsupported => return Specifier::Unsupported,
        };
        let spelling = match node.child_by_field_name("alias") {
            // In an unfinished "name as", the grammar may place ERROR
            // beside the specifier after intervening comments. A comma
            // terminates this specifier and protects its valid siblings.
            None if node.has_error() => return Specifier::Incomplete,
            None => {
                let next = iter::successors(node.next_sibling(), Node::next_sibling)
                    .find(|sibling| sibling.kind() != "comment");
                match next {
                    Some(sibling) if sibling.is_error() => return Specifier::Incomplete,
                    Some(_) | None => SpecifierName::Original,
                }
            }
            Some(alias) => match self.name(alias) {
                ReferenceName::Static(local) => SpecifierName::from(ExplicitSpecifier {
                    imported: &imported,
                    local,
                }),
                ReferenceName::Incomplete => return Specifier::Incomplete,
                ReferenceName::Dynamic => return Specifier::Dynamic,
                ReferenceName::Unsupported => return Specifier::Unsupported,
            },
        };
        Specifier::Named(NamedSpecifier {
            position: name.start_position(),
            usage: ImportUse::from(node),
            imported,
            spelling,
        })
    }
}

#[derive(Clone)]
pub(crate) enum NamespaceImport {
    Bound(JavaScriptName),
    Incomplete,
}

#[derive(Clone)]
pub(crate) struct StaticImport {
    module: ModuleSpecifier,
}

impl From<StaticImport> for ModuleSpecifier {
    fn from(import: StaticImport) -> Self {
        import.module
    }
}

#[derive(Clone)]
pub(crate) enum ImportStatement {
    Static(StaticImport),
    RequireClause,
    Incomplete,
}

#[derive(Clone)]
pub(crate) enum ExportOrigin {
    Local,
    ReExport(ModuleSpecifier),
    Incomplete,
}

#[derive(Clone)]
pub(crate) enum ModuleLoad {
    StaticImport(ModuleSpecifier),
    StaticRequire(ModuleSpecifier),
    ShadowedRequire,
    Dynamic,
    Incomplete,
    OtherCall,
}

#[derive(Clone)]
pub(crate) enum TypeAnnotation {
    Plain(JavaScriptName),
    Promise(JavaScriptName),
    Other,
    Incomplete,
}

#[derive(Eq, Hash, PartialEq)]
struct ReferenceId(usize);

impl From<Node<'_>> for ReferenceId {
    fn from(node: Node<'_>) -> Self {
        Self(node.id())
    }
}

pub(crate) enum ScriptEnvironment {
    CommonJs,
    Script,
}

pub(crate) struct ScriptRoot<'tree> {
    pub(crate) root: JavaScriptLiteral<'tree>,
    pub(crate) environment: ScriptEnvironment,
}

pub(crate) enum VariableTarget<'tree> {
    Declared(Node<'tree>),
    WrapperParameter,
    Incomplete,
    Unrelated,
}

impl CheckedSource {
    pub(crate) fn variable_target<'tree>(&self, node: Node<'tree>) -> VariableTarget<'tree> {
        let "variable_declarator" = node.kind() else {
            return VariableTarget::Unrelated;
        };
        let Some(binding) = node.child_by_field_name("name") else {
            return VariableTarget::Incomplete;
        };
        // A bare program var in a CommonJS wrapper redeclares the parameter
        // without replacing its value. Function-local vars still shadow it.
        match self.environment {
            ScriptEnvironment::CommonJs
                if binding.kind() == "identifier"
                    && node.child_by_field_name("value").is_none()
                    && node
                        .parent()
                        .is_some_and(|parent| parent.kind() == "variable_declaration") => {}
            ScriptEnvironment::Script | ScriptEnvironment::CommonJs => {
                return VariableTarget::Declared(binding);
            }
        }
        match self.name(binding) {
            ReferenceName::Static(name)
                if name == "require" || name == "module" || name == "exports" => {}
            ReferenceName::Static(_) | ReferenceName::Dynamic | ReferenceName::Unsupported => {
                return VariableTarget::Declared(binding);
            }
            ReferenceName::Incomplete => return VariableTarget::Incomplete,
        }
        for scope in iter::successors(node.parent(), Node::parent) {
            match VarScope::from(scope) {
                VarScope::Program => return VariableTarget::WrapperParameter,
                VarScope::Local => return VariableTarget::Declared(binding),
                VarScope::Inherited => {}
            }
        }
        VariableTarget::Incomplete
    }
}

/// Tree-sitter node identities are stable for the lifetime of one parsed tree.
/// No borrowed node outlives the tree and no consumer can decode a token again.
pub(crate) struct CheckedSource {
    environment: ScriptEnvironment,
    names: HashMap<ReferenceId, ReferenceName>,
    specifiers: HashMap<ReferenceId, Specifier>,
    imports: HashMap<ReferenceId, ImportStatement>,
    namespaces: HashMap<ReferenceId, NamespaceImport>,
    exports: HashMap<ReferenceId, ExportOrigin>,
    loads: HashMap<ReferenceId, ModuleLoad>,
    annotations: HashMap<ReferenceId, TypeAnnotation>,
}

struct Admission<'tree> {
    checked: CheckedSource,
    requires: Vec<PendingRequire<'tree>>,
}

struct PendingRequire<'tree> {
    call: JavaScriptLiteral<'tree>,
    callee: Node<'tree>,
    name: JavaScriptName,
}

enum Loader {
    Import,
    Require,
}

#[cfg(test)]
impl TryFrom<JavaScriptLiteral<'_>> for CheckedSource {
    type Error = JavaScriptLiteralFailure;

    fn try_from(root: JavaScriptLiteral<'_>) -> Result<Self, Self::Error> {
        Self::try_from(ScriptRoot {
            root,
            environment: ScriptEnvironment::Script,
        })
    }
}

impl TryFrom<ScriptRoot<'_>> for CheckedSource {
    type Error = JavaScriptLiteralFailure;

    fn try_from(input: ScriptRoot<'_>) -> Result<Self, Self::Error> {
        let ScriptRoot { root, environment } = input;
        let program = root.node;
        let Admission {
            mut checked,
            requires,
        } = Admission {
            checked: Self {
                environment,
                names: HashMap::new(),
                specifiers: HashMap::new(),
                imports: HashMap::new(),
                namespaces: HashMap::new(),
                exports: HashMap::new(),
                loads: HashMap::new(),
                annotations: HashMap::new(),
            },
            requires: Vec::new(),
        }
        .visit(root)?;
        // The containing scope can shadow require with a later declaration.
        let Some(first) = requires.first() else {
            return Ok(checked);
        };
        let loader = BindingQuery {
            name: &first.name,
            source: &checked,
        }
        .global_origin(program);
        for PendingRequire { call, callee, name } in requires {
            let id = call.node.into();
            let binding = BindingQuery {
                name: &name,
                source: &checked,
            };
            let load = match loader {
                GlobalOrigin::Ambient
                    if matches!(binding.root_visibility(callee), BindingVisibility::Visible) =>
                {
                    Loader::Require.admit(call)?
                }
                GlobalOrigin::Ambient | GlobalOrigin::Local => ModuleLoad::ShadowedRequire,
            };
            checked.loads.insert(id, load);
        }
        Ok(checked)
    }
}

impl<'tree> Admission<'tree> {
    fn visit(mut self, token: JavaScriptLiteral<'tree>) -> Result<Self, JavaScriptLiteralFailure> {
        let JavaScriptLiteral { node, source } = token;
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            self = self.visit(JavaScriptLiteral {
                node: child,
                source,
            })?;
        }
        let checked = &mut self.checked;
        match node.kind() {
            "member_expression" | "subscript_expression" | "nested_type_identifier" => {
                checked
                    .names
                    .insert(node.into(), checked.qualified_name(node));
            }
            "assignment_pattern" | "object_assignment_pattern" => {
                let name = match node.child_by_field_name("left") {
                    Some(target) => checked.name(target),
                    None => ReferenceName::Incomplete,
                };
                checked.names.insert(node.into(), name);
            }
            "type_annotation" => {
                checked
                    .annotations
                    .insert(node.into(), checked.classify_annotation(node));
            }
            "import_specifier" | "export_specifier" => {
                checked
                    .specifiers
                    .insert(node.into(), checked.classify_specifier(node));
            }
            "namespace_import" => {
                let namespace = match checked.identifier_child(node) {
                    ReferenceName::Static(local) => NamespaceImport::Bound(local),
                    ReferenceName::Dynamic
                    | ReferenceName::Incomplete
                    | ReferenceName::Unsupported => NamespaceImport::Incomplete,
                };
                checked.namespaces.insert(node.into(), namespace);
            }
            "import_statement" | "import_require_clause" => {
                checked
                    .imports
                    .insert(node.into(), ImportStatement::try_from(token)?);
            }
            "export_statement" => {
                checked
                    .exports
                    .insert(node.into(), ExportOrigin::try_from(token)?);
            }
            "call_expression" => return self.admit_call(token),
            _ => match ReferenceName::try_from(token)? {
                ReferenceName::Unsupported => {}
                name => {
                    checked.names.insert(node.into(), name);
                }
            },
        }
        Ok(self)
    }

    fn admit_call(
        mut self,
        call: JavaScriptLiteral<'tree>,
    ) -> Result<Self, JavaScriptLiteralFailure> {
        let id = call.node.into();
        let load = match call.node.child_by_field_name("function") {
            Some(callee) if callee.kind() == "import" => Loader::Import.admit(call)?,
            Some(callee) if callee.kind() == "identifier" => match self.checked.name(callee) {
                ReferenceName::Static(name) if name == "require" => {
                    self.requires.push(PendingRequire { call, callee, name });
                    return Ok(self);
                }
                ReferenceName::Incomplete => ModuleLoad::Incomplete,
                ReferenceName::Static(_) | ReferenceName::Dynamic | ReferenceName::Unsupported => {
                    return Ok(self);
                }
            },
            Some(_) => return Ok(self),
            None => ModuleLoad::Incomplete,
        };
        self.checked.loads.insert(id, load);
        Ok(self)
    }
}

impl TryFrom<JavaScriptLiteral<'_>> for ImportStatement {
    type Error = JavaScriptLiteralFailure;
    fn try_from(token: JavaScriptLiteral<'_>) -> Result<Self, Self::Error> {
        let JavaScriptLiteral { node, source } = token;
        let mut cursor = node.walk();
        match node.child_by_field_name("source") {
            Some(node) => match ModuleArgument::try_from(JavaScriptLiteral { node, source })? {
                ModuleArgument::Static(module) => Ok(Self::Static(StaticImport { module })),
                ModuleArgument::Dynamic | ModuleArgument::Incomplete => Ok(Self::Incomplete),
            },
            None if node
                .named_children(&mut cursor)
                .any(|child| child.kind() == "import_require_clause") =>
            {
                Ok(Self::RequireClause)
            }
            None => Ok(Self::Incomplete),
        }
    }
}

impl TryFrom<JavaScriptLiteral<'_>> for ExportOrigin {
    type Error = JavaScriptLiteralFailure;
    fn try_from(token: JavaScriptLiteral<'_>) -> Result<Self, Self::Error> {
        let JavaScriptLiteral { node, source } = token;
        let mut cursor = node.walk();
        match node.child_by_field_name("source") {
            Some(node) => match ModuleArgument::try_from(JavaScriptLiteral { node, source })? {
                ModuleArgument::Static(module) => Ok(Self::ReExport(module)),
                ModuleArgument::Dynamic | ModuleArgument::Incomplete => Ok(Self::Incomplete),
            },
            None if node
                .children(&mut cursor)
                .any(|child| child.kind() == "from" || child.is_error()) =>
            {
                Ok(Self::Incomplete)
            }
            None => Ok(Self::Local),
        }
    }
}

impl CheckedSource {
    pub(crate) fn name(&self, node: Node<'_>) -> ReferenceName {
        match self.names.get(&node.into()) {
            Some(name) => name.clone(),
            None if node.is_missing() || node.is_error() => ReferenceName::Incomplete,
            None => ReferenceName::Unsupported,
        }
    }

    pub(crate) fn identifier_child(&self, node: Node<'_>) -> ReferenceName {
        let mut cursor = node.walk();
        match node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "identifier")
        {
            Some(identifier) => self.name(identifier),
            None => ReferenceName::Incomplete,
        }
    }

    pub(crate) fn default_import(&self, node: Node<'_>) -> ReferenceName {
        let mut cursor = node.walk();
        match node
            .named_children(&mut cursor)
            .find(|child| child.kind() == "import_clause")
        {
            Some(clause) => self.identifier_child(clause),
            None => ReferenceName::Unsupported,
        }
    }

    pub(crate) fn member_name(&self, node: Node<'_>) -> ReferenceName {
        match node.kind() {
            "subscript_expression" => match node.child_by_field_name("index") {
                Some(index)
                    if matches!(index.kind(), "string" | "template_string")
                        || index.is_missing()
                        || index.is_error() =>
                {
                    self.name(index)
                }
                Some(_) => ReferenceName::Dynamic,
                None => ReferenceName::Incomplete,
            },
            "member_expression" | "nested_type_identifier" => match node
                .child_by_field_name("property")
                .or_else(|| node.child_by_field_name("name"))
            {
                Some(property) => self.name(property),
                None => ReferenceName::Incomplete,
            },
            _ => ReferenceName::Unsupported,
        }
    }

    pub(crate) fn callable_name(&self, node: Node<'_>) -> ReferenceName {
        match node.kind() {
            "identifier" => self.name(node),
            _ => self.member_name(node),
        }
    }

    fn qualified_name(&self, node: Node<'_>) -> ReferenceName {
        let Some(object) = node
            .child_by_field_name("object")
            .or_else(|| node.child_by_field_name("module"))
        else {
            return ReferenceName::Incomplete;
        };
        let owner = match self.name(object) {
            ReferenceName::Static(owner) => owner,
            other => return other,
        };
        match self.member_name(node) {
            ReferenceName::Static(property) => ReferenceName::Static(owner.qualify(&property)),
            other => other,
        }
    }

    pub(crate) fn import_statement(&self, node: Node<'_>) -> ImportStatement {
        match self.imports.get(&node.into()) {
            Some(statement) => statement.clone(),
            None => ImportStatement::Incomplete,
        }
    }

    pub(crate) fn namespace_import(&self, node: Node<'_>) -> NamespaceImport {
        match self.namespaces.get(&node.into()) {
            Some(namespace) => namespace.clone(),
            None => NamespaceImport::Incomplete,
        }
    }

    pub(crate) fn export_origin(&self, node: Node<'_>) -> ExportOrigin {
        match self.exports.get(&node.into()) {
            Some(origin) => origin.clone(),
            None => ExportOrigin::Incomplete,
        }
    }

    pub(crate) fn module_load(&self, node: Node<'_>) -> ModuleLoad {
        let node = node.runtime_expression();
        if let "await_expression" = node.kind() {
            let mut cursor = node.walk();
            return match node
                .named_children(&mut cursor)
                .find(|child| !child.is_extra())
            {
                Some(value) => self.module_load(value),
                None => ModuleLoad::Incomplete,
            };
        }
        match self.loads.get(&node.into()) {
            Some(load) => load.clone(),
            None => ModuleLoad::OtherCall,
        }
    }

    pub(crate) fn annotation(&self, node: Node<'_>) -> TypeAnnotation {
        match self.annotations.get(&node.into()) {
            Some(annotation) => annotation.clone(),
            None => TypeAnnotation::Incomplete,
        }
    }

    fn classify_annotation(&self, node: Node<'_>) -> TypeAnnotation {
        let Some(value) = node.named_child(0) else {
            return TypeAnnotation::Incomplete;
        };
        match value.kind() {
            "generic_type" => {
                let Some(constructor) = value.child_by_field_name("name") else {
                    return TypeAnnotation::Incomplete;
                };
                let Some(arguments) = value.child_by_field_name("type_arguments") else {
                    return TypeAnnotation::Incomplete;
                };
                match self.name(constructor) {
                    ReferenceName::Static(name)
                        if name == "Promise" && arguments.named_child_count() == 1 =>
                    {
                        self.promise_argument(arguments)
                    }
                    _ => TypeAnnotation::Other,
                }
            }
            _ => match self.name(value) {
                ReferenceName::Static(name) => TypeAnnotation::Plain(name),
                ReferenceName::Dynamic | ReferenceName::Unsupported => TypeAnnotation::Other,
                ReferenceName::Incomplete => TypeAnnotation::Incomplete,
            },
        }
    }

    fn promise_argument(&self, arguments: Node<'_>) -> TypeAnnotation {
        let Some(value) = arguments.named_child(0) else {
            return TypeAnnotation::Incomplete;
        };
        match self.name(value) {
            ReferenceName::Static(name) => TypeAnnotation::Promise(name),
            ReferenceName::Dynamic | ReferenceName::Unsupported => TypeAnnotation::Other,
            ReferenceName::Incomplete => TypeAnnotation::Incomplete,
        }
    }
}

impl Loader {
    fn admit(self, call: JavaScriptLiteral<'_>) -> Result<ModuleLoad, JavaScriptLiteralFailure> {
        let JavaScriptLiteral { node, source } = call;
        let Some(arguments) = node.child_by_field_name("arguments") else {
            return Ok(ModuleLoad::Incomplete);
        };
        let mut cursor = arguments.walk();
        let Some(node) = arguments
            .named_children(&mut cursor)
            .find(|child| child.kind() != "comment")
        else {
            return Ok(ModuleLoad::Incomplete);
        };
        match ModuleArgument::try_from(JavaScriptLiteral { node, source })? {
            ModuleArgument::Static(module) => Ok(match self {
                Self::Import => ModuleLoad::StaticImport(module),
                Self::Require => ModuleLoad::StaticRequire(module),
            }),
            ModuleArgument::Dynamic => Ok(ModuleLoad::Dynamic),
            ModuleArgument::Incomplete => Ok(ModuleLoad::Incomplete),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        CheckedSource, ImportUse, JavaScriptLiteral, ModuleLoad, NamedSpecifier, ReferenceName,
        Specifier, SpecifierName,
    };
    use anyhow::Context;

    #[test]
    fn named_specifiers_keep_spelling_and_source_positions_across_recovery() -> anyhow::Result<()> {
        let source = r"export { original, value as v\u0061lue,
  item as
    renamed, broken /* name */ as };";
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
        let tree = parser.parse(source, None).context("export clause")?;
        let node = tree.root_node();
        let checked = CheckedSource::try_from(JavaScriptLiteral { node, source })?;
        let clause = node
            .named_child(0)
            .context("export")?
            .named_child(0)
            .context("named exports")?;
        let mut cursor = clause.walk();
        let specifiers = clause
            .named_children(&mut cursor)
            .filter(|node| node.kind() == "export_specifier")
            .map(|node| checked.specifier(node))
            .collect::<Vec<_>>();
        assert_eq!(
            specifiers,
            [
                Specifier::Named(NamedSpecifier {
                    imported: "original".into(),
                    spelling: SpecifierName::Original,
                    position: tree_sitter::Point::new(0, 9),
                    usage: ImportUse::Runtime,
                }),
                Specifier::Named(NamedSpecifier {
                    imported: "value".into(),
                    spelling: SpecifierName::Repeated,
                    position: tree_sitter::Point::new(0, 19),
                    usage: ImportUse::Runtime,
                }),
                Specifier::Named(NamedSpecifier {
                    imported: "item".into(),
                    spelling: SpecifierName::Renamed("renamed".into()),
                    position: tree_sitter::Point::new(1, 2),
                    usage: ImportUse::Runtime,
                }),
                Specifier::Incomplete,
            ],
        );
        Ok(())
    }

    #[test]
    fn dynamic_and_incomplete_calls_do_not_hide_later_static_loads() -> anyhow::Result<()> {
        let source = r#"import(target); require(); helper("not-a-module");
            api[key]; api["key"]; await (import(/* module */ "$app\x2dwasm"));"#;
        let mut parser = tree_sitter::Parser::new();
        parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())?;
        let tree = parser.parse(source, None).context("module call source")?;
        let root = tree.root_node();
        let checked = CheckedSource::try_from(JavaScriptLiteral { node: root, source })?;
        let mut cursor = root.walk();
        let mut expressions = root
            .named_children(&mut cursor)
            .map(|statement| statement.named_child(0).context("top-level expression"));
        let dynamic = expressions.next().context("dynamic import")??;
        let missing = expressions.next().context("incomplete require")??;
        let other = expressions.next().context("ordinary call")??;
        let key = expressions.next().context("variable property")??;
        let literal = expressions.next().context("static property")??;
        let module = expressions.next().context("wrapped import")??;
        assert!(matches!(checked.module_load(dynamic), ModuleLoad::Dynamic));
        assert!(matches!(
            checked.module_load(missing),
            ModuleLoad::Incomplete
        ));
        assert!(matches!(checked.module_load(other), ModuleLoad::OtherCall));
        assert_eq!(checked.member_name(key), ReferenceName::Dynamic);
        assert_eq!(
            checked.member_name(literal),
            ReferenceName::Static("key".into())
        );
        assert!(
            matches!(checked.module_load(module), ModuleLoad::StaticImport(name) if name == "$app-wasm".into())
        );
        Ok(())
    }
}
