mod common;

mod chat_completions {
    use shiomi::model::ChatGPT;
    use shiomi::protocol::chat_completions::ChatCompletions;
    use shiomi::provider::open_ai::OpenAI;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(ChatCompletions, OpenAI, ChatGPT::Mini, Reasoning::Low, "你是谁？");
    }
}
