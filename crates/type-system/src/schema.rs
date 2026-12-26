use std::hash::Hash;

use rustc_hash::FxHashMap;

use crate::{
    cloning_utils::map_option_node,
    definitions::{DirectiveDefinition, Field, ObjectDefinition, TypeDefinition},
    node::Node,
    root_types::RootTypes,
    text::Text,
};

/// Representation of GraphQL Type System.
#[derive(Debug, Clone)]
pub struct Schema<Str, OriginalNode> {
    /// Description of schema.
    pub(crate) description: Option<Node<Str, OriginalNode>>,
    /// Types in this schema.
    pub(crate) type_definitions:
        FxHashMap<Str, Node<TypeDefinition<Str, OriginalNode>, OriginalNode>>,
    /// Directives in this schema.
    pub(crate) directive_definitions:
        FxHashMap<Str, Node<DirectiveDefinition<Str, OriginalNode>, OriginalNode>>,
    /// Keeps insertion order for stable iteration order.
    pub(crate) type_names: Vec<Str>,
    /// Keeps insertion order for stable iteration order.
    pub(crate) directive_names: Vec<Str>,
    pub(crate) root_types: Node<RootTypes<Option<Node<Str, OriginalNode>>>, OriginalNode>,
    pub(crate) index: SchemaIndex<Str>,
}

/// Fields of types with more fields than this are found by [`SchemaIndex::fields`].
/// For smaller types, a linear search is fast enough.
const MAX_FIELDS_FOR_LINEAR_SEARCH: usize = 16;

/// Index for looking up definitions in a schema.
#[derive(Debug, Clone)]
pub(crate) struct SchemaIndex<Str> {
    /// For each interface, names of the object types that implement it, in order of definition.
    interface_implementers: FxHashMap<Str, Vec<Str>>,
    /// For each object or interface type with many fields, indices of its fields.
    fields: FxHashMap<Str, FxHashMap<Str, usize>>,
}

impl<'a, Str: Text<'a>> SchemaIndex<Str> {
    pub(crate) fn new<OriginalNode>(
        type_names: &[Str],
        type_definitions: &FxHashMap<Str, Node<TypeDefinition<Str, OriginalNode>, OriginalNode>>,
    ) -> Self {
        let mut interface_implementers = FxHashMap::<Str, Vec<Str>>::default();
        let mut fields = FxHashMap::default();
        for type_name in type_names {
            let Some(def) = type_definitions.get(type_name.borrow()) else {
                continue;
            };
            if let TypeDefinition::Object(object) = &**def {
                for interface in object.interfaces.iter() {
                    let implementers = interface_implementers
                        .entry(interface.inner_ref().clone())
                        .or_default();
                    // An invalid schema may have the same interface twice
                    if implementers.last() != Some(type_name) {
                        implementers.push(type_name.clone());
                    }
                }
            }
            let type_fields = fields_of_type(def);
            if type_fields.len() > MAX_FIELDS_FOR_LINEAR_SEARCH {
                let mut indices =
                    FxHashMap::with_capacity_and_hasher(type_fields.len(), Default::default());
                for (idx, field) in type_fields.iter().enumerate() {
                    // Same as linear search, the first one is used if there are duplicates
                    indices.entry(field.name.inner_ref().clone()).or_insert(idx);
                }
                fields.insert(type_name.clone(), indices);
            }
        }
        Self {
            interface_implementers,
            fields,
        }
    }
}

impl<Str> SchemaIndex<Str> {
    fn map_str<U: Eq + Hash>(&self, f: impl Fn(&Str) -> U) -> SchemaIndex<U> {
        SchemaIndex {
            interface_implementers: self
                .interface_implementers
                .iter()
                .map(|(name, implementers)| (f(name), implementers.iter().map(&f).collect()))
                .collect(),
            fields: self
                .fields
                .iter()
                .map(|(name, indices)| {
                    let indices = indices.iter().map(|(name, idx)| (f(name), *idx)).collect();
                    (f(name), indices)
                })
                .collect(),
        }
    }
}

/// Returns fields of an object or interface type. Other types have no fields.
fn fields_of_type<Str, OriginalNode>(
    def: &TypeDefinition<Str, OriginalNode>,
) -> &[Field<Str, OriginalNode>] {
    match def {
        TypeDefinition::Object(def) => &def.fields,
        TypeDefinition::Interface(def) => &def.fields,
        TypeDefinition::Scalar(_)
        | TypeDefinition::Union(_)
        | TypeDefinition::Enum(_)
        | TypeDefinition::InputObject(_) => &[],
    }
}

impl<Str, OriginalNode> Schema<Str, OriginalNode> {
    /// Returns description of schema.
    pub fn description(&self) -> &Option<Node<Str, OriginalNode>> {
        &self.description
    }
    /// Returns the set of root operation types.
    pub fn root_types(&self) -> &Node<RootTypes<Option<Node<Str, OriginalNode>>>, OriginalNode> {
        &self.root_types
    }
}

impl<Str, OriginalNode> Schema<Str, OriginalNode>
where
    OriginalNode: Clone,
{
    /// Maps all string values in this schema.
    pub fn map_str<U>(&self, f: impl Fn(&Str) -> U) -> Schema<U, OriginalNode>
    where
        U: Eq + Hash,
    {
        Schema {
            description: map_option_node(&self.description, &f),
            type_definitions: self
                .type_definitions
                .iter()
                .map(|(k, v)| (f(k), v.as_ref().map(|x| x.map_str(&f))))
                .collect(),
            directive_definitions: self
                .directive_definitions
                .iter()
                .map(|(k, v)| (f(k), v.as_ref().map(|x| x.map_str(&f))))
                .collect(),
            type_names: self.type_names.iter().map(&f).collect(),
            directive_names: self.directive_names.iter().map(&f).collect(),
            root_types: self
                .root_types
                .as_ref()
                .map(|root_types| root_types.map_str(&f)),
            index: self.index.map_str(&f),
        }
    }
}

impl<'a, Str: Text<'a>, OriginalNode> Schema<Str, OriginalNode> {
    /// Queries a type by name.
    pub fn get_type(
        &self,
        name: &str,
    ) -> Option<&Node<TypeDefinition<Str, OriginalNode>, OriginalNode>> {
        self.type_definitions.get(name)
    }
    /// Queries a directive by name.
    pub fn get_directive(
        &self,
        name: &str,
    ) -> Option<&Node<DirectiveDefinition<Str, OriginalNode>, OriginalNode>> {
        self.directive_definitions.get(name)
    }
    /// Queries a field of an object or interface type by name.
    pub fn find_field(
        &self,
        type_name: &str,
        field_name: &str,
    ) -> Option<&Field<Str, OriginalNode>> {
        let fields = fields_of_type(self.get_type(type_name)?);
        if fields.len() > MAX_FIELDS_FOR_LINEAR_SEARCH {
            let idx = *self.index.fields.get(type_name)?.get(field_name)?;
            fields.get(idx)
        } else {
            fields
                .iter()
                .find(|field| field.name.inner_ref().borrow() == field_name)
        }
    }
    /// Iterate over object types that implement given interface, in order of definition.
    pub fn interface_implementers(
        &self,
        interface_name: &str,
    ) -> impl Iterator<Item = &ObjectDefinition<Str, OriginalNode>> + use<'_, Str, OriginalNode>
    {
        self.index
            .interface_implementers
            .get(interface_name)
            .into_iter()
            .flatten()
            .filter_map(|name| self.get_type(name.borrow())?.as_object())
    }

    /// Iterate over types.
    pub fn iter_types(
        &self,
    ) -> impl Iterator<Item = (&Str, &Node<TypeDefinition<Str, OriginalNode>, OriginalNode>)>
    + use<'_, Str, OriginalNode> {
        self.type_names.iter().filter_map(move |type_name| {
            self.type_definitions
                .get(type_name.borrow())
                .map(|ty| (type_name, ty))
        })
    }
    /// Iterate over directives.
    pub fn iter_directives(
        &self,
    ) -> impl Iterator<
        Item = (
            &Str,
            &Node<DirectiveDefinition<Str, OriginalNode>, OriginalNode>,
        ),
    > + use<'_, Str, OriginalNode> {
        self.directive_names.iter().filter_map(move |type_name| {
            self.directive_definitions
                .get(type_name.borrow())
                .map(|ty| (type_name, ty))
        })
    }
}
