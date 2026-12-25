use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClipPayload {
    pub mime_type: String,
    pub data: Vec<u8>,
    pub text_hint: Option<String>,
    pub size_bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StyledRun {
    pub text: String,
    pub color_rgba: [u8; 4],
    pub bold: bool,
    pub italic: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StyledLine {
    pub tokens: Vec<StyledRun>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Badge {
    pub text: String,
    pub bg_color_rgba: [u8; 4],
    pub text_color_rgba: [u8; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PreviewBlock {
    PlainText(String),
    CodeBlock {
        language: String,
        lines: Vec<StyledLine>,
    },
    KeyValueTable(Vec<(String, String)>),
    ColorSwatch {
        rgba: [u8; 4],
        label: String,
    },
    ImagePreview {
        width: u32,
        height: u32,
        rgba_thumb: Vec<u8>,
    },
    BadgeRow(Vec<Badge>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewDocument {
    pub title: String,
    pub summary_badges: Vec<Badge>,
    pub blocks: Vec<PreviewBlock>,
}

pub trait PreviewPlugin: Send + Sync {
    fn id(&self) -> &'static str;
    fn priority(&self) -> u32;
    fn can_handle(&self, payload: &ClipPayload) -> bool;
    fn render_preview(&self, payload: &ClipPayload) -> Result<PreviewDocument, String>;
}
