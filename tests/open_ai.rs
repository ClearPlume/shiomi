mod common;

mod chat_completions {
    use shiomi::engine::Engine;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::open_ai::OpenAI;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(
            |m| Engine::OpenAIChat(ChatCompletions, m),
            OpenAI,
            "gpt-5.6-luna",
            Reasoning::Low,
            "你是谁？",
        );
    }
}
