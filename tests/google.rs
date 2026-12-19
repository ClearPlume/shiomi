mod common;

mod generate_content {
    use shiomi::flight::response::Delta;
    use shiomi::model::Gemini;
    use shiomi::protocol::generate_content::GenerateContent;
    use shiomi::provider::google::Google;
    use shiomi::request::Reasoning;

    #[test]
    #[ignore]
    fn basic() {
        crate::common::ask(GenerateContent, Google, Gemini::Pro, Reasoning::Low, "你是谁？");
    }

    #[test]
    #[ignore]
    fn reasoning() {
        let events = crate::common::ask(
            GenerateContent,
            Google,
            Gemini::Flash,
            Reasoning::Max,
            "一个房间里有三盏灯，房间外有三个开关。你只能进房间一次。如何确定哪个开关对应哪盏灯？",
        );
        assert!(events.iter().any(|d| matches!(d, Delta::Reasoning(_))));
    }
}
