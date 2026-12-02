//! Android binary XML (AXML) writer.
//!
//! Mirrors aapt2's output for the XML documents Webrogue generates. aapt2
//! places attribute names that have framework resource IDs first (sorted by
//! resource ID), then every other string in lexicographic order. Source XML
//! from `res/` uses a UTF-8 string pool, while the manifest is flattened with a
//! UTF-16 pool.

use std::collections::{BTreeSet, HashMap};

pub const ANDROID_NS: &str = "http://schemas.android.com/apk/res/android";

const RES_XML_TYPE: u16 = 0x0003;
const RES_XML_RESOURCE_MAP_TYPE: u16 = 0x0180;
const RES_XML_START_NAMESPACE_TYPE: u16 = 0x0100;
const RES_XML_END_NAMESPACE_TYPE: u16 = 0x0101;
const RES_XML_START_ELEMENT_TYPE: u16 = 0x0102;
const RES_XML_END_ELEMENT_TYPE: u16 = 0x0103;
const RES_XML_NODE_HEADER_SIZE: u16 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Encoding {
    Utf8,
    Utf16,
}

#[derive(Clone, Debug)]
pub enum Value {
    String(String),
    Int(i32),
    Hex(u32),
    Bool(bool),
    Reference(u32),
}

#[derive(Clone, Debug)]
pub struct Attribute {
    /// Namespace URI, or `None` for an attribute without a namespace.
    pub namespace: Option<&'static str>,
    pub name: &'static str,
    pub value: Value,
}

#[derive(Clone, Debug)]
pub struct Element {
    pub name: &'static str,
    /// Namespace URI, or `None` for an element without a namespace.
    pub namespace: Option<&'static str>,
    /// Source line number stored in the AXML node header.
    pub line: u32,
    pub attributes: Vec<Attribute>,
    pub children: Vec<Element>,
}

impl Element {
    pub fn new(name: &'static str) -> Self {
        Self {
            name,
            namespace: None,
            line: 0,
            attributes: Vec::new(),
            children: Vec::new(),
        }
    }

    pub fn line(mut self, line: u32) -> Self {
        self.line = line;
        self
    }

    pub fn attr(mut self, name: &'static str, value: Value) -> Self {
        self.attributes.push(Attribute {
            namespace: None,
            name,
            value,
        });
        self
    }

    pub fn android_attr(mut self, name: &'static str, value: Value) -> Self {
        self.attributes.push(Attribute {
            namespace: Some(ANDROID_NS),
            name,
            value,
        });
        self
    }

    pub fn child(mut self, child: Element) -> Self {
        self.children.push(child);
        self
    }
}

struct Strings {
    values: Vec<String>,
    indices: HashMap<String, u32>,
}

impl Strings {
    fn from_ordered(values: Vec<String>) -> Self {
        let indices = values
            .iter()
            .enumerate()
            .map(|(index, value)| (value.clone(), index as u32))
            .collect();
        Self { values, indices }
    }

    fn index(&self, value: &str) -> u32 {
        *self
            .indices
            .get(value)
            .unwrap_or_else(|| panic!("AXML string was not interned: {value:?}"))
    }
}

/// Framework attribute resource IDs used by the generated manifest.
///
/// Values are taken from `android.R.attr` (`android.jar`, API 36).
fn attr_resource_id(name: &str) -> Option<u32> {
    Some(match name {
        "theme" => 0x01010000,
        "label" => 0x01010001,
        "icon" => 0x01010002,
        "name" => 0x01010003,
        "hasCode" => 0x0101000c,
        "debuggable" => 0x0101000f,
        "exported" => 0x01010010,
        "taskAffinity" => 0x01010012,
        "launchMode" => 0x0101001d,
        "configChanges" => 0x0101001f,
        "value" => 0x01010024,
        "alwaysRetainTaskState" => 0x01010203,
        "minSdkVersion" => 0x0101020c,
        "versionCode" => 0x0101021b,
        "versionName" => 0x0101021c,
        "targetSdkVersion" => 0x01010270,
        "allowBackup" => 0x01010280,
        "glEsVersion" => 0x01010281,
        "required" => 0x0101028e,
        "installLocation" => 0x010102b7,
        "hardwareAccelerated" => 0x010102d3,
        "extractNativeLibs" => 0x010104ea,
        "compileSdkVersion" => 0x01010572,
        "compileSdkVersionCodename" => 0x01010573,
        "drawable" => 0x01010199,
        _ => return None,
    })
}

/// Serializes an XML tree into Android's binary XML format, using the UTF-8
/// string pool aapt2 produces for files compiled from `res/`.
pub fn write(root: &Element, namespaces: &[(&str, &str)]) -> Vec<u8> {
    write_with_encoding(root, namespaces, Encoding::Utf8)
}

/// Serializes an XML tree with an explicit string pool encoding.
pub fn write_with_encoding(
    root: &Element,
    namespaces: &[(&str, &str)],
    encoding: Encoding,
) -> Vec<u8> {
    let mut all = BTreeSet::new();
    let mut attribute_ids = Vec::new();
    collect_strings(root, namespaces, &mut all, &mut attribute_ids);

    attribute_ids.sort_unstable_by_key(|(_, id)| *id);
    attribute_ids.dedup_by_key(|(_, id)| *id);

    let attributed = attribute_ids
        .iter()
        .map(|(name, _)| (*name).to_owned())
        .collect::<BTreeSet<_>>();

    let mut values = attribute_ids
        .iter()
        .map(|(name, _)| (*name).to_owned())
        .collect::<Vec<_>>();
    values.extend(
        all.into_iter()
            .filter(|value| !attributed.contains(value))
            .collect::<Vec<_>>(),
    );
    let strings = Strings::from_ordered(values);

    let resource_map = attribute_ids.iter().map(|(_, id)| *id).collect::<Vec<_>>();

    let mut chunks = Vec::new();
    match encoding {
        Encoding::Utf8 => chunks.extend_from_slice(&crate::string_pool::write(&strings.values)),
        Encoding::Utf16 => {
            chunks.extend_from_slice(&crate::string_pool::write_utf16(&strings.values))
        }
    }
    chunks.extend_from_slice(&resource_map_chunk(&resource_map));
    let root_line = root.line;
    for (prefix, uri) in namespaces {
        chunks.extend_from_slice(&namespace_chunk(
            RES_XML_START_NAMESPACE_TYPE,
            root_line,
            strings.index(prefix),
            strings.index(uri),
        ));
    }
    write_element(&mut chunks, root, &strings);
    for (prefix, uri) in namespaces.iter().rev() {
        chunks.extend_from_slice(&namespace_chunk(
            RES_XML_END_NAMESPACE_TYPE,
            root_line,
            strings.index(prefix),
            strings.index(uri),
        ));
    }

    let size = 8 + chunks.len();
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&RES_XML_TYPE.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&chunks);
    out
}

fn collect_strings(
    element: &Element,
    namespaces: &[(&str, &str)],
    all: &mut BTreeSet<String>,
    attribute_ids: &mut Vec<(&'static str, u32)>,
) {
    for (prefix, uri) in namespaces {
        all.insert((*prefix).to_owned());
        all.insert((*uri).to_owned());
    }
    collect_element_strings(element, all, attribute_ids);
}

fn collect_element_strings(
    element: &Element,
    all: &mut BTreeSet<String>,
    attribute_ids: &mut Vec<(&'static str, u32)>,
) {
    all.insert(element.name.to_owned());
    if let Some(namespace) = element.namespace {
        all.insert(namespace.to_owned());
    }
    for attribute in &element.attributes {
        all.insert(attribute.name.to_owned());
        if let Some(namespace) = attribute.namespace {
            all.insert(namespace.to_owned());
        }
        if let Some(id) = attr_resource_id(attribute.name) {
            attribute_ids.push((attribute.name, id));
        }
        if let Value::String(value) = &attribute.value {
            all.insert(value.clone());
        }
    }
    for child in &element.children {
        collect_element_strings(child, all, attribute_ids);
    }
}

fn resource_map_chunk(resource_map: &[u32]) -> Vec<u8> {
    let size = 8 + 4 * resource_map.len();
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&RES_XML_RESOURCE_MAP_TYPE.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    for id in resource_map {
        out.extend_from_slice(&id.to_le_bytes());
    }
    out
}

fn node_header(ty: u16, size: usize, line: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&ty.to_le_bytes());
    out.extend_from_slice(&RES_XML_NODE_HEADER_SIZE.to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.extend_from_slice(&line.to_le_bytes());
    out.extend_from_slice(&0xffff_ffffu32.to_le_bytes()); // comment
    out
}

fn namespace_chunk(ty: u16, line: u32, prefix: u32, uri: u32) -> Vec<u8> {
    let mut out = node_header(ty, 24, line);
    out.extend_from_slice(&prefix.to_le_bytes());
    out.extend_from_slice(&uri.to_le_bytes());
    out
}

/// Attributes with framework resource IDs are emitted first, ordered by ID;
/// attributes without IDs keep their model order and follow.
fn ordered_attributes(element: &Element) -> Vec<&Attribute> {
    let mut attributed = element
        .attributes
        .iter()
        .filter(|attribute| attr_resource_id(attribute.name).is_some())
        .collect::<Vec<_>>();
    attributed.sort_by_key(|attribute| attr_resource_id(attribute.name));
    attributed.extend(
        element
            .attributes
            .iter()
            .filter(|attribute| attr_resource_id(attribute.name).is_none()),
    );
    attributed
}

fn write_element(out: &mut Vec<u8>, element: &Element, strings: &Strings) {
    let attribute_start = 20u16;
    let attribute_size = 20u16;
    let attributes = ordered_attributes(element);
    let size = 16 + attribute_start as usize + attribute_size as usize * attributes.len();
    out.extend_from_slice(&node_header(RES_XML_START_ELEMENT_TYPE, size, element.line));
    out.extend_from_slice(&namespace_index(element.namespace, strings).to_le_bytes());
    out.extend_from_slice(&strings.index(element.name).to_le_bytes());
    out.extend_from_slice(&attribute_start.to_le_bytes());
    out.extend_from_slice(&attribute_size.to_le_bytes());
    out.extend_from_slice(&(attributes.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes()); // idIndex
    out.extend_from_slice(&0u16.to_le_bytes()); // classIndex
    out.extend_from_slice(&0u16.to_le_bytes()); // styleIndex
    for attribute in attributes {
        write_attribute(out, attribute, strings);
    }

    for child in &element.children {
        write_element(out, child, strings);
    }

    let mut end = node_header(RES_XML_END_ELEMENT_TYPE, 24, element.line);
    end.extend_from_slice(&namespace_index(element.namespace, strings).to_le_bytes());
    end.extend_from_slice(&strings.index(element.name).to_le_bytes());
    out.extend_from_slice(&end);
}

fn namespace_index(namespace: Option<&'static str>, strings: &Strings) -> u32 {
    match namespace {
        Some(namespace) => strings.index(namespace),
        None => 0xffff_ffff,
    }
}

fn write_attribute(out: &mut Vec<u8>, attribute: &Attribute, strings: &Strings) {
    out.extend_from_slice(&namespace_index(attribute.namespace, strings).to_le_bytes());
    out.extend_from_slice(&strings.index(attribute.name).to_le_bytes());

    let (raw_value, data_type, data) = match &attribute.value {
        Value::String(value) => {
            let index = strings.index(value);
            (index, 0x03u8, index)
        }
        Value::Int(value) => (0xffff_ffff, 0x10u8, *value as u32),
        Value::Hex(value) => (0xffff_ffff, 0x11u8, *value),
        Value::Bool(value) => (0xffff_ffff, 0x12u8, if *value { 0xffff_ffff } else { 0 }),
        Value::Reference(value) => (0xffff_ffff, 0x01u8, *value),
    };

    out.extend_from_slice(&raw_value.to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes()); // Res_value size
    out.push(0); // res0
    out.push(data_type);
    out.extend_from_slice(&data.to_le_bytes());
}
