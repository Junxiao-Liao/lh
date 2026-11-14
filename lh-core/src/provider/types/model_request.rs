use super::model_message::ModelMessage;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModelRequest {
    pub messages: Vec<ModelMessage>,
}
