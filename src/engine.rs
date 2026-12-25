use crate::catalog::{Catalog, CatalogProvider, Catalogs, Model};
use crate::error::Error;
use crate::program::Binding;
use crate::protocol::{Protocol, ProtocolId, Serves, chat_completions::ChatCompletions, generate_content::GenerateContent, messages::Messages};
use crate::provider::{
    ProviderId, anthropic::Anthropic, deepseek::DS, google::Google, open_ai::OpenAI, open_router::OpenRouter, x_ai::xAI, xiaomi::Xiaomi,
};

#[derive(Clone)]
pub enum Engine {
    DeepSeekMessages(Messages, Model<DS>),
    DeepSeekChat(ChatCompletions, Model<DS>),
    AnthropicMessages(Messages, Model<Anthropic>),
    GoogleGenerate(GenerateContent, Model<Google>),
    OpenAIChat(ChatCompletions, Model<OpenAI>),
    OpenRouterChat(ChatCompletions, Model<OpenRouter>),
    XAIChat(ChatCompletions, Model<xAI>),
    XiaomiMessages(Messages, Model<Xiaomi>),
    XiaomiChat(ChatCompletions, Model<Xiaomi>),
}

impl Engine {
    pub fn resolve(catalogs: &Catalogs, provider: ProviderId, id: &str, protocol: Option<ProtocolId>) -> Result<Self, Error> {
        fn lookup<V: CatalogProvider>(catalog: &Catalog<V>, id: &str) -> Result<Model<V>, Error> {
            let model = catalog.resolve(id).ok_or_else(|| {
                if catalog.updated_at().is_none() {
                    Error::Session(format!(
                        "{} 模型目录不可用，无法选择 {id}。{}",
                        V::NAME,
                        catalog.error().unwrap_or_default()
                    ))
                } else {
                    Error::Session(format!("{} 目录中找不到模型 {id}", V::NAME))
                }
            })?;
            model.provider().key().map_err(|error| {
                Error::Session(format!(
                    "{} 无法发送请求 · {error}（settings.toml 的 [providers.{}]）",
                    V::NAME,
                    V::ID.key()
                ))
            })?;
            Ok(model)
        }
        Ok(match (provider, protocol) {
            (ProviderId::DeepSeek, None | Some(ProtocolId::Messages)) => Self::DeepSeekMessages(Messages, lookup(&catalogs.deepseek, id)?),
            (ProviderId::DeepSeek, Some(ProtocolId::ChatCompletions)) => Self::DeepSeekChat(ChatCompletions, lookup(&catalogs.deepseek, id)?),
            (ProviderId::Anthropic, None | Some(ProtocolId::Messages)) => Self::AnthropicMessages(Messages, lookup(&catalogs.anthropic, id)?),
            (ProviderId::Google, None | Some(ProtocolId::GenerateContent)) => {
                Self::GoogleGenerate(GenerateContent, lookup(&catalogs.google, id)?)
            }
            (ProviderId::OpenAI, None | Some(ProtocolId::ChatCompletions)) => Self::OpenAIChat(ChatCompletions, lookup(&catalogs.openai, id)?),
            (ProviderId::OpenRouter, None | Some(ProtocolId::ChatCompletions)) => {
                Self::OpenRouterChat(ChatCompletions, lookup(&catalogs.openrouter, id)?)
            }
            (ProviderId::XAI, None | Some(ProtocolId::ChatCompletions)) => Self::XAIChat(ChatCompletions, lookup(&catalogs.xai, id)?),
            (ProviderId::Xiaomi, None | Some(ProtocolId::Messages)) => Self::XiaomiMessages(Messages, lookup(&catalogs.xiaomi, id)?),
            (ProviderId::Xiaomi, Some(ProtocolId::ChatCompletions)) => Self::XiaomiChat(ChatCompletions, lookup(&catalogs.xiaomi, id)?),
            (_, Some(protocol)) => return Err(Error::Session(format!("{} 不支持协议 {protocol:?}", provider.key()))),
        })
    }

    pub fn binding(&self) -> Binding {
        fn binding<P: Protocol, V: Serves<P>>(_: &P, model: &Model<V>) -> Binding {
            Binding {
                provider: V::NAME.into(),
                protocol: P::NAME.into(),
                model: model.id().into(),
            }
        }
        match self {
            Self::DeepSeekMessages(p, m) => binding(p, m),
            Self::DeepSeekChat(p, m) => binding(p, m),
            Self::AnthropicMessages(p, m) => binding(p, m),
            Self::GoogleGenerate(p, m) => binding(p, m),
            Self::OpenAIChat(p, m) => binding(p, m),
            Self::OpenRouterChat(p, m) => binding(p, m),
            Self::XAIChat(p, m) => binding(p, m),
            Self::XiaomiMessages(p, m) => binding(p, m),
            Self::XiaomiChat(p, m) => binding(p, m),
        }
    }
}
