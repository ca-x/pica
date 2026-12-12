use super::Page;
pub const PAGE: Page = Page {
    id: "openai",
    title: "OpenAI Responses",
    address: "API Base URL，含 /v1",
    protocol: "openai",
    url: "",
    model: "",
    form: super::Form::API,
};
