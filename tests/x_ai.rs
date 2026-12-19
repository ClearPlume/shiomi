mod common;

mod chat_completions {
    use shiomi::flight::response::Delta;
    use shiomi::model::Grok;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::x_ai::xAI;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(ChatCompletions, xAI, Grok::Standard, Reasoning::Low, "你是谁？");
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(ChatCompletions, xAI, Grok::Standard, Reasoning::Max, "你是谁？");
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}
