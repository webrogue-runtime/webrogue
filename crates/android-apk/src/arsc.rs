use std::collections::HashMap;

const RES_TABLE_TYPE: u16 = 0x0002;
const RES_TABLE_PACKAGE_TYPE: u16 = 0x0200;
const RES_TABLE_TYPE_SPEC_TYPE: u16 = 0x0202;
const RES_TABLE_TYPE_TYPE: u16 = 0x0201;
const PACKAGE_HEADER_SIZE: u16 = 288;
const CONFIG_SIZE: u32 = 64;
const TYPE_CHUNK_HEADER_SIZE: u16 = 20 + CONFIG_SIZE as u16;

const CONFIG_DENSITY: u32 = 0x0100;
const CONFIG_VERSION: u32 = 0x0400;
const CONFIG_UI_MODE: u32 = 0x1000;

/// A resource configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Config {
    Default,
    Density(u16),
    Night,
    AnyDpiV26,
}

impl Config {
    fn density(self) -> u16 {
        match self {
            Config::Density(density) => density,
            Config::AnyDpiV26 => 0xfffe,
            Config::Default | Config::Night => 0,
        }
    }

    fn version(self) -> u16 {
        match self {
            Config::AnyDpiV26 => 26,
            _ => 0,
        }
    }

    fn ui_mode(self) -> u8 {
        match self {
            Config::Night => 0x20,
            _ => 0,
        }
    }

    /// Mirrors the field order of `ResTable_config::compare`.
    fn sort_key(self) -> (u16, u16, u8) {
        (self.density(), self.version(), self.ui_mode())
    }

    /// The `ResTable_config::diff` bits relevant to the configurations here.
    fn diff(self, other: Config) -> u32 {
        let mut diff = 0;
        if self.density() != other.density() {
            diff |= CONFIG_DENSITY;
        }
        if self.version() != other.version() {
            diff |= CONFIG_VERSION;
        }
        if self.ui_mode() != other.ui_mode() {
            diff |= CONFIG_UI_MODE;
        }
        diff
    }
}

#[derive(Default)]
pub struct ResourceTableBuilder {
    package_name: String,
    types: Vec<Type>,
}

struct Type {
    id: u8,
    name: String,
    entries: Vec<Entry>,
}

struct Entry {
    key_name: String,
    value: String,
    config: Config,
}

impl ResourceTableBuilder {
    pub fn new(package_name: impl Into<String>) -> Self {
        Self {
            package_name: package_name.into(),
            types: Vec::new(),
        }
    }

    /// Declares a resource type with an explicit type ID.
    pub fn add_type(&mut self, id: u8, name: &str) -> &mut Self {
        if !self.types.iter().any(|type_def| type_def.id == id) {
            self.types.push(Type {
                id,
                name: name.to_owned(),
                entries: Vec::new(),
            });
        }
        self
    }

    /// Adds a simple resource in the default configuration.
    ///
    /// Type IDs are assigned in first-seen order. For file-based resources
    /// (drawables/mipmaps), `value` is the path inside the APK (`res/...`).
    /// For string resources, it is the string itself.
    pub fn add(&mut self, type_name: &str, key_name: &str, value: &str) -> &mut Self {
        let id = self
            .types
            .iter()
            .find(|type_def| type_def.name == type_name)
            .map(|type_def| type_def.id)
            .unwrap_or_else(|| {
                self.types
                    .iter()
                    .map(|type_def| type_def.id)
                    .max()
                    .unwrap_or(0)
                    + 1
            });
        self.add_with_config(id, type_name, key_name, value, Config::Default)
    }

    /// Adds a resource entry in a specific configuration.
    pub fn add_with_config(
        &mut self,
        type_id: u8,
        type_name: &str,
        key_name: &str,
        value: &str,
        config: Config,
    ) -> &mut Self {
        self.add_type(type_id, type_name);
        let type_def = self
            .types
            .iter_mut()
            .find(|type_def| type_def.id == type_id)
            .expect("type was added");
        type_def.entries.push(Entry {
            key_name: key_name.to_owned(),
            value: value.to_owned(),
            config,
        });
        self
    }

    pub fn build(&self) -> Vec<u8> {
        let mut types = self.types.iter().collect::<Vec<_>>();
        types.sort_by_key(|type_def| type_def.id);

        let max_type_id = types.iter().map(|type_def| type_def.id).max().unwrap_or(0) as usize;
        let mut type_names = Vec::with_capacity(max_type_id);
        let mut expected_type_id = 1u8;
        for type_def in &types {
            while type_def.id > expected_type_id {
                type_names.push(format!("?{expected_type_id}"));
                expected_type_id += 1;
            }
            type_names.push(type_def.name.clone());
            expected_type_id = type_def.id.saturating_add(1);
        }

        let mut key_names = Vec::new();
        let mut key_indices = HashMap::new();
        for type_def in &types {
            for entry in &type_def.entries {
                if !key_indices.contains_key(&entry.key_name) {
                    key_indices.insert(entry.key_name.clone(), key_names.len() as u32);
                    key_names.push(entry.key_name.clone());
                }
            }
        }

        // aapt2 sorts the value string pool by (priority, configuration, value).
        // File references use high priority; string values use normal priority.
        let mut global_entries = Vec::new();
        let mut seen_global = HashMap::new();
        for type_def in &types {
            for entry in &type_def.entries {
                if seen_global.contains_key(&entry.value) {
                    continue;
                }
                seen_global.insert(entry.value.clone(), ());
                let priority = if type_def.name != "string" && entry.value.starts_with("res/") {
                    1
                } else {
                    0x7fff_ffff
                };
                global_entries.push((priority, entry.config.sort_key(), entry.value.clone()));
            }
        }
        global_entries.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then(left.1.cmp(&right.1))
                .then(left.2.cmp(&right.2))
        });
        let global_strings = global_entries
            .into_iter()
            .map(|(_, _, value)| value)
            .collect::<Vec<_>>();
        let global_indices = global_strings
            .iter()
            .enumerate()
            .map(|(index, value)| (value.clone(), index as u32))
            .collect::<HashMap<_, _>>();

        let type_pool = crate::string_pool::write_utf16(&type_names);
        let key_pool = crate::string_pool::write(&key_names);

        let mut package_body = Vec::new();
        package_body.extend_from_slice(&type_pool);
        package_body.extend_from_slice(&key_pool);

        for type_def in &types {
            let keys = unique_keys(&type_def.entries);
            let flags = spec_flags(type_def);
            let mut configs = type_def
                .entries
                .iter()
                .map(|entry| entry.config)
                .collect::<Vec<_>>();
            configs.sort_by_key(|config| config.sort_key());
            configs.dedup();
            package_body.extend_from_slice(&type_spec(type_def.id, configs.len(), &flags));
            for config in configs {
                package_body.extend_from_slice(&type_chunk(
                    type_def.id,
                    &keys,
                    config,
                    &type_def.entries,
                    &key_names,
                    &global_indices,
                ));
            }
        }

        let package_size = PACKAGE_HEADER_SIZE as usize + package_body.len();
        let type_strings_offset = PACKAGE_HEADER_SIZE;
        let key_strings_offset = PACKAGE_HEADER_SIZE as usize + type_pool.len();

        let mut package = Vec::with_capacity(package_size);
        package.extend_from_slice(&RES_TABLE_PACKAGE_TYPE.to_le_bytes());
        package.extend_from_slice(&PACKAGE_HEADER_SIZE.to_le_bytes());
        package.extend_from_slice(&(package_size as u32).to_le_bytes());
        package.extend_from_slice(&0x7fu32.to_le_bytes()); // package id

        let mut name = [0u16; 128];
        for (slot, unit) in name
            .iter_mut()
            .zip(self.package_name.encode_utf16().take(127))
        {
            *slot = unit;
        }
        for unit in name {
            package.extend_from_slice(&unit.to_le_bytes());
        }

        package.extend_from_slice(&(type_strings_offset as u32).to_le_bytes());
        package.extend_from_slice(&0u32.to_le_bytes()); // lastPublicType
        package.extend_from_slice(&(key_strings_offset as u32).to_le_bytes());
        package.extend_from_slice(&0u32.to_le_bytes()); // lastPublicKey
        package.extend_from_slice(&0u32.to_le_bytes()); // typeIdOffset
        package.extend_from_slice(&package_body);

        let global_pool = crate::string_pool::write(&global_strings);
        let table_size = 12 + global_pool.len() + package.len();
        let mut out = Vec::with_capacity(table_size);
        out.extend_from_slice(&RES_TABLE_TYPE.to_le_bytes());
        out.extend_from_slice(&12u16.to_le_bytes());
        out.extend_from_slice(&(table_size as u32).to_le_bytes());
        out.extend_from_slice(&1u32.to_le_bytes()); // packageCount
        out.extend_from_slice(&global_pool);
        out.extend_from_slice(&package);
        out
    }
}

fn unique_keys(entries: &[Entry]) -> Vec<&str> {
    let mut seen = HashMap::new();
    let mut keys = Vec::new();
    for entry in entries {
        if !seen.contains_key(entry.key_name.as_str()) {
            seen.insert(entry.key_name.as_str(), ());
            keys.push(entry.key_name.as_str());
        }
    }
    keys
}

fn spec_flags(type_def: &Type) -> Vec<u32> {
    unique_keys(&type_def.entries)
        .into_iter()
        .map(|key| {
            let mut configs = type_def
                .entries
                .iter()
                .filter(|entry| entry.key_name == key)
                .map(|entry| entry.config)
                .collect::<Vec<_>>();
            configs.sort_by_key(|config| config.sort_key());
            configs.dedup();
            let mut flags = 0;
            for (index, config) in configs.iter().enumerate() {
                for other in &configs[index + 1..] {
                    flags |= config.diff(*other);
                }
            }
            flags
        })
        .collect()
}

fn type_spec(type_id: u8, types_count: usize, flags: &[u32]) -> Vec<u8> {
    let size = 16 + 4 * flags.len();
    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&RES_TABLE_TYPE_SPEC_TYPE.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.push(type_id);
    out.push(0); // res0
    out.extend_from_slice(&(types_count as u16).to_le_bytes());
    out.extend_from_slice(&(flags.len() as u32).to_le_bytes());
    for flag in flags {
        out.extend_from_slice(&flag.to_le_bytes());
    }
    out
}

fn type_chunk(
    type_id: u8,
    keys: &[&str],
    config: Config,
    entries: &[Entry],
    key_names: &[String],
    global_indices: &HashMap<String, u32>,
) -> Vec<u8> {
    let entry_count = keys.len();
    let entries_start = TYPE_CHUNK_HEADER_SIZE as usize + 4 * entry_count;

    let mut entry_data = Vec::new();
    let mut offsets = Vec::with_capacity(entry_count);
    for key in keys {
        match entries
            .iter()
            .find(|entry| entry.key_name == *key && entry.config == config)
        {
            Some(entry) => {
                offsets.push(entry_data.len() as u32);
                let key_index = key_names
                    .iter()
                    .position(|name| name == &entry.key_name)
                    .expect("key was collected");
                let data = global_indices
                    .get(&entry.value)
                    .copied()
                    .expect("value was collected");

                entry_data.extend_from_slice(&8u16.to_le_bytes()); // ResTable_entry size
                entry_data.extend_from_slice(&0u16.to_le_bytes()); // flags
                entry_data.extend_from_slice(&(key_index as u32).to_le_bytes());
                entry_data.extend_from_slice(&8u16.to_le_bytes()); // Res_value size
                entry_data.push(0); // res0
                entry_data.push(0x03); // TYPE_STRING
                entry_data.extend_from_slice(&data.to_le_bytes());
            }
            None => offsets.push(0xffff_ffff),
        }
    }

    debug_assert_eq!(
        (entries_start + entry_data.len()) % 4,
        0,
        "type chunk must stay 4-byte aligned"
    );
    let size = entries_start + entry_data.len();

    let mut out = Vec::with_capacity(size);
    out.extend_from_slice(&RES_TABLE_TYPE_TYPE.to_le_bytes());
    out.extend_from_slice(&TYPE_CHUNK_HEADER_SIZE.to_le_bytes());
    out.extend_from_slice(&(size as u32).to_le_bytes());
    out.push(type_id);
    out.push(0); // flags
    out.extend_from_slice(&0u16.to_le_bytes()); // reserved
    out.extend_from_slice(&(entry_count as u32).to_le_bytes());
    out.extend_from_slice(&(entries_start as u32).to_le_bytes());
    out.extend_from_slice(&config_bytes(config));
    for offset in offsets {
        out.extend_from_slice(&offset.to_le_bytes());
    }
    out.extend_from_slice(&entry_data);
    out
}

fn config_bytes(config: Config) -> [u8; CONFIG_SIZE as usize] {
    let mut out = [0u8; CONFIG_SIZE as usize];
    out[0..4].copy_from_slice(&CONFIG_SIZE.to_le_bytes());
    match config {
        Config::Default => {}
        Config::Density(density) => out[14..16].copy_from_slice(&density.to_le_bytes()),
        Config::Night => out[29] = 0x20, // UI_MODE_NIGHT_YES
        Config::AnyDpiV26 => {
            out[14..16].copy_from_slice(&0xfffeu16.to_le_bytes()); // anydpi
            out[24..26].copy_from_slice(&26u16.to_le_bytes()); // v26
        }
    }
    out
}
