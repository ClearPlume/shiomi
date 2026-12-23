mod common;

mod chat_completions {
    use shiomi::engine::Engine;
    use shiomi::flight::response::Delta;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::x_ai::xAI;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(|m| Engine::XAIChat(ChatCompletions, m), xAI, "grok-4.6", Reasoning::Low, "你是谁？");
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(|m| Engine::XAIChat(ChatCompletions, m), xAI, "grok-4.6", Reasoning::Max, "你是谁？");
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}
