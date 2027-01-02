use crate::javascript_literals::{JavaScriptLiteral, JavaScriptLiteralFailure};
use crate::javascript_scopes::ScopedBinding;
use crate::typescript_runtime::TypeScriptRuntimeNode;
pub(crate) use crate::wasm_module_sources::ModuleSpecifier;
use std::collections::HashMap;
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

/// Tree-sitter node identities are stable for the lifetime of one parsed tree.
/// No borrowed node outlives the tree and no consumer can decode a token again.
pub(crate) struct CheckedSource {
    names: HashMap<ReferenceId, ReferenceName>,
    imports: HashMap<ReferenceId, ImportStatement>,
    namespaces: HashMap<ReferenceId, NamespaceImport>,
    exports: HashMap<ReferenceId, ExportOrigin>,
    loads: HashMap<ReferenceId, ModuleLoad>,
    annotations: HashMap<ReferenceId, TypeAnnotation>,
}

struct Admission<'tree> {
    checked: CheckedSource,
    calls: Vec<Node<'tree>>,
}

impl TryFrom<JavaScriptLiteral<'_>> for CheckedSource {
    type Error = JavaScriptLiteralFailure;

    fn try_from(root: JavaScriptLiteral<'_>) -> Result<Self, Self::Error> {
        let Admission { mut checked, calls } = Admission {
            checked: Self {
                names: HashMap::new(),
                imports: HashMap::new(),
                namespaces: HashMap::new(),
                exports: HashMap::new(),
                loads: HashMap::new(),
                annotations: HashMap::new(),
            },
            calls: Vec::new(),
        }
        .visit(JavaScriptLiteral {
            node: root.node,
            source: root.source,
        })?;
        // A require binding may be shadowed by a later declaration. Resolve just
        // the candidate calls after indexing the complete set of binding names.
        for node in calls {
            let load = checked.admit_load(JavaScriptLiteral {
                node,
                source: root.source,
            })?;
            match load {
                ModuleLoad::OtherCall => {}
                ModuleLoad::StaticImport(_)
                | ModuleLoad::StaticRequire(_)
                | ModuleLoad::ShadowedRequire
                | ModuleLoad::Dynamic
                | ModuleLoad::Incomplete => {
                    checked.loads.insert(node.into(), load);
                }
            }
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
            "identifier"
            | "property_identifier"
            | "private_property_identifier"
            | "shorthand_property_identifier"
            | "shorthand_property_identifier_pattern"
            | "type_identifier"
            | "this" => {
                let name = match node.is_missing() {
                    true => ReferenceName::Incomplete,
                    false => ReferenceName::Static(token.semantic_javascript_name()?.into()),
                };
                checked.names.insert(node.into(), name);
            }
            "string" | "template_string" if token.is_static_name_position() => {
                checked
                    .names
                    .insert(node.into(), ReferenceName::try_from(token)?);
            }
            "member_expression" | "subscript_expression" | "nested_type_identifier" => {
                checked
                    .names
                    .insert(node.into(), checked.qualified_name(node));
            }
            "type_annotation" => {
                checked
                    .annotations
                    .insert(node.into(), checked.classify_annotation(node));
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
            "call_expression" => self.calls.push(node),
            _ => {}
        }
        Ok(self)
    }
}

impl JavaScriptLiteral<'_> {
    fn is_static_name_position(&self) -> bool {
        let Some(parent) = self.node.parent() else {
            return false;
        };
        match parent.kind() {
            "import_specifier" | "export_specifier" | "namespace_export" => true,
            "pair" | "pair_pattern" => parent.child_by_field_name("key") == Some(self.node),
            "subscript_expression" => parent.child_by_field_name("index") == Some(self.node),
            _ => false,
        }
    }
}

impl TryFrom<JavaScriptLiteral<'_>> for ReferenceName {
    type Error = JavaScriptLiteralFailure;
    fn try_from(token: JavaScriptLiteral<'_>) -> Result<Self, Self::Error> {
        let node = token.node;
        match node.kind() {
            _ if node.is_missing() => Ok(Self::Incomplete),
            "template_string" if token.contains_template_substitution() => Ok(Self::Dynamic),
            "string" | "template_string" => match token.decode_static_literal() {
                Ok(text) => Ok(Self::Static(text.into())),
                Err(JavaScriptLiteralFailure::InvalidDelimiter) if node.has_error() => {
                    Ok(Self::Incomplete)
                }
                Err(error) => Err(error),
            },
            _ => Ok(Self::Dynamic),
        }
    }
}

enum ModuleArgument {
    Static(ModuleSpecifier),
    Dynamic,
    Incomplete,
}

impl TryFrom<JavaScriptLiteral<'_>> for ModuleArgument {
    type Error = JavaScriptLiteralFailure;
    fn try_from(token: JavaScriptLiteral<'_>) -> Result<Self, Self::Error> {
        let node = token.node;
        match node.kind() {
            _ if node.is_missing() || node.is_error() => Ok(Self::Incomplete),
            "template_string" if token.contains_template_substitution() => Ok(Self::Dynamic),
            "string" | "template_string" => match token.decode_static_literal() {
                Ok(text) => Ok(Self::Static(text.into())),
                Err(JavaScriptLiteralFailure::InvalidDelimiter) if node.has_error() => {
                    Ok(Self::Incomplete)
                }
                Err(error) => Err(error),
            },
            _ => Ok(Self::Dynamic),
        }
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
                        || index.is_missing() =>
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
        let ReferenceName::Static(owner) = self.name(object) else {
            return ReferenceName::Unsupported;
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

    fn admit_load(
        &self,
        token: JavaScriptLiteral<'_>,
    ) -> Result<ModuleLoad, JavaScriptLiteralFailure> {
        let JavaScriptLiteral { node, source } = token;
        let Some(function) = node.child_by_field_name("function") else {
            return Ok(ModuleLoad::Incomplete);
        };
        let load = match function.kind() {
            "import" => ModuleLoad::StaticImport,
            "identifier" => {
                let ReferenceName::Static(name) = self.name(function) else {
                    return Ok(ModuleLoad::Incomplete);
                };
                match name {
                    name if name != "require" => return Ok(ModuleLoad::OtherCall),
                    name if !ScopedBinding::root_binding_is_visible(function, &name, self) => {
                        return Ok(ModuleLoad::ShadowedRequire);
                    }
                    _ => ModuleLoad::StaticRequire,
                }
            }
            _ => return Ok(ModuleLoad::OtherCall),
        };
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
            ModuleArgument::Static(module) => Ok(load(module)),
            ModuleArgument::Dynamic => Ok(ModuleLoad::Dynamic),
            ModuleArgument::Incomplete => Ok(ModuleLoad::Incomplete),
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
