use clap::Subcommand;
use schemars::{
    Schema, SchemaGenerator,
    generate::SchemaSettings,
    transform::{Transform, transform_subschemas},
};

#[derive(Clone)]
pub struct MyTransform;

impl Transform for MyTransform {
    fn transform(&mut self, schema: &mut Schema) {
        transform_subschemas(self, schema);
        let schema_object = schema.as_object_mut().unwrap();

        if schema_object.get("pattern")
            == Some(&serde_json::Value::String(
                "^#?([a-fA-F0-9]{6})$".to_string(),
            ))
        {
            schema_object.insert(
                "format".to_owned(),
                serde_json::Value::String("color".to_string()),
            );
        }

        let Some(ty) = schema_object.get("type") else {
            return;
        };
        if !(ty
            .as_array()
            .cloned()
            .unwrap_or_default()
            .contains(&serde_json::Value::String("object".to_string()))
            || ty.as_str() == Some("object"))
        {
            return;
        }
        if !schema_object.contains_key("additionalProperties") {
            schema_object.insert(
                "additionalProperties".to_string(),
                serde_json::Value::Bool(false),
            );
        }
    }
}

#[derive(Subcommand, Debug, Clone)]
pub enum InternalSchemaDumpCommand {
    WebrogueJson,
    JsonApiRequest,
    JsonApiResponse,
}

impl InternalSchemaDumpCommand {
    pub fn run(&self) -> anyhow::Result<()> {
        match self {
            InternalSchemaDumpCommand::WebrogueJson => {
                let schema =
                    SchemaGenerator::new(SchemaSettings::default().with_transform(MyTransform))
                        .root_schema_for::<webrogue_vfs::config::Config>();

                println!("{}", serde_json::to_string_pretty(&schema).unwrap());
            }
            InternalSchemaDumpCommand::JsonApiRequest => {
                let schema = SchemaGenerator::new(SchemaSettings::default())
                    .root_schema_for::<crate::json_api::Request>();

                println!("{}", serde_json::to_string_pretty(&schema).unwrap());
            }
            InternalSchemaDumpCommand::JsonApiResponse => {
                let schema = SchemaGenerator::new(SchemaSettings::default())
                    .root_schema_for::<webrogue_cli_goodies::JsonApiResponse>();

                println!("{}", serde_json::to_string_pretty(&schema).unwrap());
            }
        }

        Ok(())
    }
}
