#[derive(strum::IntoStaticStr, Copy, Clone)]
#[strum(prefix = "Claude-")]
pub enum Claude {
    Haiku,
    Sonnet,
    Opus,
    Fable,
}

#[derive(strum::IntoStaticStr, Copy, Clone)]
#[strum(prefix = "ChatGPT-")]
pub enum ChatGPT {
    Mini,
    Standard,
    Pro,
}

#[derive(strum::IntoStaticStr, Copy, Clone)]
#[strum(prefix = "MiMo-")]
pub enum MiMo {
    Standard,
    Pro,
}

#[derive(strum::IntoStaticStr, Copy, Clone)]
#[strum(prefix = "DeepSeek-")]
pub enum DeepSeek {
    Flash,
    Pro,
}

#[derive(strum::IntoStaticStr, Copy, Clone)]
#[strum(prefix = "Grok-")]
pub enum Grok {
    Standard,
}

#[derive(strum::IntoStaticStr, Copy, Clone)]
#[strum(prefix = "Gemini-")]
pub enum Gemini {
    FlashLite,
    Flash,
    Pro,
}
