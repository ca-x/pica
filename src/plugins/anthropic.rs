use super::Page;
pub const PAGE: Page = Page {
    id: "anthropic",
    title: "Anthropic Messages",
    address: "API 根地址，不含 /v1",
    protocol: "anthropic",
    url: "",
    model: "",
    form: super::Form::API,
};
