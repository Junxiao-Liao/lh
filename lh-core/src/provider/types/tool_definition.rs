/// A tool offered to the model: its name, description and JSON input schema.
/// The tools feature builds these from its registry; the wire formats translate
/// them into each provider's tool shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: serde_json::Value,
}
