mod common;

mod generate_content {
    use shiomi::engine::Engine;
    use shiomi::flight::response::Delta;
    use shiomi::protocol::generate_content::GenerateContent;
    use shiomi::provider::google::Google;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(
            |m| Engine::GoogleGenerate(GenerateContent, m),
            Google,
            "models/gemini-3.1-pro-preview",
            Reasoning::Low,
            "你是谁？",
        );
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(
            |m| Engine::GoogleGenerate(GenerateContent, m),
            Google,
            "models/gemini-3.8-flash",
            Reasoning::Max,
            "一个房间里有三盏灯，房间外有三个开关。你只能进房间一次。如何确定哪个开关对应哪盏灯？",
        );
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}
