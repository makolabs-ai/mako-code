// AI provider abstraction supporting Mako Labs, OpenRouter, Ollama, and custom OpenAI-compatible gateways (New-API, OneAPI, LiteLLM)

#[derive(Debug, Clone, PartialEq)]
pub enum Provider {
    Mako,
    OpenRouter,
    Ollama,
    OpenAICompatible(String),
}

impl Provider {
    pub fn from_str(s: &str) -> Self {
        let trimmed = s.trim();
        let lower = trimmed.to_lowercase();
        if lower == "mako" || lower == "makolabs" {
            Provider::Mako
        } else if lower == "ollama" {
            Provider::Ollama
        } else if lower.starts_with("http://") || lower.starts_with("https://") {
            Provider::OpenAICompatible(trimmed.trim_end_matches('/').to_string())
        } else {
            Provider::OpenRouter
        }
    }

    pub fn base_url(&self) -> &str {
        match self {
            Provider::Mako => "https://api.makolabs.ai/v1",
            Provider::OpenRouter => "https://openrouter.ai/api/v1",
            Provider::Ollama => "http://localhost:11434/v1",
            Provider::OpenAICompatible(url) => url.as_str(),
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Provider::Mako => "mako",
            Provider::OpenRouter => "openrouter",
            Provider::Ollama => "ollama",
            Provider::OpenAICompatible(_) => "openai-compatible",
        }
    }
}
