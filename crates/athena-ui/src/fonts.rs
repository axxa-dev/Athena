pub type FontReply = tokio::sync::oneshot::Sender<Result<Option<Vec<u8>>, String>>;

/// File selection is platform-specific. Cancellation is not an error and does not change the selection.
pub trait FontPicker {
    fn pick(&self, reply: FontReply) -> Result<(), String>;
    fn saved(&self) -> Option<Vec<u8>>;
    fn save(&self, bytes: &[u8]) -> Result<(), String>;
}
